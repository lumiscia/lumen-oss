//! Rasters shown smaller than they are: when they are filtered and when their mips are made.

use lumen_engine::composition::Composition;
use lumen_engine::gpu::GpuCompositionRenderer;
use serde_json::{Value, json};

use crate::support::scene::{
    Quad, material, merge, model, model_glb, ortho, plane, plate, quads, render_3d_with, rgba_png,
    unlit, with_material,
};
use crate::support::{Frame, TestMedia, gpu, render, scene};

/// A `size` square of single-texel black and white squares: the finest detail a raster holds,
/// whose average is mid grey.
fn checker(size: u32) -> Vec<u8> {
    (0..size * size)
        .flat_map(|index| {
            let (x, y) = (index % size, index / size);
            let value = if (x + y) % 2 == 0 { 255 } else { 0 };
            [value, value, value, 255]
        })
        .collect()
}

/// The pixels of `frame` at least 3 pixels from any that is not opaque.
fn interior(frame: &Frame) -> Vec<(u32, u32)> {
    let opaque = |x: i64, y: i64| {
        (0..frame.width as i64).contains(&x)
            && (0..frame.height as i64).contains(&y)
            && frame.pixel(x as u32, y as u32)[3] == 255
    };
    let mut pixels = Vec::new();
    for y in 0..frame.height {
        for x in 0..frame.width {
            let near = (-3..=3).all(|dy| (-3..=3).all(|dx| opaque(x as i64 + dx, y as i64 + dy)));
            if near {
                pixels.push((x, y));
            }
        }
    }
    pixels
}

/// A plane tilted away from a camera, showing the `size` square `pixels` far smaller than it is.
fn tilted_plane(
    pixels: Vec<u8>,
    size: u32,
    supersample: u32,
    sampling: &str,
) -> (Composition, TestMedia) {
    let scene = scene(
        (128, 128),
        json!([
            { "id": 10, "type": "media_in", "params": { "kind": "image", "source": "plate" } },
            plane(1, 10, json!({ "width": 4, "rotation": [-60, 0, 0], "sampling": sampling })),
            { "id": 100, "type": "render_3d", "params": { "supersample": supersample },
              "in": { "scene": 1 } },
        ]),
    );
    (
        scene.into(),
        TestMedia::default().image("plate", size, size, pixels),
    )
}

#[test]
fn a_raster_shown_much_smaller_than_it_is_filtered_instead_of_aliased() {
    let gpu = gpu();
    let render_plane = |pixels: Vec<u8>, supersample: u32| {
        let (composition, media) = tilted_plane(pixels, 512, supersample, "linear");
        render(&mut gpu.renderer(), &composition, 0.0, &media)
    };
    // The average of single-texel squares is the grey of a plane showing nothing finer: what any
    // number of samples per pixel would converge on. Light averages, so half black and half white
    // is the 188 that is half the light of white, not the 128 that is half its code.
    let reference = render_plane([188, 188, 188, 255].repeat(512 * 512), 1);
    let pixels = interior(&reference);
    assert!(
        pixels.len() > 1000,
        "the plane covers {} pixels",
        pixels.len()
    );
    let error = |frame: &Frame| {
        let sum: u32 = pixels
            .iter()
            .map(|&(x, y)| u32::from(frame.pixel(x, y)[0].abs_diff(reference.pixel(x, y)[0])))
            .sum();
        f64::from(sum) / pixels.len() as f64
    };
    // Supersampling averages the colours as stored, so where its finer samples reach into the
    // raster's first level the checker's squares average to the 128 that is half their code,
    // and the grey darkens a little in the rows nearest the camera.
    for (supersample, allowed) in [(1, 5.0), (2, 30.0)] {
        let frame = render_plane(checker(512), supersample);
        let aliasing = error(&frame);
        assert!(
            aliasing < allowed,
            "{supersample}x supersampled: {aliasing} levels from the grey on average"
        );
    }
}

/// The outputs that draw a cut-out where the colour covers at least half of a pixel with it.
const DATA: [&str; 4] = ["depth", "normal", "light", "albedo"];

/// Asserts that each of `outputs` of `nodes`, the last of which is the scene and node 2 the camera,
/// draws a pixel of a `size` square frame where its colour, over nothing, covers at least half of
/// it, and returns how many pixels are drawn. Rounding decides the pixels whose colour changes as
/// the camera moves by a five-hundredth of a pixel, which are left out, and so are those within a few
/// levels of half unless `exact`.
fn assert_drawn_where_half_covered(
    renderer: &mut GpuCompositionRenderer,
    (nodes, media): (&[Value], &TestMedia),
    (size, supersample): (u32, u32),
    outputs: &[&str],
    exact: bool,
    what: &str,
) -> usize {
    let mut frame = |output: &str, shift: f64| {
        let mut nodes = nodes.to_vec();
        for node in nodes.iter_mut().filter(|node| node["id"] == 2) {
            node["params"]["position"] = json!([shift, shift * 0.7, 5]);
        }
        let last = nodes.last().expect("a scene node")["id"].clone();
        nodes.push(json!({
            "id": 100, "type": "render_3d", "in": { "scene": last },
            "params": { "supersample": supersample, "output": output },
        }));
        let composition: Composition = scene((size, size), json!(nodes)).into();
        render(renderer, &composition, 0.0, media)
    };
    let step = 0.002 * 4.0 / f64::from(size);
    let colors = [0.0, step, -step].map(|shift| frame("color", shift));
    let covered: Vec<Option<bool>> = (0..(size * size) as usize)
        .map(|pixel| {
            let alphas = colors.each_ref().map(|color| color.rgba[pixel * 4 + 3]);
            let steady = alphas.iter().all(|alpha| alpha.abs_diff(alphas[0]) <= 4);
            let decided = exact || !(120..=135).contains(&alphas[0]);
            (steady && decided).then_some(alphas[0] >= 127)
        })
        .collect();
    let decided = covered.iter().flatten().count();
    assert!(
        decided * 10 >= covered.len() * 6,
        "{what}: {decided} pixels are decided"
    );
    for &output in outputs {
        let data = frame(output, 0.0);
        for (pixel, &covered) in covered.iter().enumerate() {
            let texel = &data.rgba[pixel * 4..][..4];
            let drawn = match output {
                "depth" => texel[0] < 255,
                _ => texel[3] == 255,
            };
            if let Some(covered) = covered {
                let at = (pixel as u32 % size, pixel as u32 / size);
                assert_eq!(
                    drawn, covered,
                    "{what}, {supersample}x supersampled: {output} at {at:?}"
                );
            }
        }
    }
    covered.iter().flatten().filter(|&&covered| covered).count()
}

#[test]
fn a_cut_out_drawn_in_one_pixel_shows_in_every_output_where_it_shows_in_colour() {
    // Opaque at its ends and clear in the middle, where the pixel's centre is.
    let strip = [[255; 4], [0; 4], [255; 4]].concat();
    let media = TestMedia::default().image("plate", 3, 1, strip);
    let nodes = [
        plate(10),
        material(11, json!({ "alpha_mode": "mask" })),
        with_material(plane(1, 10, json!({})), 11),
    ];
    let gpu = gpu();
    let mut renderer = gpu.renderer();
    // The plane is thinner than the gap between the samples of twice supersampled colour, which
    // misses it.
    for (supersample, drawn) in [(1, 1), (2, 0)] {
        let covered = assert_drawn_where_half_covered(
            &mut renderer,
            (&nodes, &media),
            (1, supersample),
            &DATA,
            true,
            "a strip",
        );
        assert_eq!(covered, drawn);
    }
}

#[test]
fn a_half_opaque_plane_shown_small_is_drawn_whole_in_data_outputs() {
    let gpu = gpu();
    let mut renderer = gpu.renderer();
    let media = TestMedia::default().image("plate", 100, 150, [255; 4].repeat(100 * 150));
    let mut drawn = |opacity: f64| {
        let nodes = vec![
            plate(10),
            material(11, json!({ "opacity": opacity })),
            with_material(plane(1, 10, json!({ "width": 1.3 })), 11),
        ];
        let scene = render_3d_with(json!({ "output": "normal", "supersample": 1 }), nodes);
        let frame = render(&mut renderer, &scene.into(), 0.0, &media);
        frame.rgba.chunks(4).filter(|pixel| pixel[3] == 255).count()
    };
    assert_eq!(drawn(0.5), drawn(1.0));
}

/// A `size` square of white whose alpha is different at each texel, but always the same for a size.
fn speckled(size: u32) -> Vec<u8> {
    let mut seed = size;
    (0..size * size)
        .flat_map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            [255, 255, 255, [0, 60, 170, 255][(seed >> 24) as usize % 4]]
        })
        .collect()
}

#[test]
fn data_outputs_draw_a_cut_out_where_the_colour_covers_half_of_a_pixel() {
    let camera = |objects: &[u32]| [ortho(2, json!({})), merge(3, objects, json!({}))];
    let on_plane = |params: Value, material_params: Value| {
        let mut params = params;
        params["width"] = json!(5.3);
        params["position"] = json!([0.07, 0.03, 0]);
        let card = with_material(plane(1, 10, params), 11);
        let mut nodes = vec![plate(10), material(11, material_params), card];
        nodes.extend(camera(&[1, 2]));
        nodes
    };
    let projected = {
        let mut surface = material(
            11,
            json!({ "alpha_mode": "mask", "projector_occlusion": true }),
        );
        surface["in"] = json!({ "texture": 10, "projector": 20 });
        let mut nodes = vec![
            plate(10),
            surface,
            with_material(plane_shape(1, 8.0, [0.0, 0.0, 0.0]), 11),
            // Behind the camera, hiding some of the wall from the projector, off to the side.
            plane_shape(5, 1.5, [2.8, 0.0, 5.6]),
            json!({ "id": 20, "type": "camera_3d", "params": {
                "projection": "orthographic", "ortho_height": 5.1,
                "position": [4, 0, 8], "look_at": true } }),
        ];
        nodes.extend(camera(&[1, 5, 2]));
        nodes
    };
    let card = |alpha_mode: &str, size: u32| {
        let mut surface = unlit("card", [1.0; 4]);
        surface["alphaMode"] = json!(alpha_mode);
        surface["pbrMetallicRoughness"]["baseColorTexture"] = json!({ "index": 0 });
        let edges = Quad {
            edges: [-2.6, -2.3, 2.4, 2.7],
            material: 0,
            normal: [0.0, 0.0, 1.0],
            mirrored_u: false,
        };
        let image = rgba_png(size, size, &speckled(size));
        model_glb(json!([surface]), Some(&image), &[edges])
    };
    let map = |file: &str| {
        let mut nodes = vec![model(1, json!({ "source": file }))];
        nodes.extend(camera(&[1, 2]));
        nodes
    };
    let masked = |params: Value| on_plane(params, json!({ "alpha_mode": "mask" }));
    let high_cutoff = json!({ "alpha_mode": "mask", "alpha_cutoff": 0.75 });
    let gpu = gpu();
    let mut renderer = gpu.renderer();
    for size in [9, 23, 40] {
        let region = json!({ "region": [1, 2, size - 3, size - 4] });
        let (mask, blend) = (format!("mask{size}.glb"), format!("blend{size}.glb"));
        // Half-covered pixels count but where they are blended or the plane ends in the frame.
        let scenes = [
            ("masked", true, masked(json!({}))),
            (
                "masked by a high cutoff",
                true,
                on_plane(json!({}), high_cutoff.clone()),
            ),
            (
                "blended",
                false,
                on_plane(json!({}), json!({ "opacity": 0.9 })),
            ),
            ("nearest", true, masked(json!({ "sampling": "nearest" }))),
            ("a region", false, masked(region)),
            ("projected", true, projected.clone()),
            ("a masked model's map", true, map(&mask)),
            ("a blended model's map", false, map(&blend)),
        ];
        let media = TestMedia::default()
            .straight_image("plate", size, size, speckled(size))
            .model(&mask, card("MASK", size))
            .model(&blend, card("BLEND", size));
        for (name, exact, nodes) in &scenes {
            for supersample in [1, 2, 3] {
                let drawn = assert_drawn_where_half_covered(
                    &mut renderer,
                    (nodes, &media),
                    (16, supersample),
                    &["normal"],
                    *exact,
                    &format!("{name}, {size} texels across"),
                );
                assert!(
                    (1..256).contains(&drawn),
                    "{name}: {drawn} pixels are drawn"
                );
            }
        }
    }
}

/// A plane facing +Z, `size` units across, at `position`.
fn plane_shape(id: u32, size: f64, position: [f64; 3]) -> Value {
    json!({ "id": id, "type": "shape_3d", "in": {}, "params": {
        "shape": "plane", "size": [size, 1, size], "rotation": [90, 0, 0], "position": position } })
}

#[test]
fn a_nearest_plane_shows_only_whole_texels_magnified_or_minified() {
    let gpu = gpu();
    // How many pixels inside the plane blend the checker's black and white.
    let blended = |(composition, media): (Composition, TestMedia)| {
        let frame = render(&mut gpu.renderer(), &composition, 0.0, &media);
        let pixels = interior(&frame);
        assert!(
            pixels.len() > 1000,
            "the plane covers {} pixels",
            pixels.len()
        );
        pixels
            .iter()
            .filter(|&&(x, y)| (2..254).contains(&frame.pixel(x, y)[0]))
            .count()
    };
    // Eight texels across 64 pixels.
    let magnified = render_3d_with(
        json!({ "supersample": 1 }),
        vec![
            plate(10),
            plane(1, 10, json!({ "width": 4, "sampling": "nearest" })),
            ortho(2, json!({})),
            merge(3, &[1, 2], json!({})),
        ],
    );
    let media = TestMedia::default().image("plate", 8, 8, checker(8));
    assert_eq!(blended((magnified.into(), media)), 0);
    assert_eq!(blended(tilted_plane(checker(512), 512, 1, "nearest")), 0);
}

/// A `size` square raster on a model's long thin `screen` rectangle, rolled to run corner to
/// corner of a 160 pixel frame, with `supersample` 1.
fn model_screen(pixels: Vec<u8>, size: u32) -> (Composition, TestMedia) {
    let tv = quads(
        json!([unlit("screen", [0.0, 1.0, 0.0, 1.0])]),
        &[([-2.0, -0.35, 2.0, 0.35], 0)],
    );
    let nodes = json!([
        plate(10),
        {
            "id": 1, "type": "model_3d", "in": { "texture": 10 },
            "params": { "source": "tv.glb", "texture_material": "screen", "rotation": [0, 0, 45] },
        },
        ortho(2, json!({})),
        merge(3, &[1, 2], json!({})),
        { "id": 100, "type": "render_3d", "in": { "scene": 3 },
          "params": { "supersample": 1, "width": 160, "height": 160 } },
    ]);
    (
        scene((160, 160), nodes).into(),
        TestMedia::default()
            .image("plate", size, size, pixels)
            .model("tv.glb", tv),
    )
}

#[test]
fn a_models_raster_is_filtered_where_a_thin_diagonal_surface_squeezes_it() {
    let gpu = gpu();
    // The rectangle's bounds are 133 pixels across each way, more than the raster's 96 texels,
    // but its 96 texels cover only 28 pixels across its width.
    let render_screen = |pixels: Vec<u8>| {
        let (composition, media) = model_screen(pixels, 96);
        render(&mut gpu.renderer(), &composition, 0.0, &media)
    };
    let frame = render_screen(checker(96));
    let pixels = interior(&frame);
    assert!(
        pixels.len() > 500,
        "the surface covers {} pixels",
        pixels.len()
    );
    // Aliased, the checker's squares come and go from pixel to pixel; filtered, they stay as
    // even a grey as the filter's taps make them.
    let values: Vec<f64> = pixels
        .iter()
        .map(|&(x, y)| f64::from(frame.pixel(x, y)[0]))
        .collect();
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    let spread = values.iter().map(|v| (v - mean).abs()).sum::<f64>() / values.len() as f64;
    assert!(spread < 12.0, "pixels are {spread} levels from their mean");
}

#[test]
fn a_raster_shown_at_its_own_size_is_not_filtered() {
    let gpu = gpu();
    let pixels = checker(64);
    let scene = render_3d_with(
        json!({ "supersample": 1 }),
        vec![
            plate(10),
            plane(1, 10, json!({ "width": 4 })),
            ortho(2, json!({})),
            merge(3, &[1, 2], json!({})),
        ],
    );
    let frame = render(
        &mut gpu.renderer(),
        &scene.into(),
        0.0,
        &TestMedia::default().image("plate", 64, 64, pixels.clone()),
    );
    let worst = frame
        .rgba
        .iter()
        .zip(&pixels)
        .map(|(shown, texel)| shown.abs_diff(*texel))
        .max()
        .unwrap();
    assert!(
        worst <= 2,
        "a plane at one texel to a pixel is off by {worst}"
    );
}

#[test]
fn a_changing_raster_gets_mips_only_while_it_is_shown_smaller_than_it_is() {
    let gpu = gpu();
    // The steady passes a frame records with a raster that changes every frame, shown by a plane
    // `width` units across to an orthographic camera that sees 4 units, or from `distance` away
    // by a perspective one.
    let passes = |width: u32, distance: Option<f64>| {
        let camera = match distance {
            Some(z) => json!({ "id": 2, "type": "camera_3d", "params": { "position": [0, 0, z] } }),
            None => ortho(2, json!({})),
        };
        let composition: Composition = scene(
            (256, 256),
            json!([
                { "id": 10, "type": "background",
                  "params": { "paint": "=rgb(frame * 30, 99, 200)" } },
                plane(1, 10, json!({ "width": width })),
                camera,
                merge(3, &[1, 2], json!({})),
                { "id": 100, "type": "render_3d", "params": {}, "in": { "scene": 3 } },
            ]),
        )
        .frames(4)
        .into();
        let mut renderer = gpu.renderer();
        let media = TestMedia::default();
        (0..4)
            .map(|frame| {
                render(&mut renderer, &composition, f64::from(frame), &media);
                renderer.recorded_pass_count()
            })
            .last()
            .unwrap()
    };
    // A texel to a pixel, and half a texel to a pixel, take no more passes than one another.
    let unfiltered = passes(4, None);
    assert_eq!(passes(8, None), unfiltered);
    assert!(
        passes(8, Some(60.0)) >= unfiltered + 3,
        "a plane far away has mips made each frame"
    );
}

#[test]
fn mips_of_a_raster_that_stays_the_same_are_made_once() {
    let gpu = gpu();
    let passes = |source: Value, media: TestMedia| {
        let composition: Composition = scene(
            (256, 256),
            json!([
                source,
                plane(1, 10, json!({ "width": 8, "position": [0, 0, -30] })),
                { "id": 2, "type": "camera_3d",
                  "params": { "position": "=vec3(frame * 0.1, 0, 5)" } },
                merge(3, &[1, 2], json!({})),
                { "id": 100, "type": "render_3d", "params": {}, "in": { "scene": 3 } },
            ]),
        )
        .frames(4)
        .into();
        let mut renderer = gpu.renderer();
        (0..4)
            .map(|frame| {
                render(&mut renderer, &composition, f64::from(frame), &media);
                renderer.recorded_pass_count()
            })
            .collect::<Vec<_>>()
    };
    let image =
        json!({ "id": 10, "type": "media_in", "params": { "kind": "image", "source": "plate" } });
    let still = passes(
        image,
        TestMedia::default().image("plate", 512, 512, checker(512)),
    );
    assert!(
        still[0] > still[1],
        "the first frame makes the mips: {still:?}"
    );
    assert!(
        still[1..].iter().all(|&count| count == still[1]),
        "{still:?}"
    );
    let changing = json!({ "id": 10, "type": "background", "params": { "paint": "=rgb(frame * 30, 99, 200)" } });
    let changing = passes(changing, TestMedia::default());
    assert!(
        changing[1..].iter().all(|&count| count == changing[1]) && changing[1] > still[1],
        "a raster that changes has its mips made every frame: {changing:?} against {still:?}"
    );
}
