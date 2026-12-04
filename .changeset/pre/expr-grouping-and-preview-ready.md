---
"@lumiscia/lumen-shared": patch
"@lumiscia/lumen-preview": patch
---

`new Expr("frame + 1").mul(2)` is `(frame + 1) * 2`: an expression made with the `Expr` constructor is bracketed when it is an operand, as one made with `expr` is. A preview session's awaited `seek()` settles when a subscriber disposes the session during it. `whenReady()` resolves with the retry's outcome when `onError` starts another load, and waits for the replacement worker's first frame after `attach()` is called again.
