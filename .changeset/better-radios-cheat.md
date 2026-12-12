---
"@lumiscia/lumen-types": minor
"@lumiscia/lumen-shared": minor
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-react": minor
"@lumiscia/lumen-svelte": minor
"@lumiscia/lumen-cli": minor
"@lumiscia/lumen-sdk": minor
---

Use plain source names and bind files, URLs or uploaded media outside the composition. Direct `asset:` and `lumen:` references and the SDK's `assetSource` helper are removed. Declaring `assets` on a composition gives the SDK and players a list of required names. Batch uploads report progress.

Use named `render_3d` mattes, derive composition duration from bound media, and drive node expressions with `audioClip` timing. Audio clips support fade curves and crossfades. The CLI and SDK share `RenderConfig`.

Browser video now uses Lumen's Rust packet index and WebCodecs. Supported video inputs are non-fragmented H.264 MP4 and VP9 WebM. Movie audio requires AAC-LC or Opus respectively. Standalone audio uses the browser's Web Audio decoder. The preview worker plans frames and mixes audio in Rust. Update self-hosted preview runtimes together and remove the separate audio worker. The serialized audio plan types are no longer exported.
