import { Composition, defineAssets, nodes as n } from "@lumiscia/lumen-shared";

import { footage } from "../components/footage.js";
import { title } from "../components/title.js";
import { CLIP, FPS, H, SANS, SECONDS, W } from "../theme.js";

/** The clip, with its sound, under a title. */
export function createHello(): Composition {
  return new Composition({
    assets: defineAssets({ [CLIP]: "video", [SANS]: "font" }),
    render_settings: { width: W, height: H },
    timeline: { fps: FPS, duration_seconds: SECONDS },
  })
    .addOutput(n.merge({ base: footage(CLIP), overlay: title("Hello from Lumen") }))
    .addAudio({ source: CLIP, start_seconds: 0, duration_seconds: SECONDS });
}
