import { Composition, defineAssets, nodes as n } from "@lumiscia/lumen-shared";

import { footage } from "./components/footage.js";
import { title } from "./components/title.js";
import { FPS, H, SECONDS, W } from "./theme.js";

const assets = defineAssets({ clip: "video" });

/** The clip, with its sound, under a title. */
export function createComposition() {
  const clip = assets.clip.name;
  return new Composition({
    assets,
    render_settings: { width: W, height: H },
    timeline: { fps: FPS, duration_seconds: SECONDS },
  })
    .addOutput(n.merge({ base: footage(clip), overlay: title("Hello from Lumen") }))
    .addAudio({ source: clip, start_seconds: 0, duration_seconds: SECONDS });
}
