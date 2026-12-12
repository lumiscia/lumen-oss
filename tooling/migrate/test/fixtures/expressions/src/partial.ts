import { cos, expressions as e } from "@lumiscia/lumen-shared";

export const x = e.clamp(e.time, 0, 1);
export const y = cos(e.time);
export { cos };
