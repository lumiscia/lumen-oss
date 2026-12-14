import { composition, defineAssets, nodes as n } from "@lumiscia/lumen-shared";
import type { Lumen } from "../src/client.js";

// Type-checked by tsconfig.test.json without making requests.
declare const lumen: Lumen;
const declared = defineAssets({ interview: "video", logo: "image", serif: "font" });
const film = composition({ assets: declared, root: n.media_in({ source: declared.interview }) });
const binding = { media: "m_1" };

lumen.render(film, { assets: { interview: binding, logo: binding } });
lumen.render(film, { assets: { interview: binding, logo: binding, serif: binding } });
lumen.check(film, { assets: { logo: binding }, media: { interview: "https://x/a.mp4" } });
lumen.check(film, { media: { interview: "https://x/a.mp4", logo: "https://x/b.png" } });
// @ts-expect-error `logo` is unbound
lumen.render(film, { assets: { interview: binding } });
// @ts-expect-error `closing` isn't declared
lumen.render(film, { assets: { interview: binding, logo: binding, closing: binding } });
// @ts-expect-error a declared composition needs its bindings
lumen.check(film);
// A composition that declares nothing takes no names; plain JSON takes any or none.
const loose = composition({ root: n.text() });
lumen.render(loose);
// @ts-expect-error nothing is declared
lumen.render(loose, { assets: { anything: binding } });
lumen.check(loose.toJSON(), { assets: { anything: binding } });
