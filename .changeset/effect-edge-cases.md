---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
---

Raster effects behave at their edges. A `transform` param that is NaN or infinite now fails the render, naming the node and the param, where it used to wipe the whole frame to transparent, and so does a NaN or infinite `shadow_2d` offset, which used to make the shadow vanish. `corner_pin`'s linear sampling no longer darkens its antialiased edges, which it counted twice. `erode_dilate` with a `radius` of 0 and some `softness`, or a tiny `radius`, no longer turns half-transparent pixels opaque; the softness still fades outward from the edge. `color_correct`, `exposure`, `channels` and `lens_distortion` at neutral settings now pass the raster through, leaving translucent pixels exactly as they were instead of one code off. `chroma_key` now keys and suppresses spill on the premultiplied colour, so the pixels it leaves alone keep their exact colour. A 3-blade `lens_blur` bokeh no longer grows a spike below it and a notch above it on Metal. The docs now say that blurs, shadows, glows and `erode_dilate` stop at the edges of a source smaller than the canvas, and that a `transform` first lets them spread past.
