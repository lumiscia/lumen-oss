import { describe, expect, it } from "vitest";
import {
  audioClip,
  composition,
  defineAssets,
  expressions as e,
  nodes as n,
} from "../src/index.js";

describe("audio placement timing", () => {
  it("uses the same rounded times in the mixer and in frame expressions", () => {
    const line = audioClip({
      source: "dialogue",
      startSeconds: 0.1254,
      durationSeconds: 2.0003,
      offsetSeconds: 1,
      speed: 1.25,
    });
    const film = composition({
      timeline: { fps: 24, duration_frames: line.end.add(e.sec(1)) },
      audio: [line],
      root: n.time_remap({ frame: line.sourceFrame, source: n.media_in({ source: "shot" }) }),
    }).toJSON();

    expect(film.timeline.duration_frames).toBe("=(125ms + 2000ms + 1s)");
    expect(film.audio?.clips[0]).toMatchObject({
      start_ms: 125,
      duration_ms: 2000,
      source_start_ms: 1000,
      speed: 1.25,
    });
    expect(film.nodes.find((node) => node.type === "time_remap")?.params).toEqual({
      frame: line.sourceFrame.toString(),
    });
    expect(line.active.toString()).toBe("=((frame >= 125ms) && (frame < (125ms + 2000ms)))");
    expect(line.progress.toString()).toBe("=clamp(((frame - 125ms) / 2000ms), 0, 1)");
  });

  it("leaves metadata reads open for the engine and quotes names", () => {
    const assets = defineAssets({ "director's cut": "video", music: "audio", logo: "image" });
    const video = assets["director's cut"];
    const dialogue = audioClip({ source: video, startSeconds: 2, offsetSeconds: 1, speed: 2 });
    const film = composition({
      timeline: { duration_frames: e.max(dialogue.end, assets.music.duration_frames) },
      root: n.media_in({ source: video }),
      audio: [dialogue],
    }).toJSON();
    expect(film.timeline.duration_frames).toContain("media_duration('music')");
    expect(film.audio?.clips[0]?.duration_ms).toContain("media_duration('director\\'s cut')");
    expect(film.audio?.clips[0]?.source_id).toBe("director's cut");
    expect(JSON.stringify(video)).toBe(
      JSON.stringify({ type: "asset", name: "director's cut", kind: "video" }),
    );
    // @ts-expect-error static images have no duration
    void assets.logo.duration_frames;
    // @ts-expect-error audio has no picture dimensions
    void assets.music.width;
  });

  it("checks placement ranges before emitting unusable expressions", () => {
    expect(() => audioClip({ source: "a", speed: 0 })).toThrow(/speed/);
    expect(() => audioClip({ source: "a", loopSeconds: 0.0001 })).toThrow(/loop/);
    expect(() => audioClip({ source: "a", durationSeconds: 0 })).toThrow(/clip/);
  });
});
