import { readFile } from "node:fs/promises";

import { Lumen, assetSource, type RenderOptions } from "@lumiscia/lumen-sdk";
import { composition, nodes } from "@lumiscia/lumen-shared";
import type { NodeValue, Size } from "@lumiscia/lumen-shared";

export { LumenError } from "@lumiscia/lumen-sdk";
export { defineAssets } from "@lumiscia/lumen-shared";

const lumen = new Lumen({ apiKey: "key" });
const upload = await lumen.uploadMedia({ body: await readFile("clip.mp4"), fileName: "clip.mp4" });

const size: Size = { width: 1280, height: 720 };
const root = composition(size);
root.add(nodes.mediaIn({ source: assetSource(upload) }));
export const logo = `asset:${upload.id}`;

export const options: RenderOptions = {};
export type Value = NodeValue;
export const render = () => lumen.render(root);
