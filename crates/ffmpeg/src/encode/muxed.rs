use crate::audio::AudioFrame;
use crate::gpu::GpuVideoInput;
use crate::video::CpuVideoFrame;
use crate::{FfmpegError, Result};

use super::audio::{
    AudioEncoder, AudioEncoderConfig, AudioPacketEncoder, AudioStream, EncodedAudioPacket,
};
use super::output::OutputContext;
use super::video::{ContainerCrop, VideoEncoder, VideoEncoderConfig};

pub struct MuxedEncoder {
    output: OutputContext,
    video: VideoEncoder,
    audio: Option<AudioEncoder>,
    /// The audio stream, which outlasts an audio encoder taken out of this one.
    audio_stream: Option<AudioStream>,
}

impl MuxedEncoder {
    pub fn create(path: impl Into<String>, video: VideoEncoderConfig) -> Result<Self> {
        Self::create_with_audio(path, video, None)
    }

    pub fn create_with_audio(
        path: impl Into<String>,
        video: VideoEncoderConfig,
        audio: Option<AudioEncoderConfig>,
    ) -> Result<Self> {
        let mut output = OutputContext::create(path)?;
        let mut video = VideoEncoder::create(&mut output, video)?;
        let mut audio = audio
            .map(|config| AudioEncoder::create(&mut output, config))
            .transpose()?;
        output.write_header()?;
        video.refresh_stream_time_base(&output)?;
        if let Some(audio) = audio.as_mut() {
            audio.refresh_stream_time_base(&output)?;
        }
        let audio_stream = audio.as_ref().map(AudioEncoder::stream);
        Ok(Self {
            output,
            video,
            audio,
            audio_stream,
        })
    }

    pub fn write_video_frame(&mut self, frame: &CpuVideoFrame) -> Result<()> {
        self.video.send_cpu_frame(&mut self.output, frame)
    }

    pub fn write_gpu_frame(&mut self, frame: &GpuVideoInput<'_>) -> Result<()> {
        self.video.send_gpu_frame(&mut self.output, frame)
    }

    /// Appends interleaved f32 samples to one contiguous audio stream that starts at time zero.
    pub fn write_audio_frame(&mut self, frame: &AudioFrame) -> Result<()> {
        let Some(audio) = self.audio.as_mut() else {
            return Err(FfmpegError::new(
                "MuxedEncoder::write_audio_frame",
                "encoder was created without an audio stream",
            ));
        };
        audio.send_audio_frame(&mut self.output, frame)
    }

    /// Takes out the audio encoder, so audio can encode on another thread while video encodes on
    /// this one. Its packets come back through [`write_audio_packets`](Self::write_audio_packets),
    /// and [`write_audio_frame`](Self::write_audio_frame) fails from then on. `None` when the
    /// output has no audio stream or the encoder was already taken.
    pub fn take_audio_encoder(&mut self) -> Option<AudioPacketEncoder> {
        self.audio.take().map(AudioPacketEncoder::new)
    }

    /// Writes packets an encoder [`take_audio_encoder`](Self::take_audio_encoder) took out made,
    /// in order, to the audio stream.
    pub fn write_audio_packets(&mut self, packets: Vec<EncodedAudioPacket>) -> Result<()> {
        let Some(stream) = self.audio_stream else {
            return Err(FfmpegError::new(
                "MuxedEncoder::write_audio_packets",
                "encoder was created without an audio stream",
            ));
        };
        for mut packet in packets {
            stream.write(&mut self.output, &mut packet.0)?;
        }
        Ok(())
    }

    pub fn container_crop(&self) -> Option<ContainerCrop> {
        self.video.container_crop()
    }

    /// The YUV format [`write_video_frame`](Self::write_video_frame) takes without converting, or
    /// `None` for an encoder that takes GPU frames. An 8-bit encoder also takes RGBA8.
    pub fn cpu_input_format(&self) -> Option<crate::video::PixelFormat> {
        self.video.cpu_input_format()
    }

    pub fn finish(mut self) -> Result<()> {
        self.video.flush(&mut self.output)?;
        if let Some(audio) = self.audio.as_mut() {
            audio.flush(&mut self.output)?;
        }
        self.output.write_trailer()?;
        self.output.close()
    }
}
