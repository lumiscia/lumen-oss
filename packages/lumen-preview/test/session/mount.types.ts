import {
  createLumenPreview,
  mountPreview,
  type LumenPreviewComposition,
  type LumenRuntime,
} from "../../src/index.js";

type LumenComposition = Extract<LumenPreviewComposition, { readonly nodes: unknown }>;
type Ref<Name extends string> = {
  readonly type: "asset";
  readonly name: Name;
  readonly kind: "image";
};

declare const film: { toJSON(): LumenComposition; readonly assets: { readonly logo: Ref<"logo"> } };
declare const bare: { toJSON(): LumenComposition; readonly assets: {} };
declare const host: HTMLElement;
declare const runtime: LumenRuntime;
const preview = createLumenPreview();

mountPreview(host, { preview, runtime, composition: film, assets: { logo: "logo.png" } });
mountPreview(host, { preview, runtime, composition: bare, assets: {} });
mountPreview(host, { preview, runtime, composition: bare });
// @ts-expect-error a composition that declares no assets binds none
mountPreview(host, { preview, runtime, composition: bare, assets: { typo: "/other.png" } });
