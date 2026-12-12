import { lerp } from "@lumiscia/lumen-shared";

export const values = [1, 2].map((e) => lerp(e, 1, 0.5));
