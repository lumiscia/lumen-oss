import type { LumenPreviewComposition } from "@lumiscia/lumen-preview";

import type { LumenPreviewContext } from "../src/lib/preview.svelte.js";
import type { PlayerProps } from "../src/lib/types.js";

type LumenComposition = Extract<LumenPreviewComposition, { readonly nodes: unknown }>;
type Ref<Name extends string, Kind extends string = "image"> = {
  readonly type: "asset";
  readonly name: Name;
  readonly kind: Kind;
};
type Film = { toJSON(): LumenComposition; readonly assets: { readonly logo: Ref<"logo"> } };
type Titled = {
  toJSON(): LumenComposition;
  readonly assets: { readonly logo: Ref<"logo">; readonly serif: Ref<"serif", "font"> };
};

declare const film: Film;
declare const titled: Titled;
declare const preview: LumenPreviewContext;

const bound: PlayerProps<Film> = { preview, composition: film, assets: { logo: "logo.png" } };
const loose: PlayerProps = { preview, assets: { anything: "a.png" } };
// @ts-expect-error `logo` is unbound
const unbound: PlayerProps<Film> = { preview, composition: film, assets: {} };
// @ts-expect-error a declared composition needs its assets
const missing: PlayerProps<Film> = { preview, composition: film };
const unboundFont: PlayerProps<Titled> = {
  preview,
  composition: titled,
  // @ts-expect-error the browser has no fonts of its own to look a declared font up in
  assets: { logo: "logo.png" },
};
const boundFont: PlayerProps<Titled> = {
  preview,
  composition: titled,
  assets: { logo: "logo.png", serif: "serif.ttf" },
};
const removed: PlayerProps = {
  preview,
  // @ts-expect-error `assets` binds every file
  media: { logo: "logo.png" },
};
void [bound, loose, unbound, missing, unboundFont, boundFont, removed];
