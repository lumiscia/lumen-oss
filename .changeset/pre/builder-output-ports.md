---
"@lumiscia/lumen-preview": patch
---

A graph built in Rust whose input reads an output its source node doesn't have now fails validation with `connection.invalid_from_port`, as a JSON connection naming that output does, instead of drawing the node's default output.
