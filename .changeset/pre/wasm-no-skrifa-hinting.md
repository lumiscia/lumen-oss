---
"@lumiscia/lumen-preview": patch
---

Scale glyph outlines directly with unhinted `skrifa` and rasterize them through one `zeno` instantiation instead of going through `cosmic_text::SwashCache` and `swash`, removing unused font-autohinting, a second `zeno` copy and duplicate scaler code from the browser WebAssembly binaries with no visual or API changes. Against the build before the text rasterizer changed, the full binary is 373 KB smaller raw and 77 KB smaller brotli-11, and the 2D binary 262 KB and 31 KB.
