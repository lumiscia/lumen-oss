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
composition({ compositions: [card], root: card.clip({ props: { title: "Hello" } }) });
// @ts-expect-error size expects a number
card.clip({ props: { size: "large" } });
// @ts-expect-error undeclared prop
card.clip({ props: { caption: "Hello" } });
const scene = defineComposition({ name: "scene", root: n.shape_3d() });
composition({ compositions: [scene], root: n.render_3d({ scene: scene.clip() }) });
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
  compositions: [reel],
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

const badgeAssets = defineAssets({ badge: "image", sting: "audio" });
const badge = defineComposition({
  name: "badge",
  assets: { badge: badgeAssets.badge },
  root: n.media_in({ source: badgeAssets.badge }),
});
const titled = defineComposition({
  name: "titled",
  assets: { sting: badgeAssets.sting },
  compositions: [badge],
  root: badge.clip(),
});
const titledRefs: {
  readonly badge: AssetRef<"badge", "image">;
  readonly sting: AssetRef<"sting", "audio">;
} = titled.assets;
const film = composition({ assets: media, compositions: [titled], root: titled.clip() });
const filmRefs: {
  readonly opening: AssetRef<"opening", "video">;
  readonly badge: AssetRef<"badge", "image">;
  readonly sting: AssetRef<"sting", "audio">;
} = film.assets;
void [titledRefs, filmRefs];
const inherited = composition({ compositions: [badge], root: badge.clip() });
const inheritedRefs: { readonly badge: AssetRef<"badge", "image"> } = inherited.assets;
void inheritedRefs;
// @ts-expect-error a root without `assets` holds only what its definitions declare
void inherited.assets.sting;
// @ts-expect-error a definition declares only its own assets and those of what it lists
void badge.assets.sting;
// @ts-expect-error root options use the document's key names
composition({ renderSettings: { width: 1, height: 1 }, root: n.text() });
composition({ render_settings: { width: 1 }, blend_space: "srgb", root: n.text() });
composition({
  timeline: { fps: 30, duration_seconds: media.opening.duration_seconds },
  root: n.text(),
});
