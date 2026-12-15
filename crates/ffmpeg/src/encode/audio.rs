use std::ptr;

use crate::audio::AudioFrame;
use crate::ffi::{self, AvFrame, AvPacket, CodecContextGuard, sys};
use crate::{FfmpegError, Result};
use sys::AVMediaType::AVMEDIA_TYPE_AUDIO;
use sys::AVSampleFormat::{AV_SAMPLE_FMT_FLT, AV_SAMPLE_FMT_FLTP};

use super::codec::{find_audio_encoder, select_audio_sample_format};
use super::common::{refresh_stream_time_base, send_frame_and_receive_packets, write_packet};
use super::output::OutputContext;

#[derive(Debug, Clone)]
pub struct AudioEncoderConfig {
    pub sample_rate: u32,
    pub channels: u16,
    pub bit_rate: i64,
    pub encoder_name: Option<String>,
}

impl AudioEncoderConfig {
    pub fn aac(sample_rate: u32, channels: u16) -> Self {
        Self {
            sample_rate,
            channels,
            bit_rate: 192_000,
            encoder_name: None,
        }
    }

    /// Opus from `libopus`, the audio WebM holds. Opus encodes 48 kHz.
    pub fn opus(sample_rate: u32, channels: u16) -> Self {
        Self {
            sample_rate,
            channels,
            bit_rate: 160_000,
            encoder_name: Some(super::codec::OPUS_ENCODER.to_string()),
        }
    }
}

pub(crate) struct AudioEncoder {
    stream_index: usize,
    stream_time_base: sys::AVRational,
    context: *mut sys::AVCodecContext,
    sample_format: sys::AVSampleFormat,
    sample_rate: u32,
    channels: u16,
    frame_size: usize,
    pending: Vec<f32>,
    next_pts: i64,
}

unsafe impl Send for AudioEncoder {}

impl AudioEncoder {
    pub fn create(output: &mut OutputContext, config: AudioEncoderConfig) -> Result<Self> {
        if config.sample_rate == 0 || config.channels == 0 {
            return Err(FfmpegError::new(
                "AudioEncoder::create",
                "sample_rate and channels must be greater than zero",
            ));
        }
        let codec = find_audio_encoder(&config)?;
        let sample_format = select_audio_sample_format(codec)?;
        let stream = unsafe { sys::avformat_new_stream(output.ptr, ptr::null()) };
        if stream.is_null() {
            return Err(FfmpegError::new(
                "avformat_new_stream",
                "failed to allocate audio output stream",
            ));
        }
        let mut context_guard = CodecContextGuard(unsafe { sys::avcodec_alloc_context3(codec) });
        let context = context_guard.0;
        if context.is_null() {
            return Err(FfmpegError::out_of_memory(
                "avcodec_alloc_context3",
                "failed to allocate audio encoder context",
            ));
        }
        let time_base = sys::AVRational {
            num: 1,
            den: config.sample_rate as i32,
        };
        unsafe {
            (*context).codec_id = (*codec).id;
            (*context).codec_type = AVMEDIA_TYPE_AUDIO;
            (*context).sample_rate = config.sample_rate as i32;
            (*context).sample_fmt = sample_format;
            (*context).bit_rate = config.bit_rate;
            (*context).time_base = time_base;
            sys::av_channel_layout_default(&mut (*context).ch_layout, config.channels as i32);
            if ((*(*output.ptr).oformat).flags & sys::AVFMT_GLOBALHEADER) != 0 {
                (*context).flags |= sys::AV_CODEC_FLAG_GLOBAL_HEADER as i32;
            }
            ffi::check(
                sys::avcodec_open2(context, codec, ptr::null_mut()),
                "avcodec_open2",
            )?;
            ffi::check(
                sys::avcodec_parameters_from_context((*stream).codecpar, context),
                "avcodec_parameters_from_context",
            )?;
            (*stream).time_base = time_base;
        }
        let frame_size = unsafe { (*context).frame_size.max(0) as usize };
        let frame_size = frame_size.max(1);
        Ok(Self {
            stream_index: unsafe { (*stream).index as usize },
            stream_time_base: time_base,
            context: context_guard.release(),
            sample_format,
            sample_rate: config.sample_rate,
            channels: config.channels,
            frame_size,
            pending: Vec::with_capacity(frame_size.saturating_mul(config.channels as usize)),
            next_pts: 0,
        })
    }

    pub(in crate::encode) fn refresh_stream_time_base(
        &mut self,
        output: &OutputContext,
    ) -> Result<()> {
        self.stream_time_base = refresh_stream_time_base(
            output,
            self.stream_index,
            "AudioEncoder::refresh_stream_time_base",
        )?;
        Ok(())
    }

    /// Where the encoder's packets go in the output: its stream, the time base the encoder stamps
    /// packets in, and the stream's.
    pub(in crate::encode) fn stream(&self) -> AudioStream {
        AudioStream {
            index: self.stream_index,
            codec_time_base: unsafe { (*self.context).time_base },
            stream_time_base: self.stream_time_base,
        }
    }

    pub(in crate::encode) fn send_audio_frame(
        &mut self,
        output: &mut OutputContext,
        frame: &AudioFrame,
    ) -> Result<()> {
        let stream = self.stream();
        self.encode(frame, &mut |mut packet| stream.write(output, &mut packet))
    }

    /// Encodes `frame`, handing each packet the encoder finishes to `on_packet`.
    fn encode(
        &mut self,
        frame: &AudioFrame,
        on_packet: &mut dyn FnMut(AvPacket) -> Result<()>,
    ) -> Result<()> {
        self.validate_audio_frame(frame)?;
        let samples_per_packet = self.frame_size.saturating_mul(self.channels as usize);
        let frame_size = self.frame_size;
        let mut pending = std::mem::take(&mut self.pending);
        let result = for_each_packet(
            &mut pending,
            &frame.interleaved_f32,
            samples_per_packet,
            |packet| self.send_samples(packet, frame_size, on_packet),
        );
        self.pending = pending;
        result
    }

    fn validate_audio_frame(&self, frame: &AudioFrame) -> Result<()> {
        if frame.sample_rate != self.sample_rate || frame.channels != self.channels {
            return Err(FfmpegError::new(
                "AudioEncoder::send_audio_frame",
                format!(
                    "expected {} Hz, {} channel audio; got {} Hz, {} channel",
                    self.sample_rate, self.channels, frame.sample_rate, frame.channels
                ),
            ));
        }
        let channels = self.channels as usize;
        if frame.interleaved_f32.len() != frame.samples.saturating_mul(channels) {
            return Err(FfmpegError::new(
                "AudioEncoder::send_audio_frame",
                "audio sample count does not match interleaved buffer length",
            ));
        }
        Ok(())
    }

    pub(in crate::encode) fn flush(&mut self, output: &mut OutputContext) -> Result<()> {
        let stream = self.stream();
        self.drain(&mut |mut packet| stream.write(output, &mut packet))
    }

    /// Encodes the samples still pending, padded with silence to a whole packet, and flushes the
    /// encoder.
    fn drain(&mut self, on_packet: &mut dyn FnMut(AvPacket) -> Result<()>) -> Result<()> {
        if !self.pending.is_empty() {
            let channels = self.channels as usize;
            let samples = self.pending.len().div_ceil(channels);
            let mut chunk = std::mem::take(&mut self.pending);
            chunk.resize(samples.saturating_mul(channels), 0.0);
            self.send_samples(&chunk, samples, on_packet)?;
        }
        send_frame_and_receive_packets(self.context, ptr::null(), 0, on_packet)
    }

    fn send_samples(
        &mut self,
        samples: &[f32],
        sample_count: usize,
        on_packet: &mut dyn FnMut(AvPacket) -> Result<()>,
    ) -> Result<()> {
        let mut frame = AvFrame::new()?;
        unsafe {
            (*frame.as_mut_ptr()).format = self.sample_format as i32;
            (*frame.as_mut_ptr()).nb_samples = sample_count as i32;
            (*frame.as_mut_ptr()).sample_rate = self.sample_rate as i32;
            sys::av_channel_layout_default(
                &mut (*frame.as_mut_ptr()).ch_layout,
                self.channels as i32,
            );
            ffi::check(
                sys::av_frame_get_buffer(frame.as_mut_ptr(), 0),
                "av_frame_get_buffer",
            )?;
            ffi::check(
                sys::av_frame_make_writable(frame.as_mut_ptr()),
                "av_frame_make_writable",
            )?;
            fill_audio_frame(frame.as_mut_ptr(), samples, sample_count, self.channels)?;
            (*frame.as_mut_ptr()).pts = self.next_pts;
        }
        self.next_pts = self.next_pts.saturating_add(sample_count as i64);
        send_frame_and_receive_packets(self.context, frame.as_ptr(), 0, on_packet)
    }
}

/// The output stream an audio encoder writes to.
#[derive(Clone, Copy)]
pub(in crate::encode) struct AudioStream {
    index: usize,
    codec_time_base: sys::AVRational,
    stream_time_base: sys::AVRational,
}

impl AudioStream {
    pub(in crate::encode) fn write(
        &self,
        output: &mut OutputContext,
        packet: &mut AvPacket,
    ) -> Result<()> {
        write_packet(
            output,
            packet,
            self.index,
            self.codec_time_base,
            self.stream_time_base,
        )
    }
}

/// The audio encoder of a [`MuxedEncoder`](super::MuxedEncoder), taken out with
/// [`MuxedEncoder::take_audio_encoder`](super::MuxedEncoder::take_audio_encoder) so audio can
/// encode on another thread. It keeps the packets it makes for
/// [`MuxedEncoder::write_audio_packets`](super::MuxedEncoder::write_audio_packets).
pub struct AudioPacketEncoder {
    encoder: AudioEncoder,
    packets: Vec<EncodedAudioPacket>,
}

impl AudioPacketEncoder {
    pub(in crate::encode) fn new(encoder: AudioEncoder) -> Self {
        Self {
            encoder,
            packets: Vec::new(),
        }
    }

    /// Appends interleaved f32 samples to the stream, which starts at time zero, as
    /// [`MuxedEncoder::write_audio_frame`](super::MuxedEncoder::write_audio_frame) does.
    pub fn encode(&mut self, frame: &AudioFrame) -> Result<()> {
        let packets = &mut self.packets;
        self.encoder.encode(frame, &mut |packet| {
            packets.push(EncodedAudioPacket(packet));
            Ok(())
        })
    }

    /// Flushes the encoder and returns every packet of the stream, in the order it made them.
    pub fn finish(mut self) -> Result<Vec<EncodedAudioPacket>> {
        let packets = &mut self.packets;
        self.encoder.drain(&mut |packet| {
            packets.push(EncodedAudioPacket(packet));
            Ok(())
        })?;
        Ok(self.packets)
    }
}

/// A packet an [`AudioPacketEncoder`] made, timestamped in its encoder's time base. It keeps the
/// encoder's side data, such as Opus skip samples, and AAC priming's negative timestamps.
pub struct EncodedAudioPacket(pub(in crate::encode) AvPacket);

// The packet owns its data, and nothing else refers to it.
unsafe impl Send for EncodedAudioPacket {}

impl Drop for AudioEncoder {
    fn drop(&mut self) {
        unsafe {
            sys::avcodec_free_context(&mut self.context);
        }
    }
}

/// Sends every complete packet of `pending` followed by `incoming`, in order,
/// and leaves the incomplete tail in `pending`. `pending` must hold less than
/// one packet on entry.
fn for_each_packet(
    pending: &mut Vec<f32>,
    incoming: &[f32],
    samples_per_packet: usize,
    mut send: impl FnMut(&[f32]) -> Result<()>,
) -> Result<()> {
    let mut incoming = incoming;
    if !pending.is_empty() {
        let missing = samples_per_packet.saturating_sub(pending.len());
        if incoming.len() < missing {
            pending.extend_from_slice(incoming);
            return Ok(());
        }
        pending.extend_from_slice(&incoming[..missing]);
        incoming = &incoming[missing..];
        send(pending)?;
        pending.clear();
    }
    let mut packets = incoming.chunks_exact(samples_per_packet);
    for packet in &mut packets {
        send(packet)?;
    }
    pending.extend_from_slice(packets.remainder());
    Ok(())
}

unsafe fn fill_audio_frame(
    frame: *mut sys::AVFrame,
    samples: &[f32],
    sample_count: usize,
    channels: u16,
) -> Result<()> {
    let channels = channels as usize;
    let format = unsafe { std::mem::transmute::<i32, sys::AVSampleFormat>((*frame).format) };
    match format {
        AV_SAMPLE_FMT_FLTP => {
            for channel in 0..channels {
                let plane = unsafe { (*frame).data[channel] }.cast::<f32>();
                if plane.is_null() {
                    return Err(FfmpegError::new(
                        "AudioEncoder::fill_audio_frame",
                        "audio frame plane is null",
                    ));
                }
                for sample in 0..sample_count {
                    unsafe {
                        *plane.add(sample) = samples[sample.saturating_mul(channels) + channel];
                    }
                }
            }
            Ok(())
        }
        AV_SAMPLE_FMT_FLT => {
            let data = unsafe { (*frame).data[0] }.cast::<f32>();
            if data.is_null() {
                return Err(FfmpegError::new(
                    "AudioEncoder::fill_audio_frame",
                    "audio frame data is null",
                ));
            }
            unsafe {
                std::ptr::copy_nonoverlapping(samples.as_ptr(), data, samples.len());
            }
            Ok(())
        }
        _ => Err(FfmpegError::new(
            "AudioEncoder::fill_audio_frame",
            "unsupported audio encoder sample format",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::for_each_packet;

    #[test]
    fn packets_match_front_draining_for_uneven_chunks() {
        let samples_per_packet = 1024 * 2;
        let chunk_sizes = [1, 2047, 2048, 2049, 5000, 0, 4096, 3, 30_001, 2045];
        let mut next = 0.0_f32;

        let mut expected_pending = Vec::new();
        let mut expected = Vec::new();
        let mut pending = Vec::new();
        let mut sent = Vec::new();
        for size in chunk_sizes {
            let chunk: Vec<f32> = (0..size)
                .map(|_| {
                    next += 1.0;
                    next
                })
                .collect();

            expected_pending.extend_from_slice(&chunk);
            while expected_pending.len() >= samples_per_packet {
                expected.push(
                    expected_pending
                        .drain(..samples_per_packet)
                        .collect::<Vec<_>>(),
                );
            }

            for_each_packet(&mut pending, &chunk, samples_per_packet, |packet| {
                sent.push(packet.to_vec());
                Ok(())
            })
            .unwrap();
            assert_eq!(pending, expected_pending);
        }
        assert_eq!(sent, expected);
    }
}
