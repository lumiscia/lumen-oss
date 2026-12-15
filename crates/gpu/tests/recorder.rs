use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use lumen_engine_gpu::*;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const LAYOUT: &[LayoutEntry] = &[LayoutEntry::compute(0, LayoutKind::StorageTexture(FORMAT))];
const WHOLE: Dispatch = Dispatch { x: 1, y: 1, z: 1 };

// One device for the whole file. Holding its guard runs a test alone on it.
static GPU: LazyLock<Mutex<Renderer>> = LazyLock::new(|| {
    Mutex::new(pollster::block_on(Renderer::new()).expect("lumen-gpu tests need a wgpu adapter"))
});

fn setup() -> (MutexGuard<'static, Renderer>, Recorder) {
    let renderer = GPU.lock().unwrap_or_else(PoisonError::into_inner);
    let recorder = Recorder::new(renderer.device.clone(), renderer.queue.clone());
    (renderer, recorder)
}

/// A runtime program writing `value` to the red channel of texel `x`, so a pass that ran another
/// program shows it.
fn program_writing(recorder: &mut Recorder, value: u32, x: u32) -> ProgramRef {
    queue_writing(recorder, value, x, 0).expect("program")
}

/// [`program_writing`], queued with `tag` when the recorder batches programs.
fn queue_writing(
    recorder: &mut Recorder,
    value: u32,
    x: u32,
    tag: u64,
) -> Result<ProgramRef, FrameError> {
    recorder.dynamic_compute_program_tagged(
        "test",
        u64::from(value) << 32 | u64::from(x),
        || {
            format!(
                "@group(0) @binding(0) var output: texture_storage_2d<rgba8unorm, write>;\n\
                 @compute @workgroup_size(1) fn cs_main() {{\n\
                   textureStore(output, vec2<i32>({x}, 0), vec4<f32>({value}.0 / 255.0, 0.0, 0.0, 1.0));\n\
                 }}"
            )
        },
        "cs_main",
        LAYOUT,
        tag,
    )
}

/// A runtime program that doesn't compile, queued with `tag`.
fn queue_broken(recorder: &mut Recorder, hash: u64, tag: u64) -> ProgramRef {
    recorder
        .dynamic_compute_program_tagged(
            "broken",
            hash,
            || "@compute @workgroup_size(1) fn cs_main() { let x: u32 = 1.5; }".to_owned(),
            "cs_main",
            LAYOUT,
            tag,
        )
        .expect("queued")
}

/// Submits the frame and returns the red channel of `size` texels of `target`.
fn submit_and_read(
    renderer: &Renderer,
    recorder: &mut Recorder,
    target: TexRef,
    size: Size,
) -> Vec<u8> {
    let output = recorder.resolve(target, None).expect("resolve");
    recorder.upload().expect("upload");
    recorder.submit().expect("submit");
    let rgba = renderer
        .read_texture_rgba8(recorder.texture(output), size)
        .expect("read");
    recorder.end_frame();
    rgba.chunks(4).map(|texel| texel[0]).collect()
}

#[test]
fn programs_a_frame_recorded_stay_until_it_is_submitted() {
    let (renderer, mut recorder) = setup();
    let size = Size::new(1, 1);
    let usage = TextureDesc::storage(size, FORMAT).usage;

    recorder.begin_frame();
    let from_this_frame = program_writing(&mut recorder, 7, 0);
    let target = recorder.acquire(size, FORMAT, usage);
    recorder.compute(from_this_frame, &[(0, Res::Tex(target))], WHOLE);
    for value in 100..164 {
        program_writing(&mut recorder, value, 0);
    }
    assert_eq!(submit_and_read(&renderer, &mut recorder, target, size), [7]);

    // Recording a program held from an earlier frame pins it just the same.
    recorder.begin_frame();
    let held = program_writing(&mut recorder, 9, 0);
    recorder.begin_frame();
    let target = recorder.acquire(size, FORMAT, usage);
    recorder.compute(held, &[(0, Res::Tex(target))], WHOLE);
    for value in 200..255 {
        program_writing(&mut recorder, value, 0);
    }
    for x in 1..10 {
        program_writing(&mut recorder, 255, x);
    }
    assert_eq!(submit_and_read(&renderer, &mut recorder, target, size), [9]);
}

#[test]
fn a_frame_using_more_programs_than_the_bound_renders_and_the_excess_goes_later() {
    let (renderer, mut recorder) = setup();
    const USED: u32 = 70;
    let size = Size::new(USED, 1);
    let usage = TextureDesc::storage(size, FORMAT).usage;
    let expected: Vec<u8> = (0..USED as u8).collect();

    for _ in 0..2 {
        recorder.begin_frame();
        let target = recorder.acquire(size, FORMAT, usage);
        for value in 0..USED {
            let program = program_writing(&mut recorder, value, value);
            recorder.compute(program, &[(0, Res::Tex(target))], WHOLE);
        }
        assert_eq!(
            submit_and_read(&renderer, &mut recorder, target, size),
            expected
        );
        assert_eq!(recorder.program_count(), USED as usize);
    }
    assert_eq!(recorder.stats().programs_created, u64::from(USED));

    recorder.begin_frame();
    let target = recorder.acquire(size, FORMAT, usage);
    let program = program_writing(&mut recorder, 0, 0);
    recorder.compute(program, &[(0, Res::Tex(target))], WHOLE);
    submit_and_read(&renderer, &mut recorder, target, size);
    assert_eq!(recorder.program_count(), 64);
}

const ENTRIES_SHADER: &str = "
override VALUE: f32 = 1.0;
@group(0) @binding(0) var output: texture_storage_2d<rgba8unorm, write>;
@compute @workgroup_size(1) fn first() {
    textureStore(output, vec2<i32>(0, 0), vec4<f32>(VALUE / 255.0, 0.0, 0.0, 1.0));
}
@compute @workgroup_size(1) fn second() {
    textureStore(output, vec2<i32>(1, 0), vec4<f32>(2.0 * VALUE / 255.0, 0.0, 0.0, 1.0));
}";

#[test]
fn programs_of_one_static_shader_keep_their_entry_points_and_overrides() {
    let (renderer, mut recorder) = setup();
    let size = Size::new(2, 1);
    let usage = TextureDesc::storage(size, FORMAT).usage;
    assert!(
        recorder
            .compute_program("test", ENTRIES_SHADER, "missing", LAYOUT)
            .is_err()
    );
    let mut frame = |overrides: PipelineOverrides| {
        recorder.set_overrides(overrides);
        recorder.begin_frame();
        let target = recorder.acquire(size, FORMAT, usage);
        for entry in ["first", "second"] {
            let program = recorder
                .compute_program("test", ENTRIES_SHADER, entry, LAYOUT)
                .expect("program");
            recorder.compute(program, &[(0, Res::Tex(target))], WHOLE);
        }
        submit_and_read(&renderer, &mut recorder, target, size)
    };
    assert_eq!(frame(&[("VALUE", 10.0)]), [10, 20]);
    assert_eq!(frame(&[("VALUE", 30.0)]), [30, 60]);
    assert_eq!(recorder.stats().programs_created, 4);
    assert_eq!(recorder.stats().shader_modules_created, 1);
}

#[test]
fn a_copy_keeps_each_texel_where_it_was() {
    let (renderer, mut recorder) = setup();
    let size = Size::new(2, 2);
    let source = renderer.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("copied"),
        size: size.as_extent(),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    renderer.queue.write_texture(
        source.as_image_copy(),
        &[10, 0, 0, 255, 20, 0, 0, 255, 30, 0, 0, 255, 40, 0, 0, 255],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(8),
            rows_per_image: Some(2),
        },
        size.as_extent(),
    );
    recorder.begin_frame();
    let source = recorder.adopt(std::sync::Arc::new(source));
    let usage = TextureDesc::storage(size, FORMAT).usage | wgpu::TextureUsages::COPY_DST;
    let target = recorder.acquire(size, FORMAT, usage);
    recorder.copy(source, target, [0, 0], size);
    assert_eq!(
        submit_and_read(&renderer, &mut recorder, target, size),
        [10, 20, 30, 40]
    );
}

const PLANE_SIZE: Size = Size::new(2, 1);
const PLANE_USAGE: wgpu::TextureUsages = wgpu::TextureUsages::TEXTURE_BINDING
    .union(wgpu::TextureUsages::COPY_DST)
    .union(wgpu::TextureUsages::COPY_SRC);

const PLANE_LAYOUT: wgpu::TexelCopyBufferLayout = wgpu::TexelCopyBufferLayout {
    offset: 0,
    bytes_per_row: Some(PLANE_SIZE.width * 4),
    rows_per_image: Some(PLANE_SIZE.height),
};

/// A shared plane of `PLANE_SIZE` texels with these red values.
fn plane(reds: [u8; 2]) -> Arc<Vec<u8>> {
    Arc::new(reds.iter().flat_map(|&red| [red, 0, 0, 255]).collect())
}

/// Records a frame whose plane, written early from `data`, `passes` reads into the texture it
/// returns, and returns whether the plane was written and the red channel of that texture.
fn frame_with_plane(
    renderer: &Renderer,
    recorder: &mut Recorder,
    data: &Arc<Vec<u8>>,
    passes: impl FnOnce(&mut Recorder, TexRef) -> TexRef,
) -> (bool, Vec<u8>) {
    recorder.begin_frame();
    let plane = recorder.acquire_shared_upload(PLANE_SIZE, FORMAT, PLANE_USAGE);
    let target = passes(recorder, plane);
    let output = recorder.resolve(target, None).expect("resolve");
    let wrote = recorder.write_shared(plane, data, PLANE_LAYOUT);
    recorder.upload().expect("upload");
    recorder.submit().expect("submit");
    let rgba = renderer
        .read_texture_rgba8(recorder.texture(output), PLANE_SIZE)
        .expect("read");
    recorder.end_frame();
    (wrote, rgba.chunks(4).map(|texel| texel[0]).collect())
}

#[test]
fn a_shared_write_its_texture_still_holds_is_skipped() {
    let (renderer, mut recorder) = setup();
    let (a, b) = (plane([10, 20]), plane([30, 40]));
    let mut frame =
        |data: &Arc<Vec<u8>>| frame_with_plane(&renderer, &mut recorder, data, |_, plane| plane);

    assert_eq!(frame(&a), (true, vec![10, 20]));
    assert_eq!(frame(&Arc::clone(&a)), (false, vec![10, 20]));
    // The same bytes in another allocation are written again.
    assert_eq!(frame(&plane([10, 20])), (true, vec![10, 20]));
    assert_eq!(frame(&b), (true, vec![30, 40]));
    assert_eq!(frame(&a), (true, vec![10, 20]));

    recorder.begin_frame();
    let tex = recorder.acquire_shared_upload(PLANE_SIZE, FORMAT, PLANE_USAGE);
    let physical = recorder.resolve(tex, None).expect("resolve");
    assert!(recorder.write_shared(physical, &b, PLANE_LAYOUT));
    assert!(recorder.write_shared(tex, &a, PLANE_LAYOUT));

    // Abandon after resolution, before uploading a different plane.
    recorder.begin_frame();
    let tex = recorder.acquire_shared_upload(PLANE_SIZE, FORMAT, PLANE_USAGE);
    recorder.resolve(tex, None).expect("resolve");
    assert_eq!(
        frame_with_plane(&renderer, &mut recorder, &b, |_, plane| plane),
        (true, vec![30, 40])
    );
}

#[test]
fn a_shared_write_is_redone_once_a_pass_writes_its_texture() {
    let (renderer, mut recorder) = setup();
    let a = plane([10, 20]);
    let other = renderer.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("other"),
        size: PLANE_SIZE.as_extent(),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    renderer.queue.write_texture(
        other.as_image_copy(),
        &plane([50, 60]),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(8),
            rows_per_image: Some(1),
        },
        PLANE_SIZE.as_extent(),
    );
    let other = recorder.adopt(Arc::new(other));
    let mut frame = |passes: fn(&mut Recorder, TexRef, TexRef) -> TexRef| {
        frame_with_plane(&renderer, &mut recorder, &a, |rec, plane| {
            passes(rec, plane, other)
        })
    };

    assert_eq!(frame(|_, plane, _| plane), (true, vec![10, 20]));
    // Once the plane is read, its texture goes to a later texture of the frame, which a copy
    // writes.
    let reused = frame(|rec, plane, other| {
        let usage = wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST;
        let target = rec.acquire(PLANE_SIZE, FORMAT, usage);
        rec.copy(plane, target, [0, 0], PLANE_SIZE);
        let later = rec.acquire(PLANE_SIZE, FORMAT, PLANE_USAGE);
        rec.copy(other, later, [0, 0], PLANE_SIZE);
        target
    });
    assert_eq!(reused, (true, vec![10, 20]));
    assert_eq!(frame(|_, plane, _| plane), (true, vec![10, 20]));
    // A copy into the plane itself after its write.
    let copied = frame(|rec, plane, other| {
        rec.copy(other, plane, [0, 0], PLANE_SIZE);
        plane
    });
    assert_eq!(copied, (false, vec![50, 60]));
    assert_eq!(frame(|_, plane, _| plane), (true, vec![10, 20]));

    recorder.begin_frame();
    let tex = recorder.acquire_shared_upload(PLANE_SIZE, FORMAT, PLANE_USAGE);
    let physical = recorder.resolve(tex, None).expect("resolve");
    assert!(!recorder.write_shared(tex, &a, PLANE_LAYOUT));
    recorder.begin_frame();
    recorder.copy(other, physical, [0, 0], PLANE_SIZE);
    recorder.resolve(physical, None).expect("resolve");
    recorder.upload().expect("upload");
    recorder.submit().expect("submit");
    assert_eq!(
        frame_with_plane(&renderer, &mut recorder, &a, |_, plane| plane),
        (true, vec![10, 20])
    );
}

#[test]
fn releasing_everything_frees_what_the_recorder_held_and_it_records_again() {
    let (renderer, mut recorder) = setup();
    let size = Size::new(1, 1);
    let usage = TextureDesc::storage(size, FORMAT).usage;
    let frame = |recorder: &mut Recorder| {
        recorder.begin_frame();
        let program = program_writing(recorder, 3, 0);
        let target = recorder.acquire(size, FORMAT, usage);
        recorder.uniform(&[0_u32; 4]);
        recorder.compute(program, &[(0, Res::Tex(target))], WHOLE);
        submit_and_read(&renderer, recorder, target, size)
    };
    assert_eq!(frame(&mut recorder), [3]);
    assert!(recorder.held_bytes() > 0);

    recorder.release_all();
    assert_eq!(recorder.held_bytes(), 0);
    assert_eq!(recorder.program_count(), 0);
    assert_eq!(recorder.bind_group_count(), 0);

    assert_eq!(frame(&mut recorder), [3]);
}

const DRAW_SHADER: &str = "
struct Params { value: f32, depth: f32 }
@group(0) @binding(0) var<uniform> params: Params;
@vertex fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, params.depth, 1.0);
}
@fragment fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(params.value / 255.0, 0.0, 0.0, 1.0);
}";
const DRAW_LAYOUT: &[LayoutEntry] = &[LayoutEntry::staged(
    0,
    wgpu::ShaderStages::VERTEX_FRAGMENT,
    LayoutKind::Uniform,
)];
const DRAW_USAGE: wgpu::TextureUsages = wgpu::TextureUsages::RENDER_ATTACHMENT
    .union(wgpu::TextureUsages::TEXTURE_BINDING)
    .union(wgpu::TextureUsages::COPY_SRC);

#[test]
fn the_pool_budget_counts_only_textures_the_frame_left_unused() {
    let (renderer, mut recorder) = setup();
    let size = Size::new(64, 64);
    let usage = TextureDesc::storage(size, FORMAT).usage;
    recorder.set_pool_budget(recorder_texture_bytes(size));

    recorder.begin_frame();
    let program = program_writing(&mut recorder, 1, 0);
    let kept = recorder.acquire(size, FORMAT, usage);
    let spare = recorder.acquire(size, FORMAT, usage);
    recorder.compute(program, &[(0, Res::Tex(kept))], WHOLE);
    recorder.compute(program, &[(0, Res::Tex(spare))], WHOLE);
    recorder.retain(kept);
    recorder.resolve(kept, None).expect("resolve");
    recorder.upload().expect("upload");
    let submission = recorder.submit().expect("submit");
    // The process must not exit while lavapipe's queue thread still runs the submission.
    renderer
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: None,
        })
        .expect("wait for the submission");
    recorder.end_frame();

    // The retained texture alone fills the budget, and the spare still fits it.
    recorder.begin_frame();
    recorder.end_frame();
    assert_eq!(recorder.stats().textures_destroyed, 0);

    recorder.set_pool_budget(0);
    recorder.begin_frame();
    recorder.end_frame();
    assert_eq!(recorder.stats().textures_destroyed, 1);
}

fn recorder_texture_bytes(size: Size) -> u64 {
    u64::from(size.width) * u64::from(size.height) * 4
}

/// A program covering the target with a red `value` at a depth, both given by its uniform.
fn draw_program(recorder: &mut Recorder, depth: Option<DepthTest>) -> ProgramRef {
    recorder
        .render_program(
            "test draw",
            DRAW_SHADER,
            "vs_main",
            "fs_main",
            DRAW_LAYOUT,
            RenderTargetSpec {
                depth,
                ..RenderTargetSpec::flat(FORMAT, wgpu::BlendState::REPLACE)
            },
            0,
        )
        .expect("program")
}

#[test]
fn a_draw_behind_what_is_already_drawn_is_hidden_unless_nothing_wrote_depth() {
    let (renderer, mut recorder) = setup();
    let size = Size::new(1, 1);
    let drawn = |recorder: &mut Recorder, near: DepthTest| {
        recorder.begin_frame();
        let target = recorder.acquire(size, FORMAT, DRAW_USAGE);
        let depth = recorder.acquire(size, DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let draws = [(near, [10.0_f32, 0.25]), (DepthTest::Write, [20.0, 0.75])];
        for (index, (test, params)) in draws.into_iter().enumerate() {
            let program = draw_program(recorder, Some(test));
            let load = if index == 0 {
                TargetLoad::Clear
            } else {
                TargetLoad::Load
            };
            let bindings = [(0, recorder.uniform(&params))];
            recorder.draw_with_depth(program, &bindings, target, load, depth, load, 3, 1);
        }
        submit_and_read(&renderer, recorder, target, size)
    };
    assert_eq!(drawn(&mut recorder, DepthTest::Write), [10]);
    assert_eq!(drawn(&mut recorder, DepthTest::Read), [20]);
}

#[test]
fn a_draw_without_a_viewport_covers_the_target_after_one_with_a_viewport() {
    let (renderer, mut recorder) = setup();
    let size = Size::new(2, 1);
    recorder.begin_frame();
    let target = recorder.acquire(size, FORMAT, DRAW_USAGE);
    let program = draw_program(&mut recorder, None);
    let left = [(0, recorder.uniform(&[10.0_f32, 0.0]))];
    recorder.draw(
        program,
        &left,
        target,
        TargetLoad::Clear,
        3,
        1,
        Some([0.0, 0.0, 1.0, 1.0]),
    );
    let right = [(0, recorder.uniform(&[20.0_f32, 0.0]))];
    recorder.draw(
        program,
        &right,
        target,
        TargetLoad::Load,
        3,
        1,
        Some([1.0, 0.0, 1.0, 1.0]),
    );
    assert_eq!(
        submit_and_read(&renderer, &mut recorder, target, size),
        [10, 20]
    );

    recorder.begin_frame();
    let target = recorder.acquire(size, FORMAT, DRAW_USAGE);
    recorder.draw(
        program,
        &left,
        target,
        TargetLoad::Clear,
        3,
        1,
        Some([0.0, 0.0, 1.0, 1.0]),
    );
    let whole = [(0, recorder.uniform(&[30.0_f32, 0.0]))];
    recorder.draw(program, &whole, target, TargetLoad::Load, 3, 1, None);
    assert_eq!(
        submit_and_read(&renderer, &mut recorder, target, size),
        [30, 30]
    );
}

#[test]
fn a_render_program_binding_a_storage_texture_is_refused() {
    let (_renderer, mut recorder) = setup();
    const WRITING: &[LayoutEntry] = &[LayoutEntry::staged(
        0,
        wgpu::ShaderStages::FRAGMENT,
        LayoutKind::StorageTexture(FORMAT),
    )];
    let program = recorder.render_program(
        "test draw",
        DRAW_SHADER,
        "vs_main",
        "fs_main",
        WRITING,
        RenderTargetSpec::flat(FORMAT, wgpu::BlendState::REPLACE),
        0,
    );
    assert!(program.is_err());
}

const DEPTH_SHADER: &str = "
struct Params { value: f32, depth: f32 }
@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var map: texture_depth_2d;
@group(0) @binding(2) var compare: sampler_comparison;
@vertex fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, params.depth, 1.0);
}
@fragment fn fs_depth() {}
@fragment fn fs_compare() -> @location(0) vec4<f32> {
    let lit = textureSampleCompareLevel(map, compare, vec2<f32>(0.5), params.depth);
    return vec4<f32>(lit, 0.0, 0.0, 1.0);
}";

#[test]
fn a_depth_only_draw_writes_depth_a_later_draw_compares_against() {
    const WRITE_LAYOUT: &[LayoutEntry] = &[LayoutEntry::staged(
        0,
        wgpu::ShaderStages::VERTEX_FRAGMENT,
        LayoutKind::Uniform,
    )];
    const COMPARE_LAYOUT: &[LayoutEntry] = &[
        LayoutEntry::staged(0, wgpu::ShaderStages::VERTEX_FRAGMENT, LayoutKind::Uniform),
        LayoutEntry::staged(1, wgpu::ShaderStages::FRAGMENT, LayoutKind::DepthTexture),
        LayoutEntry::staged(
            2,
            wgpu::ShaderStages::FRAGMENT,
            LayoutKind::ComparisonSampler,
        ),
    ];
    let (renderer, mut recorder) = setup();
    let size = Size::new(1, 1);
    let write = recorder
        .render_program(
            "test depth",
            DEPTH_SHADER,
            "vs_main",
            "fs_depth",
            WRITE_LAYOUT,
            RenderTargetSpec::depth_only(DepthTest::Write, None),
            0,
        )
        .expect("program");
    let compare = recorder
        .render_program(
            "test compare",
            DEPTH_SHADER,
            "vs_main",
            "fs_compare",
            COMPARE_LAYOUT,
            RenderTargetSpec::flat(FORMAT, wgpu::BlendState::REPLACE),
            0,
        )
        .expect("program");
    let sampler = recorder.sampler(1, || wgpu::SamplerDescriptor {
        compare: Some(wgpu::CompareFunction::LessEqual),
        ..wgpu::SamplerDescriptor::default()
    });
    let lit = |recorder: &mut Recorder, reference: f32| {
        recorder.begin_frame();
        let map = recorder.acquire(
            size,
            DEPTH_FORMAT,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let at_half = [(0, recorder.uniform(&[0.0_f32, 0.5]))];
        recorder.draw_depth(write, &at_half, map, TargetLoad::Clear, 3, 1);
        let target = recorder.acquire(size, FORMAT, DRAW_USAGE);
        let bindings = [
            (0, recorder.uniform(&[0.0_f32, reference])),
            (1, Res::Tex(map)),
            (2, Res::Sampler(sampler)),
        ];
        recorder.draw(compare, &bindings, target, TargetLoad::Clear, 3, 1, None);
        submit_and_read(&renderer, recorder, target, size)
    };
    assert_eq!(lit(&mut recorder, 0.25), [255]);
    assert_eq!(lit(&mut recorder, 0.75), [0]);
}

#[test]
fn a_frame_with_more_storage_than_the_device_takes_fails_to_upload() {
    let (_renderer, mut recorder) = setup();
    recorder.limit_storage(1 << 16, 1 << 17);

    recorder.begin_frame();
    recorder.storage_parts(&[&[0u8; (1 << 16) + 1]]);
    let error = recorder.upload().expect_err("one binding over the limit");
    assert!(error.to_string().contains("doesn't fit the GPU"), "{error}");
    assert!(matches!(error, FrameError::TooLarge(_)), "{error:?}");

    recorder.begin_frame();
    for _ in 0..3 {
        recorder.storage_parts(&[&[0u8; 1 << 16]]);
    }
    recorder.upload().expect_err("the buffer over its limit");

    recorder.begin_frame();
    recorder.storage_parts(&[&[0u8; 1 << 16]]);
    recorder.storage_parts(&[&[0u8; 1 << 16]]);
    recorder.upload().expect("a frame within both limits");
}

const SECOND_SHADER: &str = "
@group(0) @binding(0) var output: texture_storage_2d<rgba8unorm, write>;
@compute @workgroup_size(1) fn write_third() {
    textureStore(output, vec2<i32>(2, 0), vec4<f32>(42.0 / 255.0, 0.0, 0.0, 1.0));
}";

#[test]
fn batched_static_programs_compile_together_and_share_modules() {
    let (renderer, mut recorder) = setup();
    let size = Size::new(3, 1);
    let usage = TextureDesc::storage(size, FORMAT).usage;

    recorder.set_overrides(&[("VALUE", 10.0)]);
    recorder.begin_frame();
    recorder.begin_program_batch();
    let first = recorder
        .compute_program("first", ENTRIES_SHADER, "first", LAYOUT)
        .expect("queue first");
    let first_again = recorder
        .compute_program("first", ENTRIES_SHADER, "first", LAYOUT)
        .expect("dedup first");
    assert_eq!(first, first_again);
    let second = recorder
        .compute_program("second", ENTRIES_SHADER, "second", LAYOUT)
        .expect("queue second");
    let third = recorder
        .compute_program("third", SECOND_SHADER, "write_third", LAYOUT)
        .expect("queue third");
    assert_eq!(recorder.program_count(), 0);
    recorder.finish_program_batch().expect("compile batch");

    let target = recorder.acquire(size, FORMAT, usage);
    recorder.compute(first, &[(0, Res::Tex(target))], WHOLE);
    recorder.compute(second, &[(0, Res::Tex(target))], WHOLE);
    recorder.compute(third, &[(0, Res::Tex(target))], WHOLE);
    assert_eq!(
        submit_and_read(&renderer, &mut recorder, target, size),
        [10, 20, 42]
    );
    assert_eq!(recorder.stats().programs_created, 3);
    assert_eq!(recorder.stats().shader_modules_created, 2);
}

#[test]
fn batched_runtime_programs_compile_together_once_per_source() {
    let (renderer, mut recorder) = setup();
    let size = Size::new(3, 1);
    let usage = TextureDesc::storage(size, FORMAT).usage;

    recorder.begin_frame();
    recorder.begin_program_batch();
    let first = queue_writing(&mut recorder, 11, 0, 0).expect("queue first");
    let again = queue_writing(&mut recorder, 11, 0, 1).expect("queue first again");
    assert_eq!(first, again);
    let second = queue_writing(&mut recorder, 22, 1, 2).expect("queue second");
    let third = recorder
        .compute_program("third", SECOND_SHADER, "write_third", LAYOUT)
        .expect("queue third");
    assert_eq!(recorder.program_count(), 0);
    recorder.finish_program_batch().expect("compile batch");
    assert_eq!(recorder.stats().programs_created, 3);
    assert_eq!(recorder.stats().shader_modules_created, 3);

    let target = recorder.acquire(size, FORMAT, usage);
    for program in [first, second, third] {
        recorder.compute(program, &[(0, Res::Tex(target))], WHOLE);
    }
    assert_eq!(
        submit_and_read(&renderer, &mut recorder, target, size),
        [11, 22, 42]
    );

    // The next batch finds them all.
    recorder.begin_frame();
    recorder.begin_program_batch();
    assert_eq!(
        queue_writing(&mut recorder, 22, 1, 0).expect("cached"),
        second
    );
    recorder.finish_program_batch().expect("nothing to compile");
    assert_eq!(recorder.stats().programs_created, 3);
}

#[test]
fn a_runtime_program_failing_in_a_batch_names_its_tag_and_keeps_the_rest() {
    let (renderer, mut recorder) = setup();
    let size = Size::new(3, 1);
    let usage = TextureDesc::storage(size, FORMAT).usage;

    recorder.begin_frame();
    recorder.begin_program_batch();
    let valid = queue_writing(&mut recorder, 33, 0, 10).expect("queue valid");
    let builtin = recorder
        .compute_program("third", SECOND_SHADER, "write_third", LAYOUT)
        .expect("queue built-in");
    queue_broken(&mut recorder, 1, 11);
    queue_broken(&mut recorder, 2, 12);
    let target = recorder.acquire(size, FORMAT, usage);
    recorder.compute(builtin, &[(0, Res::Tex(target))], WHOLE);
    let error = recorder
        .finish_program_batch_tagged()
        .expect_err("a shader that doesn't compile");
    // The first queued failure, whichever thread finished first.
    assert_eq!(error.tag, Some(11), "{error}");
    assert_eq!(recorder.pass_count(), 0);
    assert_eq!(recorder.program_count(), 2);
    assert_eq!(recorder.stats().programs_created, 2);
    assert_eq!(recorder.stats().shader_modules_created, 2);

    // What built is found again rather than compiled, and the failed source compiles anew.
    recorder.begin_frame();
    recorder.begin_program_batch();
    assert_eq!(
        queue_writing(&mut recorder, 33, 0, 0).expect("cached"),
        valid
    );
    assert_eq!(
        recorder
            .compute_program("third", SECOND_SHADER, "write_third", LAYOUT)
            .expect("cached built-in"),
        builtin
    );
    queue_broken(&mut recorder, 2, 13);
    let error = recorder
        .finish_program_batch_tagged()
        .expect_err("still broken");
    assert_eq!(error.tag, Some(13), "{error}");
    assert_eq!(recorder.stats().programs_created, 2);

    recorder.begin_frame();
    let target = recorder.acquire(size, FORMAT, usage);
    recorder.compute(valid, &[(0, Res::Tex(target))], WHOLE);
    recorder.compute(builtin, &[(0, Res::Tex(target))], WHOLE);
    assert_eq!(
        submit_and_read(&renderer, &mut recorder, target, size),
        [33, 0, 42]
    );
}

#[test]
fn a_failed_or_aborted_program_batch_rolls_back_cleanly() {
    let (renderer, mut recorder) = setup();
    let size = Size::new(3, 1);
    let usage = TextureDesc::storage(size, FORMAT).usage;

    // Aborted batch leaves nothing cached, counted, or recorded in passes.
    recorder.begin_frame();
    recorder.begin_program_batch();
    let aborted = recorder
        .compute_program("first", ENTRIES_SHADER, "first", LAYOUT)
        .expect("queue first");
    let target = recorder.acquire(size, FORMAT, usage);
    recorder.compute(aborted, &[(0, Res::Tex(target))], WHOLE);
    recorder.abort_program_batch();
    assert_eq!(recorder.pass_count(), 0);
    assert_eq!(recorder.program_count(), 0);
    assert_eq!(recorder.stats().programs_created, 0);
    assert_eq!(recorder.stats().shader_modules_created, 0);

    // A batch with a valid shader and a missing entry point fails cleanly on worker threads
    // without panicking, keeping the valid program and dropping the broken one with its module.
    recorder.begin_frame();
    recorder.begin_program_batch();
    let _ = recorder
        .compute_program("third", SECOND_SHADER, "write_third", LAYOUT)
        .expect("queue third");
    let _ = recorder
        .compute_program("broken", ENTRIES_SHADER, "missing", LAYOUT)
        .expect("queue broken");
    let error = recorder
        .finish_program_batch_tagged()
        .expect_err("missing entry point");
    assert_eq!(error.tag, None);
    assert_eq!(recorder.program_count(), 1);
    assert_eq!(recorder.stats().programs_created, 1);
    assert_eq!(recorder.stats().shader_modules_created, 1);

    // Subsequent valid batch on the same recorder still works.
    recorder.begin_frame();
    recorder.begin_program_batch();
    let third = recorder
        .compute_program("third", SECOND_SHADER, "write_third", LAYOUT)
        .expect("queue third again");
    recorder
        .finish_program_batch()
        .expect("compile valid batch");
    let target = recorder.acquire(size, FORMAT, usage);
    recorder.compute(third, &[(0, Res::Tex(target))], WHOLE);
    assert_eq!(
        submit_and_read(&renderer, &mut recorder, target, size),
        [0, 0, 42]
    );
    assert_eq!(recorder.stats().programs_created, 1);
    assert_eq!(recorder.stats().shader_modules_created, 1);
}
