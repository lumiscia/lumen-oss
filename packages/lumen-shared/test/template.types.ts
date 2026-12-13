import { Composition } from "../src/composition.js";
import { frame, hex, progress, rgb, sec, uppercase, vec2, vec3 } from "../src/expression.js";
import { defineComposition, prop } from "../src/template.js";

const titleCard = defineComposition({
  name: "title_card",
  render_settings: { width: 960, height: 360 },
  timeline: { fps: 24, duration_seconds: 2 },
  props: {
    title: prop.string("Untitled"),
    accent: prop.color("#ee5b24"),
    index: prop.number(1),
    offset: prop.vec2(),
    spot: prop.vec3([0, 0, 0]),
  },
  build(c, p) {
    const label = c.addNode({
      type: "text",
      params: { content: p.title, color: p.accent, position: p.offset.add([0, 40]) },
    });
    // @ts-expect-error a string prop is not a number
    c.addNode({ type: "text", params: { font_size: p.title } });
    // @ts-expect-error a vec3 prop is not a colour
    c.addNode({ type: "text", params: { color: p.spot } });
    return label;
  },
});

titleCard.clip({ start_frame: 30, props: { title: "Shapes", accent: [255, 0, 0], index: 2 } });
titleCard.clip({ start_frame: sec(2), props: { title: uppercase("x"), accent: hex("#22d3ee") } });
titleCard.clip({ props: { accent: rgb(1, 2, 3), index: progress(0, 10), offset: vec2(1, 2) } });
titleCard.clip({
  on_end: "ping_pong",
  range_start_frame: 10,
  range_end_frame: 40,
  duration_frames: 60,
});
// @ts-expect-error `on_end` takes its listed values
titleCard.clip({ on_end: "bounce" });
titleCard.clip({ props: { spot: [1, 2, 3] } });
titleCard.clip({ props: { spot: vec3(frame, 0, 1) } });

// @ts-expect-error unknown prop
titleCard.clip({ props: { titel: "Shapes" } });
// @ts-expect-error a number prop takes a number
titleCard.clip({ props: { index: "two" } });
// @ts-expect-error a number prop takes a number expression
titleCard.clip({ props: { index: uppercase("two") } });
// @ts-expect-error a colour prop takes a colour
titleCard.clip({ props: { accent: [1, 2] } });
// @ts-expect-error a vec3 prop doesn't take a colour expression
titleCard.clip({ props: { spot: rgb(1, 2, 3) } });
// @ts-expect-error a colour prop doesn't take a vec3 expression
titleCard.clip({ props: { accent: vec3(1, 2, 3) } });
// @ts-expect-error `freeze` is no end mode
titleCard.clip({ on_end: "freeze" });
const plain = defineComposition({ name: "plain", build: (c) => c.addNode({ type: "background" }) });
// @ts-expect-error templates without props take none
plain.clip({ props: { title: "x" } });
// @ts-expect-error defaults match the declared type
prop.number("1");

const card = defineComposition({
  name: "card",
  props: { photo: prop.asset("image"), reel: prop.asset("video"), title: prop.string() },
  build(c, p) {
    c.addAudio({ source: p.reel, start_seconds: 0, duration_seconds: 1 });
    // @ts-expect-error an image prop is no audio source
    c.addAudio({ source: p.photo, start_seconds: 0, duration_seconds: 1 });
    // @ts-expect-error template sources can only read an asset prop
    c.addNode({ type: "media_in", params: { source: uppercase("logo") } });
    // @ts-expect-error a model cannot read an image prop
    c.addNode({ type: "model_3d", params: { source: p.photo } });
    return c.addNode({ type: "media_in", params: { source: p.photo } });
  },
});
card.clip({ start_frame: 10, props: { photo: "a.png", reel: "b.mp4" } });
card.clip({ props: { photo: "a.png", reel: "b.mp4", title: "x" } });
// @ts-expect-error asset props are bound by every clip
card.clip();
// @ts-expect-error asset props are bound by every clip
card.clip({ start_frame: 10 });
// @ts-expect-error each asset prop is bound
card.clip({ props: { photo: "a.png" } });
// @ts-expect-error an asset prop takes a name
card.clip({ props: { photo: 1, reel: "b.mp4" } });
// @ts-expect-error an asset prop takes a name or an asset prop's read
card.clip({ props: { photo: uppercase("a.png"), reel: "b.mp4" } });
const placed = card.place({ props: { photo: "a.png", reel: "b.mp4" }, track_id: "sfx", gain: 0.5 });
new Composition({ compositions: [card] }).addAudio(placed.audio).addNode(placed.visual);
// @ts-expect-error asset props are bound by every placement
card.place({ track_id: "sfx" });
// @ts-expect-error playback options do not make the asset props optional
card.place({ reverse: true, duration_frames: 10, props: { photo: "a.png" } });
// @ts-expect-error a placement takes only declared props
card.place({ props: { photo: "a.png", reel: "b.mp4", titel: "Shapes" } });
// @ts-expect-error speed is not a placement option
plain.place({ start_frame: 10, speed: 2 });
// @ts-expect-error a placement's gain is a number or an expression
card.place({ props: { photo: "a.png", reel: "b.mp4" }, gain: "loud" });
defineComposition({
  name: "deck",
  compositions: [card],
  props: { hero: prop.asset("image"), intro: prop.asset("video") },
  build(c, p) {
    c.addNode(card.clip({ props: { photo: p.hero, reel: p.intro } }));
    // @ts-expect-error a forwarded asset prop holds the same kind
    return c.addNode(card.clip({ props: { photo: p.intro, reel: p.intro } }));
  },
});
// @ts-expect-error an asset prop holds a kind of media a source reads
prop.asset("font");
// @ts-expect-error an asset prop has no default
prop.asset("image", "a.png");
defineComposition({
  name: "defaulted",
  // @ts-expect-error an asset prop has no default
  props: { photo: { type: "asset", kind: "image", default: "a.png" } },
  build: (c: Composition) => c.addNode({ type: "background" }),
});
new Composition().addAudio({ source: "music.mp3", start_seconds: 0, duration_seconds: 1 });
// @ts-expect-error a template's rate is in `timeline`
defineComposition({ name: "rated", fps: 30, build: () => 0 });
// @ts-expect-error a template's size is `render_settings`
defineComposition({ name: "sized", size: { width: 1, height: 1 }, build: () => 0 });
defineComposition({
  name: "both",
  // @ts-expect-error a timeline takes `duration_frames` or `duration_seconds`, not both
  timeline: { duration_frames: 1, duration_seconds: 1 },
  build: () => 0,
});
defineComposition({
  name: "timed",
  // @ts-expect-error a template's duration is a number
  timeline: { fps: 30, duration_frames: frame.mul(2) },
  build: () => 0,
});
defineComposition({
  name: "timed",
  // @ts-expect-error a template's duration is a number
  timeline: { fps: 30, duration_seconds: frame.div(2) },
  build: () => 0,
});
// @ts-expect-error `compositions` lists definitions
defineComposition({ name: "listed", compositions: ["card"], build: () => 0 });
const exposed: {
  readonly name: string;
  readonly props: { readonly photo: { readonly type: "asset"; readonly kind: "image" } };
} = card;
void exposed;
