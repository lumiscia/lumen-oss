import { clamp, cos, expressions as e } from "@lumiscia/lumen-shared";

export const x = clamp(e.time, 0, 1);
export const y = cos(e.time);
export { cos };
