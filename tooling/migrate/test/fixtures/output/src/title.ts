import {
  composition,
  ease,
  nodes,
  prop,
  sin,
  textWidth as measure,
  time,
  when,
  type Expr,
} from "@lumiscia/lumen-shared";

export function title(text: string) {
  const root = composition({ width: 1280, height: 720 });
  const label = root.add(nodes.text({ text, opacity: when(time, 1, 0) }));
  const width: Expr<number> = measure(label);
  const wobble = { sin, x: sin(time) };
  return { root, width, wobble, eased: ease(ease.outExpo, time), title: prop("title") };
}
