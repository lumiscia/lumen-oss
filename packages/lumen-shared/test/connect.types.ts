import type { NodeOutputName, NodeOutputPortKind } from "@lumiscia/lumen-types";

import { Composition } from "../src/composition.js";
import { nodes } from "../src/nodes.js";
import type { NodeReference, NodeSource } from "../src/types.js";

const composition = new Composition();
const background = composition.addNode({ type: "background" });
const merge = composition.addNode({ type: "merge" });
const output = composition.addNode({ type: "media_output" });

composition.connect(background, merge, { to_port: "base" });
composition.connect(merge, output, { to_port: "source" });
composition.connect(merge.id, output.id, { to_port: "source" });
composition.connect<"merge">(background, merge, { to_port: "base" });

// @ts-expect-error the target port is required
composition.connect(merge, output);
// @ts-expect-error merge has no `source` input
composition.connect(background, merge, { to_port: "source" });
// @ts-expect-error background has no inputs
composition.connect(merge, background, { to_port: "source" });
// @ts-expect-error no node has an `input` port
composition.connect(merge.id, output.id, { to_port: "input" });

composition.addNode({ type: "merge", inputs: { base: background, overlay: merge.id } });
composition.addNode({ type: "multimerge", inputs: { layers: [background, merge] } });
composition.addNode({ type: "switch", inputs: { layers: background } });

// @ts-expect-error merge has no `source` input
composition.addNode({ type: "merge", inputs: { source: background } });
// @ts-expect-error `base` takes one node
composition.addNode({ type: "merge", inputs: { base: [background, merge] } });
// @ts-expect-error background has no inputs
composition.addNode({ type: "background", inputs: { source: merge } });

const box = composition.addNode({ type: "shape_3d", params: { position: [0, 1, 0] } });
const group = composition.addNode({ type: "merge_3d", inputs: { objects: [box] } });
const render = composition.addNode({ type: "render_3d", inputs: { scene: group } });
composition.connect(box, group, { to_port: "objects" });
composition.connect(render, output, { to_port: "source" });

// @ts-expect-error a scene goes through a render_3d before a raster input
composition.connect(box, output, { to_port: "source" });
// @ts-expect-error a scene goes through a render_3d before a raster input
composition.addNode({ type: "opacity", inputs: { source: group } });
// @ts-expect-error background outputs a raster, not a scene
composition.addNode({ type: "render_3d", inputs: { scene: background } });
const depth = composition.addNode({
  type: "render_3d",
  params: { output: "depth", depth_near: 4, depth_far: 12 },
  inputs: { scene: group },
});
composition.addNode({ type: "merge", inputs: { base: render, overlay: background, mask: depth } });
// @ts-expect-error `output` is color, depth or normal
composition.addNode({ type: "render_3d", params: { output: "zbuffer" }, inputs: { scene: group } });

const plane = composition.addNode({
  type: "image_plane_3d",
  params: { width: 2 },
  inputs: { source: background },
});
composition.addNode({ type: "merge_3d", inputs: { objects: [box, plane] } });
// @ts-expect-error an image plane shows a raster, not a scene
composition.addNode({ type: "image_plane_3d", inputs: { source: group } });
// @ts-expect-error an image plane outputs a scene, which a raster input doesn't take
composition.addNode({ type: "opacity", inputs: { source: plane } });
// @ts-expect-error a render_3d outputs a raster, not a scene
composition.addNode({ type: "merge_3d", inputs: { objects: [box, render] } });

const model = composition.addNode({
  type: "model_3d",
  params: { source: "tv", texture_material: "screen", animation: "Idle" },
  inputs: { texture: background },
});
composition.addNode({ type: "merge_3d", inputs: { objects: [model, plane] } });
// @ts-expect-error a model shows a raster on its material, not a scene
composition.addNode({ type: "model_3d", inputs: { texture: group } });

composition.addNode({ type: "merge", inputs: { base: render.out.color, mask: render.out.depth } });
composition.addNode({
  type: "opacity",
  inputs: { source: nodes.render_3d({ scene: group }).out.normal },
});
composition.connect(render.out.depth, output, { to_port: "source" });
// @ts-expect-error render_3d has no `roughness` output
void render.out.roughness;
// @ts-expect-error `out` holds the outputs beside the default `output`
void render.out.output;
// @ts-expect-error background names no outputs beside `output`
void background.out;
// @ts-expect-error shape_3d names no outputs beside `output`
void nodes.shape_3d().out;
// @ts-expect-error render_3d's `depth` is a raster, not a scene
composition.addNode({ type: "merge_3d", inputs: { objects: [render.out.depth] } });
const depthSource: NodeSource<"raster"> = render.out.depth;
const either = composition.addNode(
  Math.random() > 0.5 ? nodes.render_3d({ scene: group }) : nodes.background(),
);
if (either.type === "render_3d") {
  void either.out.depth;
} else {
  // @ts-expect-error background names no outputs beside `output`
  void either.out;
}
void depthSource;

// @ts-expect-error background outputs a raster, not a scene
const scene: NodeReference<"scene"> = background;
const sceneNode: NodeReference<"scene"> = group;
const sceneById: NodeReference<"scene"> = background.id;
const raster: NodeReference<"raster"> = render;
// @ts-expect-error shape_3d outputs a scene, not a raster
const rasterScene: NodeReference<"raster"> = box;
const any: NodeReference = merge;
void [scene, sceneNode, sceneById, raster, rasterScene, any];

// A union of kinds keeps the outputs of each.
const anyOutput: NodeOutputName = "depth";
const unionOutput: NodeOutputName<"background" | "render_3d"> = "depth";
const unionKind: NodeOutputPortKind<"background" | "render_3d", "depth"> = "raster";
// @ts-expect-error no node kind names a `roughness` output
const missingOutput: NodeOutputName = "roughness";
// @ts-expect-error background names no `depth` output
const exactOutput: NodeOutputName<"background"> = "depth";
void [anyOutput, unionOutput, unionKind, missingOutput, exactOutput];

// A `render_3d` names each matte its `mattes` lists, for a `mask` with a `mask_mode`.
const products = nodes.render_3d({ scene: group, mattes: ["product", "floor"] });
composition.addNode({
  type: "merge",
  inputs: { base: products.out.color, overlay: background, mask: products.mattes.product },
});
nodes.lens_blur({ source: products.out.color, mask: products.mattes.floor });
// @ts-expect-error `mattes` lists no `shadow`
void products.mattes.shadow;
// @ts-expect-error a matte read by name feeds only a `mask`
composition.addNode({ type: "merge", inputs: { base: products.mattes.product } });
// @ts-expect-error opacity has no `mask_mode` to read a matte by name with
composition.addNode({ type: "opacity", inputs: { source: products.mattes.product } });
// @ts-expect-error a render without `mattes` names none
void nodes.render_3d({ scene: group }).mattes.product;
// @ts-expect-error shape_3d has no mattes
void nodes.shape_3d().mattes;

const hero = composition.addNode({
  type: "render_3d",
  params: { mattes: ["hero"] },
  inputs: { scene: group },
});
composition.connect(hero.mattes.hero, merge, { to_port: "mask" });
// @ts-expect-error a matte read by name feeds only a `mask`
composition.connect(hero.mattes.hero, merge, { to_port: "base" });
// @ts-expect-error `mattes` lists no `villain`
void hero.mattes.villain;
const addedProducts = composition.addNode(products);
composition.connect(addedProducts.mattes.floor, merge, { to_port: "mask" });
// @ts-expect-error `mattes` lists no `hero`
void addedProducts.mattes.hero;
// @ts-expect-error a render without `mattes` names none
void render.mattes.product;
const listed: string[] = ["any"];
void nodes.render_3d({ scene: group, mattes: listed }).mattes.whatever;
