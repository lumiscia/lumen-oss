import { createLumenPreviewWorkerHost } from "../worker-host.js";

import initPreview, * as previewBindings from "../../wasm/lumen_wasm_2d.js";

createLumenPreviewWorkerHost({ initPreview, previewBindings });
