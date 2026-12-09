---
"@lumiscia/lumen-preview": minor
---

A long run of one operator in an expression, like `a + b + c + …` or the bracketed `((a + b) + c) + …` that the TypeScript builder writes, no longer fails with "expands deeper than 64 levels": it counts as one level however long it is, so `moves()` with 62 or more steps works. Real nesting keeps its limits. An `instance_2d` or `instance_3d` count that evaluates to infinity now clamps to the most copies, and one that evaluates to minus infinity to none, as the docs say, instead of failing. A parse error in a long expression quotes the part around where it failed instead of the whole source. For Rust users of `lumen-engine`, `ExprNode` has a new `Chain` variant.
