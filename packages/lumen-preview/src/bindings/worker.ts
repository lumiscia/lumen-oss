import { createLumenPreviewWorkerHost } from "../worker-host.js";

import initPreview, * as previewBindings from "../../wasm/lumen_wasm.js";

createLumenPreviewWorkerHost({ initPreview, previewBindings });
