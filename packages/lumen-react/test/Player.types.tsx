import type { LumenPreviewComposition } from "@lumiscia/lumen-preview";
import { createLumenPreview } from "@lumiscia/lumen-preview/preview";

import { Player } from "../src/index.js";

type LumenComposition = Extract<LumenPreviewComposition, { readonly nodes: unknown }>;
type Ref<Name extends string> = {
  readonly type: "asset";
  readonly name: Name;
  readonly kind: "image";
};

declare const film: {
  toJSON(): LumenComposition;
  readonly assets: { readonly logo: Ref<"logo">; readonly badge: Ref<"badge"> };
};
declare const json: LumenComposition;
const preview = createLumenPreview();

void [
  <Player preview={preview} composition={film} assets={{ logo: "logo.png", badge: "badge.png" }} />,
  <Player preview={preview} composition={json} assets={{ anything: "a.png" }} />,
  <Player preview={preview} />,
  // @ts-expect-error `badge` is unbound
  <Player preview={preview} composition={film} assets={{ logo: "logo.png" }} />,
  <Player
    preview={preview}
    composition={film}
    // @ts-expect-error `closing` isn't declared
    assets={{ logo: "logo.png", badge: "badge.png", closing: "c.png" }}
  />,
  // @ts-expect-error a declared composition needs its assets
  <Player preview={preview} composition={film} />,
];
