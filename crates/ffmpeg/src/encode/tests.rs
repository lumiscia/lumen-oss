use std::fs;

#[cfg(ffmpeg_frame_cropping)]
use crate::FfmpegError;
#[cfg(ffmpeg_frame_cropping)]
use crate::ffi::sys;
#[cfg(ffmpeg_frame_cropping)]
use crate::format::InputContext;
use crate::gpu::GpuBackend;
#[cfg(feature = "vulkan")]
use crate::gpu::GpuVideoInput;
use crate::video::{CpuVideoFrame, EncodeMode, PixelFormat};

use super::{muxed::MuxedEncoder, quality::RateControl, video::VideoEncoderConfig};

#[cfg(feature = "vulkan")]
#[test]
fn cpu_upload_encoder_rejects_gpu_input() {
    let dir = tempfile::tempdir().expect("temp dir");
    use ash::vk::Handle;

    use crate::gpu::VulkanVideoFrame;

    let path = dir.path().join("gpu_failure.mp4");
    let config = VideoEncoderConfig::cpu_rgba(16, 16, 30, "libx264");
    let mut encoder =
        MuxedEncoder::create(path.to_string_lossy().to_string(), config).expect("libx264 encoder");
    // SAFETY: The CPU encoder rejects the frame before any work could read the fake buffer.
    let frame = unsafe {
        VulkanVideoFrame::new(
            ash::vk::Device::from_raw(1),
            ash::vk::Buffer::from_raw(1),
            crate::gpu::VulkanFrameLayout::nv12(16, 16),
            None,
            std::sync::Arc::new(()),
        )
    };
    let input = GpuVideoInput::Vulkan(&frame);

    let error = encoder
        .write_gpu_frame(&input)
        .expect_err("CPU encoder should reject GPU input");
    assert_eq!(error.backend, Some(GpuBackend::Vulkan));
}

#[cfg(feature = "vulkan")]
#[test]
fn vulkan_texture_encoder_rejects_invalid_config_at_create() {
    let dir = tempfile::tempdir().expect("temp dir");
    for (width, height, expected) in [
        (15, 16, "even dimensions"),
        (16, 15, "even dimensions"),
        (16, 16, "vulkan_device"),
    ] {
        let path = dir.path().join("gpu_create_failure.mp4");
        let mut config = VideoEncoderConfig::cpu_rgba(width, height, 30, "h264_vulkan");
        config.mode = EncodeMode::GpuTexture(GpuBackend::Vulkan);

        let error = match MuxedEncoder::create(path.to_string_lossy().to_string(), config) {
            Ok(_) => panic!("Vulkan texture encode at {width}x{height} should fail at create"),
            Err(error) => error,
        };
        assert_eq!(error.operation, "VideoEncoder::create");
        assert_eq!(error.backend, Some(GpuBackend::Vulkan));
        assert!(error.message.contains(expected), "{error}");
    }
}

#[cfg(ffmpeg_frame_cropping)]
#[test]
fn vulkan_av1_crops_coded_padding_in_the_container() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (width, height) = (256, 138);
    let path = dir.path().join("vulkan_crop.mp4");
    let config = VideoEncoderConfig::cpu_rgba(width, height, 30, "av1_vulkan");
    let mut encoder = match MuxedEncoder::create(path.to_string_lossy().to_string(), config) {
        Ok(encoder) => encoder,
        Err(error) if vulkan_encode_unavailable(&error) => {
            eprintln!("av1_vulkan unavailable ({error}); skipping Vulkan crop test");
            return;
        }
        Err(error) => panic!("av1_vulkan is available but failed to initialise: {error}"),
    };
    let Some(crop) = encoder.container_crop() else {
        eprintln!("av1_vulkan codes {width}x{height} exactly; skipping Vulkan crop test");
        return;
    };
    encoder
        .write_video_frame(&noisy_frame(width, height, 0))
        .expect("encode frame");
    encoder.finish().expect("finish encode");

    let input = InputContext::open(path.to_string_lossy().to_string()).expect("open encoded file");
    let stream = &input.media_info().video_streams[0];
    assert_eq!(
        (stream.width, stream.height),
        (crop.coded_width, crop.coded_height)
    );
    let sides: [u32; 4] = unsafe {
        let params = (**(*input.ptr).streams.add(stream.stream_index)).codecpar;
        let side_data = sys::av_packet_side_data_get(
            (*params).coded_side_data,
            (*params).nb_coded_side_data,
            sys::AVPacketSideDataType::AV_PKT_DATA_FRAME_CROPPING,
        );
        assert!(!side_data.is_null(), "stream has no cropping side data");
        std::slice::from_raw_parts((*side_data).data, 16)
            .as_chunks::<4>()
            .0
            .iter()
            .map(|side| u32::from_le_bytes(*side))
            .collect::<Vec<_>>()
            .try_into()
            .unwrap()
    };
    assert_eq!(
        sides,
        [0, crop.coded_height - height, 0, crop.coded_width - width]
    );
}

fn noisy_frame(width: u32, height: u32, seed: u32) -> CpuVideoFrame {
    let stride = width as usize * 4;
    let data = (0..stride * height as usize)
        .map(|index| {
            (index as u32)
                .wrapping_mul(2_654_435_761)
                .wrapping_add(seed) as u8
                >> 3
        })
        .collect();
    CpuVideoFrame {
        width,
        height,
        stride,
        pixel_format: PixelFormat::Rgba8,
        pts: Some(i64::from(seed)),
        data,
    }
}

/// A render that fails before its first frame still closes its encoder.
#[cfg(ffmpeg_frame_cropping)]
#[test]
fn finishing_a_vulkan_encoder_that_got_no_frames_does_not_crash() {
    let dir = tempfile::tempdir().expect("temp dir");
    for name in ["h264_vulkan", "av1_vulkan"] {
        let path = dir.path().join("vulkan_no_frames.mp4");
        let config = VideoEncoderConfig::cpu_rgba(256, 144, 30, name);
        let encoder = match MuxedEncoder::create(path.to_string_lossy().to_string(), config) {
            Ok(encoder) => encoder,
            Err(error) if vulkan_encode_unavailable(&error) => {
                eprintln!("{name} unavailable ({error}); skipping");
                continue;
            }
            Err(error) => panic!("{name} is available but failed to initialise: {error}"),
        };
        encoder.finish().expect("finish encode");
    }
}

#[test]
fn unsupported_rate_control_errors_at_create() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("unsupported_crf.mp4");
    let mut config = VideoEncoderConfig::cpu_rgba(16, 16, 30, "libx264");
    config.quality.rate_control = Some(RateControl::Crf(23));
    config.quality.preset = Some("p4".to_string());

    let error = match MuxedEncoder::create(path.to_string_lossy().to_string(), config) {
        Ok(_) => panic!("an NVENC preset should be rejected for libx264"),
        Err(error) => error,
    };
    assert!(error.message.contains("invalid preset"), "{error}");
}

#[test]
fn an_option_that_changes_the_pixel_format_errors_at_create() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("pixel_format_option.mp4");
    let mut config = VideoEncoderConfig::cpu_rgba(16, 16, 30, "libx264");
    config.quality.options = vec![("pixel_format".to_string(), "yuv444p".to_string())];
    let error = match MuxedEncoder::create(path.to_string_lossy().to_string(), config) {
        Ok(_) => panic!("the bit depth sets the pixel format, not an option"),
        Err(error) => error,
    };
    assert!(error.message.contains("pixel format"), "{error}");
}

#[test]
fn a_frame_without_a_pts_errors() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("no_pts.mp4");
    let config = VideoEncoderConfig::cpu_rgba(16, 16, 30, "libx264");
    let mut encoder =
        MuxedEncoder::create(path.to_string_lossy().to_string(), config).expect("libx264 encoder");
    let frame = CpuVideoFrame {
        pts: None,
        ..noisy_frame(16, 16, 0)
    };
    let error = encoder.write_video_frame(&frame).unwrap_err();
    assert!(error.message.contains("pts"), "{error}");
}

#[test]
fn texture_input_needs_an_encoder_of_that_backend() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("texture_mismatch.mp4");
    let mut config = VideoEncoderConfig::cpu_rgba(16, 16, 30, "libx264");
    config.mode = EncodeMode::GpuTexture(GpuBackend::Cuda);
    let error = match MuxedEncoder::create(path.to_string_lossy().to_string(), config) {
        Ok(_) => panic!("libx264 takes no CUDA textures"),
        Err(error) => error,
    };
    assert!(error.message.contains("libx264"), "{error}");
}

/// Missing encoder, no Vulkan device, or a device without video encode support.
#[cfg(ffmpeg_frame_cropping)]
fn vulkan_encode_unavailable(error: &FfmpegError) -> bool {
    error.operation == "avcodec_find_encoder_by_name"
        || error.operation == "av_hwdevice_ctx_create"
        || error.code == Some(sys::AVERROR(libc::ENOSYS))
}

/// Encodes a few frames with each software encoder's `standard` settings, where this build has it.
#[test]
fn software_encoders_encode_through_a_preset() {
    let dir = tempfile::tempdir().expect("temp dir");
    use crate::{EncodeCodec, QualityConfig, QualityRequest};

    for (codec, encoder) in [
        (EncodeCodec::Hevc, "libx265"),
        (EncodeCodec::Av1, "libsvtav1"),
    ] {
        if super::codec::encoder_info(&encoder.into()).is_err() {
            eprintln!("{encoder} not in this FFmpeg build; skipping");
            continue;
        }
        let choice = QualityConfig::built_in()
            .resolve(&QualityRequest {
                codec: Some(codec),
                encoder: Some(encoder.to_string()),
                ..QualityRequest::default()
            })
            .expect("standard has an entry");
        let path = dir.path().join(format!("{encoder}.mp4"));
        let mut config = VideoEncoderConfig::cpu_rgba(64, 64, 30, encoder);
        config.quality = choice.first().quality.clone();
        let mut muxed =
            MuxedEncoder::create(path.to_string_lossy().to_string(), config).expect(encoder);
        for seed in 0..5 {
            muxed
                .write_video_frame(&noisy_frame(64, 64, seed))
                .expect("write frame");
        }
        muxed.finish().expect("finish encode");
        assert!(fs::metadata(&path).expect("output").len() > 0);
    }
}

#[test]
fn a_container_that_cannot_hold_the_codec_errors_at_create() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("h264_in_webm.webm");
    let config = VideoEncoderConfig::cpu_rgba(16, 16, 30, "libx264");
    let error = match MuxedEncoder::create(path.to_string_lossy().to_string(), config) {
        Ok(_) => panic!("webm can't hold H.264"),
        Err(error) => error,
    };
    assert!(
        error.message.contains("webm container can't hold") && error.message.contains("libx264"),
        "{error}"
    );
}

/// A flat frame of `format` with luma `y`, neutral chroma, and alpha `left` on the left half and
/// `right` on the right, laid out as [`CpuVideoFrame`] describes with unpadded rows.
fn yuva_frame(format: PixelFormat, size: u32, y: u16, left: u16, right: u16) -> CpuVideoFrame {
    let (sample, full_chroma, depth) = match format {
        PixelFormat::Yuva420p => (1, false, 8),
        PixelFormat::Yuva444p10 => (2, true, 10),
        _ => unreachable!("an alpha format"),
    };
    let side = size as usize;
    let chroma_side = if full_chroma { side } else { side / 2 };
    let neutral = 1u16 << (depth - 1);
    let bytes = |value: u16| -> Vec<u8> {
        match sample {
            1 => vec![value as u8],
            _ => value.to_le_bytes().to_vec(),
        }
    };
    let mut data = Vec::new();
    for _ in 0..side * side {
        data.extend(bytes(y));
    }
    for _ in 0..2 * chroma_side * chroma_side {
        data.extend(bytes(neutral));
    }
    for _ in 0..side {
        for x in 0..side {
            data.extend(bytes(if x < side / 2 { left } else { right }));
        }
    }
    CpuVideoFrame {
        width: size,
        height: size,
        stride: side * sample,
        pixel_format: format,
        pts: Some(0),
        data,
    }
}

/// The first decoded frame of `path`'s video, with whether the container signals an alpha layer.
fn decode_first_yuv(path: &std::path::Path) -> (crate::video::YuvVideoFrame, bool) {
    use crate::video::{DecodeMode, DecodedVideoFrame, VideoDecoder, VideoDecoderConfig};

    let mut input = crate::format::InputContext::open(path.to_string_lossy().to_string())
        .expect("open encoded file");
    let stream_index = input
        .best_video_stream()
        .expect("video stream")
        .stream_index;
    let alpha_layer = input.has_alpha_layer(stream_index);
    let mut decoder = VideoDecoder::open(
        &input,
        VideoDecoderConfig {
            stream_index,
            mode: DecodeMode::Cpu,
        },
    )
    .expect("open decoder");
    loop {
        match input.read_packet().expect("read packet") {
            Some(packet) => decoder.send_packet(&packet).expect("send packet"),
            None => decoder.send_eof().expect("send eof"),
        }
        if let Some(frame) = decoder.receive_video_frame().expect("receive frame") {
            match frame {
                DecodedVideoFrame::Yuv(frame) => return (frame, alpha_layer),
                DecodedVideoFrame::Rgba { .. } => panic!("the stream decodes as YUV"),
            }
        }
    }
}

/// The alpha sample at `(x, y)` of a decoded planar frame with alpha.
fn alpha_sample(frame: &crate::video::YuvVideoFrame, x: u32, y: u32) -> u16 {
    let (width, height) = (frame.width as usize, frame.height as usize);
    let bytes = if frame.depth > 8 { 2 } else { 1 };
    let chroma = match frame.subsampling {
        crate::video::YuvSubsampling::Yuv444 => width * height,
        _ => width.div_ceil(2) * height.div_ceil(2),
    };
    let at = (width * height + 2 * chroma + y as usize * width + x as usize) * bytes;
    match bytes {
        1 => u16::from(frame.data[at]),
        _ => u16::from_le_bytes([frame.data[at], frame.data[at + 1]]),
    }
}

#[test]
fn alpha_planes_reach_prores_in_mov_and_vp9_in_webm() {
    let dir = tempfile::tempdir().expect("temp dir");
    use super::codec::BitDepth;

    for (encoder, extension, format, depth, (y, left, right), tolerance) in [
        (
            "prores_ks",
            "mov",
            PixelFormat::Yuva444p10,
            BitDepth::Ten,
            (500, 1023, 300),
            [4, 0],
        ),
        (
            "libvpx-vp9",
            "webm",
            PixelFormat::Yuva420p,
            BitDepth::Eight,
            (120, 255, 77),
            [3, 3],
        ),
    ] {
        if super::codec::encoder_info(&encoder.into()).is_err() {
            eprintln!("{encoder} not in this FFmpeg build; skipping its alpha round trip");
            continue;
        }
        let path = dir.path().join(format!("{encoder}.{extension}"));
        let mut config = VideoEncoderConfig::cpu_rgba(64, 64, 30, encoder);
        config.bit_depth = depth;
        config.alpha = true;
        let mut muxed =
            MuxedEncoder::create(path.to_string_lossy().to_string(), config).expect(encoder);
        assert_eq!(muxed.cpu_input_format(), Some(format));
        let rgba = noisy_frame(64, 64, 0);
        assert!(
            muxed.write_video_frame(&rgba).is_err(),
            "{encoder} takes no RGBA"
        );
        for pts in 0..3 {
            let frame = CpuVideoFrame {
                pts: Some(pts),
                ..yuva_frame(format, 64, y, left, right)
            };
            muxed.write_video_frame(&frame).expect("write frame");
        }
        muxed.finish().expect("finish encode");

        let (decoded, alpha_layer) = decode_first_yuv(&path);
        assert!(decoded.has_alpha, "{encoder} lost its alpha plane");
        assert_eq!(alpha_layer, encoder == "libvpx-vp9", "{encoder} alpha_mode");
        // FFmpeg decodes ProRes 4444 at 12 bits.
        let shift = decoded.depth - depth.bits();
        for (x, expected_alpha) in [(8, left), (56, right)] {
            let luma = decoded.sample(x, 32)[0] >> shift;
            assert!(
                luma.abs_diff(y) <= tolerance[0],
                "{encoder} Y {luma} at {x}"
            );
            let alpha = alpha_sample(&decoded, x, 32) >> shift;
            assert!(
                alpha.abs_diff(expected_alpha) <= tolerance[1],
                "{encoder} alpha {alpha} at {x}, wrote {expected_alpha}"
            );
        }
    }
}

#[test]
fn alpha_needs_an_encoder_that_writes_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("alpha_h264.mp4");
    let mut config = VideoEncoderConfig::cpu_rgba(16, 16, 30, "libx264");
    config.alpha = true;
    let error = match MuxedEncoder::create(path.to_string_lossy().to_string(), config) {
        Ok(_) => panic!("libx264 can't write alpha"),
        Err(error) => error,
    };
    assert!(
        error.message.contains("prores (.mov) or vp9 (.webm)"),
        "{error}"
    );
}

/// prores_ks drops the alpha plane at `alpha_bits` 0 and outside the 4444 profiles, so a preset
/// or direct caller asking for either fails when the encoder opens instead of writing opaque video.
#[test]
fn prores_options_that_would_drop_alpha_fail_at_open() {
    let dir = tempfile::tempdir().expect("temp dir");
    use crate::{EncodeCodec, QualityConfig, QualityRequest};

    if super::codec::encoder_info(&"prores_ks".into()).is_err() {
        eprintln!("prores_ks not in this FFmpeg build; skipping");
        return;
    }
    let config_with = |alpha_bits: &str| {
        let presets = QualityConfig::from_json(&format!(
            r#"{{ "presets": {{ "keyed": {{ "encoders": {{ "prores_ks": {{ "qp": 4, "options": {{ "alpha_bits": "{alpha_bits}" }} }} }} }} }} }}"#
        ))
        .expect("config");
        let choice = presets
            .resolve(&QualityRequest {
                preset: Some("keyed".into()),
                codec: Some(EncodeCodec::ProRes),
                alpha: Some(true),
                ..QualityRequest::default()
            })
            .expect("keyed resolves");
        let mut config = VideoEncoderConfig::cpu_rgba(64, 64, 30, "prores_ks");
        config.quality = choice.first().quality.clone();
        config.bit_depth = choice.bit_depth();
        config.alpha = choice.alpha();
        config
    };
    let refused = |config: VideoEncoderConfig, option: &str| {
        let path = dir.path().join("prores_refused.mov");
        match MuxedEncoder::create(path.to_string_lossy().to_string(), config) {
            Ok(_) => panic!("{option} would drop alpha"),
            Err(error) => assert!(error.message.contains(option), "{error}"),
        }
    };

    refused(config_with("0"), "`alpha_bits` to 0");
    refused(config_with("8"), "`alpha_bits` to 8");
    let mut hq = VideoEncoderConfig::cpu_rgba(64, 64, 30, "prores_ks");
    hq.bit_depth = super::codec::BitDepth::Ten;
    hq.alpha = true;
    hq.quality.options = vec![("profile".into(), "hq".into())];
    refused(hq, "`profile` to 3");

    let path = dir.path().join("prores_alpha_bits.mov");
    let mut muxed =
        MuxedEncoder::create(path.to_string_lossy().to_string(), config_with("16")).expect("open");
    for pts in 0..3 {
        let frame = CpuVideoFrame {
            pts: Some(pts),
            ..yuva_frame(PixelFormat::Yuva444p10, 64, 500, 1023, 300)
        };
        muxed.write_video_frame(&frame).expect("write frame");
    }
    muxed.finish().expect("finish encode");
    let (decoded, _) = decode_first_yuv(&path);
    assert!(decoded.has_alpha, "alpha_bits 16 keeps the alpha plane");
    let shift = decoded.depth - 10;
    assert_eq!(alpha_sample(&decoded, 56, 32) >> shift, 300);
}

fn sine(offset: usize, samples: usize) -> crate::audio::AudioFrame {
    let interleaved_f32 = (offset..offset + samples)
        .flat_map(|sample| {
            let value = (sample as f32 / 48_000.0 * 440.0 * std::f32::consts::TAU).sin() * 0.2;
            [value, value]
        })
        .collect();
    crate::audio::AudioFrame {
        sample_rate: 48_000,
        channels: 2,
        samples,
        interleaved_f32,
    }
}

/// One second of audio and 30 frames of video, with the audio written by the encoder itself or by
/// one taken out of it onto another thread, in uneven chunks.
fn write_muxed(
    path: &std::path::Path,
    video: &str,
    audio: super::AudioEncoderConfig,
    detach: bool,
) {
    let mut muxed = MuxedEncoder::create_with_audio(
        path.to_string_lossy().to_string(),
        VideoEncoderConfig::cpu_rgba(64, 64, 30, video),
        Some(audio),
    )
    .expect("create encoder");
    let chunks = [1, 1023, 4096, 30_000, 12_880];
    assert_eq!(chunks.iter().sum::<usize>(), 48_000);
    let encode = |mut write: Box<dyn FnMut(&crate::audio::AudioFrame) + Send + '_>| {
        let mut offset = 0;
        for samples in chunks {
            write(&sine(offset, samples));
            offset += samples;
        }
    };
    if detach {
        let mut audio = muxed.take_audio_encoder().expect("an audio encoder");
        assert!(muxed.take_audio_encoder().is_none());
        assert!(muxed.write_audio_frame(&sine(0, 1)).is_err());
        let packets = std::thread::scope(|scope| {
            let audio_thread = scope.spawn(move || {
                encode(Box::new(|frame| audio.encode(frame).expect("encode audio")));
                audio.finish().expect("flush audio")
            });
            for pts in 0..30 {
                muxed
                    .write_video_frame(&noisy_frame(64, 64, pts))
                    .expect("write video frame");
            }
            audio_thread.join().unwrap()
        });
        let first = packets.first().expect("audio packets").0.pts();
        if path.extension().is_some_and(|extension| extension == "mp4") {
            // AAC's priming samples come before time zero.
            assert!(first.is_some_and(|pts| pts < 0), "{first:?}");
        }
        muxed
            .write_audio_packets(packets)
            .expect("write audio packets");
    } else {
        for pts in 0..30 {
            muxed
                .write_video_frame(&noisy_frame(64, 64, pts))
                .expect("write video frame");
        }
        encode(Box::new(|frame| {
            muxed.write_audio_frame(frame).expect("write audio frame")
        }));
    }
    muxed.finish().expect("finish");
}

#[test]
fn audio_encoded_on_another_thread_muxes_as_the_encoder_would() {
    let dir = tempfile::tempdir().expect("temp dir");
    for (extension, video, audio) in [
        ("mp4", "libx264", super::AudioEncoderConfig::aac(48_000, 2)),
        (
            "webm",
            "libvpx-vp9",
            super::AudioEncoderConfig::opus(48_000, 2),
        ),
    ] {
        let audio_encoder = audio.encoder_name.clone().unwrap_or_else(|| "aac".into());
        if super::codec::encoder_info(&video.into()).is_err()
            || super::check_audio_encoder(&audio).is_err()
        {
            eprintln!("{video} or {audio_encoder} not in this FFmpeg build; skipping {extension}");
            continue;
        }
        let attached = dir.path().join(format!("attached.{extension}"));
        let detached = dir.path().join(format!("detached.{extension}"));
        write_muxed(&attached, video, audio.clone(), false);
        write_muxed(&detached, video, audio, true);
        if extension == "mp4" {
            assert!(
                fs::read(&attached).unwrap() == fs::read(&detached).unwrap(),
                "{extension} differs when audio encodes on another thread"
            );
        }

        // Compare decoded audio between attached and detached (and against the source sine).
        // WebM/Matroska muxing can differ in container cluster ordering between flushing audio
        // before vs. after delayed VP9 frames, so compare the decoded streams bit-for-bit.
        let mut attached_reader =
            crate::audio::AudioRangeReader::open(attached.to_string_lossy().to_string())
                .expect("open attached audio");
        let mut detached_reader =
            crate::audio::AudioRangeReader::open(detached.to_string_lossy().to_string())
                .expect("open detached audio");
        let attached_duration = attached_reader.duration_seconds().expect("duration");
        let detached_duration = detached_reader.duration_seconds().expect("duration");
        assert!(
            (detached_duration - 1.0).abs() < 0.03,
            "{extension}: {detached_duration} s"
        );
        assert!(
            (attached_duration - detached_duration).abs() < 0.001,
            "{extension}: attached {attached_duration} s vs detached {detached_duration} s"
        );
        let attached_decoded = attached_reader
            .read(0, 48_000)
            .expect("read attached audio");
        let detached_decoded = detached_reader
            .read(0, 48_000)
            .expect("read detached audio");
        assert_eq!(detached_decoded.samples, 48_000);
        assert_eq!(
            attached_decoded.interleaved_f32, detached_decoded.interleaved_f32,
            "{extension}: decoded audio differs when encoded on another thread"
        );
        let expected = sine(0, 48_000).interleaved_f32;
        let middle = 24_000 * 2..25_000 * 2;
        let error = detached_decoded.interleaved_f32[middle.clone()]
            .iter()
            .zip(&expected[middle])
            .map(|(got, want)| (got - want).abs())
            .fold(0.0_f32, f32::max);
        assert!(error < 0.05, "{extension}: decoded sine is off by {error}");
    }
}
