import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { basename } from "node:path";
import { fileURLToPath } from "node:url";

import { runtime } from "@lumiscia/lumen-preview/urls";
import { runtime2d } from "@lumiscia/lumen-preview/urls-2d";

for (const manifest of [runtime, runtime2d]) {
  for (const { file, url } of Object.values(manifest)) {
    const path = fileURLToPath(url);
    assert.equal(basename(path), file, `${url} is not named ${file}`);
    assert.ok(existsSync(path), `${url} is missing`);
  }
}

console.log("every file the runtime manifests name exists");
