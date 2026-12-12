import { Planes } from "./generated/browser.js";

// TypeScript's worker library omits the WebGPU flag namespaces.
declare const GPUTextureUsage: Record<
  "RENDER_ATTACHMENT" | "COPY_SRC" | "COPY_DST" | "TEXTURE_BINDING",
  GPUTextureUsageFlags
>;
declare const GPUBufferUsage: Record<"COPY_DST" | "MAP_READ", GPUBufferUsageFlags>;
declare const GPUMapMode: { readonly READ: GPUMapModeFlags };

type Path = "planes" | "direct" | "copy" | "external";
type Playback = (draw: (frame: VideoFrame) => Promise<void>) => Promise<number>;

function shader(path: Path, nv12: boolean, width: number, height: number, alpha: boolean) {
  const source = {
    external: `@group(0) @binding(0) var image: texture_external;
      @group(0) @binding(1) var filtering: sampler;
      fn rgb(p: vec2f) -> vec3f {
        return textureSampleBaseClampToEdge(image,filtering,p/vec2f(${width},${height})).rgb;
      }`,
    copy: `@group(0) @binding(0) var image: texture_2d<f32>;
      fn rgb(p:vec2f) -> vec3f { return textureLoad(image,vec2i(p),0).rgb; }`,
    planes: `@group(0) @binding(0) var luma: texture_2d<f32>;
      @group(0) @binding(1) var u: texture_2d<f32>;
      ${nv12 ? "" : "@group(0) @binding(2) var v: texture_2d<f32>;"}
      fn rgb(p:vec2f) -> vec3f {
        let y = (textureLoad(luma,vec2i(p),0).r*255.-16.)/219.;
        let c = vec2i(p)/2;
        let uv = (${nv12 ? "textureLoad(u,c,0).rg" : "vec2f(textureLoad(u,c,0).r,textureLoad(v,c,0).r)"}*255.-128.)/224.;
        return vec3f(y+1.5748*uv.y,y-0.187324*uv.x-0.468124*uv.y,y+1.8556*uv.x);
      }`,
  };
  return `${source[path === "direct" ? "planes" : path]}
    ${alpha ? "@group(0) @binding(3) var opacity:texture_2d<f32>;" : ""}
    @vertex fn vs(@builtin(vertex_index) i:u32) -> @builtin(position) vec4f {
      let points=array(vec2f(-1,-1),vec2f(-1,3),vec2f(3,-1));
      return vec4f(points[i],0,1);
    }
    @fragment fn fs(@builtin(position) p:vec4f) -> @location(0) vec4f {
      return vec4f(rgb(p.xy),${alpha ? "textureLoad(opacity,vec2i(p.xy),0).r" : "1."});
    }`;
}

async function measure(
  device: GPUDevice,
  memory: WebAssembly.Memory,
  frames: VideoFrame[],
  masks: VideoFrame[],
  path: Path,
  playback: Playback,
) {
  const frame = frames[0]!,
    alpha = masks[0];
  const w = frame.displayWidth,
    h = frame.displayHeight;
  const nv12 = frame.format === "NV12";
  const yuv = path === "planes" || path === "direct";
  if (yuv && !nv12 && frame.format !== "I420") throw Error("Need NV12 or I420 planes");
  const resources: GPUTexture[] = [];
  function texture(
    format: GPUTextureFormat,
    width = w,
    height = h,
    usage = GPUTextureUsage.COPY_DST | GPUTextureUsage.TEXTURE_BINDING,
  ) {
    const tex = device.createTexture({ size: [width, height], format, usage });
    resources.push(tex);
    return tex;
  }
  const { queue } = device;
  const pitch = Math.ceil((w * 4) / 256) * 256;
  const read = device.createBuffer({
    size: pitch * h,
    usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ,
  });
  try {
    const target = texture(
      "rgba8unorm",
      w,
      h,
      GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC,
    );
    const module = device.createShaderModule({ code: shader(path, nv12, w, h, !!alpha) });
    const pipeline = await device.createRenderPipelineAsync({
      layout: "auto",
      vertex: { module, entryPoint: "vs" },
      fragment: { module, entryPoint: "fs", targets: [{ format: "rgba8unorm" }] },
    });
    const sampler = device.createSampler({ minFilter: "linear", magFilter: "linear" });
    const copied =
      path === "copy"
        ? texture(
            "rgba8unorm",
            w,
            h,
            GPUTextureUsage.COPY_DST |
              GPUTextureUsage.RENDER_ATTACHMENT |
              GPUTextureUsage.TEXTURE_BINDING,
          )
        : undefined;
    const planes = yuv
      ? [texture("r8unorm"), texture(nv12 ? "rg8unorm" : "r8unorm", w / 2, h / 2)]
      : [];
    if (yuv && !nv12) planes.push(texture("r8unorm", w / 2, h / 2));
    const data = planes.length ? new Uint8Array(frame.allocationSize()) : undefined;
    const opacity = alpha ? texture("r8unorm") : undefined;
    const mask = alpha ? new Uint8Array(alpha.allocationSize()) : undefined;
    async function draw(frame: VideoFrame, alpha: VideoFrame | undefined) {
      const entries: GPUBindGroupEntry[] = [];
      if (data) {
        const layout = await frame.copyTo(data);
        const owned = path === "planes" ? new Planes(data) : undefined;
        try {
          const view = owned ? new Uint8Array(memory.buffer, owned.offset(), data.length) : data;
          planes.forEach((tex, i) => {
            const { offset, stride } = layout[i]!;
            queue.writeTexture({ texture: tex }, view, { offset, bytesPerRow: stride }, [
              tex.width,
              tex.height,
            ]);
            entries.push({ binding: i, resource: tex.createView() });
          });
        } finally {
          owned?.free();
        }
      } else if (copied) {
        queue.copyExternalImageToTexture(
          { source: frame },
          { texture: copied, colorSpace: "srgb" },
          [w, h],
        );
        entries.push({ binding: 0, resource: copied.createView() });
      } else {
        entries.push(
          { binding: 0, resource: device.importExternalTexture({ source: frame }) },
          { binding: 1, resource: sampler },
        );
      }
      if (alpha && mask && opacity) {
        const { offset, stride } = (await alpha.copyTo(mask))[0]!;
        queue.writeTexture({ texture: opacity }, mask, { offset, bytesPerRow: stride }, [w, h]);
        entries.push({ binding: 3, resource: opacity.createView() });
      }
      const bind = device.createBindGroup({ layout: pipeline.getBindGroupLayout(0), entries });
      const encoder = device.createCommandEncoder();
      const pass = encoder.beginRenderPass({
        colorAttachments: [
          {
            view: target.createView(),
            loadOp: "clear",
            storeOp: "store",
            clearValue: [0, 0, 0, 0],
          },
        ],
      });
      pass.setPipeline(pipeline);
      pass.setBindGroup(0, bind);
      pass.draw(3);
      pass.end();
      queue.submit([encoder.finish()]);
    }
    const times = [];
    for (let i = -3; i < 17; i++) {
      const start = performance.now();
      const sample = (i + 3) % frames.length;
      await draw(frames[sample]!, masks[sample]);
      await queue.onSubmittedWorkDone();
      if (i >= 0) times.push(performance.now() - start);
    }
    async function pixels() {
      const encoder = device.createCommandEncoder();
      encoder.copyTextureToBuffer({ texture: target }, { buffer: read, bytesPerRow: pitch }, [
        w,
        h,
      ]);
      queue.submit([encoder.finish()]);
      await read.mapAsync(GPUMapMode.READ);
      const mapped = new Uint8Array(read.getMappedRange());
      const pixels = new Uint8Array(w * h * 4);
      for (let row = 0; row < h; row++)
        pixels.set(mapped.subarray(row * pitch, row * pitch + w * 4), row * w * 4);
      read.unmap();
      return pixels;
    }
    const sample = await pixels();
    // Keep the serial probe separate from decode-to-draw throughput.
    async function play(run: Playback, depth: number) {
      let submitted = 0;
      const start = performance.now();
      const count = await run(async (picture) => {
        await draw(picture, undefined);
        if (++submitted % depth === 0) await queue.onSubmittedWorkDone();
      });
      if (submitted % depth) await queue.onSubmittedWorkDone();
      const elapsed = performance.now() - start;
      if (count !== submitted) throw Error("Missing GPU draws");
      return +elapsed.toFixed(2);
    }
    const playbackMs: Record<number, number> = {};
    if (!masks.length) {
      let reference: Uint8Array | undefined;
      for (const interval of [1, 2, 4, 8]) {
        playbackMs[interval] = await play(playback, interval);
        const last = await pixels();
        reference ??= last;
        if (!last.every((value, i) => value === reference![i]))
          throw Error("Final frame differs after queueing");
      }
    }
    times.sort((a, b) => a - b);
    return {
      pixels: sample,
      playbackMs,
      median: +times[8]!.toFixed(3),
      p90: +times[15]!.toFixed(3),
    };
  } finally {
    read.destroy();
    resources.forEach((texture) => texture.destroy());
  }
}

export async function compare(
  device: GPUDevice,
  memory: WebAssembly.Memory,
  frames: VideoFrame[],
  masks: VideoFrame[],
  playback: Playback,
) {
  let reference: Uint8Array | undefined;
  const results: Record<string, unknown> = {};
  for (const path of ["planes", "direct", "copy", "external"] as const) {
    device.pushErrorScope("validation");
    try {
      const { pixels, median, p90, playbackMs } = await measure(
        device,
        memory,
        frames,
        masks,
        path,
        playback,
      );
      if (path === "planes") reference = pixels;
      let delta = 0,
        opacity = 0;
      for (let i = 0; i < pixels.length; i++) {
        if (i % 4 === 3) opacity += pixels[i]!;
        else if (reference) delta += Math.abs(reference[i]! - pixels[i]!);
      }
      results[path] = {
        median,
        p90,
        playbackMs,
        meanAlpha: +((opacity * 4) / pixels.length).toFixed(2),
        rgbMAE: reference ? +(delta / (pixels.length * 0.75)).toFixed(3) : null,
      };
    } catch (e) {
      results[path] = String(e);
    } finally {
      const error = await device.popErrorScope();
      if (error) results[path] = error.message;
    }
  }
  return results;
}
