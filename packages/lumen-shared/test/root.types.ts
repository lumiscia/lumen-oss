import {
  composition,
  defineAssets,
  defineComposition,
  defineProps,
  nodes as n,
  prop,
  type AssetRef,
  type Composition,
} from "../src/index.js";

const props = defineProps({ title: prop.string(), size: prop.number(72) });
const card = defineComposition({
  name: "card",
  props,
  root: n.text({ content: props.title, font_size: props.size }),
});
composition({ root: card.clip({ props: { title: "Hello" } }) });
// @ts-expect-error size expects a number
card.clip({ props: { size: "large" } });
// @ts-expect-error undeclared prop
card.clip({ props: { caption: "Hello" } });
const scene = defineComposition({ name: "scene", root: n.shape_3d() });
composition({ root: n.render_3d({ scene: scene.clip() }) });
// @ts-expect-error a scene still needs rendering
composition({ root: scene.clip() });
// @ts-expect-error a template has one root
defineComposition({ name: "card", root: n.text(), build: () => n.text() });
// @ts-expect-error a fresh graph has no node with this id
composition({ root: 0 });
// @ts-expect-error a declarative template has no pre-existing nodes
defineComposition({ name: "empty", root: 0 });

const media = defineAssets({ opening: "video", logo: "image" });
const shot = defineProps({ shot: prop.asset("video") });
const reel = defineComposition({
  name: "reel",
  props: shot,
  root: n.media_in({ source: shot.shot }),
});
const declared = composition({
  assets: media,
  root: n.multimerge({
    layers: [reel.clip({ props: { shot: media.opening } }), n.media_in({ source: media.logo })],
  }),
});
const declaredRefs: { readonly opening: AssetRef<"opening", "video"> } = declared.assets;
const loose: Composition = declared;
const undeclared: Readonly<Record<string, AssetRef>> = composition({ root: n.text() }).assets;
void [declaredRefs, loose, undeclared];
// @ts-expect-error only declared aliases are there
void declared.assets.closing;
