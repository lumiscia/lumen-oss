import {
  expr,
  fn,
  hex,
  keyframes,
  literal,
  moves,
  ms,
  node,
  num,
  sampledKeys,
  sec,
  textHeight,
  textWidth,
  when,
} from "./expression.js";
import { engineExpressions } from "./generated/engine-expressions.js";
import { prop } from "./template.js";

/**
 * Expression builders by the engine's names, as `e.text_width(title)`, `e.out_expo(t)` or
 * `e.instance_count`, beside the helpers the engine has no builtin for, such as `e.when`.
 * `e.prop` is the template `prop`.
 */
export const expressions = {
  ...engineExpressions,
  text_width: textWidth,
  text_height: textHeight,
  prop,
  when,
  node,
  expr,
  fn,
  hex,
  keyframes,
  literal,
  moves,
  ms,
  num,
  sec,
  sampled_keys: sampledKeys,
} as const;
