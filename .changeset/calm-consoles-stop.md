---
"@lumiscia/lumen-preview": patch
---

On Windows, `Ctrl-C` or `Ctrl-Break` during `lumen render` stops the render before its next frame and removes the temporary output file, as SIGINT and SIGTERM do on Linux and macOS.
