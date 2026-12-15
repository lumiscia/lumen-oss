use std::{
    cell::Cell,
    path::Path,
    time::{Duration, Instant},
};

use crate::{
    composition::Composition,
    gpu::{EncodeYuvFormat, EncodeYuvLayout, GpuCompositionRenderer, RasterHandle, YuvConverter},
};
use lumen_ffmpeg::{
    AudioPacketEncoder, BitDepth, CpuVideoFrame, EncodedAudioPacket, Encoder, EncoderCandidate,
    EncoderFamily, FfmpegError, PixelFormat, VideoEncoderChoice, check_alpha, check_bit_depth,
};
use lumen_gpu::wgpu::{PollType, SubmissionIndex};

use super::{
    CancelToken, Error, ErrorCode,
    encoder::{AudioCancelled, EncoderSink, has_audio},
    gpu::RenderTiming,
    job::{FrameJob, GpuEncoder, HeldRenderer, Job, RendererOpen},
    readback::{ReadbackRing, ReadbackSource},
};

#[cfg(any(
    all(target_os = "linux", feature = "cuda", feature = "vulkan"),
    all(target_os = "macos", feature = "metal"),
))]
use super::device_budget::reserve_devices;
#[cfg(all(target_os = "linux", feature = "vulkan"))]
use super::device_budget::reserve_shared_video_device;

#[cfg(all(target_os = "linux", feature = "cuda", feature = "vulkan"))]
mod cuda;
#[cfg(all(target_os = "macos", feature = "metal"))]
mod metal;
#[cfg(all(target_os = "linux", feature = "vulkan"))]
mod vulkan;

/// How one render's frames get from the renderer into its encoder. Each target writes one finished
/// frame at a time and owns what has to happen between submitting it and encoding it.
#[allow(clippy::large_enum_variant)]
pub(super) enum EncodeTarget {
    /// Converts frames to the encoder's YUV format on the GPU, reads them back through a ring of
    /// buffers and encodes them on a writer thread.
    Cpu {
        sink: EncoderSink,
        converter: YuvConverter,
        ring: ReadbackRing,
    },
    /// Converts frames to NV12 or P010 on the render device, which the encoder shares.
    #[cfg(all(target_os = "linux", feature = "vulkan"))]
    Vulkan(vulkan::VulkanTarget),
    /// Renders into memory CUDA imports, converts the frames to NV12 or P010 there, and NVENC reads
    /// them.
    #[cfg(all(target_os = "linux", feature = "cuda", feature = "vulkan"))]
    Cuda(cuda::CudaTarget),
    /// Renders into pixel buffers VideoToolbox reads.
    #[cfg(all(target_os = "macos", feature = "metal"))]
    Metal(metal::MetalTarget),
}

/// The encoder a video render opened, how frames reach it, and its name.
pub(super) struct OpenedTarget {
    pub target: EncodeTarget,
    pub encoder: String,
    pub path: &'static str,
}

impl EncodeTarget {
    /// Opens the choice's encoders in order until one starts at the choice's bit depth and alpha,
    /// warning for each that won't, and returns it with the renderer that draws for it, opened as
    /// `renderer` says. Software encoders, and a Vulkan Video encoder on its device, draw with
    /// `lent` when given one, and encoders taking uploaded frames pass the renderer one of them
    /// opened to the next. A cancelled `cancel` ends the wait for GPU device room with the
    /// cancelled error.
    pub(super) fn open(
        choice: &VideoEncoderChoice,
        composition: &Composition,
        renderer: RendererOpen<'_>,
        output: &Path,
        cancel: &CancelToken,
        mut lent: Option<HeldRenderer>,
    ) -> Result<(HeldRenderer, OpenedTarget), Error> {
        choice
            .open(
                |candidate| {
                    Self::open_encoder(
                        candidate,
                        candidate.encoder.family(),
                        choice.bit_depth(),
                        choice.alpha(),
                        composition,
                        renderer,
                        output,
                        cancel,
                        &mut lent,
                    )
                    .map_err(WithCauses)
                },
                |warning| tracing::warn!("{warning}"),
            )
            .map(|(opened, _)| opened)
            .map_err(|WithCauses(error)| error)
    }

    /// The hardware encoders among the choice's that can write its bit depth and alpha.
    pub(super) fn gpu_encoder(choice: &VideoEncoderChoice) -> GpuEncoder {
        let mut hardware = choice
            .candidates()
            .iter()
            .filter(|candidate| {
                candidate.encoder.family().is_hardware()
                    && Self::check_writes(&candidate.encoder, choice.bit_depth(), choice.alpha())
                        .is_ok()
            })
            .map(|candidate| candidate.encoder.family())
            .peekable();
        if hardware.peek().is_none() {
            GpuEncoder::None
        } else if hardware.all(|family| family == EncoderFamily::Vulkan) {
            GpuEncoder::Vulkan
        } else {
            GpuEncoder::Other
        }
    }

    /// Why `encoder` can't write `bit_depth`, with alpha when `alpha` is set, if it can't.
    fn check_writes(encoder: &Encoder, bit_depth: BitDepth, alpha: bool) -> Result<(), String> {
        check_bit_depth(encoder, bit_depth)?;
        if alpha {
            check_alpha(encoder, bit_depth)?;
        }
        Ok(())
    }

    /// Opens one encoder on the target its family has, and CPU upload for the rest. A hardware
    /// target that won't open moves to CPU upload with the same encoder. CPU upload by a software
    /// encoder draws with `lent` when there is one, and leaves it there when the encoder won't
    /// start. A Vulkan Video encoder draws with `lent` when its device has encode queues, and
    /// otherwise every hardware encoder closes it first. A hardware encoder closes the renderer it
    /// drew with when it fails, lent or not. An encoder that can't write `bit_depth`, or alpha when
    /// asked for, fails to open.
    #[allow(
        clippy::too_many_arguments,
        reason = "the encoder, what it writes, and what the render shares with it"
    )]
    fn open_encoder(
        candidate: &EncoderCandidate,
        family: EncoderFamily,
        bit_depth: BitDepth,
        alpha: bool,
        composition: &Composition,
        renderer: RendererOpen<'_>,
        output: &Path,
        cancel: &CancelToken,
        lent: &mut Option<HeldRenderer>,
    ) -> Result<(HeldRenderer, OpenedTarget), Error> {
        if cancel.is_cancelled() {
            return Err(Error::cancelled());
        }
        let encoder = &candidate.encoder;
        let name = encoder.name();
        Self::check_writes(encoder, bit_depth, alpha)
            .map_err(|message| Error::new(ErrorCode::EncodeFailed, message, false))?;
        if family.is_hardware() && family != EncoderFamily::Vulkan {
            // It opens a renderer of its own, which decoders share the device of.
            *lent = None;
        }
        let on_gpu: Option<anyhow::Result<(HeldRenderer, Self, &'static str)>> = match family {
            #[cfg(all(target_os = "linux", feature = "vulkan"))]
            EncoderFamily::Vulkan => {
                let shares = super::job::DeviceNeeds {
                    decode: false,
                    vulkan_encode: true,
                };
                let held = match lent.take().filter(|held| held.covers(shares)) {
                    Some(held) => Ok(held),
                    None => renderer
                        .vulkan_video(timed_cell(&renderer.timing.device_wait, || {
                            reserve_shared_video_device(cancel)
                        })?),
                };
                Some(
                    held.and_then(|held| {
                        vulkan::VulkanTarget::open(
                            composition,
                            held,
                            output,
                            candidate,
                            bit_depth,
                            &renderer.timing.encoder_open,
                        )
                    })
                    .map(|(held, target)| (held, Self::Vulkan(target), "zero_copy")),
                )
            }
            #[cfg(all(target_os = "linux", feature = "cuda", feature = "vulkan"))]
            EncoderFamily::Nvenc => {
                let devices = timed_cell(&renderer.timing.device_wait, || {
                    reserve_devices(family, renderer.hardware_decode, cancel)
                })?;
                Some(
                    cuda::CudaTarget::open(
                        composition,
                        renderer,
                        devices,
                        output,
                        candidate,
                        bit_depth,
                    )
                    .map(|(held, target)| (held, Self::Cuda(target), "cuda")),
                )
            }
            #[cfg(all(target_os = "macos", feature = "metal"))]
            EncoderFamily::VideoToolbox => {
                let devices = timed_cell(&renderer.timing.device_wait, || {
                    reserve_devices(family, renderer.hardware_decode, cancel)
                })?;
                Some(
                    metal::MetalTarget::open(
                        composition,
                        renderer,
                        devices,
                        output,
                        candidate,
                        bit_depth,
                    )
                    .map(|(held, target)| (held, Self::Metal(target), "zero_copy")),
                )
            }
            _ => None,
        };
        let opened = |target, path| OpenedTarget {
            target,
            encoder: name.to_string(),
            path,
        };
        let unavailable = match on_gpu {
            Some(Ok((held, target, path))) => return Ok((held, opened(target, path))),
            Some(Err(error)) => Some(error),
            None => None,
        };

        // A hardware encoder reserves room for the device it opens, which a lent renderer lacks.
        let held = match lent.take().filter(|_| !family.is_hardware()) {
            Some(held) => held,
            None => renderer.reserve(family, cancel)?,
        };
        match Self::open_upload(
            &held.renderer,
            candidate,
            bit_depth,
            alpha,
            composition,
            output,
            &renderer.timing.encoder_open,
        ) {
            Ok(target) => {
                if let Some(error) = unavailable {
                    tracing::warn!(
                        "{name} can't keep frames on the GPU, uploading them instead: {error:#}"
                    );
                }
                Ok((held, opened(target, "cpu_upload")))
            }
            Err(error) => {
                // The upload room a hardware encoder reserved is more than the next one needs.
                if !family.is_hardware() {
                    *lent = Some(held);
                }
                Err(error)
            }
        }
    }

    /// Starts `candidate` on frames `renderer` converts to its YUV format and reads back.
    fn open_upload(
        renderer: &GpuCompositionRenderer,
        candidate: &EncoderCandidate,
        bit_depth: BitDepth,
        alpha: bool,
        composition: &Composition,
        output: &Path,
        encoder_open: &Cell<Duration>,
    ) -> Result<Self, Error> {
        let (encoder, quality) = (&candidate.encoder, &candidate.quality);
        renderer
            .check_output_size(composition)
            .map_err(|err| Error::engine("failed to render", err))?;
        let size = renderer.output_size(composition);
        let sink = timed_cell(encoder_open, || {
            EncoderSink::create(
                output,
                size.width,
                size.height,
                composition.timeline().fps(),
                encoder,
                quality,
                bit_depth,
                alpha,
                has_audio(composition),
            )
        })
        .map_err(encoder_start_failed)?;
        let format = yuv_format(sink.input_format()).ok_or_else(|| {
            Error::new(
                ErrorCode::EncodeFailed,
                format!(
                    "`{}` takes {:?} frames, which lumen can't convert to",
                    encoder.name(),
                    sink.input_format()
                ),
                false,
            )
        })?;
        let layout = EncodeYuvLayout::new(size.width, size.height, format);
        let converter = YuvConverter::new(renderer.gpu_renderer(), layout, true);
        let ring = ReadbackRing::new(&renderer.gpu_renderer().device, layout.size());
        Ok(Self::Cpu {
            sink,
            converter,
            ring,
        })
    }

    /// The format frames render to. Targets that convert to YUV on the GPU take unquantised
    /// float colour and quantise once, after chroma averaging.
    pub(super) fn output_format(&self) -> lumen_gpu::wgpu::TextureFormat {
        match self {
            Self::Cpu { .. } => lumen_gpu::wgpu::TextureFormat::Rgba16Float,
            #[cfg(all(target_os = "linux", feature = "vulkan"))]
            Self::Vulkan(_) => lumen_gpu::wgpu::TextureFormat::Rgba16Float,
            #[cfg(all(target_os = "linux", feature = "cuda", feature = "vulkan"))]
            Self::Cuda(_) => lumen_gpu::wgpu::TextureFormat::Rgba16Float,
            #[cfg(all(target_os = "macos", feature = "metal"))]
            Self::Metal(_) => lumen_gpu::wgpu::TextureFormat::Bgra8Unorm,
        }
    }

    /// Renders frame `frame` of `job` and hands it to the encoder as the frame at `pts` of the
    /// output, which counts from 0 whichever frame the output starts at.
    pub(super) fn write_frame(
        &mut self,
        job: &mut FrameJob,
        frame: u32,
        pts: u32,
        timing: &mut RenderTiming,
    ) -> Result<(), Error> {
        match self {
            Self::Cpu {
                sink,
                converter,
                ring,
            } => {
                let raster = job.render_raster(frame, timing)?.raster;
                let renderer = &*job.renderer;
                poll(renderer, frame, timing, None)?;
                checked_size(renderer.output_size(job.composition), &raster, frame)?;
                timed(&mut timing.render, || {
                    converter.submit(renderer.gpu_renderer(), &raster.texture)
                });
                let read = read_back(ring, timing, |ring| {
                    ring.push(
                        renderer.gpu_renderer(),
                        ReadbackSource::Buffer(converter.buffer()),
                        pts,
                    )
                })
                .map_err(readback_failed)?;
                send_read(sink, converter.layout(), read, timing)
            }
            #[cfg(all(target_os = "linux", feature = "vulkan"))]
            Self::Vulkan(target) => target.write_frame(job, frame, pts, timing),
            #[cfg(all(target_os = "linux", feature = "cuda", feature = "vulkan"))]
            Self::Cuda(target) => target.write_frame(job, frame, pts, timing),
            #[cfg(all(target_os = "macos", feature = "metal"))]
            Self::Metal(target) => target.write_frame(job, frame, pts, timing),
        }
    }

    /// Takes out the encoder of the output's audio stream, so the audio can encode on another
    /// thread while frames render. [`finish`](Self::finish) writes the packets it makes. `None`
    /// when the output has no audio.
    pub(super) fn take_audio_encoder(&mut self) -> Option<AudioPacketEncoder> {
        match self {
            Self::Cpu { sink, .. } => sink.take_audio_encoder(),
            #[cfg(all(target_os = "linux", feature = "vulkan"))]
            Self::Vulkan(target) => target.take_audio_encoder(),
            #[cfg(all(target_os = "linux", feature = "cuda", feature = "vulkan"))]
            Self::Cuda(target) => target.take_audio_encoder(),
            #[cfg(all(target_os = "macos", feature = "metal"))]
            Self::Metal(target) => target.take_audio_encoder(),
        }
    }

    /// Encodes the frames still in flight, writes `audio`, the packets of the encoder
    /// [`take_audio_encoder`](Self::take_audio_encoder) took, after the last of them, and finishes
    /// the output. Checks the job's cancel token between the frames it drains and before it
    /// finishes the encoder.
    pub(super) fn finish(
        self,
        job: &Job,
        audio: Vec<EncodedAudioPacket>,
        timing: &mut RenderTiming,
    ) -> Result<(), Error> {
        match self {
            Self::Cpu {
                mut sink,
                converter,
                mut ring,
            } => {
                loop {
                    job.cancel.check()?;
                    let Some(read) = read_back(&mut ring, timing, |ring| {
                        ring.pop(job.renderer.gpu_renderer())
                    })
                    .map_err(readback_failed)?
                    else {
                        break;
                    };
                    send_read(&mut sink, converter.layout(), Some(read), timing)?;
                }
                job.cancel.check()?;
                timed(&mut timing.encode_finish, || {
                    if !audio.is_empty() {
                        sink.send_audio(audio)?;
                    }
                    sink.finish()
                })
                .map_err(|err| encode_failed(format!("{err:#}")))
            }
            #[cfg(all(target_os = "linux", feature = "vulkan"))]
            Self::Vulkan(target) => finish_muxed(target.into_encoder(), job, audio, timing),
            #[cfg(all(target_os = "linux", feature = "cuda", feature = "vulkan"))]
            Self::Cuda(target) => finish_muxed(target.into_encoder(), job, audio, timing),
            #[cfg(all(target_os = "macos", feature = "metal"))]
            Self::Metal(target) => {
                let encoder = target.drain(job, timing)?;
                finish_muxed(encoder, job, audio, timing)
            }
        }
    }
}

/// An encoder of `candidate` at `depth` taking frames of `size` as `backend` textures, with AAC
/// for the composition's audio, on the device `configure` names.
#[cfg(any(
    all(target_os = "linux", feature = "vulkan"),
    all(target_os = "macos", feature = "metal"),
))]
#[allow(
    clippy::too_many_arguments,
    reason = "encoder config plus the open timing accumulator"
)]
fn gpu_texture_encoder(
    composition: &Composition,
    output: &Path,
    size: lumen_gpu::Size,
    candidate: &EncoderCandidate,
    depth: BitDepth,
    backend: lumen_ffmpeg::GpuBackend,
    encoder_open: &Cell<Duration>,
    configure: impl FnOnce(&mut lumen_ffmpeg::VideoEncoderConfig),
) -> anyhow::Result<lumen_ffmpeg::MuxedEncoder> {
    use crate::audio::{AUDIO_CHANNELS, AUDIO_SAMPLE_RATE};
    use anyhow::Context;
    use lumen_ffmpeg::{
        AudioEncoderConfig, EncodeMode, MuxedEncoder, Rational, VideoEncoderConfig,
    };

    let mut config = VideoEncoderConfig::cpu_rgba(
        size.width,
        size.height,
        Rational::from_fps(composition.timeline().fps())?,
        &candidate.encoder,
    );
    config.mode = EncodeMode::GpuTexture(backend);
    config.quality = candidate.quality.clone();
    config.bit_depth = depth;
    configure(&mut config);
    let audio = has_audio(composition)
        .then(|| AudioEncoderConfig::aac(AUDIO_SAMPLE_RATE, AUDIO_CHANNELS as u16));
    let encoder = timed_cell(encoder_open, || {
        MuxedEncoder::create_with_audio(output.to_string_lossy().to_string(), config, audio)
    })
    .with_context(|| format!("`{}` failed to start", candidate.encoder.name()))?;
    super::encoder::warn_if_container_cropped(&encoder);
    Ok(encoder)
}

/// Writes the audio packets after the last frame and finishes the encoder.
#[cfg(any(
    all(target_os = "linux", feature = "vulkan"),
    all(target_os = "macos", feature = "metal"),
))]
fn finish_muxed(
    mut encoder: lumen_ffmpeg::MuxedEncoder,
    job: &Job,
    audio: Vec<EncodedAudioPacket>,
    timing: &mut RenderTiming,
) -> Result<(), Error> {
    job.cancel.check()?;
    timed(&mut timing.encode_finish, || {
        if !audio.is_empty() {
            encoder.write_audio_packets(audio)?;
        }
        encoder.finish()
    })
    .map_err(|err| encode_failed(err.to_string()))
}

pub(super) fn timed<T>(total: &mut Duration, work: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let result = work();
    *total += started.elapsed();
    result
}

/// [`timed`], adding to a total that others hold too.
pub(super) fn timed_cell<T>(total: &Cell<Duration>, work: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let result = work();
    total.set(total.get() + started.elapsed());
    result
}

/// Runs `work` on `ring`, counting the time it spent waiting for the GPU as `gpu` and the rest as
/// `readback`.
pub(super) fn read_back<T>(
    ring: &mut ReadbackRing,
    timing: &mut RenderTiming,
    work: impl FnOnce(&mut ReadbackRing) -> T,
) -> T {
    let started = Instant::now();
    let result = work(ring);
    let waited = ring.take_gpu_wait();
    timing.gpu += waited;
    timing.readback += started.elapsed().saturating_sub(waited);
    result
}

/// A frame the readback ring returned, laid out as `layout` says, handed to the encoder.
fn send_read(
    sink: &mut EncoderSink,
    layout: EncodeYuvLayout,
    read: Option<(u32, Vec<u8>)>,
    timing: &mut RenderTiming,
) -> Result<(), Error> {
    let Some((frame, data)) = read else {
        return Ok(());
    };
    let frame = CpuVideoFrame {
        width: layout.width,
        height: layout.height,
        stride: layout.pitch() as usize,
        pixel_format: sink.input_format(),
        pts: Some(i64::from(frame)),
        data,
    };
    timed(&mut timing.encode_send, || sink.send_frame(frame))
        .map_err(|err| encode_failed(format!("{err:#}")))
}

/// The converter format for frames an encoder takes in `format`.
fn yuv_format(format: PixelFormat) -> Option<EncodeYuvFormat> {
    match format {
        PixelFormat::Nv12 => Some(EncodeYuvFormat::Nv12),
        PixelFormat::P010 => Some(EncodeYuvFormat::P010),
        PixelFormat::Yuv420p => Some(EncodeYuvFormat::Yuv420p),
        PixelFormat::Yuv420p10 => Some(EncodeYuvFormat::Yuv420p10),
        PixelFormat::Yuva420p => Some(EncodeYuvFormat::Yuva420p),
        PixelFormat::Yuv444p10 => Some(EncodeYuvFormat::Yuv444p10),
        PixelFormat::Yuva444p10 => Some(EncodeYuvFormat::Yuva444p10),
        _ => None,
    }
}

pub(super) fn readback_failed(err: anyhow::Error) -> Error {
    render_failed("failed reading rendered pixels back".to_string()).caused_by(err)
}

fn render_failed(message: String) -> Error {
    Error::new(ErrorCode::RenderFailed, message, true)
}

fn encode_failed(message: String) -> Error {
    Error::new(ErrorCode::EncodeFailed, message, true)
}

/// An error that displays with its causes, so the warning for an encoder that won't open says why.
struct WithCauses(Error);

impl std::fmt::Display for WithCauses {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)?;
        let mut cause = std::error::Error::source(&self.0);
        while let Some(error) = cause {
            write!(f, ": {error}")?;
            cause = error.source();
        }
        Ok(())
    }
}

/// An encoder that wouldn't start. Failing on the output is `output_io`, and running short of
/// memory, descriptors or a hardware encoder session is retryable. Anything else is a bad option or
/// an encoder this host can't run, which another attempt won't fix.
fn encoder_start_failed(error: anyhow::Error) -> Error {
    let message = "lumen-ffmpeg encoder failed to start";
    match error.downcast::<FfmpegError>() {
        Ok(error) => {
            let code = if error.is_output_failure() {
                ErrorCode::OutputIo
            } else {
                ErrorCode::EncodeFailed
            };
            Error::new(code, message, error.is_resource_exhaustion()).caused_by(error)
        }
        Err(error) => Error::new(ErrorCode::EncodeFailed, message, false).caused_by(error),
    }
}

pub(super) fn gpu_renderer_failed(err: anyhow::Error) -> Error {
    render_failed("failed to create GPU renderer".to_string()).caused_by(err)
}

/// A failure mixing the audio has the engine's code, and one encoding it is `encode_failed`.
pub(super) fn audio_render_failed(err: anyhow::Error) -> Error {
    if err.is::<AudioCancelled>() {
        return Error::cancelled();
    }
    encode_failed("failed to write the audio".to_string()).caused_by(err)
}

/// The size of `raster`, which fails unless it is the renderer's `output` size.
pub(super) fn checked_size(
    output: lumen_gpu::Size,
    raster: &RasterHandle,
    frame: u32,
) -> Result<lumen_gpu::Size, Error> {
    let size = raster.domain.storage_size;
    if size != output {
        return Err(render_failed(format!(
            "frame {frame} dimensions {}x{} do not match the output {}x{}",
            size.width, size.height, output.width, output.height
        )));
    }
    Ok(size)
}

#[cfg(all(target_os = "macos", feature = "metal"))]
fn poll_failed(frame: u32, err: impl std::fmt::Display) -> Error {
    render_failed(format!("GPU poll failed at frame {frame}: {err}"))
}

/// Collects finished GPU work, first waiting for the submission `until` if there is one.
pub(super) fn poll(
    renderer: &GpuCompositionRenderer,
    frame: u32,
    timing: &mut RenderTiming,
    until: Option<SubmissionIndex>,
) -> Result<(), Error> {
    let (poll_type, spent) = match until {
        Some(submission) => (
            PollType::Wait {
                submission_index: Some(submission),
                timeout: None,
            },
            &mut timing.gpu,
        ),
        None => (PollType::Poll, &mut timing.flush),
    };
    timed(spent, || renderer.gpu_renderer().device.poll(poll_type))
        .map(|_| ())
        .map_err(|err| render_failed(format!("GPU poll failed at frame {frame}: {err}")))
}

#[cfg(test)]
mod start_failure_tests {
    use lumen_ffmpeg::{Encoder, EncoderQuality, FfmpegErrorKind};

    use super::*;

    fn failed(operation: &'static str, errno: i32) -> anyhow::Error {
        let mut error = FfmpegError::new(operation, "failed");
        error.code = Some(-errno);
        error.into()
    }

    fn output_failed(errno: i32) -> anyhow::Error {
        let mut error = FfmpegError::new("avio_open", "failed").with_kind(FfmpegErrorKind::Output);
        error.code = Some(-errno);
        error.into()
    }

    #[test]
    fn failing_on_the_output_is_output_io() {
        let error = encoder_start_failed(output_failed(libc::ENOENT));
        assert_eq!(error.code(), ErrorCode::OutputIo);
        assert!(!error.retryable());
    }

    #[test]
    fn running_short_of_a_resource_is_retryable() {
        for (cause, code) in [
            (
                failed("avcodec_open2", libc::ENOMEM),
                ErrorCode::EncodeFailed,
            ),
            (
                failed("av_hwdevice_ctx_create", libc::EBUSY),
                ErrorCode::EncodeFailed,
            ),
            (output_failed(libc::EMFILE), ErrorCode::OutputIo),
        ] {
            let error = encoder_start_failed(cause);
            assert_eq!(error.code(), code);
            assert!(error.retryable());
        }
    }

    #[test]
    fn invalid_options_and_unknown_causes_are_permanent() {
        let invalid = encoder_start_failed(failed("avcodec_open2", libc::EINVAL));
        assert_eq!(invalid.code(), ErrorCode::EncodeFailed);
        assert!(!invalid.retryable());
        let other = encoder_start_failed(anyhow::anyhow!("startup thread stopped"));
        assert_eq!(other.code(), ErrorCode::EncodeFailed);
        assert!(!other.retryable());
    }

    #[test]
    fn the_ffmpeg_error_stays_the_source() {
        let error = encoder_start_failed(output_failed(libc::ENOENT));
        let source = std::error::Error::source(&error).expect("source");
        assert!(source.downcast_ref::<FfmpegError>().is_some());
    }

    #[test]
    fn only_hardware_encoders_that_can_write_the_output_count_as_gpu_encoders() {
        let choice = |encoders: &[&str]| {
            VideoEncoderChoice::new(
                encoders
                    .iter()
                    .map(|encoder| EncoderCandidate {
                        encoder: Encoder::parse(encoder),
                        quality: EncoderQuality::default(),
                    })
                    .collect(),
            )
            .unwrap()
        };
        let alpha_mov = choice(&["prores_ks", "hevc_vulkan"])
            .with_bit_depth(BitDepth::Ten)
            .with_alpha(true);
        assert_eq!(EncodeTarget::gpu_encoder(&alpha_mov), GpuEncoder::None);
        let ten_bit_h264 = choice(&["libx264", "h264_vulkan"]).with_bit_depth(BitDepth::Ten);
        assert_eq!(EncodeTarget::gpu_encoder(&ten_bit_h264), GpuEncoder::None);
        assert_eq!(
            EncodeTarget::gpu_encoder(&choice(&["libx264", "h264_vulkan"])),
            GpuEncoder::Vulkan
        );
        assert_eq!(
            EncodeTarget::gpu_encoder(&choice(&["h264_vulkan", "h264_nvenc", "libx264"])),
            GpuEncoder::Other
        );
    }

    #[test]
    fn an_output_in_a_missing_directory_is_output_io() {
        let _gpu = crate::render::gpu_test_guard();
        let missing = std::env::temp_dir()
            .join("lumen-no-such-dir")
            .join("out.mp4");
        let Err(error) = EncoderSink::create(
            &missing,
            16,
            16,
            30.0,
            &Encoder::parse("libx264"),
            &EncoderQuality::default(),
            BitDepth::Eight,
            false,
            false,
        ) else {
            panic!("the output can't be created");
        };
        assert_eq!(encoder_start_failed(error).code(), ErrorCode::OutputIo);
    }
}

#[cfg(all(test, target_os = "linux", feature = "cuda", feature = "vulkan"))]
mod tests {
    use lumen_ffmpeg::{
        DecodeMode, DecodedVideoFrame, Encoder, EncoderQuality, InputContext, VideoDecoder,
        VideoDecoderConfig, YuvVideoFrame,
    };

    use super::*;

    /// Decodes the first video stream of `path` to the YUV planes it stores, which sidesteps any
    /// colour conversion.
    fn decode_yuv(path: &std::path::Path) -> Vec<YuvVideoFrame> {
        let mut input = InputContext::open(path.to_string_lossy().to_string()).expect("open video");
        let stream_index = input
            .best_video_stream()
            .expect("video stream")
            .stream_index;
        let mut decoder = VideoDecoder::open(
            &input,
            VideoDecoderConfig {
                stream_index,
                mode: DecodeMode::Cpu,
            },
        )
        .expect("open decoder");
        let mut frames = Vec::new();
        let mut take = |decoder: &mut VideoDecoder| {
            while let Some(frame) = decoder.receive_video_frame().expect("receive frame") {
                match frame {
                    DecodedVideoFrame::Yuv(frame) => frames.push(frame),
                    DecodedVideoFrame::Rgba { .. } => panic!("the encoder writes a YUV stream"),
                }
            }
        };
        while let Some(packet) = input.read_packet().expect("read packet") {
            decoder.send_packet(&packet).expect("send packet");
            take(&mut decoder);
        }
        decoder.send_eof().expect("send eof");
        take(&mut decoder);
        frames
    }

    /// libx264 can't take CUDA frames, so its target always fails to open, after the renderer and
    /// on NVIDIA the CUDA context are up.
    #[test]
    fn a_cuda_target_that_will_not_open_leaves_a_working_cpu_upload() {
        let _gpu = crate::render::gpu_test_guard();
        let composition = super::super::parse_composition(&serde_json::json!({
            "timeline": { "fps": 24, "duration_frames": 3 },
            "render_settings": { "width": 16, "height": 16 },
            "nodes": [
                { "id": 1, "type": "background", "params": { "paint": [255, 0, 0, 255], "width": 16, "height": 16 } },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [{ "from_node": 1, "from_port": "output", "to_node": 2, "to_port": "source" }]
        }))
        .unwrap();
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("output.mp4");
        let candidate = EncoderCandidate {
            encoder: Encoder::parse("libx264"),
            quality: EncoderQuality::default(),
        };
        let media_store = crate::render::LocalMediaStore::new(
            directory.path().to_path_buf(),
            &crate::render::RenderConfig::default(),
        );

        let (
            mut job,
            OpenedTarget {
                mut target,
                encoder,
                path,
            },
        ) = Job::open(
            &composition,
            media_store,
            &crate::render::RendererConfig::default(),
            CancelToken::new(),
            None,
            GpuEncoder::Other,
            |renderer, mut lent, cancel| {
                EncodeTarget::open_encoder(
                    &candidate,
                    EncoderFamily::Nvenc,
                    BitDepth::Eight,
                    false,
                    &composition,
                    renderer,
                    &output,
                    cancel,
                    &mut lent,
                )
            },
        )
        .unwrap();

        assert_eq!((encoder.as_str(), path), ("libx264", "cpu_upload"));
        let mut timing = RenderTiming::default();
        for frame in 0..3 {
            target
                .write_frame(&mut job.frame_job(), frame, frame, &mut timing)
                .unwrap();
        }
        target.finish(&job, Vec::new(), &mut timing).unwrap();
        let frames = decode_yuv(&output);
        assert_eq!(frames.len(), 3);
        // The encoder writes red (255, 0, 0) as BT.709 limited-range Y'CbCr.
        const RED: [u16; 3] = [63, 102, 240];
        for (frame, decoded) in frames.iter().enumerate() {
            let is_red = (0..decoded.height)
                .flat_map(|y| (0..decoded.width).map(move |x| (x, y)))
                .all(|(x, y)| {
                    let sample = decoded.sample(x, y);
                    sample
                        .iter()
                        .zip(RED)
                        .all(|(got, want)| got.abs_diff(want) <= 8)
                });
            assert!(is_red, "frame {frame} isn't the composition's red");
        }
    }
}
