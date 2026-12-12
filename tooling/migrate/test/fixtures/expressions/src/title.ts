import {
  composition,
  ease,
  nodes,
  prop,
  type Expr,
  expressions as e,
} from "@lumiscia/lumen-shared";

export function title(text: string) {
  const root = composition({ width: 1280, height: 720 });
  const label = root.add(nodes.text({ text, opacity: e.when(e.time, 1, 0) }));
  const width: Expr<number> = e.text_width(label);
  const wobble = { sin: e.sin, x: e.sin(e.time) };
  return { root, width, wobble, eased: ease(ease.outExpo, e.time), title: prop("title") };
}
