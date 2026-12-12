use std::{
    collections::VecDeque,
    sync::mpsc::{self, TryRecvError},
    time::{Duration, Instant},
};

use anyhow::{Context, anyhow};
use lumen_gpu::{
    Size,
    wgpu::{self, Buffer, BufferAsyncError, MapMode, PollType, SubmissionIndex, Texture},
};

/// Frames whose bytes can be on their way to the CPU at once. Each holds a frame-sized buffer.
const RING_SLOTS: usize = 3;

type MapResult = Result<(), BufferAsyncError>;

/// What a frame is copied from.
#[derive(Clone, Copy)]
pub(super) enum ReadbackSource<'a> {
    /// A buffer holding exactly the ring's frame size.
    Buffer(&'a Buffer),
    /// The `Rgba8` texels at the origin of a texture, which come out with each row padded to
    /// [`padded_row`]. Rings for these have [`texture_bytes`] slots.
    Texture(&'a Texture, Size),
}

/// The bytes of one `Rgba8` row of `width` texels once padded to a texture copy's row alignment.
fn padded_row(width: u32) -> usize {
    (width as usize * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize)
}

/// The ring frame size for an `Rgba8` texture of `size`.
pub(super) fn texture_bytes(size: Size) -> u64 {
    (padded_row(size.width) * size.height as usize) as u64
}

/// Packs the rows of `bytes`, which a [`ReadbackSource::Texture`] of `size` padded, to a tight
/// `Rgba8` image in place.
pub(super) fn unpad_rows(bytes: &mut Vec<u8>, size: Size) {
    let (row, padded) = (size.width as usize * 4, padded_row(size.width));
    if row == padded {
        return;
    }
    for y in 1..size.height as usize {
        bytes.copy_within(y * padded..y * padded + row, y * row);
    }
    bytes.truncate(row * size.height as usize);
}

struct Pending {
    frame: u32,
    buffer: Buffer,
    submission: SubmissionIndex,
    mapped: mpsc::Receiver<MapResult>,
}

/// Copies converted frames into a fixed ring of buffers and maps them while the GPU renders on,
/// so the CPU reads a frame back [`RING_SLOTS`] frames after it was rendered instead of waiting
/// for it. Frames come out in the order they went in.
pub(super) struct ReadbackRing {
    size: u64,
    free: Vec<Buffer>,
    pending: VecDeque<Pending>,
    gpu_wait: Duration,
}

impl ReadbackRing {
    /// A ring for frames of `size` bytes.
    pub(super) fn new(device: &wgpu::Device, size: u64) -> Self {
        Self::for_frames(device, size, RING_SLOTS)
    }

    /// A ring for `frames` frames of `size` bytes, with a slot for each up to [`RING_SLOTS`].
    pub(super) fn for_frames(device: &wgpu::Device, size: u64, frames: usize) -> Self {
        let free = (0..frames.min(RING_SLOTS))
            .map(|_| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("lumen readback ring"),
                    size: size.max(4),
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                })
            })
            .collect();
        Self {
            size,
            free,
            pending: VecDeque::with_capacity(RING_SLOTS),
            gpu_wait: Duration::ZERO,
        }
    }

    /// The time since the last call that [`pop`](Self::pop) spent waiting for the GPU to finish
    /// the frame, before any of its bytes were copied.
    pub(super) fn take_gpu_wait(&mut self) -> Duration {
        std::mem::take(&mut self.gpu_wait)
    }

    /// Queues the copy of `source`, which holds `frame`, behind the work already submitted, so
    /// later work may rewrite `source`. With every slot in use it first waits for the oldest frame
    /// and returns its bytes.
    pub(super) fn push(
        &mut self,
        renderer: &lumen_gpu::Renderer,
        source: ReadbackSource<'_>,
        frame: u32,
    ) -> anyhow::Result<Option<(u32, Vec<u8>)>> {
        let oldest = if self.free.is_empty() {
            self.pop(renderer)?
        } else {
            None
        };
        let buffer = self.free.pop().expect("popping the oldest frees a slot");
        let mut encoder = renderer
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("lumen readback ring encoder"),
            });
        match source {
            ReadbackSource::Buffer(source) => {
                encoder.copy_buffer_to_buffer(source, 0, &buffer, 0, self.size);
            }
            ReadbackSource::Texture(texture, size) => encoder.copy_texture_to_buffer(
                texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded_row(size.width) as u32),
                        rows_per_image: Some(size.height),
                    },
                },
                size.as_extent(),
            ),
        }
        let submission = renderer.queue.submit([encoder.finish()]);
        let (sender, mapped) = mpsc::channel();
        buffer.slice(..).map_async(MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        self.pending.push_back(Pending {
            frame,
            buffer,
            submission,
            mapped,
        });
        Ok(oldest)
    }

    /// Waits for the oldest queued frame and returns its bytes, or `None` when nothing is queued.
    pub(super) fn pop(
        &mut self,
        renderer: &lumen_gpu::Renderer,
    ) -> anyhow::Result<Option<(u32, Vec<u8>)>> {
        let Some(pending) = self.pending.pop_front() else {
            return Ok(None);
        };
        let waiting = Instant::now();
        let result = renderer
            .device
            .poll(PollType::Wait {
                submission_index: Some(pending.submission),
                timeout: None,
            })
            .context("GPU readback poll failed")
            .and_then(|_| match pending.mapped.try_recv() {
                Ok(result) => Ok(result),
                Err(TryRecvError::Empty) => {
                    renderer
                        .device
                        .poll(PollType::wait_indefinitely())
                        .context("GPU readback poll failed")?;
                    pending
                        .mapped
                        .recv()
                        .map_err(|_| anyhow!("GPU readback callback closed"))
                }
                Err(TryRecvError::Disconnected) => Err(anyhow!("GPU readback callback closed")),
            });
        self.gpu_wait += waiting.elapsed();
        let result = result?;
        result.context("GPU readback map failed")?;
        let mapped = pending
            .buffer
            .slice(..)
            .get_mapped_range()
            .context("GPU readback map range failed")?;
        let bytes = mapped[..self.size as usize].to_vec();
        drop(mapped);
        pending.buffer.unmap();
        self.free.push(pending.buffer);
        Ok(Some((pending.frame, bytes)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pattern(frame: u32, size: u64) -> Vec<u8> {
        (0..size as u32)
            .map(|index| (index.wrapping_mul(31) ^ frame.wrapping_mul(97)) as u8)
            .collect()
    }

    #[test]
    fn frames_come_back_in_order_from_a_reused_source() {
        let _gpu = crate::render::gpu_test_guard();
        let renderer = match pollster::block_on(lumen_gpu::Renderer::new()) {
            Ok(renderer) => renderer,
            Err(error) => {
                return crate::gpu::test_device::skip_without_gpu("readback ring test", error);
            }
        };
        let size = 37 * 4 * 5;
        let source = renderer.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut ring = ReadbackRing::new(&renderer.device, size);
        let frames = 3 * RING_SLOTS as u32 + 1;

        let mut read = Vec::new();
        for frame in 0..frames {
            renderer
                .queue
                .write_buffer(&source, 0, &pattern(frame, size));
            read.extend(
                ring.push(&renderer, ReadbackSource::Buffer(&source), frame)
                    .unwrap(),
            );
            assert!(ring.pending.len() <= RING_SLOTS);
        }
        while let Some(next) = ring.pop(&renderer).unwrap() {
            read.push(next);
        }

        assert_eq!(read.len(), frames as usize);
        for (index, (frame, bytes)) in read.into_iter().enumerate() {
            assert_eq!(frame, index as u32);
            assert_eq!(bytes, pattern(frame, size), "frame {frame}");
        }
        assert_eq!(ring.free.len(), RING_SLOTS);
        for frames in [0, 1] {
            let ring = ReadbackRing::for_frames(&renderer.device, size, frames);
            assert_eq!(ring.free.len(), frames, "a ring for {frames} frames");
        }
    }

    #[test]
    fn texture_rows_come_back_unpadded_and_in_order() {
        let _gpu = crate::render::gpu_test_guard();
        let renderer = match pollster::block_on(lumen_gpu::Renderer::new()) {
            Ok(renderer) => renderer,
            Err(error) => {
                return crate::gpu::test_device::skip_without_gpu("readback ring test", error);
            }
        };
        let size = Size::new(37, 5);
        let texture = renderer.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: size.as_extent(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut ring = ReadbackRing::new(&renderer.device, texture_bytes(size));
        let tight = size.width as u64 * 4 * size.height as u64;
        let frames = 2 * RING_SLOTS as u32 + 1;

        let mut read = Vec::new();
        for frame in 0..frames {
            renderer.queue.write_texture(
                texture.as_image_copy(),
                &pattern(frame, tight),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(size.width * 4),
                    rows_per_image: Some(size.height),
                },
                size.as_extent(),
            );
            read.extend(
                ring.push(&renderer, ReadbackSource::Texture(&texture, size), frame)
                    .unwrap(),
            );
        }
        while let Some(next) = ring.pop(&renderer).unwrap() {
            read.push(next);
        }

        assert_eq!(read.len(), frames as usize);
        for (index, (frame, mut bytes)) in read.into_iter().enumerate() {
            assert_eq!(frame, index as u32);
            unpad_rows(&mut bytes, size);
            assert_eq!(bytes, pattern(frame, tight), "frame {frame}");
        }
    }
}
