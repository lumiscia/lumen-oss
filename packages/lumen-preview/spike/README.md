# Browser media spike

This standalone worker runs the Rust readers and WebCodecs alongside Mediabunny. The shipped preview still uses Mediabunny. Native FFmpeg and GPU decode keep their backends and use the shared Rust timing rules. The browser example builds without FFmpeg.

## Reproduce

Run from the workspace root after `pnpm install`. Use the workspace Rust toolchain, the wasm32-unknown-unknown target, matching wasm-bindgen CLI, and a local FFmpeg build with libx264, libvpx and libopus. Override `FFMPEG` if needed. The optional packet comparison uses `ffprobe` on PATH.

```sh
lab=packages/lumen-preview/spike
"$lab/fixtures.sh"
"$lab/build.sh"
cargo test -p lumen-engine-media --all-features --test fixtures -- --ignored
python3 -m http.server 48321 --bind 127.0.0.1 --directory "$lab/generated"
```

Open [localhost](http://127.0.0.1:48321/) and wait for Complete. Reload for another run. Use `SIZE=1920x1080 "$lab/fixtures.sh"` for the larger set. The alpha clip stays at 320×180. All outputs live in the ignored `generated` directory.

## Measurements

Linux, headless Chrome for Testing 156, AMD RDNA 3, I420 frames. WebGPU required launch flags on this machine (`--enable-unsafe-webgpu --ignore-gpu-blocklist --enable-features=Vulkan --use-angle=vulkan --disable-vulkan-surface`). The adapter reported non-fallback. Hardware video decoding was not verified. Each value is the median of three page runs in ms. Fetch, worker startup and WASM initialization are excluded.

| Four-second clip | Mediabunny decode | Rust + WebCodecs decode | YUV via WASM | GPU copy | External texture |
| ---------------- | ----------------: | ----------------------: | -----------: | -------: | ---------------: |
| AVC 720p         |              81.3 |                    80.1 |          2.8 |      3.0 |              2.3 |
| VP9 720p         |              47.9 |                    47.8 |          2.8 |      5.0 |              2.3 |
| AVC 1080p        |             128.3 |                   124.6 |          3.5 |      6.0 |              2.3 |
| VP9 1080p        |              76.8 |                    82.9 |          3.5 |      6.4 |              2.3 |

Decode covers open through the final picture, with a warm-up and three timed passes. Both paths use browser decoders. The Rust path checks output timestamps and closes frames as they arrive. VP9 at 1080p varied substantially across runs. The data gives little reason to change demuxers for decode speed alone.

The GPU columns measure **one frame** each. The worker rotates four decoded pictures, warms up three times and times 17 draws, waiting for the queue after each. It compares a limited-range BT.709 shader fed by `copyTo`, a wasm-bindgen buffer and plane uploads, against `copyExternalImageToTexture` and [external texture import](https://developer.mozilla.org/en-US/docs/Web/API/GPUDevice/importExternalTexture). This measures serial latency on a separate WebGPU device. It cannot establish zero-copy behaviour or predict compositor throughput. Copying an already populated I420 buffer into WASM alone took 0.025 ms at 720p and 0.055 ms at 1080p.

- Readback after timing showed a mean absolute RGB difference of 0.69–1.17 on an 8-bit scale for opaque clips relative to the manual shader. That shader uses nearest chroma sampling. This comparison gives no colour accuracy ground truth.
- VP9 alpha uses a second decoder and uploads the mask's luma on all paths. All 120 masks decoded and the nominal half-opacity fixture read back at 130/255. The test only checks straight alpha, before blending.
- Both audio tracks yielded 192,000 samples on channel zero. The Opus reader uses [packet duration](https://www.rfc-editor.org/rfc/rfc6716#section-3.1), codec delay and end padding to avoid a 48-sample error from millisecond rounding. The VFR clip has 114 packets covering 120 grid frames. Five nonsequential video seeks each start a fresh decoder and flush from the preceding keyframe.

| One-minute 720p video | Bytes sent to WASM on open | Mediabunny open + midpoint | Rust open + midpoint | 1 packet per call | 32 per call |
| --------------------- | -------------------------: | -------------------------: | -------------------: | ----------------: | ----------: |
| MP4                   |                     21,379 |                       0.18 |                 0.05 |             0.148 |       0.072 |
| WebM                  |                 15,246,119 |                       0.06 |                 0.65 |             0.142 |       0.058 |

The midpoint probe asks Mediabunny for a key packet and Rust for packet indices. Rust builds an eager index. The last two columns time fetching metadata for all 1,800 packets from that index, excluding chunk construction. The worker takes byte ranges from the original JS buffer. MP4 passes only the movie box into WASM. WebM copies the entire input on open. **Range reads and a cue-based WebM index are the next performance experiment.**

## Browser and format limits

- Chromium 158 without a WebGPU adapter completed the decode and seek tests. On this Linux Firefox 162 build, VP9, Opus and AAC worked. Both readers hit an H.264 `EncodingError` after `isConfigSupported` returned true. Check actual decoder output before committing to a path. WebKit was unavailable here.
- The readers target the generated fixtures. MP4 expects nonfragmented AVC and optional AAC-LC with simple edits. WebM expects finite, unlaced blocks, millisecond timestamps, profile 0 VP9 and optional mono or stereo Opus. The audio probe requires 48 kHz. Rate inference is heuristic. Streaming, general edit lists, HDR, arbitrary uploads and production playback scheduling are outside this experiment.
- Keep the YUV path available. Before enabling import in preview, test with the renderer’s actual device, browser-specific frame lifetimes, colour conversions and alpha blending.
