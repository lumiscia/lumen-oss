import type { LumenPreviewComposition } from "@lumiscia/lumen-preview";

import type { LumenPreviewContext } from "../src/lib/preview.svelte.js";
import type { PlayerProps } from "../src/lib/types.js";

type LumenComposition = Extract<LumenPreviewComposition, { readonly nodes: unknown }>;
type Ref<Name extends string> = {
  readonly type: "asset";
  readonly name: Name;
  readonly kind: "image";
};
type Film = { toJSON(): LumenComposition; readonly assets: { readonly logo: Ref<"logo"> } };

declare const film: Film;
declare const preview: LumenPreviewContext;

const bound: PlayerProps<Film> = { preview, composition: film, assets: { logo: "logo.png" } };
const loose: PlayerProps = { preview, assets: { anything: "a.png" } };
// @ts-expect-error `logo` is unbound
const unbound: PlayerProps<Film> = { preview, composition: film, assets: {} };
// @ts-expect-error a declared composition needs its assets
const missing: PlayerProps<Film> = { preview, composition: film };
void [bound, loose, unbound, missing];
