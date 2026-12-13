import { expressionBuiltins, expressionGlobals } from "@lumiscia/lumen-types";
import { expect, test } from "vitest";

import {
  Composition,
  expressions as e,
  instanceCount,
  keyframes,
  nodes as n,
  num,
  outExpo,
  prop,
  sampledKeys,
  textWidth,
  when,
} from "../src/index.js";

test("holds every engine builtin and global by its engine name", () => {
  for (const { name } of [...expressionBuiltins, ...expressionGlobals]) {
    expect(e, name).toHaveProperty(name);
  }
});

test("shares the named exports' implementations", () => {
  expect(e.text_width).toBe(textWidth);
  expect(e.out_expo).toBe(outExpo);
  expect(e.instance_count).toBe(instanceCount);
  expect(e.when).toBe(when);
  expect(e.prop).toBe(prop);
  expect(e.sampled_keys).toBe(sampledKeys);
  expect(e.keyframes).toBe(keyframes);
  expect(e.num).toBe(num);
});

test("lowers to the engine's names", () => {
  const composition = new Composition().addOutput(
    n.text({
      content: "Hello",
      position: e.vec2(e.width.sub(e.text_width("Hello", 120)).div(2), 480),
      opacity: e.out_expo(e.progress(0, 18)),
      glyph_opacity: e.when(e.glyph.lt(e.instance_count), 1, 0),
    }),
  );
  expect(composition.toJSON().nodes[0]?.params).toEqual({
    content: "Hello",
    position: "=vec2(((width - text_width('Hello', 120)) / 2), 480)",
    opacity: "=out_expo(progress(0, 18))",
    glyph_opacity: "=if((glyph < instance_count), 1, 0)",
  });
});
