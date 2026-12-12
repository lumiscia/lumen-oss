import { describe, expect, test } from "vitest";

import { Composition } from "../src/composition.js";
import { expr, fn, frame, node, textHeight, textWidth, type Num } from "../src/expression.js";
import { expressions as e } from "../src/expressions.js";
import { nodes as n } from "../src/nodes.js";
import type { NodeInput } from "../src/types.js";

describe("expressions reading nodes", () => {
  test("keeps plain ID references distinct from node values and owned handles", () => {
    const graph = new Composition();
    graph.addNode({ type: "text", id: 7 });
    const reader = graph.addNode(
      n.text({
        font_size: node({ id: 7 }, "font_size"),
        opacity: node({ id: 7, type: "text" }, "opacity"),
      }),
    );
    expect(reader.params).toEqual({
      font_size: "=node(7, 'font_size')",
      opacity: "=node(7, 'opacity')",
    });
    const foreign = new Composition().addNode({ type: "text", id: 7 });
    expect(() => graph.addNode(n.text({ opacity: node(foreign, "opacity") }))).toThrow(
      "is not a node of this composition",
    );
  });

  test("keeps node references in negated conditions and engine-named helpers", () => {
    const title = n.text({ content: "Title" });
    const graph = new Composition();
    graph.addNode(n.text({ opacity: e.when(e.text_width(title).gt(100).not(), 1, 0) }));
    expect(graph.toJSON().nodes[1]?.params).toMatchObject({
      opacity: expect.stringContaining("(!(text_width(node(0)) > 100))"),
    });
  });

  test("adds a node value read only by an expression once, before its readers", () => {
    const title = n.text({ content: "Lumen", font_size: 96 });
    const subtitle = n.text({ font_size: title.props.font_size.mul(0.5) });
    const caption = n.text({
      font_size: title.props.font_size.div(4),
      position: title.props.position,
    });
    const composition = new Composition();
    composition.addNode(subtitle);
    composition.addNode(caption);

    const { connections, nodes } = composition.toJSON();
    expect(connections).toEqual([]);
    expect(nodes).toEqual([
      { id: 0, type: "text", params: { content: "Lumen", font_size: 96 } },
      { id: 1, type: "text", params: { font_size: "=(node(0, 'font_size') * 0.5)" } },
      {
        id: 2,
        type: "text",
        params: { font_size: "=(node(0, 'font_size') / 4)", position: "=node(0, 'position')" },
      },
    ]);
  });

  test("reads a value added earlier, and a node addNode returned, by their ids", () => {
    const composition = new Composition();
    const title = n.text({ font_size: 96 });
    composition.addNode({ type: "background" });
    composition.addNode(title);
    const handle = composition.addNode(n.text({ opacity: 0.5 }));
    const reader = composition.addNode(
      n.text({ font_size: title.props.font_size, opacity: handle.props.opacity.oneMinus() }),
    );

    expect(composition.toJSON().nodes.at(-1)).toEqual({
      id: reader.id,
      type: "text",
      params: { font_size: "=node(1, 'font_size')", opacity: "=(1 - node(2, 'opacity'))" },
    });
    expect(String(handle.props.opacity)).toBe("=node(2, 'opacity')");
  });

  test("measures a text node with textWidth and textHeight", () => {
    const title = n.text({ content: "Lumen", font_size: 96 });
    const composition = new Composition();
    const outline = composition.addNode(n.text_2d({ content: "Sale" }));
    const box = composition.addNode(
      n.shape_2d({
        width: textWidth(title).add(40),
        height: textHeight(outline),
        position: expr`vec2(${textWidth(outline)}, 0)`,
      }),
    );

    expect(composition.toJSON().nodes.find((node) => node.id === box.id)?.params).toEqual({
      width: "=(text_width(node(1)) + 40)",
      height: "=text_height(node(0))",
      position: "=vec2(text_width(node(0)), 0)",
    });
    expect(() => textWidth(n.blur({ source: title }) as never)).toThrow(
      "`textWidth` measures a `text` or `text_2d` node, not a `blur`.",
    );
    expect(() => (textWidth as (...args: unknown[]) => unknown)(title, 64)).toThrow(
      "takes no other arguments",
    );
  });

  test("keeps bare ids, precedence and raw expressions as written", () => {
    const title = n.text();
    const composition = new Composition();
    const reader = composition.addNode(
      n.text({
        font_size: node<number>(7, "font_size").add(title.props.font_size).add(1).mul(2),
        opacity: expr`clamp(${title.props.opacity} - 0.5, 0, 1)`,
        rotation: expr("node(3, 'rotation') + frame"),
      }),
    );

    expect(composition.toJSON().nodes.find((node) => node.id === reader.id)?.params).toEqual({
      font_size: "=((node(7, 'font_size') + node(0, 'font_size') + 1) * 2)",
      opacity: "=clamp(node(0, 'opacity') - 0.5, 0, 1)",
      rotation: "=node(3, 'rotation') + frame",
    });
  });

  test("writes a node addNode returned by its id outside a composition, but not a node value", () => {
    const handle = new Composition().addNode(n.text());
    const scale = fn("scaled(by)", (by: Num) => node<number>(handle, "font_size").mul(by));

    expect(scale.body).toBe("(node(0, 'font_size') * by)");
    expect(() => String(n.text().props.font_size)).toThrow(
      "reads a `text` node value, which has no id until a composition adds it",
    );
  });

  test("rejects a node of another composition, even where the ids match", () => {
    const foreign = new Composition().addNode(n.text({ font_size: 40 }));
    const composition = new Composition();
    composition.addNode(n.text());
    const before = JSON.stringify(composition);
    const title = n.text();

    expect(foreign.id).toBe(0);
    expect(() =>
      composition.addNode(
        n.text({ font_size: title.props.font_size, opacity: foreign.props.opacity }),
      ),
    ).toThrow("is not a node of this composition");
    expect(() =>
      composition.addAudio({
        source: "music",
        start_seconds: 0,
        duration_seconds: 1,
        gain: foreign.props.opacity,
      }),
    ).toThrow("is not a node of this composition");
    expect(JSON.stringify(composition)).toBe(before);
    expect(composition.addNode(n.text({ font_size: title.props.font_size })).id).toBe(2);
    expect(composition.toJSON().nodes.map((node) => node.id)).toEqual([0, 1, 2]);
  });

  test("adds nothing for a failed node whose expressions read new values", () => {
    const composition = new Composition();
    composition.addNode({ id: 3, type: "background" });
    const before = JSON.stringify(composition);
    const title = n.text();

    expect(() =>
      composition.addNode({ ...n.text({ font_size: title.props.font_size }), id: 3 }),
    ).toThrow("Node `3` already exists.");
    expect(JSON.stringify(composition)).toBe(before);
    expect(composition.addNode(n.text({ opacity: title.props.opacity })).id).toBe(1);
  });

  test("leaves props out of spread copies and JSON", () => {
    const title = n.text({ font_size: 96 });
    const copy = { ...title };

    expect("props" in copy).toBe(false);
    expect(JSON.parse(JSON.stringify(title))).toEqual({ type: "text", params: { font_size: 96 } });
    expect(title.props).toBe(title.props);
    expect(Object.keys(n.text().props)).not.toContain("color");
  });

  test("adds a chain of expression reads thousands of nodes deep", () => {
    let previous = n.text({ font_size: frame });
    for (let index = 0; index < 5_000; index += 1) {
      previous = n.text({ font_size: previous.props.font_size.add(1) });
    }
    const composition = new Composition();
    composition.addNode(previous);
    expect(composition.toJSON().nodes).toHaveLength(5_001);
  });

  test("rejects a value that reads itself through an expression", () => {
    const blur: { type: "blur"; params: { radius?: unknown }; inputs: { source?: unknown } } = {
      type: "blur",
      params: {},
      inputs: {},
    };
    const text = n.text({ font_size: node(blur as NodeInput<"blur">, "radius") });
    blur.inputs.source = text;

    expect(() => new Composition().addNode(blur as NodeInput<"blur">)).toThrow(
      "reads itself through its inputs or expressions",
    );
  });
});
