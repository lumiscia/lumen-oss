import type { LumenPreviewBindings } from "../runtime.js";

import initPreview, * as previewBindings from "../../wasm/lumen_wasm.js";

export { initSync, LumenPreviewController } from "../../wasm/lumen_wasm.js";
export type { InitInput, InitOutput, SyncInitInput } from "../../wasm/lumen_wasm.js";

/** For pages that host the wasm themselves. */
export interface LumenBrowserBindingsOptions {
  previewWasmUrl?: string | URL;
}

/** Loads the wasm on this thread, to parse compositions and answer timeline questions. */
export async function loadLumenBindings(
  options: LumenBrowserBindingsOptions = {},
): Promise<LumenPreviewBindings> {
  ready ??= install(
    options.previewWasmUrl ?? new URL("../../wasm/lumen_wasm_bg.wasm", import.meta.url),
  ).catch((error: unknown) => {
    ready = null;
    throw error;
  });
  await ready;
  return previewBindings;
}

let ready: Promise<void> | null = null;

async function install(wasmUrl: string | URL): Promise<void> {
  const response = await fetch(wasmUrl);
  if (!response.ok) {
    throw new Error(`could not fetch the Lumen wasm from ${wasmUrl}: ${response.status}`);
  }
  await initPreview({ module_or_path: response });
}
