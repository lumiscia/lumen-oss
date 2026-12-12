import clipUrl from "../../assets/clip.mp4?url";
import robotoUrl from "../../../crates/text/assets/roboto/Roboto-Regular.ttf?url";
// The glTF sample fox, CC BY 4.0: its credits are in Fox.README.md beside it.
import foxUrl from "../../../crates/engine/tests/fixtures/Fox.glb?url";
import { CLIP, FOX, SANS } from "./theme.js";

/** The files of each composition's declared assets, by name. */
export const helloAssets = { [CLIP]: clipUrl, [SANS]: robotoUrl };
export const sceneAssets = { [CLIP]: clipUrl, [FOX]: foxUrl };
