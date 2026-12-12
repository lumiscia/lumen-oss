import type { LumenPreviewComposition } from "@lumiscia/lumen-preview";
import { createLumenPreview } from "@lumiscia/lumen-preview/preview";

import { Player } from "../src/index.js";

type LumenComposition = Extract<LumenPreviewComposition, { readonly nodes: unknown }>;
type Ref<Name extends string, Kind extends string = "image"> = {
  readonly type: "asset";
  readonly name: Name;
  readonly kind: Kind;
};

declare const film: {
  toJSON(): LumenComposition;
  readonly assets: { readonly logo: Ref<"logo">; readonly badge: Ref<"badge"> };
};
declare const titled: {
  toJSON(): LumenComposition;
  readonly assets: { readonly logo: Ref<"logo">; readonly serif: Ref<"serif", "font"> };
};
declare const bare: { toJSON(): LumenComposition; readonly assets: {} };
declare const json: LumenComposition;
const preview = createLumenPreview();

void [
  <Player preview={preview} composition={film} assets={{ logo: "logo.png", badge: "badge.png" }} />,
  <Player preview={preview} composition={json} assets={{ anything: "a.png" }} />,
  <Player preview={preview} />,
  <Player preview={preview} composition={bare} />,
  // @ts-expect-error a composition that declares no assets binds none
  <Player preview={preview} composition={bare} assets={{ typo: "/other.png" }} />,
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
  // @ts-expect-error the browser has no fonts of its own to look a declared font up in
  <Player preview={preview} composition={titled} assets={{ logo: "logo.png" }} />,
  <Player
    preview={preview}
    composition={titled}
    assets={{ logo: { source: "logo.png" }, serif: new Uint8Array([1]) }}
  />,
  <Player
    preview={preview}
    composition={film}
    // @ts-expect-error the declaration gives the kind
    assets={{ logo: { kind: "image", source: "logo.png" }, badge: "badge.png" }}
  />,
  // @ts-expect-error `assets` binds every file
  <Player preview={preview} composition={json} media={{ logo: "logo.png" }} />,
  // @ts-expect-error `assets` binds every file
  <Player preview={preview} composition={json} fonts={{ Inter: "inter.ttf" }} />,
];
