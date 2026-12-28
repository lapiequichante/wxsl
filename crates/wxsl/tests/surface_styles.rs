//! The surface styles on a device: the same scene and the same materials,
//! restyled by the frame. The set's validation and the generated text are in
//! `wxsl-core`, and every style's module compiles in `wxsl-stdlib`'s
//! `lighting_models`.

use std::collections::BTreeSet;

use wxsl::core::lighting::{LightingSet, DEFAULT_MODELS};
use wxsl::core::node::Value;
use wxsl::core::scene::Scene;
use wxsl::core::style::{PHOTOREAL, STYLES};
use wxsl::render::effect::stylize;
use wxsl::render::gpu::{GpuContext, OffscreenTarget};
use wxsl::render::pass::{Attachment, PassKind, ResourceDesc};
use wxsl::render::types::{Color, TextureFormat};
use wxsl::render::{RenderGraph, RenderRequest, Renderer, TargetConfig};
use wxsl::scene::{SceneImage, SceneResources};

const FORWARD: &str = include_str!("fixtures/0.1.0/forward.pipeline.json");
const DEFERRED: &str = include_str!("fixtures/0.1.0/deferred.pipeline.json");
const STILL_LIFE: &str = include_str!("fixtures/0.1.0/still_life.scene.json");

const SIZE: u32 = 128;
/// The pixelate test's pixels.
const PIXEL: u32 = 8;

mod probe;

/// Draw the still life through a pipeline document, in `style`; `None` is a
/// lighting set with no style compiled in. `finish` edits the pass list.
fn draw(
    gpu: &GpuContext,
    pipeline: &str,
    style: Option<&str>,
    finish: impl Fn(&mut RenderGraph),
) -> Vec<u8> {
    let scene = serde_json::from_str(STILL_LIFE).expect("a scene");
    draw_scene(gpu, pipeline, &scene, style, finish)
}

/// [`draw`], of any scene.
fn draw_scene(
    gpu: &GpuContext,
    pipeline: &str,
    scene: &Scene,
    style: Option<&str>,
    finish: impl Fn(&mut RenderGraph),
) -> Vec<u8> {
    let mut lighting = LightingSet::new(
        DEFAULT_MODELS
            .iter()
            .copied()
            .filter(|model| ["wxsl.pbr", "wxsl.sheen"].contains(&model.name)),
    )
    .expect("a set");
    if style.is_some() {
        lighting = lighting
            .with_styles(STYLES.iter().copied())
            .expect("shipped styles");
    }
    let target = OffscreenTarget::new(&gpu.device, SIZE, SIZE);
    let mut renderer = Renderer::new(
        &gpu.device,
        &gpu.queue,
        wxsl::stdlib_library(),
        TargetConfig::new(SIZE, SIZE, target.format()),
    )
    .expect("a renderer");
    renderer.set_lighting(lighting).expect("shipped models");
    if let Some(style) = style {
        renderer.set_surface_style(style).expect("compiled in");
    }
    let mut passes = wxsl::render::compile_pipeline(
        &serde_json::from_str(pipeline).expect("a pipeline"),
        &wxsl::render::document_registry(renderer.effects()),
        renderer.effects(),
        renderer.pipeline_config(),
    )
    .expect("the pipeline compiles");
    finish(&mut passes);
    renderer.set_graph(passes).expect("the pipeline runs");
    let mut resources = SceneResources::load_with_lighting(
        &gpu.device,
        scene,
        &wxsl::stdlib::registry(),
        None,
        renderer.lighting(),
    )
    .expect("the scene loads");
    // The scene's one image, which its host supplies: a 2x2 stripe.
    resources.set_images(vec![SceneImage::Rgba8 {
        width: 2,
        height: 2,
        pixels: [[230, 220, 200, 255], [90, 60, 40, 255]]
            .iter()
            .flat_map(|texel| [*texel, *texel])
            .flatten()
            .collect(),
    }]);
    resources
        .create_bindings(&gpu.device, &gpu.queue, &mut renderer)
        .expect("binds");
    resources.upload(&gpu.device, &gpu.queue).expect("uploads");
    // The per-instance colour the marble declares, which its host sets.
    resources
        .instance_attributes_mut(0)
        .expect("the cube")
        .set("instance_tint", Value::Vec3([0.9, 1.0, 0.8]));
    let environment = wxsl::scene::environment(scene, 1.0).expect("an environment");
    let draws = resources.draw_list();
    let request = RenderRequest::new(target.view(), &environment, &draws);
    renderer.render(&request).expect("renders");
    if let Some(style) = style {
        // Every other style is ready too: switching compiles nothing.
        let compiled = renderer.compile_stats();
        for other in STYLES.iter().map(|other| other.name).chain([style]) {
            renderer.set_surface_style(other).expect("compiled in");
            renderer.render(&request).expect("renders");
        }
        // Cache hits count lookups, even when no shader is compiled.
        let mut after = renderer.compile_stats();
        after.variant_hits = compiled.variant_hits;
        assert_eq!(after, compiled, "a switch compiled");
    }
    gpu.wait();
    target.read_rgba8(&gpu.device, &gpu.queue)
}

/// `WXSL_TEST_IMAGES=<dir>` keeps what a test drew.
fn keep(name: &str, image: &[u8]) {
    if let Some(directory) = std::env::var_os("WXSL_TEST_IMAGES") {
        let path = std::path::Path::new(&directory).join(format!("{name}.png"));
        image::save_buffer(path, image, SIZE, SIZE, image::ColorType::Rgba8).expect("saves");
    }
}

/// The mean difference between two images' colours, out of 255.
fn mean_gap(a: &[u8], b: &[u8]) -> f64 {
    let total: u64 = a
        .iter()
        .zip(b)
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    total as f64 / a.len() as f64
}

/// How many distinct colours the velvet sphere shows, left of the picture.
fn sphere_colours(image: &[u8]) -> usize {
    let mut colours = BTreeSet::new();
    for y in 36..66 {
        for x in 6..34 {
            let at = ((y * SIZE + x) * 4) as usize;
            colours.insert([image[at], image[at + 1], image[at + 2]]);
        }
    }
    colours.len()
}

#[test]
fn a_style_compiled_in_changes_nothing_until_the_frame_asks() {
    let Some(gpu) = probe::gpu() else { return };
    for (name, pipeline) in [("forward", FORWARD), ("deferred", DEFERRED)] {
        let plain = draw(&gpu, pipeline, None, |_| {});
        let ready = draw(&gpu, pipeline, Some(PHOTOREAL), |_| {});
        let worst = plain.iter().zip(&ready).map(|(a, b)| a.abs_diff(*b)).max();
        keep(&format!("{name}-photoreal"), &ready);
        assert!(worst <= Some(1), "{name}: off by {worst:?}");
    }
}

#[test]
fn both_pipelines_draw_each_style_alike_and_unlike_the_others() {
    let Some(gpu) = probe::gpu() else { return };
    let photoreal = draw(&gpu, FORWARD, None, |_| {});
    let mut drawn = vec![photoreal];
    // Pixel art shares the toon's light; its own test is below.
    for style in STYLES
        .iter()
        .map(|style| style.name)
        .filter(|name| *name != "wxsl.pixel_art")
    {
        let forward = draw(&gpu, FORWARD, Some(style), |_| {});
        let deferred = draw(&gpu, DEFERRED, Some(style), |_| {});
        keep(&format!("forward-{style}"), &forward);
        keep(&format!("deferred-{style}"), &deferred);
        let gap = mean_gap(&forward, &deferred);
        println!("{style}: forward and deferred {gap:.2} apart");
        assert!(gap < 1.5, "{style}: the pipelines are {gap} apart");
        for other in &drawn {
            let gap = mean_gap(&forward, other);
            assert!(gap > 0.5, "{style} is only {gap} from another style");
        }
        drawn.push(forward);
    }
}

#[test]
fn one_material_can_be_in_a_style_of_its_own() {
    let Some(gpu) = probe::gpu() else { return };
    let plain: Scene = serde_json::from_str(STILL_LIFE).expect("a scene");
    let mut all = plain.clone();
    let mut one = plain.clone();
    for material in &mut all.materials {
        material.config.style = Some("wxsl.toon".to_string());
    }
    // The velvet's material, whose sphere is left of the picture.
    let velvet = one
        .materials
        .iter_mut()
        .find(|material| material.name.contains("velvet"))
        .expect("the velvet");
    velvet.config.style = Some("toon".to_string());

    let mut drawn = Vec::new();
    for (name, pipeline) in [("forward", FORWARD), ("deferred", DEFERRED)] {
        let picture =
            |scene: &Scene, style: &str| draw_scene(&gpu, pipeline, scene, Some(style), |_| {});
        let toon = picture(&plain, "wxsl.toon");
        let photoreal = picture(&plain, PHOTOREAL);
        // Every material asking is the frame asking, and the frame wins.
        assert!(mean_gap(&picture(&all, PHOTOREAL), &toon) < 0.01, "{name}");
        let clay = picture(&plain, "wxsl.clay");
        assert!(mean_gap(&picture(&all, "wxsl.clay"), &clay) < 0.01);

        let mixed = picture(&one, PHOTOREAL);
        keep(&format!("{name}-one-toon"), &mixed);
        let bands = sphere_colours(&mixed);
        assert_eq!(bands, sphere_colours(&toon), "{name}: the sphere is a toon");
        assert!(bands * 2 < sphere_colours(&photoreal));
        assert!(mean_gap(&mixed, &toon) > 0.5, "{name}: the rest is not");
        drawn.push(mixed);
    }
    assert!(mean_gap(&drawn[0], &drawn[1]) < 1.5);
}

#[test]
fn the_toon_lights_a_sphere_in_a_few_flat_bands() {
    let Some(gpu) = probe::gpu() else { return };
    let smooth = sphere_colours(&draw(&gpu, FORWARD, None, |_| {}));
    let toon = draw(&gpu, FORWARD, Some("wxsl.toon"), |_| {});
    let bands = sphere_colours(&toon);
    println!("{smooth} colours smooth, {bands} in bands");
    assert!(bands * 2 < smooth, "{bands} colours against {smooth}");
}

#[test]
fn graphite_draws_in_grey_and_paper_warms_the_drawing() {
    let Some(gpu) = probe::gpu() else { return };
    let graphite = Some("wxsl.graphite");
    let plain = draw(&gpu, FORWARD, graphite, |_| {});
    let paper = draw(&gpu, FORWARD, graphite, |graph| {
        let tonemap = tonemap_pass(graph);
        let lit = graph.passes()[tonemap].reads[0].resource;
        let drawing = stylize::paper(graph, lit, "paper");
        graph.pass_mut(tonemap).unwrap().reads[0].resource = drawing;
    });
    keep("graphite-paper", &paper);
    // The velvet sphere is a lit surface, away from the background.
    let at = ((50 * SIZE + 20) * 4) as usize;
    // But for the faint tint that carries the material's lightness.
    assert!(plain[at].abs_diff(plain[at + 2]) <= 8);
    assert!(paper[at] > paper[at + 2]);
    let gap = mean_gap(&plain, &paper);
    assert!(gap > 0.3, "{gap}");
}

#[test]
fn the_outline_traces_the_textures_of_a_graphite_drawing() {
    let Some(gpu) = probe::gpu() else { return };
    let inked = |style: &str, texture: f32| {
        draw(&gpu, FORWARD, Some(style), |graph| {
            let tonemap = tonemap_pass(graph);
            let lit = graph.passes()[tonemap].reads[0].resource;
            let depth = graph
                .passes()
                .iter()
                .filter_map(|pass| pass.depth.as_ref())
                .next_back()
                .expect("a depth")
                .resource;
            let into = graph.resource(ResourceDesc::color("inked", TextureFormat::Rgba16Float));
            stylize::outline(graph, lit, depth, into, 1.5, "ink");
            let last = graph.passes().len() - 1;
            let ink = graph.pass_mut(last).unwrap();
            ink.parameters.insert("texture".into(), Value::F32(texture));
            graph.pass_mut(tonemap).unwrap().reads[0].resource = into;
        })
    };
    let plain = inked("wxsl.graphite", 0.0);
    let traced = inked("wxsl.graphite", 1.0);
    keep("graphite-traced", &traced);
    // Ink only darkens, and draws lines rather than washing the frame.
    assert!(traced
        .iter()
        .zip(&plain)
        .all(|(a, b)| *a <= b.saturating_add(1)));
    let pixels = (SIZE * SIZE) as usize;
    let lines = (0..pixels).filter(|at| plain[at * 4].abs_diff(traced[at * 4]) > 20);
    let lines = lines.count();
    println!("{lines} pixels of texture ink");
    assert!(lines > 50 && lines < pixels / 4, "{lines} pixels inked");
}

#[test]
fn a_watercolor_keeps_its_colours_and_bleeds() {
    let Some(gpu) = probe::gpu() else { return };
    let painted = |bleed: Option<f32>| {
        draw(&gpu, FORWARD, Some("wxsl.watercolor"), |graph| {
            let Some(bleed) = bleed else { return };
            let tonemap = tonemap_pass(graph);
            let lit = graph.passes()[tonemap].reads[0].resource;
            let wet = stylize::watercolor(graph, lit, "wet");
            let last = graph.passes().len() - 1;
            let pass = graph.pass_mut(last).unwrap();
            for (name, value) in [("bleed", bleed), ("rim", 0.0)] {
                pass.parameters.insert(name.into(), Value::F32(value));
            }
            graph.pass_mut(tonemap).unwrap().reads[0].resource = wet;
        })
    };
    let dry = painted(None);
    let still = painted(Some(0.0));
    let wet = painted(Some(4.0));
    keep("watercolor", &dry);
    keep("watercolor-wet", &wet);
    // Nothing moves without bleed, and it softens the edges.
    let gap = mean_gap(&dry, &still);
    assert!(gap < 0.6, "{gap}");
    let steps = |image: &[u8]| -> u64 {
        (0..image.len() - 4)
            .map(|at| u64::from(image[at].abs_diff(image[at + 4])))
            .sum()
    };
    println!("{} of edges dry, {} wet", steps(&dry), steps(&wet));
    assert!(steps(&wet) < steps(&dry));
    let colourful = wet
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|texel| texel[0].abs_diff(texel[2]) > 24)
        .count();
    assert!(colourful > 200, "{colourful} coloured pixels");
}

#[test]
fn the_printed_and_neon_styles_keep_to_their_inks() {
    let Some(gpu) = probe::gpu() else { return };
    let share = |image: &[u8], test: &dyn Fn(&[u8; 4]) -> bool| {
        let texels = image.as_chunks::<4>().0;
        texels.iter().filter(|texel| test(texel)).count() as f64 / texels.len() as f64
    };
    let drawn = |name: &str| {
        // The same inks whichever way the frame is shaded.
        [FORWARD, DEFERRED].map(|pipeline| {
            let image = draw(&gpu, pipeline, Some(&format!("wxsl.{name}")), |_| {});
            keep(name, &image);
            image
        })
    };
    for image in drawn("blueprint") {
        assert!(share(&image, &|t| t[2] >= t[0]) > 0.95);
    }
    for image in drawn("manga") {
        assert!(share(&image, &|t| t[0].abs_diff(t[2]) < 12) > 0.95);
        assert!(share(&image, &|t| t[0] < 60) > 0.02, "no ink");
        assert!(share(&image, &|t| t[0] > 200) > 0.02, "no paper");
    }
    for (comic, riso) in drawn("comic").iter().zip(&drawn("risograph")) {
        assert!(mean_gap(comic, riso) > 4.0);
    }
    for image in drawn("neon") {
        assert!(share(&image, &|t| t[0].max(t[1]).max(t[2]) < 90) > 0.3);
    }
}

#[test]
fn a_print_out_of_line_shifts_its_inks_only() {
    let Some(gpu) = probe::gpu() else { return };
    let shifted = |offset: f32| {
        draw(&gpu, FORWARD, Some("wxsl.risograph"), |graph| {
            let tonemap = tonemap_pass(graph);
            let lit = graph.passes()[tonemap].reads[0].resource;
            let print = stylize::misregister(graph, lit, "plates");
            let last = graph.passes().len() - 1;
            let pass = graph.pass_mut(last).unwrap();
            pass.parameters.insert("offset".into(), Value::F32(offset));
            graph.pass_mut(tonemap).unwrap().reads[0].resource = print;
        })
    };
    let plain = draw(&gpu, FORWARD, Some("wxsl.risograph"), |_| {});
    assert!(mean_gap(&plain, &shifted(0.0)) < 0.6);
    assert!(mean_gap(&plain, &shifted(3.0)) > 1.0);
}

fn tonemap_pass(graph: &RenderGraph) -> usize {
    graph
        .passes()
        .iter()
        .position(
            |pass| matches!(&pass.kind, PassKind::Screen { effect } if effect == "wxsl.tonemap"),
        )
        .expect("a tonemap")
}

#[test]
fn outlines_and_pixels_finish_the_frame() {
    let Some(gpu) = probe::gpu() else { return };
    let plain = draw(&gpu, FORWARD, Some("wxsl.pixel_art"), |_| {});
    let pixels = |palette: f32| {
        draw(&gpu, FORWARD, Some("wxsl.pixel_art"), |graph| {
            let hdr = |name: &str| ResourceDesc::color(name, TextureFormat::Rgba16Float);
            let depth = graph
                .passes()
                .iter()
                .filter_map(|pass| pass.depth.as_ref().map(|depth| depth.resource))
                .next_back()
                .expect("a depth");
            let tonemap = tonemap_pass(graph);
            let lit = graph.passes()[tonemap].reads[0].resource;
            let inked = graph.resource(hdr("inked"));
            let encoded = graph.resource(hdr("encoded"));
            stylize::outline(graph, lit, depth, inked, 3.0, "outline");
            let pass = graph.pass_mut(tonemap).expect("the tonemap");
            pass.reads[0].resource = inked;
            let into = std::mem::replace(
                &mut pass.color[0],
                Attachment::clear(encoded, Color::TRANSPARENT),
            );
            stylize::pixelate(graph, encoded, into, PIXEL as f32, "pixelate");
            let last = graph.passes().len() - 1;
            let pass = graph.pass_mut(last).expect("the pixels");
            pass.parameters
                .insert("palette".into(), Value::F32(palette));
        })
    };
    for palette in 1..=3 {
        let image = pixels(palette as f32);
        let colors: BTreeSet<_> = image.as_chunks::<4>().0.iter().collect();
        assert!((3..=16).contains(&colors.len()), "{} colours", colors.len());
    }
    let image = pixels(0.0);
    keep("pixel-art", &image);
    let mut palette = BTreeSet::new();
    for y in 0..SIZE {
        for x in 0..SIZE {
            let texel = |x: u32, y: u32| {
                let at = ((y * SIZE + x) * 4) as usize;
                [image[at], image[at + 1], image[at + 2]]
            };
            let corner = texel(x / PIXEL * PIXEL, y / PIXEL * PIXEL);
            assert_eq!(texel(x, y), corner, "the pixel at {x}, {y} is not flat");
            palette.insert(corner);
        }
    }
    println!("{} colours", palette.len());
    assert!(
        (4..=64).contains(&palette.len()),
        "{} colours",
        palette.len()
    );
    assert!(mean_gap(&plain, &image) > 1.0);
}
