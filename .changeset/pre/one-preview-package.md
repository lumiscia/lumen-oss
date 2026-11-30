---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-react": minor
"@lumiscia/lumen-svelte": minor
---

The browser preview is one package. `@lumiscia/lumen-bindings` is gone, and `@lumiscia/lumen-preview` now ships the wasm renderer in both builds, its worker, the audio worker and worklet, and the runtime manifests. Each import keeps its subpath, so only the package name changes, and `@lumiscia/lumen-react` and `@lumiscia/lumen-svelte` no longer depend on a second package. With Vite 6 or 7, exclude only `@lumiscia/lumen-preview` from `optimizeDeps`. `@lumiscia/lumen-preview/worker-host` is no longer exported.

| Before                                                                                                  | After                                               |
| ------------------------------------------------------------------------------------------------------- | --------------------------------------------------- |
| `@lumiscia/lumen-bindings`                                                                              | `@lumiscia/lumen-preview/bindings`                  |
| `@lumiscia/lumen-bindings/node`, `/urls`, `/urls-2d`                                                    | `@lumiscia/lumen-preview/node`, `/urls`, `/urls-2d` |
| `@lumiscia/lumen-bindings/wasm`, `/wasm-2d`, `/worker`, `/worker-2d`, `/audio-worker`, `/audio-worklet` | the same subpaths of `@lumiscia/lumen-preview`      |
