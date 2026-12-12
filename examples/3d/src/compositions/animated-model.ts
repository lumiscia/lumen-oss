import { Composition, defineAssets, expressions as e, nodes as n } from "@lumiscia/lumen-shared";

import { gradient } from "../components/backdrop.js";
import { runningFox } from "../components/fox.js";
import { FOX } from "../media.js";
import { FPS, H, SECONDS, W } from "../theme.js";

/** The glTF fox running over a shadow catcher, with an orbiting camera. */
export function createAnimatedModel(): Composition {
  // A floor that shows nothing but the shadows on it, so the fox stands on the backdrop.
  const floor = n.shape_3d({
    shape: "plane",
    size: [30, 1, 30],
    material: n.material_3d({ shadow_catcher: true }),
  });
  const sun = n.light_3d({
    light: "directional",
    intensity: 3,
    rotation: [-50, -35, 0],
    cast_shadows: true,
    shadow_softness: 0.05,
  });
  const fill = n.light_3d({ light: "ambient", intensity: 0.5 });
  // The fox runs in place, so the camera circles it.
  const camera = n.camera_3d({
    position: e.vec3(e.sin(e.time.mul(0.8)).mul(2.6), 0.9, e.cos(e.time.mul(0.8)).mul(2.6)),
    look_at: true,
    target: [0, 0.45, 0],
  });
  return new Composition({
    assets: defineAssets({ [FOX]: "model" }),
    render_settings: { width: W, height: H },
    timeline: { fps: FPS, duration_seconds: SECONDS },
  }).addOutput(
    n.merge({
      base: gradient("#202c40", "#5c7080"),
      overlay: n.render_3d({
        scene: n.merge_3d({ objects: [runningFox(), floor, sun, fill, camera] }),
        tone_mapping: "aces",
      }),
    }),
  );
}
