import type { NodeParamPortNameClash } from "@lumiscia/lumen-types";

import { Composition } from "../src/composition.js";
import {
  cos,
  floor,
  frame,
  hex,
  instance,
  instanceCount,
  mod,
  progress,
  sin,
  vec3,
  when,
} from "../src/expression.js";
import { nodes as n } from "../src/nodes.js";
import { defineComposition } from "../src/template.js";
import type { NodeInput, NodeSource, NodeValue, TimeRemapValue } from "../src/types.js";

const composition = new Composition();
const title = composition.addNode({ type: "text", params: { content: "Title" } });
const box = composition.addNode({ type: "shape_3d" });
n.instance_3d({ scene: box, copies: [], count: 2 });
n.instance_3d({ scene: box, copies: [{}] });
// @ts-expect-error nonempty copies replace the instance count
n.instance_3d({ scene: box, copies: [{}], count: 2 });

const lit = n.multimerge({ layers: [n.text({ content: "on" }), title] });
const glow = n.glow({ glow_only: true, radius: 46, source: lit });
const glowInput: NodeInput<"glow"> = glow;
const matte = n.render_2d({ drawing: n.fill_2d({ geometry: n.shape_2d() }) });
n.merge({ base: glow, overlay: title, mask: matte, opacity: progress(0, 30) });
n.text({ content: "Hi", color: when(frame.gte(10), hex("#ffffff"), [0, 0, 0]) });
n.switch({ layers: glow, selected_layer: 1 });
n.camera_3d();
n.media_in({ source: "media:intro" });
composition.addNode({ type: "multimerge", inputs: { layers: [title, glow] } });
composition.addOutput(lit);

// A node value needs the inputs its kind doesn't render without; optional ones may be left out.
// @ts-expect-error glow needs a `source`
n.glow({ radius: 4 });
// @ts-expect-error merge needs an `overlay` beside its `base`
n.merge({ base: glow, mask: matte });
// @ts-expect-error a node value read by a port needs its inputs too
n.glow({ source: { type: "blur" } });
n.glow({ source: { type: "blur", inputs: { source: title } } });
// @ts-expect-error nor does a value typed as `NodeInput`, which may lack them, fit a port
n.glow({ source: glowInput });
n.lens_blur({ source: glow });
n.multimerge();
// `addNode` takes a node before its inputs, which `connect` fills afterwards.
const pending = composition.addNode({ type: "merge", params: { opacity: 0.5 } });
composition.connect(title, pending, { to_port: "base" });
composition.connect(composition.addNode({ type: "background" }), pending, { to_port: "overlay" });

// @ts-expect-error merge has no `source` input
n.merge({ base: glow, overlay: title, source: glow });
// @ts-expect-error glow has no `radiuss` param
n.glow({ radiuss: 4, source: lit });
// @ts-expect-error `radius` takes a number
n.glow({ radius: "4", source: lit });
// @ts-expect-error `radius` takes a number expression, not a colour
n.glow({ radius: hex("#ffffff"), source: lit });
// @ts-expect-error `base` takes one node
n.merge({ base: [glow, title], overlay: title });
// @ts-expect-error background has no inputs
n.background({ source: glow });
// @ts-expect-error media_output takes no params
n.media_output({ source: glow, opacity: 1 });

// Outlined and extruded text show a numeric expression's value, as `text` does.
declare const label: string;
n.text_2d({ content: frame });
n.text_3d({ content: frame });
n.text_2d({ content: label });
n.text_3d({ content: "=frame" });
composition.addNode({ type: "text_2d", params: { content: frame.mul(2) } });
// @ts-expect-error text_2d content takes a string or an expression, not an object
n.text_2d({ content: { text: "a" } });
// @ts-expect-error text_3d content takes no spans
n.text_3d({ content: [{ text: "a" }] });
// @ts-expect-error a font family takes a string expression, not a numeric one
n.text_2d({ font_family: frame });

const scene = n.merge_3d({ objects: [n.shape_3d({ shape: "box" }), box, n.light_3d()] });
const sceneValue: NodeValue<"scene"> = scene;
const raster: NodeSource<"raster"> = n.render_3d({ scene, width: 480 });
n.image_plane_3d({ source: n.render_3d({ scene }) });
n.model_3d({ source: "tv", texture: glow });
const ring = instance.div(instanceCount).mul(2 * Math.PI);
n.render_3d({
  scene: n.instance_3d({
    scene: n.model_3d({ source: "tree" }),
    count: 12,
    position: vec3(cos(ring).mul(4), 0, sin(ring).mul(4)),
    rotation: vec3(0, instance.mul(30), 0),
  }),
});
n.instance_3d({
  scene: n.merge_3d({ objects: [box, n.light_3d()] }),
  count: 100,
  position: vec3(mod(instance, 10).mul(1.5), 0, floor(instance.div(10)).mul(1.5)),
  scale: [0.5, 0.5, 0.5],
});
// @ts-expect-error an instance_3d takes a scene, not a raster
n.instance_3d({ scene: glow });

// @ts-expect-error a scene goes through a render_3d before a raster input
n.opacity({ source: scene });
// @ts-expect-error a scene goes through a render_3d before a raster input
n.multimerge({ layers: [glow, n.shape_3d()] });
// @ts-expect-error a scene goes through a render_3d before a raster input
composition.addNode({ type: "opacity", inputs: { source: n.shape_3d() } });
// @ts-expect-error a scene goes through a render_3d before a raster input
composition.addOutput(scene);
// @ts-expect-error background outputs a raster, not a scene
n.render_3d({ scene: n.background() });
// @ts-expect-error a render_3d outputs a raster, not a scene
n.merge_3d({ objects: [box, n.render_3d({ scene })] });
// @ts-expect-error an image plane shows a raster, not a scene
n.image_plane_3d({ source: scene });
n.shape_3d({ material: n.material_3d({ color: "#ff0000" }) });
// @ts-expect-error a material goes through the `material` input of an object, not a scene input
n.merge_3d({ objects: [n.material_3d()] });
// @ts-expect-error a shape outputs a scene, not a material
n.shape_3d({ material: n.shape_3d() });
const gradient = {
  type: "linear",
  stops: [
    { offset: 0, color: "#000000" },
    { offset: 1, color: "#ffffff" },
  ],
} as const;
// @ts-expect-error a 3D colour is solid, never a gradient
n.material_3d({ color: gradient });
// @ts-expect-error a shadow's colour is solid, never a gradient
n.shadow({ color: gradient });
// @ts-expect-error shape_3d outputs a scene, not a raster
const rasterScene: NodeValue<"raster"> = n.shape_3d();

defineComposition({ name: "card", build: () => n.text({ content: "Card" }) });
const sceneCard = defineComposition({ name: "card", build: () => scene });
n.merge_3d({ objects: [sceneCard.clip(), n.light_3d()] });
n.render_3d({ scene: sceneCard.clip({ start_frame: 10 }) });
// @ts-expect-error a scene template's clip outputs a scene, not a raster
n.opacity({ source: sceneCard.clip() });
// @ts-expect-error an image template's clip outputs a raster, not a scene
n.merge_3d({ objects: [defineComposition({ name: "plain", build: () => n.background() }).clip()] });
// @ts-expect-error a template outputs a raster or a scene, not a geometry
defineComposition({ name: "outline", build: () => n.shape_2d() });

// The reference `addNode` returns for a clip keeps its template's kind.
const sceneClip = new Composition().addNode(sceneCard.clip());
n.merge_3d({ objects: [sceneClip] });
// @ts-expect-error an added scene clip is a scene, not a raster
n.opacity({ source: sceneClip });
const plainCard = defineComposition({ name: "plain", build: () => n.background() });
const rasterClip = new Composition().addNode(plainCard.clip());
n.opacity({ source: rasterClip });
// @ts-expect-error an added image clip is a raster, not a scene
n.merge_3d({ objects: [rasterClip] });

// A time remap outputs what its source does.
n.render_3d({ scene: n.time_remap({ source: n.shape_3d({}), frame }) });
n.merge_3d({ objects: [n.time_remap({ source: sceneCard.clip(), frame: frame.mul(2) })] });
n.opacity({ source: n.time_remap({ source: n.background(), frame }) });
// @ts-expect-error a time remap of a scene is a scene, not a raster
n.opacity({ source: n.time_remap({ source: n.shape_3d(), frame }) });
// @ts-expect-error a time remap of a raster is a raster, not a scene
n.render_3d({ scene: n.time_remap({ source: n.background(), frame }) });
// @ts-expect-error a time remap reads a raster or a scene, not a geometry
n.time_remap({ source: n.shape_2d(), frame });
const remaps = new Composition();
const remappedScene = remaps.addNode(n.time_remap({ source: n.shape_3d(), frame }));
n.render_3d({ scene: remappedScene });
// @ts-expect-error an added time remap of a scene is a scene
n.opacity({ source: remappedScene });
remaps.connect(remaps.addNode(n.shape_3d()), remaps.addNode({ type: "time_remap" }), {
  to_port: "source",
});
// An added time remap written out is of the kind its source outputs.
const remappedLiteral = remaps.addNode({ type: "time_remap", inputs: { source: n.shape_3d() } });
n.render_3d({ scene: remappedLiteral });
// @ts-expect-error a remapped scene isn't a raster
n.opacity({ source: remappedLiteral });
n.opacity({ source: remaps.addNode(n.time_remap({ source: n.background(), frame })) });
// A time remap typed as one kind keeps it once added.
declare function remapScene(): TimeRemapValue<"scene">;
declare function remapRaster(): TimeRemapValue<"raster">;
n.render_3d({ scene: remaps.addNode(remapScene()) });
n.opacity({ source: remaps.addNode(remapRaster()) });
// @ts-expect-error a time remap typed as a scene isn't a raster
n.opacity({ source: remaps.addNode(remapScene()) });
// @ts-expect-error a time remap typed as a raster isn't a scene
n.render_3d({ scene: remaps.addNode(remapRaster()) });

// A template that may return either kind makes clips that fit neither kind of input.
const either = defineComposition({
  name: "either",
  build: () => (Math.random() > 0.5 ? n.shape_3d() : n.background()),
});
// @ts-expect-error the clip may output a raster
n.merge_3d({ objects: [either.clip()] });
// @ts-expect-error the clip may output a scene
n.opacity({ source: either.clip() });
const mixed = new Composition();
const eitherClip = mixed.addNode(either.clip());
const faded = mixed.addNode({ type: "opacity" });
// @ts-expect-error an added clip that may output a scene isn't a raster
n.opacity({ source: eitherClip });
// @ts-expect-error nor does it connect to a raster input
mixed.connect(eitherClip, faded, { to_port: "source" });
// @ts-expect-error and it may output a raster, so it isn't a scene either
n.merge_3d({ objects: [eitherClip] });
mixed.connect(mixed.addNode(plainCard.clip()), faded, { to_port: "source" });

// No kind gives a param and an input port the same name.
// @ts-expect-error `NodeParamPortNameClash` is `never`
const clash: NodeParamPortNameClash = "source";

// @ts-expect-error a timeline takes `duration_frames` or `duration_seconds`, not both
new Composition({ timeline: { duration_frames: 90, duration_seconds: 3 } });

void [sceneValue, raster, rasterScene, clash];

// A template that returns a bare node id has clips that fit either kind of input.
const byId = defineComposition({ name: "by_id", build: (c) => c.addNode(n.shape_3d()).id });
n.merge_3d({ objects: [byId.clip(), n.light_3d()] });
n.opacity({ source: byId.clip() });
const byIdClip = new Composition().addNode(byId.clip());
n.merge_3d({ objects: [byIdClip] });
n.opacity({ source: byIdClip });
// @ts-expect-error a clip fits a raster or a scene input, not a geometry
n.fill_2d({ geometry: byId.clip() });
// @ts-expect-error an added clip is no material either
n.shape_3d({ material: byIdClip });
