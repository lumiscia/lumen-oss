use std::sync::{Arc, Mutex};

use lumen_ffmpeg::{AudioRangeReader, InputContext};

use super::{open_failure, open_input, stream_failure};
use crate::{
    audio::{AUDIO_CHANNELS, AudioBuffer, AudioResolver},
    error::MediaError,
    media::AssetKind,
};

/// Readers kept open per source. A seek can't land on exactly the samples a continuous read gives,
/// so clips that overlap on one source each keep a reader and never seek during playback.
const MAX_READERS: usize = 4;

pub struct FfmpegAudioResolver {
    source: String,
    duration_seconds: Option<f64>,
    /// Least recently used first.
    readers: Mutex<Vec<AudioRangeReader>>,
}

impl FfmpegAudioResolver {
    pub fn open(source: impl Into<String>) -> Result<Self, MediaError> {
        Self::from_input(open_input(&source.into(), AssetKind::Audio)?)
    }

    /// Reads the best audio stream of an input that is already open. Later readers reopen its path.
    pub fn from_input(input: InputContext) -> Result<Self, MediaError> {
        let source = input.path().to_string();
        let stream = input
            .best_audio_stream()
            .map_err(|err| stream_failure(&input, AssetKind::Audio, &err))?;
        let reader = AudioRangeReader::from_input(input, stream.stream_index)
            .map_err(|err| open_failure(&source, AssetKind::Audio, &err))?;
        Ok(Self {
            duration_seconds: reader.duration_seconds(),
            source,
            readers: Mutex::new(vec![reader]),
        })
    }
}

impl AudioResolver for FfmpegAudioResolver {
    fn duration_seconds(&self) -> Option<f64> {
        self.duration_seconds
    }

    fn resolve_range(
        &self,
        start_sample: u64,
        frames: usize,
    ) -> Result<Arc<AudioBuffer>, MediaError> {
        let mut readers = self
            .readers
            .lock()
            .map_err(|_| MediaError::decode(&self.source, "audio reader panicked"))?;
        // The reader that is already there, else one that hasn't read yet, else a new one while
        // there's room, else the least recently used one, which seeks.
        let index = match [start_sample, 0].into_iter().find_map(|position| {
            readers
                .iter()
                .position(|reader| reader.position() == position)
        }) {
            Some(index) => index,
            None if readers.len() < MAX_READERS => {
                let reader = AudioRangeReader::open(self.source.as_str())
                    .map_err(|err| decode_error(&self.source, err))?;
                readers.push(reader);
                readers.len() - 1
            }
            None => 0,
        };
        let mut reader = readers.remove(index);
        let decoded = reader.read(start_sample, frames);
        readers.push(reader);
        let decoded = decoded.map_err(|err| decode_error(&self.source, err))?;
        drop(readers);

        let channels = (0..AUDIO_CHANNELS)
            .map(|channel| {
                decoded
                    .interleaved_f32
                    .iter()
                    .skip(channel)
                    .step_by(AUDIO_CHANNELS)
                    .copied()
                    .collect()
            })
            .collect();
        Ok(Arc::new(AudioBuffer::from_channels(channels)))
    }
}

fn decode_error(source: &str, err: lumen_ffmpeg::FfmpegError) -> MediaError {
    super::ffmpeg_failure(source, AssetKind::Audio, "audio decode failed", &err)
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use crate::audio::{AudioMixer, AudioResolver};
    use crate::media::test_ffmpeg::ffmpeg;

    const CHIRP: &str = "aevalsrc=0.4*sin(2*PI*(300+200*t)*t):d=6:s=48000";

    use lumen_ffmpeg::AudioRangeReader;

    use super::FfmpegAudioResolver;

    #[test]
    fn audio_paths_read_uploads_but_not_playlists() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("lumen_audio_allowlist_{unique}"));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let wav = dir.join("tone.wav");
        let segment = dir.join("tone.ts");
        for (path, codec) in [(&wav, "pcm_s16le"), (&segment, "aac")] {
            let args = [
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=0.5",
                "-c:a",
                codec,
            ];
            if !ffmpeg(&args, path) {
                return;
            }
        }
        let playlist = dir.join("tone.m3u8");
        std::fs::write(
            &playlist,
            format!(
                "#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXTINF:0.5,\n{}\n#EXT-X-ENDLIST\n",
                segment.display()
            ),
        )
        .expect("write playlist");
        let wav = wav.to_str().expect("wav path");
        let playlist = playlist.to_str().expect("playlist path");

        let decoded = FfmpegAudioResolver::open(wav)
            .expect("open wav")
            .resolve_range(0, 4800)
            .expect("decode wav");
        let playlist = FfmpegAudioResolver::open(playlist);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(decoded.frames(), 4800);
        assert!(playlist.is_err());
    }

    /// Two clips of one source read in turn. A seek lands within a millisecond of the continuous
    /// read in Matroska, so each position must keep its own reader to match one read on its own.
    #[test]
    fn positions_read_in_turn_each_match_a_reader_of_their_own() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("lumen_audio_pool_{unique}.mkv"));
        if !ffmpeg(&["-f", "lavfi", "-i", CHIRP, "-c:a", "pcm_s16le"], &path) {
            return;
        }
        let source = path.to_str().expect("path");
        const CHUNK: usize = 4_800;
        let starts = [12_345_u64, 100_000];

        let pooled = FfmpegAudioResolver::open(source).expect("open");
        let mut readers = starts.map(|_| AudioRangeReader::open(source).expect("open reader"));
        for round in 0..4 {
            for (start, reader) in starts.iter().zip(&mut readers) {
                let start = start + (round * CHUNK) as u64;
                let expected = reader.read(start, CHUNK).expect("read");
                let range = pooled.resolve_range(start, CHUNK).expect("resolve");
                let channel = |channel: usize| -> Vec<f32> {
                    expected.interleaved_f32[channel..]
                        .iter()
                        .step_by(2)
                        .copied()
                        .collect()
                };
                assert_eq!(range.channels()[0], channel(0), "left from {start}");
                assert_eq!(range.channels()[1], channel(1), "right from {start}");
            }
        }
        let _ = std::fs::remove_file(path);
    }

    #[derive(Debug)]
    struct OneFile(String);

    impl crate::media::MediaStore for OneFile {
        fn audio(
            &self,
            _: &str,
        ) -> Result<
            crate::media::ResolvedMedia<dyn crate::audio::AudioResolver>,
            crate::error::MediaError,
        > {
            Ok((
                crate::media::MediaIdentity::of_key("chirp"),
                Box::new(FfmpegAudioResolver::open(self.0.as_str())?),
            ))
        }
    }

    /// A reversed clip reads its range forwards in one pass, so a render gives the samples a
    /// continuous read does wherever it starts, even in Matroska, whose seeks land a millisecond
    /// or so off.
    #[test]
    fn a_reversed_clip_plays_a_continuous_read_backwards_wherever_a_render_starts() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("lumen_audio_reverse_{unique}.mkv"));
        let args = [
            "-f",
            "lavfi",
            "-i",
            CHIRP,
            "-af",
            "asetnsamples=n=1000",
            "-c:a",
            "pcm_s16le",
            "-cluster_time_limit",
            "100",
        ];
        if !ffmpeg(&args, &path) {
            return;
        }
        let source = path.to_str().expect("path");
        const LENGTH: usize = 6 * 48_000;
        let continuous = AudioRangeReader::open(source)
            .expect("open reader")
            .read(0, LENGTH)
            .expect("read");
        let document = serde_json::json!({
            "timeline": { "fps": 30, "duration_frames": 180 },
            "render_settings": { "width": 4, "height": 4 },
            "assets": { "chirp": "audio" },
            "nodes": [{ "id": 1, "type": "background" }, { "id": 2, "type": "media_output" }],
            "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }],
            "audio": {
                "tracks": [{ "id": "main" }],
                "clips": [{
                    "id": "c", "source": "chirp", "track_id": "main",
                    "start_seconds": 0, "duration_seconds": 6, "reverse": true
                }]
            }
        });
        let composition = crate::json::parse_value(&document).expect("composition");
        let render = |start: u64| {
            let store = OneFile(source.to_string());
            AudioMixer::new(&composition, &store)
                .mix_range(start, LENGTH - start as usize)
                .expect("mix")
        };
        let full = render(0);
        // Frame 133 of 30 fps.
        let partial = render(212_800);
        let _ = std::fs::remove_file(&path);

        let left = |n: usize| continuous.interleaved_f32[n * 2];
        // Past the clip's edge fades, root sample `i` plays source sample `LENGTH - 1 - i`.
        for source_sample in [73_728, 4_096, 40_000, 70_000] {
            let at = LENGTH - 1 - source_sample;
            assert_eq!(
                full.channels()[0][at],
                left(source_sample),
                "full at {source_sample}"
            );
            assert_eq!(
                partial.channels()[0][at - 212_800],
                left(source_sample),
                "partial at {source_sample}"
            );
        }
        assert_eq!(full.channels()[0][212_800..], partial.channels()[0][..]);
    }
}
