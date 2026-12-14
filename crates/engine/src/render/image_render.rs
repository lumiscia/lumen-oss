use std::{
    ops::Range,
    panic::{self, AssertUnwindSafe},
    sync::mpsc::{self, Receiver, SyncSender},
    thread::{self, Scope},
    time::{Duration, Instant},
};

use crate::{composition::Composition, gpu::OutputAlpha};
use image::{
    ExtendedColorType, ImageEncoder,
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
};
use lumen_ffmpeg::EncoderFamily;
use lumen_gpu::{Size, wgpu::TextureFormat};

use super::{
    CancelToken, Error, ErrorCode, OutputFormat, RenderOutput, RenderProgress, RenderReport,
    RenderTiming,
    device_budget::reserve_devices,
    encode_target::{
        checked_size, gpu_renderer_failed, poll, read_back, readback_failed, render_raster,
    },
    gpu::{create_gpu_renderer, prefetch_media_frames},
    media::LocalMediaStore,
    readback::{ReadbackRing, ReadbackSource, texture_bytes, unpad_rows},
    session::{HeldRenderer, RenderSession},
};

/// One finished frame of an image render.
#[derive(Debug)]
pub struct EncodedImage {
    /// The composition's frame number.
    pub frame: u32,
    /// The PNG or JPEG file.
    pub bytes: Vec<u8>,
}

/// A render of a still or an image sequence with its composition compiled, ready to hand frames to
/// a caller one at a time. Frames are read back and encoded while later ones render, so memory
/// holds a few frames, as many as worker threads plus the readback ring, whatever the length of the
/// range.
pub struct ImageRender<'a> {
    composition: &'a Composition,
    media_store: LocalMediaStore,
    format: OutputFormat,
    jpeg_quality: u8,
    frames: Range<u32>,
    /// The frames of the range to render, when not all of them.
    only: Option<Vec<u32>>,
    cancel: CancelToken,
    /// The session that lent the renderer, or keeps the one this render opens, once it ends well.
    session: Option<&'a mut RenderSession>,
    // Last, so everything holding a device closes before its room is given back.
    renderer: HeldRenderer,
}

impl<'a> ImageRender<'a> {
    /// Checks `output`, which must name an image format and a range that fits the timeline, and
    /// then opens the renderer. Cancelling `cancel` ends the wait for GPU device room, and stops
    /// [`run`](Self::run) with [`ErrorCode::Cancelled`].
    pub fn open(
        composition: &'a Composition,
        media_store: LocalMediaStore,
        output: &RenderOutput,
        cancel: CancelToken,
    ) -> Result<Self, Error> {
        Self::open_with(composition, media_store, output, cancel, None)
    }

    /// [`Self::open`], with `session`'s renderer when it lends one.
    pub(super) fn open_with(
        composition: &'a Composition,
        mut media_store: LocalMediaStore,
        output: &RenderOutput,
        cancel: CancelToken,
        mut session: Option<&'a mut RenderSession>,
    ) -> Result<Self, Error> {
        if output.format.image_extension().is_none() {
            return Err(Error::new(
                ErrorCode::InvalidOutput,
                "an image render needs a png, jpeg, png_sequence or jpeg_sequence format",
                false,
            ));
        }
        let frames = output.resolve(composition.timeline().duration_frames)?;
        let renderer = match RenderSession::lend(&mut session, &mut media_store, false)? {
            Some(lent) => lent,
            None => {
                let devices = reserve_devices(
                    EncoderFamily::Other,
                    media_store.video_options.prefer_hardware_decode,
                    &cancel,
                )?;
                let renderer =
                    create_gpu_renderer(&mut media_store).map_err(gpu_renderer_failed)?;
                HeldRenderer::new(renderer, devices)
            }
        };
        let mut render = Self {
            composition,
            media_store,
            format: output.format,
            jpeg_quality: output.jpeg_quality(),
            frames,
            only: None,
            cancel,
            session,
            renderer,
        };
        render
            .renderer
            .check_output_size(composition)
            .map_err(|err| Error::engine("failed to render", err))?;
        // A JPEG is the frame over black, composited in the blend space; a PNG keeps straight alpha.
        render
            .renderer
            .set_output_alpha(if output.format.is_jpeg() {
                OutputAlpha::Opaque
            } else {
                OutputAlpha::Straight
            });
        render
            .renderer
            .compile_with_output_format(composition, TextureFormat::Rgba8Unorm)
            .map_err(|err| Error::engine("failed to compile composition", err))?;
        Ok(render)
    }

    /// Sets the most glyph, stroke and decoration instances one text node may draw, as
    /// [`crate::gpu::GpuCompositionRenderer::set_max_text_glyphs`] does.
    pub fn set_max_text_glyphs(&mut self, glyphs: usize) {
        self.renderer.set_max_text_glyphs(glyphs);
    }

    /// Times each node's own bind, as
    /// [`crate::gpu::GpuCompositionRenderer::set_profile_nodes`] does, and reports it in
    /// [`RenderReport::node_timing`].
    pub fn set_profile_nodes(&mut self, profile: bool) {
        self.renderer.set_profile_nodes(profile);
    }

    /// The range this render draws from.
    pub fn frames(&self) -> Range<u32> {
        self.frames.clone()
    }

    /// Renders only `frames`, in the order given, in place of every frame of the range. Each must
    /// be in the range.
    pub fn render_only(&mut self, frames: Vec<u32>) -> Result<(), Error> {
        if let Some(frame) = frames.iter().find(|frame| !self.frames.contains(frame)) {
            return Err(Error::new(
                ErrorCode::InvalidOutput,
                format!(
                    "frame {frame} is outside the render's frames {}..{}",
                    self.frames.start, self.frames.end
                ),
                false,
            ));
        }
        self.only = Some(frames);
        Ok(())
    }

    /// Renders each frame in order and passes it to `on_image`, on the calling thread. An error
    /// from it ends the render: a [`Error`] as it is, and any other as [`ErrorCode::OutputIo`].
    /// Cancelling stops it before the next frame is rendered or handed over.
    ///
    /// Frames flow through a pipeline: the GPU renders a frame and copies it to a readback slot,
    /// the oldest slot's pixels go to the next encoder thread in turn, and the encoded frames are
    /// collected in the same order, so the images reach `on_image` in frame order.
    pub fn run(
        mut self,
        on_image: &mut dyn FnMut(EncodedImage) -> anyhow::Result<()>,
        on_progress: &mut dyn FnMut(RenderProgress),
    ) -> Result<RenderReport, Error> {
        let started = Instant::now();
        let frames: Box<dyn ExactSizeIterator<Item = u32>> = match self.only.take() {
            Some(frames) => Box::new(frames.into_iter()),
            None => Box::new(self.frames.clone()),
        };
        let total_frames = frames.len() as u32;
        let mut timing = RenderTiming::default();
        let mut ring = ReadbackRing::for_frames(
            &self.renderer.gpu_renderer().device,
            texture_bytes(self.renderer.output_size(self.composition)),
            total_frames as usize,
        );
        let (format, jpeg_quality) = (self.format, self.jpeg_quality);
        let cancel = self.cancel.clone();
        thread::scope(|scope| -> Result<(), Error> {
            let workers = encode_workers(total_frames as usize);
            let mut pool = EncodePool::start(scope, workers, format, jpeg_quality);
            let mut deliver = |pool: &mut EncodePool, timing: &mut RenderTiming| {
                let image = pool.collect(timing)?;
                cancel.check()?;
                deliver_image(image, on_image)?;
                let completed = pool.collected as u32;
                on_progress(RenderProgress {
                    stage: "rendering",
                    frame: completed,
                    total_frames,
                    ratio: (completed as f32 / total_frames as f32).clamp(0.0, 1.0),
                });
                Ok::<(), Error>(())
            };
            for frame in frames {
                self.cancel.check()?;
                prefetch_media_frames(self.composition, &self.media_store, frame);
                let rendered = render_raster(
                    &mut self.renderer,
                    self.composition,
                    &self.media_store,
                    frame,
                    &mut timing,
                )?;
                let size = checked_size(
                    self.renderer.output_size(self.composition),
                    &rendered.raster,
                    frame,
                )?;
                poll(&self.renderer, frame, &mut timing, None)?;
                let read = read_back(&mut ring, &mut timing, |ring| {
                    ring.push(
                        self.renderer.gpu_renderer(),
                        ReadbackSource::Texture(&rendered.raster.texture, size),
                        frame,
                    )
                })
                .map_err(readback_failed)?;
                if let Some((frame, pixels)) = read {
                    pool.send(frame, pixels, size)?;
                    if pool.outstanding() > pool.workers() {
                        deliver(&mut pool, &mut timing)?;
                    }
                }
            }
            let size = self.renderer.output_size(self.composition);
            while let Some((frame, pixels)) = read_back(&mut ring, &mut timing, |ring| {
                ring.pop(self.renderer.gpu_renderer())
            })
            .map_err(readback_failed)?
            {
                self.cancel.check()?;
                pool.send(frame, pixels, size)?;
                if pool.outstanding() > pool.workers() {
                    deliver(&mut pool, &mut timing)?;
                }
            }
            while pool.outstanding() > 0 {
                deliver(&mut pool, &mut timing)?;
            }
            Ok(())
        })?;
        drop(ring);
        timing.total = started.elapsed();
        let report = RenderReport::finish(&mut self.renderer, total_frames, timing);
        if let Some(session) = self.session {
            session.keep(self.renderer);
        }
        Ok(report)
    }
}

/// Hands one finished frame to `on_image`.
fn deliver_image(
    image: EncodedImage,
    on_image: &mut dyn FnMut(EncodedImage) -> anyhow::Result<()>,
) -> Result<(), Error> {
    let frame = image.frame;
    on_image(image).map_err(|error| {
        error.downcast::<Error>().unwrap_or_else(|error| {
            Error::new(
                ErrorCode::OutputIo,
                format!("failed to write frame {frame}"),
                true,
            )
            .caused_by(error)
        })
    })
}

/// The encoder threads a render of `frames` frames starts: every core but the render thread's,
/// up to 8 and to one a frame.
fn encode_workers(frames: usize) -> usize {
    thread::available_parallelism()
        .map_or(1, |cores| cores.get() - 1)
        .clamp(1, 8)
        .min(frames)
}

struct EncodeJob {
    frame: u32,
    /// Rows padded as the readback ring leaves them.
    pixels: Vec<u8>,
    size: Size,
}

struct Encoded {
    frame: u32,
    bytes: anyhow::Result<Vec<u8>>,
    took: Duration,
}

struct EncodeWorker {
    jobs: SyncSender<EncodeJob>,
    results: Receiver<Encoded>,
}

/// Encoder threads that take frames in turn and give them back in the same order. Each thread
/// holds at most one queued frame and one finished one, which bounds the frames in memory.
struct EncodePool {
    workers: Vec<EncodeWorker>,
    sent: usize,
    collected: usize,
}

impl EncodePool {
    /// Starts `count` threads in `scope`. They end when the pool is dropped.
    fn start<'scope>(
        scope: &'scope Scope<'scope, '_>,
        count: usize,
        format: OutputFormat,
        jpeg_quality: u8,
    ) -> Self {
        let workers = (0..count)
            .map(|_| {
                let (jobs, queued) = mpsc::sync_channel::<EncodeJob>(1);
                let (done, results) = mpsc::channel();
                scope.spawn(move || {
                    for EncodeJob {
                        frame,
                        mut pixels,
                        size,
                    } in queued
                    {
                        let started = Instant::now();
                        // A panic becomes the frame's error, so the scope's join doesn't panic.
                        let bytes = panic::catch_unwind(AssertUnwindSafe(|| {
                            unpad_rows(&mut pixels, size);
                            encode_image(pixels, size, format, jpeg_quality)
                        }))
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("the image encoder panicked")));
                        let took = started.elapsed();
                        if done.send(Encoded { frame, bytes, took }).is_err() {
                            break;
                        }
                    }
                });
                EncodeWorker { jobs, results }
            })
            .collect();
        Self {
            workers,
            sent: 0,
            collected: 0,
        }
    }

    fn workers(&self) -> usize {
        self.workers.len()
    }

    /// Frames sent and not yet collected.
    fn outstanding(&self) -> usize {
        self.sent - self.collected
    }

    /// Queues `pixels` for the next thread in turn, waiting if its queue is full.
    fn send(&mut self, frame: u32, pixels: Vec<u8>, size: Size) -> Result<(), Error> {
        let worker = &self.workers[self.sent % self.workers.len()];
        worker
            .jobs
            .send(EncodeJob {
                frame,
                pixels,
                size,
            })
            .map_err(|_| encoder_stopped())?;
        self.sent += 1;
        Ok(())
    }

    /// Waits for the oldest frame sent, adding the time its thread spent encoding it to
    /// `timing.encode_send`, which several threads make exceed the render's wall time.
    fn collect(&mut self, timing: &mut RenderTiming) -> Result<EncodedImage, Error> {
        let worker = &self.workers[self.collected % self.workers.len()];
        let Encoded { frame, bytes, took } =
            worker.results.recv().map_err(|_| encoder_stopped())?;
        self.collected += 1;
        timing.encode_send += took;
        let bytes = bytes.map_err(|err| {
            Error::new(
                ErrorCode::EncodeFailed,
                format!("failed to encode frame {frame}"),
                false,
            )
            .caused_by(err)
        })?;
        Ok(EncodedImage { frame, bytes })
    }
}

fn encoder_stopped() -> Error {
    Error::new(
        ErrorCode::EncodeFailed,
        "an image encoder thread stopped",
        false,
    )
}

/// RGBA pixels as a PNG, or their colour as a JPEG.
fn encode_image(
    pixels: Vec<u8>,
    size: Size,
    format: OutputFormat,
    jpeg_quality: u8,
) -> anyhow::Result<Vec<u8>> {
    let mut encoded = Vec::new();
    if format.is_jpeg() {
        let rgb: Vec<u8> = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect();
        JpegEncoder::new_with_quality(&mut encoded, jpeg_quality).write_image(
            &rgb,
            size.width,
            size.height,
            ExtendedColorType::Rgb8,
        )?;
    } else {
        PngEncoder::new(&mut encoded).write_image(
            &pixels,
            size.width,
            size.height,
            ExtendedColorType::Rgba8,
        )?;
    }
    Ok(encoded)
}
