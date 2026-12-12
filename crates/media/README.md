# lumen-engine-media

Media timing rules shared by Lumen's native and browser readers: where video samples land on a
stream's frame grid, how many frames a stream holds, where audio samples land on the 48 kHz output
clock, and which content frame a playback range shows. The rules take container timestamps as
input, so they hold whichever demuxer read them.

## Features

- `demux`: container indexes for browser playback, MP4 with H.264 and AAC-LC and WebM with VP9
  and Opus. Readers never copy sample data; packets hold byte ranges into the original file.

## Example

```rust
use lumen_media::demux::{Error, Indexer, Indexing};
use lumen_media::frames::{FrameTime, PlaybackRange, RangeEnd};

/// The frame a looped movie shows 120 frames in.
fn looped_frame(file: &[u8]) -> Result<Option<f64>, Error> {
    let mut indexer = Indexer::new(file.len() as u64);
    let movie = loop {
        let at = indexer.position() as usize;
        match indexer.feed(&file[at..])? {
            Indexing::More(next) => indexer = next,
            Indexing::Done(movie) => break movie,
        }
    };
    let length = Some(f64::from(movie.frames()));
    let range = PlaybackRange { start: 0.0, length, reverse: false, end: RangeEnd::Loop };
    let shown = range.content_time(FrameTime::from(120.0), FrameTime::from(1.0));
    Ok(shown.map(FrameTime::whole_frame))
}
```
