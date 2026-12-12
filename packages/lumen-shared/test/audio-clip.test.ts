import { describe, expect, it } from "vitest";
import {
  audioClip,
  composition,
  defineAssets,
  expressions as e,
  nodes as n,
} from "../src/index.js";

describe("audio clip timing", () => {
  it("uses the same sample-rounded seconds in the mixer and in frame expressions", () => {
    const line = audioClip({
      source: "dialogue",
      start_seconds: 0.5000001,
      duration_seconds: 2.25,
      range_start_seconds: 1,
      speed: 1.25,
    });
    const film = composition({
      timeline: { fps: 24, duration_frames: line.end_frame.add(e.sec(1)) },
      audio: [line],
      root: n.time_remap({ frame: line.source_frame, source: n.media_in({ source: "shot" }) }),
    }).toJSON();

    expect(film.timeline.duration_frames).toBe("=(0.5s + 2.25s + 1s)");
    expect(film.audio?.clips[0]).toEqual({
      id: "main-clip-1",
      source: "dialogue",
      track_id: "main",
      start_seconds: 0.5,
      duration_seconds: 2.25,
      range_start_seconds: 1,
      speed: 1.25,
    });
    expect(film.nodes.find((node) => node.type === "time_remap")?.params).toEqual({
      frame: line.source_frame.toString(),
    });
    expect(line.active.toString()).toBe("=((frame >= 0.5s) && (frame < (0.5s + 2.25s)))");
    expect(line.progress.toString()).toBe("=clamp(((frame - 0.5s) / 2.25s), 0, 1)");
    expect(line.source_seconds.toString()).toBe("=((clamp((time - 0.5), 0, 2.25) * 1.25) + 1)");
  });

  it("plays a looped range to its duration and a plain range to its end", () => {
    const loop = audioClip({
      source: "bed",
      duration_seconds: 10,
      range_start_seconds: 2,
      range_end_seconds: 3.5,
      on_end: "loop",
    });
    expect(loop.source_seconds.toString()).toBe("=(mod((clamp((time - 0), 0, 10) * 1), 1.5) + 2)");
    const once = audioClip({
      source: "bed",
      range_start_seconds: 2,
      range_end_seconds: 3.5,
      speed: 2,
    });
    expect(once.duration_seconds).toBe(0.75);
    expect(once.source_seconds.toString()).toBe(
      "=(min((clamp((time - 0), 0, 0.75) * 2), 1.5) + 2)",
    );
  });

  it("leaves metadata reads open for the engine and quotes names", () => {
    const assets = defineAssets({ "director's cut": "video", music: "audio", logo: "image" });
    const video = assets["director's cut"];
    const dialogue = audioClip({
      source: video,
      start_seconds: 2,
      range_start_seconds: 1,
      speed: 2,
    });
    const film = composition({
      timeline: { duration_frames: e.max(dialogue.end_frame, assets.music.duration_frames) },
      root: n.media_in({ source: video }),
      audio: [dialogue],
    }).toJSON();
    expect(film.timeline.duration_frames).toContain("media_duration('music')");
    const clip = film.audio?.clips[0];
    expect(clip !== undefined && "source" in clip && clip.duration_seconds).toBe(
      "=((media_duration('director\\'s cut') - 1) / 2)",
    );
    expect(clip !== undefined && "source" in clip && clip.source).toBe("director's cut");
    expect(JSON.stringify(video)).toBe(
      JSON.stringify({ type: "asset", name: "director's cut", kind: "video" }),
    );
    // @ts-expect-error static images have no duration
    void assets.logo.duration_frames;
    // @ts-expect-error audio has no picture dimensions
    void assets.music.width;
  });

  it("checks ranges before emitting unusable expressions", () => {
    expect(() => audioClip({ source: "a", speed: 0 })).toThrow(/speed/);
    expect(() => audioClip({ source: "a", range_end_seconds: 0.000001 })).toThrow(/range_end/);
    expect(() => audioClip({ source: "a", duration_seconds: 10, on_end: "loop" })).toThrow(
      /range_end_seconds/,
    );
    expect(() => audioClip({ source: "a", duration_seconds: 0.000001 })).toThrow(/one sample/);
  });
});
