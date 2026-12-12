#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/../../.."
out=packages/lumen-preview/spike/generated
mkdir -p "$out"
cargo build -p lumen-engine-media --example browser --release --features mp4,webm --target wasm32-unknown-unknown
wasm-bindgen "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/examples/browser.wasm" --target web --out-dir "$out"
cd packages/lumen-preview
pnpm exec tsc -p spike
pnpm exec esbuild spike/worker.ts --bundle --format=esm --outfile=spike/generated/worker.js
cp spike/index.html spike/generated/
