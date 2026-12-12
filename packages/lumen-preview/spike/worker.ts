import { ALL_FORMATS, BufferSource, EncodedPacketSink, Input, VideoSampleSink } from "mediabunny";
import init, { Index, Planes } from "./generated/browser.js";
import { audio, movieBox, video, videoConfig, seekWebm, decodeWindow } from "./decode.js";
import { compare } from "./gpu.js";

async function median(run: () => unknown, samples = 7, repeats = 1) {
  await run();
  const times = [];
  for (let i = 0; i < samples; i++) {
    const start = performance.now();
    for (let j = 0; j < repeats; j++) await run();
    times.push((performance.now() - start) / repeats);
  }
  return +times.sort((a, b) => a - b)[Math.floor(samples / 2)]!.toFixed(4);
}

async function baseline(file: Uint8Array<ArrayBuffer>, decode: boolean) {
  const input = new Input({ source: new BufferSource(file), formats: ALL_FORMATS });
  try {
    const track = await input.getPrimaryVideoTrack();
    if (!track) throw Error("No video track");
    if (!decode) {
      const key = await new EncodedPacketSink(track).getKeyPacket(
        (await track.computeDuration()) / 2,
      );
      if (!key) throw Error("No keyframe");
      return;
    }
    let count = 0;
    for await (const sample of new VideoSampleSink(track).samples()) {
      count++;
      sample.close();
    }
    if (!count) throw Error("No frames");
    return count;
  } finally {
    input.dispose();
  }
}

async function attempt(run: () => Promise<unknown>) {
  try {
    return await run();
  } catch (error) {
    return String(error);
  }
}

async function compareSeeks(file: Uint8Array<ArrayBuffer>, index: Index) {
  const frame = Math.floor(index.frames() / 2);
  const midpoint = () => seekWebm(file.length, (start, end) => file.subarray(start, end), frame);
  const { indexBytes, bytes } = midpoint();
  const openSeek = await median(midpoint, 7, 100);
  // Compare the cost of one full Blob read with five partial reads.
  const blob = new Blob([file]);
  const reader = new FileReaderSync();
  const read = (start: number, end: number) =>
    new Uint8Array(reader.readAsArrayBuffer(blob.slice(start, end)));
  const fullBlobMs = await median(() => {
    const full = Index.fromWebM(read(0, blob.size));
    try {
      full.seek(frame);
    } finally {
      full.free();
    }
  });
  const cuedBlobMs = await median(() => seekWebm(blob.size, read, frame), 7, 5);
  const readAheadMs = await median(() => seekWebm(blob.size, read, frame, true), 7, 5);
  const target = frame + 17;
  const window = seekWebm(blob.size, read, target, true);
  const { count, pts } = await decodeWindow(window);
  const [key, last] = index.seek(target);
  if (count !== last! - key! + 1 || pts !== index.batch(false, last!, 1)[2])
    throw Error("Cued seek disagrees with full index");
  return {
    indexBytes,
    bytes,
    openSeek,
    fullBlobMs,
    cuedBlobMs,
    readAheadMs,
    readAheadBytes: window.bytes,
    reads: window.reads,
    target,
    count,
    pts,
  };
}

async function bench(name: string, memory: WebAssembly.Memory, device?: GPUDevice) {
  const response = await fetch(name);
  if (!response.ok) throw Error("Missing fixture " + name);
  const file = new Uint8Array(await response.arrayBuffer());
  const mp4 = name.endsWith(".mp4");
  const open = () => (mp4 ? Index.fromMovieBox(movieBox(file), file.length) : Index.fromWebM(file));
  const index = open();
  const report: Record<string, unknown> = {
    name,
    bytes: file.length,
    wasmInputBytes: mp4 ? movieBox(file).length : file.length,
    size: [index.width(), index.height()],
    codec: index.codec(false),
    frames: index.frames(),
    fps: +index.fps().toFixed(4),
    packets: index.count(false),
  };
  const frames: VideoFrame[] = [];
  const masks: VideoFrame[] = [];
  try {
    report.bunnyOpenSeek = await attempt(() => median(() => baseline(file, false), 7, 5));
    report.wasmOpenSeek = await median(
      () => {
        const x = open();
        try {
          x.seek(Math.floor(x.frames() / 2));
        } finally {
          x.free();
        }
      },
      7,
      10,
    );
    const count = index.count(false);
    const bridge = (size: number) =>
      median(
        () => {
          for (let i = 0; i < count; i += size) index.batch(false, i, size);
        },
        7,
        50,
      );
    report.bridgeSingle = await bridge(1);
    report.bridge32 = await bridge(32);
    if (!mp4) report.cued = await attempt(() => compareSeeks(file, index));
    if (name.startsWith("long.")) return report;
    report.audio = await attempt(() => audio(index, file));
    let config: VideoDecoderConfig | undefined;
    try {
      const supported = await videoConfig(index);
      config = supported;
      report.videoConfigSupported = true;
      const alpha = index.batch(false, 0, 1)[6] !== 0;
      const sequential = async () => {
        const current = open();
        try {
          report.decoded = await video(current, file, supported, { keep: frames });
          if (alpha)
            report.alphaFrames = await video(current, file, supported, {
              alpha: true,
              keep: masks,
            });
        } finally {
          current.free();
        }
      };
      report.wasmDecode = await median(sequential, 3);
    } catch (e) {
      report.wasmDecode = String(e);
    }
    report.bunnyDecode = await attempt(() =>
      median(async () => {
        report.bunnyFrames = await baseline(file, true);
      }, 3),
    );
    if (!config || typeof report.wasmDecode !== "number") return report;
    report.fiveSeeks = await attempt(() =>
      median(async () => {
        for (const frame of [91, 10, 119, 29, 60]) await video(index, file, config, { frame });
      }, 3),
    );
    const first = frames[0];
    if (!first) throw Error("No decoded frame");
    report.format = first.format;
    report.color = first.colorSpace.toJSON();
    if (first.format)
      report.planesToWasm = await attempt(async () => {
        const data = new Uint8Array(first.allocationSize());
        await first.copyTo(data);
        report.planeBytes = data.length;
        return median(() => new Planes(data).free(), 7, 20);
      });
    if (device)
      report.gpu = await compare(device, memory, frames, masks, (draw) =>
        video(index, file, config, { draw }),
      );
  } catch (e) {
    report.error = String(e);
  } finally {
    for (const frame of [...frames, ...masks]) frame.close();
    index.free();
  }
  return report;
}

async function run() {
  const { memory } = await init();
  let device: GPUDevice | undefined;
  try {
    const adapter = await navigator.gpu?.requestAdapter();
    if (adapter) device = await adapter.requestDevice();
    postMessage({
      result: {
        browser: navigator.userAgent,
        gpu: adapter
          ? [adapter.info.vendor, adapter.info.architecture, adapter.info.isFallbackAdapter]
          : "No adapter",
      },
    });
  } catch (e) {
    postMessage({ result: { gpu: String(e) } });
  }
  try {
    for (const name of ["avc.mp4", "vfr.mp4", "vp9.webm", "alpha.webm", "long.mp4", "long.webm"]) {
      postMessage({ status: "Measuring " + name });
      const result = await attempt(() => bench(name, memory, device));
      postMessage({ result: typeof result === "string" ? { name, error: result } : result });
    }
  } finally {
    device?.destroy();
  }
}
run().then(
  () => postMessage({ done: "Complete" }),
  (error) => postMessage({ result: String(error), done: "Failed" }),
);
