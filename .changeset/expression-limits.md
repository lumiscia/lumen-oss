---
"@lumiscia/lumen-preview": minor
---

A long run of one operator in an expression, like `a + b + c + …` or the bracketed `((a + b) + c) + …` that the TypeScript builder writes, no longer fails with "expands deeper than 64 levels": a run of eight or more of one operator counts as one level however long it is, so `moves()` with 62 or more steps works. A shorter run counts a level for each operator, as before. Real nesting keeps its limits. An `instance_2d` or `instance_3d` count that evaluates to infinity now clamps to the most copies, and one that evaluates to minus infinity to none, as the docs say, instead of failing. Every parse error, including an unknown variable or function and a stray `&`, `|` or `=`, now names the byte it is at, and in a long expression the error quotes the part around that byte instead of the whole source. For Rust users of `lumen-engine`, `ExprNode` has a new `Chain` variant.
