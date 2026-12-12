import { composition, defineComposition, defineProps, nodes as n, prop } from "../src/index.js";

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
