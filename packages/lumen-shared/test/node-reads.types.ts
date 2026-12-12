import type { Color, Vec2 } from "@lumiscia/lumen-types";

import { Composition } from "../src/composition.js";
import { textHeight, textWidth, type Expr, type Vec3Value } from "../src/expression.js";
import { nodes as n } from "../src/nodes.js";

type Is<T, U> = [T] extends [U] ? ([U] extends [T] ? true : false) : false;
const is = <T extends true>(): T | undefined => undefined;

const title = n.text({ content: "Lumen", font_size: 96 });
const handle = new Composition().addNode(n.text_2d({ content: "Sale" }));

is<Is<typeof title.props.font_size, Expr<number>>>();
is<Is<typeof title.props.position, Expr<Vec2>>>();
is<Is<typeof title.props.font_family, Expr<string>>>();
is<Is<typeof title.props.paint_supersample, Expr<boolean>>>();
is<Is<typeof handle.props.font_size, Expr<number>>>();
const light = n.light_3d();
const camera = n.camera_3d();
is<Is<typeof light.props.color, Expr<Color>>>();
is<Is<typeof camera.props.position, Expr<Vec3Value>>>();

n.text({ font_size: title.props.font_size.mul(0.5), position: handle.props.position });
textWidth(title).add(textHeight(handle));
textWidth("Sale", 64);

// A paint, text content and an enum read as no value, nothing in plain spans and an index.
// @ts-expect-error
void title.props.color;
// @ts-expect-error
void title.props.content;
// @ts-expect-error
void title.props.alignment_horizontal;
// @ts-expect-error a number param doesn't take a vec2 read
n.text({ font_size: title.props.position });
// @ts-expect-error only text and text_2d nodes are measured
textWidth(n.blur({ source: title }));
// @ts-expect-error a measured node takes no other arguments
textWidth(title, 64);
