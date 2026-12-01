---
"@lumiscia/lumen-preview": patch
"@lumiscia/lumen-cli": patch
---

Image renders (`-o dir/%d.png` or `.jpg`, stills and server zips included) now read frames back through the same ring of buffers as video renders and encode them on several threads while later frames render, so the GPU keeps working and runs at a higher clock. A 360-frame 2D PNG sequence renders about 2.3× faster, a 300-frame 3D one about 3×, and a JPEG sequence about 5.8×. Output files are byte-identical. `lumen render` now prints the same timing summary for image renders as for video.
