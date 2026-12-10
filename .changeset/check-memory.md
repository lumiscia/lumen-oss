---
"@lumiscia/lumen-preview": minor
---

Loading a composition takes far less memory: each node now costs what its own kind needs instead of the largest kind's size, so a 2 MiB composition that took 1.2 to 1.5 GB to check now takes about 100 to 220 MB. `lumen-server` runs at most `--max-concurrent-renders` checks of `POST /renders/check` at once, apart from renders, and at most `--max-queued-renders` more wait for one to end; a check past that is refused with `503` and `render_queue_full` before its body is read. For Rust users of the `lumen-engine` crate, a `NodeKind` variant now holds its payload boxed, so build one with `NodeKind::from(background)` rather than `NodeKind::Background(background)`, and `Deferred::Expr` holds a boxed expression.
