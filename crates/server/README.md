# lumen-server

`lumen-server` is a small local HTTP server that renders Lumen compositions. It renders with the render library of [`lumen-engine`](../engine/README.md#render-library), `lumen_engine::render`, which is what to embed in a render platform of your own.

For production usage, the smoothest path is the hosted platform at [lumiscia.com](https://lumiscia.com). Self-hosting this crate is possible, but you will still need GPU machines, queueing, artifact storage, auth, deployment, and monitoring.

This crate is experimental and its HTTP API may change.

## Platform Notes

Native rendering requires a GPU.

Supported targets today are:

- Linux with Vulkan rendering and optional CUDA/NVENC interop when built with `vulkan,cuda`.
- macOS with Metal rendering and VideoToolbox-oriented media paths when built with `metal`.

## HTTP API

Its routes, requests, responses, socket events and error codes are those of the [`lumen-server-api`](../server-api) crate, and [`definitions/openapi.json`](../../definitions/openapi.json), an OpenAPI 3.1 document, is generated from them for other implementations of the API. Every object on the wire is camelCase; the composition inside a request keeps its own format. The server accepts the same public render payload shape as the hosted Lumen API:

```json
{
  "composition": {
    "timeline": { "fps": 30, "duration_frames": 120 },
    "render_settings": { "width": 1280, "height": 720 },
    "assets": { "hero": "image" },
    "nodes": [
      { "id": 1, "type": "media_in", "params": { "source": "hero" } },
      { "id": 2, "type": "media_output" }
    ],
    "connections": [{ "from_node": 1, "from_port": "output", "to_node": 2, "to_port": "source" }]
  },
  "media": {
    "hero": "https://example.com/hero.png"
  }
}
```

`quality`, `codec`, `bitDepth` and `alpha` are optional. `quality` names a preset: `draft`, `standard`, `high` and `lossless` exist on every host, and the [quality config](#quality-config) can add others. `codec` is `h264`, `hevc` or `av1` in an `mp4`, `prores` (ProRes 4444, `prores_ks`) in a `mov`, or `vp9` (`libvpx-vp9`) in a `webm`; a `mov` or `webm` render without a codec gets its format's. `bitDepth` is `8` (the default) or `10`, which encodes HEVC Main 10 or 10-bit AV1, quantised once from the renderer's float colour; ProRes is always 10-bit. `alpha: true` keeps the frame's transparency as an alpha channel. Each wins over the config's defaults, then `standard`, `h264`, 8 bits and opaque. A composition holds none of them.

```json
{ "composition": { "...": "..." }, "quality": "high", "codec": "hevc", "bitDepth": 10 }
{ "composition": { "...": "..." }, "alpha": true, "output": { "format": "mov" } }
{ "composition": { "...": "..." }, "alpha": true, "quality": "high", "output": { "format": "webm" } }
```

An alpha video's colour is straight (not premultiplied) sRGB-encoded BT.709 limited range, the colour a PNG of the frame holds, and its alpha is full range with no dither. A fully transparent pixel is black. ProRes 4444 is `yuva444p10le`; VP9 is `yuva420p`, whose chroma is the alpha-weighted average of each 2×2 block, so transparent pixels don't darken edges, and its WebM track carries `alpha_mode=1`. Hardware encoders write no alpha: auto selection goes straight to the software encoder, and a pinned hardware encoder is refused. Alpha in an `mp4`, or with `h264`, `hevc` or `av1`, is refused, never rendered opaque. WebM audio is Opus, so a WebM with audio needs an FFmpeg with `libopus`; without it, or without an AAC encoder for an `mp4` or `mov`, a composition with audio returns `422` with `invalid_output` when the render is requested.

They're resolved when the render is requested, with the same resolver the render uses. A preset this host doesn't define, a codec none of the encoders it tries has settings for, a codec other than the one `LUMEN_VIDEO_ENCODER`'s encoder writes, 10 bits with `h264` or with no encoder that writes them, or alpha with no encoder that writes it returns `422` with the code `invalid_quality`. A `codec` or `bitDepth` that isn't one of those values is `422` with `invalid_request_body`. A codec the format can't hold, or alpha in an `mp4`, returns `422` with `invalid_output`.

10-bit is never traded for 8: an encoder that can't write it is skipped like one that won't open, and a pinned one fails the render. `libx265` and `libsvtav1` write `yuv420p10le`; `hevc_vulkan`, `av1_vulkan` and NVENC take P010 where the device supports it, which is only known when they open; H.264 and VideoToolbox are always 8-bit.

`output` is optional and picks what is rendered. Without it the artifact is an MP4 of the whole timeline, as before:

```json
{ "composition": { "...": "..." }, "output": { "format": "mp4", "frames": { "start": 30, "end": 90 } } }
{ "composition": { "...": "..." }, "output": { "format": "png", "frames": { "start": 45 } } }
{ "composition": { "...": "..." }, "output": { "format": "jpeg", "jpegQuality": 80 } }
{ "composition": { "...": "..." }, "output": { "format": "png_sequence", "frames": { "start": 0, "end": 120 } } }
```

`format` is `mp4` (the default), `mov`, `webm`, `png`, `jpeg`, `png_sequence` or `jpeg_sequence`; `frames` is `start..end` of the timeline with `end` not included, either side optional; `jpegQuality` is 1 to 100 for the JPEG formats. The artifact is what the format says, with its `Content-Type` and a `Content-Disposition` filename of `<render id>.<extension>`:

| `format`                        | `Content-Type`    | Artifact                                                                                                                   |
| ------------------------------- | ----------------- | -------------------------------------------------------------------------------------------------------------------------- |
| `mp4`                           | `video/mp4`       | The video of the frames, starting at time 0, with the audio cut to the same span.                                          |
| `mov`                           | `video/quicktime` | The same video in ProRes 4444, with AAC audio.                                                                             |
| `webm`                          | `video/webm`      | The same video in VP9, with Opus audio.                                                                                    |
| `png`                           | `image/png`       | One frame, the one at `frames.start` (0 by default), with transparency.                                                    |
| `jpeg`                          | `image/jpeg`      | One opaque frame, transparent pixels composited onto black.                                                                |
| `png_sequence`, `jpeg_sequence` | `application/zip` | A stored ZIP with `frame_0000.png` or `.jpg` per frame, numbered with the timeline's frames and padded for its last frame. |

`quality`, `codec`, `bitDepth` and `alpha` apply to videos only: sent with another format they return `422` with `invalid_output`, and an `output` can't carry encoder settings. The range and the format's options are checked when the render is requested: an empty range, one past the timeline, a still of more than one frame or a `jpegQuality` outside 1 to 100 or on another format is `422` with `invalid_output`, and a sequence longer than `--max-sequence-frames` is `422` with `output_too_large`. A sequence whose images add up to more than `--max-sequence-bytes` ends as `failed` with `output_too_large`. Progress counts the frames of the range, and cancelling a sequence stops it before its next frame.

`scale` is optional and renders at that fraction of the composition's size, as `lumen render --scale` does: `0.5` gives a half-size draft that looks like the full render scaled down, and the output is the width and height times the scale, rounded up. It must be above 0 (`422` with `invalid_output` otherwise) and defaults to 1; a video encoder needs an even width and height of at least 2, which an odd scale can miss.

Bind the composition's names to [uploaded media](#media-uploads) in the request. Both `POST /renders` and `POST /renders/check` accept the same `assets` field.

```json
{
  "assets": {
    "interview": { "media": "m_0123456789abcdef0123456789abcdef" }
  }
}
```

Each name is one the composition declares in its root `assets`, as `{ "interview": "video" }`, and every media source it reads must be declared. The server checks what the composition reads, not every declaration: a name the composition reads that neither `assets` nor `media` binds is refused with `422` and `media.not_found`, except a font, which is looked up by family as below. A declared name nothing reads needs no binding and is only an `asset.unused` warning. An `assets` entry for a name the composition doesn't read is never looked up, and the files the `media` map names are downloaded and staged for the job whether or not it reads them. The server never reads a source from its own filesystem. A video node can read `interview` and an audio clip can use that name for the same video's sound. The server checks the upload's kind and whether the video contains audio. A job holds only the uploads it reads. A name may occur in either `assets` or the remote URL map `media`. The two maps share a limit of 256 entries. A composition can't name an upload by its id: a source or font family written `asset:<id>` fails to parse as `node.invalid_param`.

Metadata expressions such as `media_duration('interview')` read an upload's metadata when the render is requested. A name that `media` binds to a URL has no metadata until it is downloaded, so a composition that reads its metadata fails with `media.not_found`; bind it to an upload instead.

The self-hosted server does not implement artifact staging, provider progress callbacks, billing, accounts, durable queueing, or durable artifact storage; it renders in a local background task, stores the artifact (a video, an image or a ZIP of images) as a file on local disk, and streams it from `GET /renders/:id/artifact`.

`POST /renders` validates the request before accepting it. A composition that does not parse, an invalid manifest, a name `assets` binds to media this server doesn't have or of the wrong kind, or a `quality` or `codec` this host can't serve returns `422`. `webhookUrl` returns `400` with the code `webhooks_unsupported`, because this server does not deliver webhooks. A body over 2 MiB returns `413` with the code `request_too_large`, and a body that is not the expected JSON returns the matching `4xx` with the code `invalid_request_body`. Render IDs are always generated by the server.

A failed request answers with its status and `{ "code": "...", "error": "..." }`, with `media` too when a media source failed: the engine's `MediaFailure` (`definitions/runtime.schema.json`), its `details` shown without the server's paths. A composition that does not parse, or names an asset it can't use, is a `422` with the code `invalid_project_payload` and a `diagnostics` array of everything wrong with it, at most 50:

```json
{
  "code": "invalid_project_payload",
  "error": "node 1: unknown param `paintt`; node 2: unknown or unsupported node type `sparkle`",
  "diagnostics": [
    {
      "severity": "error",
      "code": "node.unknown_param",
      "path": "/nodes/0/params/paintt",
      "node": 1,
      "message": "node 1: unknown param `paintt`"
    },
    {
      "severity": "error",
      "code": "node.unknown_type",
      "path": "/nodes/1/type",
      "node": 2,
      "message": "node 2: unknown or unsupported node type `sparkle`"
    }
  ]
}
```

`POST /renders/check` takes the same body as `POST /renders` and checks the composition without rendering it or downloading its media. It answers `200` with `{ "ok": false, "diagnostics": [...] }`, where `ok` is `false` only when there is an error. Warnings, such as `font.fallback` for a text family no font answers to, leave it `true` and never fail a render. Fonts resolve as a render on this host would: from `--font-dir` or `LUMEN_FONT_DIR`, the system fonts, or a manifest alias the composition names as a family. Names `assets` binds are checked against the uploaded media, with the same `media.not_found` and `media.wrong_kind` errors a render would be refused with. An invalid manifest returns `422`, as it does for `POST /renders`; `quality` and `codec` are not checked. At most `--max-concurrent-renders` checks run at once, apart from renders, and at most `--max-queued-renders` more wait for one to end. A check past that is refused at once with `503` and `render_queue_full`, before its body is read, as `POST /renders` is when its queue is full.

`path` is a JSON pointer into the composition, `node` the node's id when there is one, and `message` free-form, trimmed and cut at 1024 characters like every error message. Codes are public and stable; clients must accept codes they don't know. The [engine README](../engine/README.md#diagnostics) lists the codes, the compatibility rules, and what only a render finds.

A render that fails after being accepted keeps why. `GET /renders/:id` and `GET /renders/:id/progress` return it as `render.error`: `{ "code": "...", "message": "...", "retryable": false }`, with `media` when a media source failed, as on an error response. The WebSocket's `render.failed` event carries it as `error`. The code is one of the [render error codes](#error-codes), or a media staging code such as `media_download_failed`.

`GET /renders/:id/artifact` returns `409` with `artifact_not_ready` until the render succeeds, and `409` with the render's own error code if it failed or was cancelled. A succeeded render also reports the artifact's relative URL as `render.url`, its size as `render.outputBytes` and how long it rendered as `render.durationMs`. `render.status` is `queued`, `processing`, `succeeded`, `failed` or `cancelled`, and `render.progress` goes from 0 to 1.

`POST /renders/:id/cancel` cancels a queued or running render. A queued render ends as `cancelled` before the response, gives its place in the queue back at once and never starts, so it answers `200`. A running render answers `202` with its current status and stops at its next frame boundary (or, while it waits for GPU device room, at once; after the last frame, at the next audio chunk, drained frame or before the encoder finishes), then closes its encoder, deletes its temporary output, releases its media and frees its slot; poll it or watch its socket for `cancelled`. A render that has already ended, including one cancelled before, answers `200` unchanged, so repeating the request is harmless and a finished render keeps its result. A render whose output is already complete when the request arrives may still end as `succeeded`. An unknown or evicted id is `404` with `render_not_found`. A cancelled render reports `render.status` `cancelled` and the code `render_cancelled` with `retryable: false` as its `render.error`, and the socket sends `{ "type": "render.cancelled", "renderId": "r_123" }` and closes.

S3-compatible artifact storage is planned for a future self-hosted release. For now, the HTTP binary's local artifact storage is intended for local development and single-process testing, not durable production delivery. Each artifact is a file in a directory the server creates at startup in the system temporary directory (`TMPDIR` on Unix), named `lumen-server-renders-<random>`, so it takes disk rather than memory. Only the most recent `--retained-renders` finished renders (default 16, `LUMEN_SERVER_RETAINED_RENDERS`) are kept. Older renders are dropped, record and file together, and return `404`. On `SIGTERM` or Ctrl-C the server cancels its running renders and deletes the directory; a server that is killed outright leaves it behind.

Renders run in submission order, `--max-concurrent-renders` at a time (default 1, `LUMEN_SERVER_MAX_CONCURRENT_RENDERS`). Later renders stay `queued` until a slot frees. Raise it only if the GPU has the memory for parallel renders. At most `--max-queued-renders` renders wait for a slot (default 32, `LUMEN_SERVER_MAX_QUEUED_RENDERS`); a `POST /renders` past that is refused at once with `503` and `render_queue_full`, before its composition is checked or anything is kept for it, so a burst can't pile up work or memory. `503` rather than `429` because the limit is the server's capacity, shared by every client, not a rate a client exceeded. There is no `Retry-After`: how long the queue takes to drain depends on the renders in it. `0` queues nothing, and a render is refused unless a slot is free. A running render also waits before its first frame while others hold most of the Vulkan contexts NVIDIA's driver allows a process: at most 14 NVENC renders or `h264_vulkan` renders that keep frames on the GPU, 9 `h264_vulkan` renders that upload frames, or 6 of those with hardware decode. GPU memory can still run out first. Renders then usually fail with an error, but it has also hung the driver on a Blackwell card, so stay within what the card's memory holds.

### Quality config

`--quality-config` or `LUMEN_QUALITY_CONFIG` names a JSON file that sets the defaults, the encoders each codec tries, and the presets' settings per encoder. It is checked when the server starts, which fails on unknown fields or codecs, an encoder this FFmpeg doesn't have or that writes another codec, settings an encoder can't use, and `options` an encoder doesn't have or whose value it rejects. Whether hardware accepts a value is only known when the encoder opens.

```json
{
  "default_preset": "standard",
  "default_codec": "h264",
  "codecs": {
    "hevc": { "encoders": ["hevc_nvenc", "hevc_vulkan", "libx265"] }
  },
  "presets": {
    "standard": {
      "encoders": { "h264_vulkan": { "qp": 23 } }
    },
    "archive": {
      "codec": "hevc",
      "encoders": {
        "hevc_nvenc": {
          "crf": 17,
          "preset": "p7",
          "options": { "tune": "hq", "rc-lookahead": "32" }
        },
        "libx265": { "crf": 16, "preset": "slower" }
      }
    }
  }
}
```

- `codecs.<codec>.encoders` is the order a codec's encoders are tried in, and the first that opens wins, with a warning for each that didn't. Without it, Linux tries `<codec>_vulkan` then `libx264`, `libx265` or `libsvtav1`, macOS tries `h264_videotoolbox` or `hevc_videotoolbox` then the same software encoders, and elsewhere only the software encoder. On a Linux host with NVIDIA's encode library, `av1` tries `av1_nvenc` in place of `av1_vulkan`, which encodes wrong frames there. Other NVENC encoders are only tried when named here or in `LUMEN_VIDEO_ENCODER`.
- A preset's `encoders` are keyed by FFmpeg encoder name. Each sets at most one of `crf`, `qp` and `bitrate` (bits per second, or text such as `"14M"`), plus an optional `preset`, which lumen translates for the encoder: `crf` is `rc=vbr` plus `cq` on NVENC, and `qp` is `rc_mode=cqp` on Vulkan. `options` are FFmpeg AVOptions, set after those, and may not repeat a key they set. Startup checks each option's name and, for numbers and named values, its range. Free-text values such as libx264's `tune` or `profile` are only checked when the encoder opens, so a bad one fails renders instead of startup. `prores_ks` always encodes the 4444 profile, and with alpha its `alpha_bits` must stay 16: an option that changes either, which would drop the alpha plane, fails the encoder when it opens.
- A render only tries the encoders its preset has settings for, so `lossless` skips to an encoder that is truly lossless: `libx264` (`qp` 0), `libx265` (`x265-params lossless=1`) and NVENC H.264 and HEVC (`tune=lossless`).
- An entry for a built-in preset replaces that encoder's built-in settings, and other encoders keep theirs. A custom preset's `codec` and `bit_depth` (`8` or `10`) apply when the request names neither.
- `LUMEN_VIDEO_ENCODER` pins one encoder with no fallback. A preset without settings for it, or a codec it doesn't write, returns `422`.

The built-in settings are in `crates/ffmpeg/src/encode/preset.rs`.

### Media uploads

Files can be uploaded once and then bound, through a request's `assets`, to the names any number of compositions use in `media_in`'s or `model_3d`'s `source`, an audio clip's `source`, or a `text` or `text_3d` node's or a span's `font_family`. The composition holds only the names, so it doesn't change between this server, `lumen --assets` and the hosted API. A document never carries a URL or presigned link, and an id names the same bytes for as long as it exists, so it is safe to cache renders on.

Each file is checked once, when its bytes are complete, by opening it with the decoders renders use: binary glTF (`.glb`) models with the model reader; Radiance (`.hdr`) and OpenEXR (`.exr`) environment maps with the environment map reader; TrueType and OpenType fonts with the font loader; PNG, JPEG, GIF, WebP, BMP, TIFF and ICO with the image decoder; anything else with FFmpeg as video or audio. The file name and declared content type play no part. A file that opens becomes `validated` with its `kind` (`image`, `video`, `audio`, `font`, `model` or `environment`) and `metadata`; one that doesn't becomes `rejected` with a `rejectionReason`. A model's `metadata` lists its animation clips (`animations`: `index`, `name` when the file names it, `duration` in seconds), materials (`materials`: `index`, `name` when named, `hasBaseColorTexture`) and cameras (`cameras`: `index`, `name` when named), which are what a `model_3d`'s `animation`, `texture_material` and `camera` select by; a clip or camera with no name is selected by its index, as text, and a material with none can't be selected. A name is tried before an index, and the first of several equal names wins. A model with more than 4096 clips, materials and cameras together, or whose names take more than 64 KiB together, is rejected. `GET /media/:id` returns the same. WOFF fonts and everything renders refuse, such as playlists, are rejected. The check decodes an environment map in full, as a render would, which takes up to about half a second of CPU and 130 MiB at peak for the largest, 8192 × 4096.

| Route                                                  | Body                                         | Answers                                     |
| ------------------------------------------------------ | -------------------------------------------- | ------------------------------------------- |
| `POST /media`                                          | `{ "contentType", "fileName", "sizeBytes" }` | `201` `{ "media", "uploadUrl" }`, `pending` |
| `PUT /media/:id/content`                               | the file's bytes                             | `200` `{ "media" }`, checked                |
| `POST /media/:id/multipart`                            | none                                         | `201` `{ "uploadId" }`                      |
| `PUT /media/:id/multipart/:uploadId/parts/:partNumber` | one part's bytes                             | `200` `{ "etag", "partNumber" }`            |
| `POST /media/:id/multipart/:uploadId/complete`         | `{ "parts": [{ "etag", "partNumber" }] }`    | `200` `{ "media" }`, checked                |
| `POST /media/url`                                      | `{ "url", "fileName"? }`                     | `201` `{ "media" }`, checked                |
| `GET /media/:id`                                       |                                              | `200` `{ "media" }`                         |
| `GET /media/:id/content`                               |                                              | `200` the validated bytes                   |
| `DELETE /media/:id`                                    |                                              | `204`                                       |

A file is sent in one `PUT` to its `uploadUrl`, or in parts. Part numbers run from 1 to 10000, a part sent again replaces the earlier one (its etag comes from its bytes, so the same bytes keep the etag they had), one request at a time sends a part number (another gets `409` with `upload_part_in_progress`), and `complete` joins the parts it lists, in ascending order, with the etags their uploads returned. Either way the bytes must add up to `sizeBytes`, which is at most `--media-max-bytes`. What a media's uploads hold on disk never passes `sizeBytes`: stored parts and the parts and bodies still arriving all count, except that a stored part being replaced doesn't count against its replacement, so a part can be sent again at full size, and a body that would pass the size is refused with `413` as it arrives. A body whose client goes away stops counting. At most `--media-max-pending` media, 100 by default, wait for their content at once: past it, `POST /media` answers `503` with `media_upload_limit` until one is checked, deleted or expires. URL imports don't count, since each ends with its request. The TypeScript SDK's `uploadMedia` and `createUrlMedia` work against these routes unchanged.

```json
{
  "media": {
    "id": "m_6f1c2a9e0b5d4e7f8a3b1c2d3e4f5a6b",
    "contentType": "video/mp4",
    "createdAt": "2026-11-08T12:00:00Z",
    "expiresAt": "2026-11-09T12:00:00Z",
    "fileName": "intro.mp4",
    "objectKey": null,
    "rejectionReason": null,
    "sizeBytes": 1843200,
    "sourceType": "upload",
    "sourceUrl": null,
    "status": "validated",
    "uploadedBytes": 1843200,
    "kind": "video",
    "metadata": {
      "width": 1920,
      "height": 1080,
      "durationMs": 4000,
      "fps": 30.0,
      "frameCount": 120,
      "codec": "h264",
      "hasAudio": true
    }
  }
}
```

Images report `width` and `height`; audio `durationMs`, `sampleRate` and `channels`; fonts their `families` and `faces`, each with its `family`, `weight` and `style`. A font asset is one family, and weight and style choose among its faces.

`POST /media/url` downloads the file once, through the same address checks and `--allow-media-host` list as manifest downloads, and keeps it like an upload. `fileName` defaults to the URL's last path segment.

`GET /media/:id/content` serves the file with its declared content type only when that agrees with its kind, and as `application/octet-stream` otherwise, with `X-Content-Type-Options: nosniff`.

Only `validated` media resolves. An id that is unknown, expired, deleted, `pending` or `rejected` is `media.not_found`, and media of another kind than the field reads, such as an image as a video, is `media.wrong_kind`. Both are refused when the render is requested.

Media is kept in `--media-dir`, one directory per id, and survives a restart until it expires; multipart uploads in progress don't. Files and records are written to a temporary file and renamed into place. Each upload expires `--media-ttl` after it was created, as its `expiresAt` says. From then on every lookup treats it as missing, and a sweep deletes it within a minute, or within the TTL when that is shorter. A render keeps each upload its bound names resolve to until it ends. A `DELETE` removes the media's record before it answers, so it stays deleted after a restart. Media that expires or is deleted while a render holds it reads as missing to everything else, and is removed once the last render holding it ends.

The default `--media-dir` is under the system temp directory, which can be cleared, so set it to persistent storage when using a long `--media-ttl`.

Media errors use these codes: `media_not_found` (`404`), `media_already_uploaded`, `media_upload_in_progress`, `upload_part_in_progress` and `media_not_validated` (`409`), `media_too_large` (`413`), `media_size_mismatch` and `invalid_upload_parts` (`400`), and `upload_not_found` (`404`). A URL import that fails answers with the download's own code, such as `media_download_forbidden_host`.

### Media and fonts

A render reads manifest media from one place: a directory created for that job, holding only the files downloaded from its manifest. A composition without a manifest gets an empty directory, so any source that is not a manifest alias fails, including relative paths, absolute paths, and `file://` URLs. Sources are matched after resolving symlinks.

Video and audio are only read from containers that keep their data inside the file:

- **Video:** MP4 and MOV, plus Matroska and WebM, MPEG-TS, AVI, FLV, ASF/WMV, Ogg, MXF, and IVF. MPEG-PS files and raw H.264 and HEVC streams are refused as `media.unsupported`, because they don't carry a timestamp for every frame. Remux or re-encode them into MP4 or MKV first.
- **Audio:** MP3, AAC, WAV, W64, FLAC, AIFF, CAF, AC-3, E-AC-3, DTS, AMR, and WavPack, plus the audio forms of the containers above and of MPEG-PS.
- **Images are not video:** a still image, GIF or APNG bound to a name declared `video` is refused as `media.wrong_kind`. Declare it `image` instead.

Formats that point at other files or hosts are refused, including HLS, DASH, concat lists, image sequences, and SDP, because they could read outside the job directory. Assets declared as `image` are decoded from their bytes without FFmpeg.

Each job's manifest is limited to 256 entries, 512 MiB per file, and 2 GiB in total. Aliases can use up to 128 letters, digits, `.`, `_`, and `-`, and can't be only dots. Decoding decides whether a file is usable, so the response `Content-Type` is not checked.

Downloads refuse hosts that resolve to private, loopback, link-local, and other non-public addresses. The check runs on every connection, so it covers DNS rebinding and redirects. Up to 5 redirects are followed. Environment proxy settings are ignored. To download from an internal host, list it as it appears in the URL with `--allow-media-host` (repeatable; `LUMEN_SERVER_ALLOW_MEDIA_HOSTS` takes a comma-separated list).

Fonts are found by the family name inside each font file, not by file name, in the same order as `lumen`:

- an upload `assets` binds to the family's name, or a font the job's `media` map stages under that name. Either wins over every source below, including the bundled font.
- the directory `--font-dir` or `LUMEN_FONT_DIR` names, if set. The server refuses to start if it isn't a directory. It is scanned once per render.
- the installed system fonts, scanned the first time a family isn't found above and then kept for the life of the process. The family `Roboto` skips this step, so it is always the bundled font unless the directory has one. `--system-fonts false` or `LUMEN_SERVER_SYSTEM_FONTS=false` skips it for every family and leaves the sources above it in use.

A family that none of them has is logged once per render as a warning, and text using it falls back to the bundled font. A family that names a `font` the composition declares in `assets` must resolve: one that doesn't fails the render with `media.not_found`. A composition can only read fonts it binds, the font directory and the system fonts, never other files on the server. A font directory is trusted, so it follows symlinks.

`GET /renders/:id/progress` answers with the same `{ "render": ... }` as `GET /renders/:id`. The WebSocket at `GET /renders/:id/socket` sends the render's current status when it connects, then each change, and closes after the render succeeds, fails or is cancelled. It sends SDK render events like:

```json
{
  "type": "render.progress",
  "renderId": "r_123",
  "progress": 0.42
}
```

The binary exposes:

- `GET /health`
- `POST /renders`
- `POST /renders/check`
- `GET /renders/:id`
- `POST /renders/:id/cancel`
- `GET /renders/:id/progress`
- `GET /renders/:id/socket`
- `GET /renders/:id/artifact`
- `POST /media`, `POST /media/url`, `GET /media/:id`, `DELETE /media/:id`, `PUT` and `GET /media/:id/content`, and the multipart routes under `/media/:id/multipart`, described in [Media uploads](#media-uploads)

Run it with:

```bash
cargo run -p lumen-server -- --bind 127.0.0.1:8080
```

When using the TypeScript SDK against the local server, set the SDK base URL to `http://127.0.0.1:8080`.

Set `--token` or `LUMEN_SERVER_TOKEN` to require `Authorization: Bearer ...` on every route except `/health`, including the WebSocket. The check runs before the request body is read. The server exits with an error if it is asked to bind a non-loopback address without a token. An empty token counts as no token.

Progress WebSocket updates are coalesced by default. Set
`--progress-min-delta` or `LUMEN_SERVER_PROGRESS_MIN_DELTA` to control the
minimum progress increase required before another non-terminal progress event is
broadcast. The value is a `0.0` to `1.0` fraction; the default is `0.02`.
Terminal updates, state changes, and stage changes are still broadcast
immediately. Set it to `0` to emit every renderer progress update.

Set `RUST_LOG=lumen_server=debug,lumen_engine::render=debug` for detailed per-frame render progress logs
and CUDA/Vulkan device diagnostics.

The renderer logs the selected adapter name, backend, device type, vendor,
device, driver, and driver details when a render starts. For software Vulkan or
non-NVIDIA validation, the same adapter-selection knobs used by `wgpu` are
available:

```bash
LUMEN_GPU_FORCE_FALLBACK_ADAPTER=1 \
WGPU_BACKEND=vulkan \
WGPU_POWER_PREF=none \
cargo run -p lumen-server --features vulkan
```

On Linux CI, the SDK integration test also points Vulkan at lavapipe with
`VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json`. This is a portability
baseline, not a hardware performance target.

### Flags and environment

| Flag                              | Environment                           | Default                     | Meaning                                                                                                                 |
| --------------------------------- | ------------------------------------- | --------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| `--bind <addr>`                   | `LUMEN_SERVER_BIND`                   | `127.0.0.1:8080`            | Address to listen on. A non-loopback address requires a token.                                                          |
| `--token <token>`                 | `LUMEN_SERVER_TOKEN`                  | none                        | Bearer token required on every route except `/health`.                                                                  |
| `--max-concurrent-renders <n>`    | `LUMEN_SERVER_MAX_CONCURRENT_RENDERS` | 1                           | Renders that run at once, and checks that run at once.                                                                  |
| `--max-queued-renders <n>`        | `LUMEN_SERVER_MAX_QUEUED_RENDERS`     | 32                          | Renders that may wait for a slot, and checks that may. More are refused with `503`; `0` queues nothing.                 |
| `--retained-renders <n>`          | `LUMEN_SERVER_RETAINED_RENDERS`       | 16                          | Finished renders kept, each as a file on disk.                                                                          |
| `--allow-media-host <host>`       | `LUMEN_SERVER_ALLOW_MEDIA_HOSTS`      | none                        | Hosts allowed to resolve to non-public addresses. Repeatable, or comma-separated in the variable.                       |
| `--progress-min-delta <fraction>` | `LUMEN_SERVER_PROGRESS_MIN_DELTA`     | 0.02                        | Minimum progress increase between non-terminal updates.                                                                 |
| `--media-dir <path>`              | `LUMEN_SERVER_MEDIA_DIR`              | `<temp>/lumen-server-media` | Directory uploaded media is kept in, created if missing.                                                                |
| `--media-ttl <duration>`          | `LUMEN_SERVER_MEDIA_TTL`              | `24h`                       | How long uploaded media is kept: seconds, or a number with `s`, `m`, `h` or `d`.                                        |
| `--media-max-bytes <n>`           | `LUMEN_SERVER_MEDIA_MAX_BYTES`        | 2147483648                  | Largest uploaded or imported file.                                                                                      |
| `--media-max-pending <n>`         | `LUMEN_SERVER_MEDIA_MAX_PENDING`      | 100                         | Most media waiting for its content at once. More are refused with `503`.                                                |
| `--max-sequence-frames <n>`       | `LUMEN_SERVER_MAX_SEQUENCE_FRAMES`    | 3600                        | Most frames an image sequence may have, from 1 to 65535. A longer one is refused with `422` and `output_too_large`.     |
| `--max-sequence-bytes <n>`        | `LUMEN_SERVER_MAX_SEQUENCE_BYTES`     | 536870912                   | Most bytes a sequence's images may add up to, up to 3 GiB. A sequence past it fails with `output_too_large`.            |
| `--max-text-glyphs <n>`           | `LUMEN_SERVER_MAX_TEXT_GLYPHS`        | 16384                       | Most glyph, stroke and decoration instances one text node may draw, from 1 to 1048576. A text over it fails its render. |
| `--verbose-debug`                 | `LUMEN_SERVER_VERBOSE_DEBUG`          | false                       | Per-frame renderer diagnostics.                                                                                         |
| `--font-dir <path>`               | `LUMEN_FONT_DIR`                      | none                        | Directory of fonts, looked up before the system fonts. Must exist.                                                      |
| `--system-fonts <bool>`           | `LUMEN_SERVER_SYSTEM_FONTS`           | true                        | Whether font families are looked up among the fonts installed on the host.                                              |
|                                   | `LUMEN_VIDEO_ENCODER`                 | platform default            | Encoder name, used when the render options name none.                                                                   |
|                                   | `LUMEN_HARDWARE_DECODE`               |                             | `1`, `true`, `yes` or `on` turns GPU video decode on, and any other value turns it off.                                 |

Linux workers built with `cargo build --release -p lumen-server --features pipeline-cache` can use the same read-only [Vulkan pipeline seed and deployment settings](../cli/README.md#vulkan-pipeline-seeds) as the CLI.

## Development

```bash
cargo check -p lumen-server
cargo test -p lumen-server --features vulkan
```
