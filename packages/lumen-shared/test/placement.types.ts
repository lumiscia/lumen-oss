import { expectTypeOf } from "vitest";
import {
  audioClip,
  Composition,
  defineComposition,
  nodes as n,
  sec,
  type CompositionAudioOptions,
  type Expr,
  type Placement,
  type PlaceOptions,
  type PlayTiming,
} from "../src/index.js";

const hit = defineComposition({ name: "hit", root: n.background() });
const film = new Composition({ compositions: [hit] });
const open = hit.place();
film.addAudio(open.audio);
expectTypeOf(open).toExtend<PlayTiming<undefined>>();
expectTypeOf(hit.place({ duration_frames: -1 })).toExtend<PlayTiming<undefined>>();
expectTypeOf(hit.place({ reverse: true }).audio).toBeUndefined();
expectTypeOf(hit.place({ on_end: "ping_pong" }).audio).toBeUndefined();

declare const forward: "hide" | "hold" | "loop";
declare const length: 12 | 24;
const timed = hit.place({ reverse: false, on_end: forward, duration_frames: length });
film.addAudio(timed.audio);
expectTypeOf(timed).toExtend<PlayTiming>();
expectTypeOf(hit.place({ duration_frames: sec(2) })).toExtend<PlayTiming>();
expectTypeOf(hit.place({ duration_frames: "=fps" })).toExtend<PlayTiming>();
expectTypeOf(audioClip({ source: "hit" })).toExtend<PlayTiming>();

declare const reverse: boolean;
declare const duration_frames: number;
const dynamic = hit.place({ reverse, duration_frames });
// @ts-expect-error reverse playback may leave audio undefined
film.addAudio(dynamic.audio);
if (dynamic.audio) film.addAudio(dynamic.audio);
if (dynamic.end_frame !== undefined) dynamic.progress.mul(2);
expectTypeOf(dynamic.end_frame).toEqualTypeOf<Expr<number> | undefined>();
expectTypeOf(dynamic.duration_frames).toEqualTypeOf<Expr<number> | undefined>();
expectTypeOf(dynamic.progress).toEqualTypeOf<Expr<number> | undefined>();

declare const on_end: "ping_pong" | "loop";
declare const duration: -1 | 24;
const mixed = hit.place({ on_end, duration_frames: duration });
expectTypeOf(mixed.audio).toEqualTypeOf<CompositionAudioOptions | undefined>();
expectTypeOf(mixed.progress).toEqualTypeOf<Expr<number> | undefined>();
declare const playback: { reverse: true } | { on_end: "ping_pong" };
expectTypeOf(hit.place(playback).audio).toBeUndefined();
declare const maybeTimed: { duration_frames: 30 } | undefined;
expectTypeOf(hit.place(maybeTimed).progress).toEqualTypeOf<Expr<number> | undefined>();
declare const options: PlaceOptions<typeof hit.props>;
expectTypeOf(hit.place(options).audio).toEqualTypeOf<CompositionAudioOptions | undefined>();
expectTypeOf(hit.place(options).progress).toEqualTypeOf<Expr<number> | undefined>();

interface Tagged extends Placement {
  tag: string;
}
const place: (options?: PlaceOptions<typeof hit.props>) => Placement = hit.place;
const placements: Placement[] = [{ start_frame: 0 }].map(hit.place);
expectTypeOf({ ...place(), tag: "a" }).toExtend<Tagged>();
expectTypeOf(placements).toEqualTypeOf<Placement[]>();

const scene = defineComposition({ name: "scene", root: n.shape_3d() });
n.render_3d({ scene: scene.place({ reverse: true }).visual });
// @ts-expect-error a placed scene still needs rendering
n.opacity({ source: scene.place().visual });
