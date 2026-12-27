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
    let scene: Scene = serde_json::from_str(STILL_LIFE).expect("a scene");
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
        &scene,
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
    let environment = wxsl::scene::environment(&scene, 1.0).expect("an environment");
    let draws = resources.draw_list();
    let request = RenderRequest {
        view: target.view(),
        environment: &environment,
        draws: &draws,
    };
    renderer
        .render(&gpu.device, &gpu.queue, &request)
        .expect("renders");
    if let Some(style) = style {
        // Every other style is ready too: switching compiles nothing.
        let compiled = renderer.compile_stats();
        for other in STYLES.iter().map(|other| other.name).chain([style]) {
            renderer.set_surface_style(other).expect("compiled in");
            renderer
                .render(&gpu.device, &gpu.queue, &request)
                .expect("renders");
        }
        assert_eq!(renderer.compile_stats(), compiled, "a switch compiled");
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
    for style in ["wxsl.toon", "wxsl.low_poly", "wxsl.clay"] {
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
fn the_toon_lights_a_sphere_in_a_few_flat_bands() {
    let Some(gpu) = probe::gpu() else { return };
    let smooth = sphere_colours(&draw(&gpu, FORWARD, None, |_| {}));
    let toon = draw(&gpu, FORWARD, Some("wxsl.toon"), |_| {});
    let bands = sphere_colours(&toon);
    println!("{smooth} colours smooth, {bands} in bands");
    assert!(bands * 2 < smooth, "{bands} colours against {smooth}");
}

#[test]
fn outlines_and_pixels_finish_the_frame() {
    let Some(gpu) = probe::gpu() else { return };
    let plain = draw(&gpu, FORWARD, Some("wxsl.pixel_art"), |_| {});
    let image = draw(&gpu, FORWARD, Some("wxsl.pixel_art"), |graph| {
        let hdr = |name: &str| ResourceDesc::color(name, TextureFormat::Rgba16Float);
        let depth = graph
            .passes()
            .iter()
            .filter_map(|pass| pass.depth.as_ref().map(|depth| depth.resource))
            .next_back()
            .expect("a depth");
        let tonemap = graph
            .passes()
            .iter()
            .position(|pass| {
                matches!(&pass.kind, PassKind::Screen { effect } if effect == "wxsl.tonemap")
            })
            .expect("a tonemap");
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
    });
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
