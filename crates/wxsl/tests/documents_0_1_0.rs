//! Documents saved by 0.1.0 load unchanged and draw the same picture.
//!
//! The files under `fixtures/0.1.0/` are frozen (see their README). A
//! failure here is a file a user can no longer open, or one that now looks
//! different: fix the reader, not the fixture. Loading needs no device; the
//! picture skips without an adapter.

use wxsl::core::graph::Graph;
use wxsl::core::lighting::{LightingSet, DEFAULT_MODELS};
use wxsl::core::node::Value;
use wxsl::core::scene::{MeshSource, Scene, SceneLightKind, Tags};
use wxsl::render::gpu::{GpuContext, OffscreenTarget};
use wxsl::render::{RenderRequest, Renderer, TargetConfig};
use wxsl::scene::{SceneImage, SceneResources};

const GRAPH: &str = include_str!("fixtures/0.1.0/graph.wxsl.json");
const FORWARD: &str = include_str!("fixtures/0.1.0/forward.pipeline.json");
const DEFERRED: &str = include_str!("fixtures/0.1.0/deferred.pipeline.json");
const STILL_LIFE: &str = include_str!("fixtures/0.1.0/still_life.scene.json");
const EVERY_FIELD: &str = include_str!("fixtures/0.1.0/every_field.scene.json");

fn graph(text: &str) -> Graph {
    serde_json::from_str(text).expect("a 0.1.0 graph parses")
}

fn scene(text: &str) -> Scene {
    serde_json::from_str(text).expect("a 0.1.0 scene parses")
}

#[test]
fn graphs_and_pipelines_load_and_survive_a_save() {
    for text in [GRAPH, FORWARD, DEFERRED] {
        let loaded = graph(text);
        let saved = serde_json::to_string(&loaded).expect("serializes");
        assert_eq!(graph(&saved), loaded, "{}", loaded.name());
    }
}

#[test]
fn scenes_load_and_survive_a_save() {
    for text in [STILL_LIFE, EVERY_FIELD] {
        let loaded = scene(text);
        let saved = serde_json::to_string(&loaded).expect("serializes");
        assert_eq!(scene(&saved), loaded, "{}", loaded.name);
    }
}

#[test]
fn a_scenes_fields_keep_their_meaning() {
    let still_life = scene(STILL_LIFE);
    assert!(still_life.validate().is_empty());
    let [marble, velvet, paint, floor] = &still_life.materials[..] else {
        panic!("four materials");
    };
    assert!(marble.config.cast_shadow && marble.config.receive_shadow);
    assert_eq!(velvet.config.model.as_deref(), Some("wxsl.sheen"));
    assert_eq!(
        velvet.bindings.params["tint"],
        Value::Vec3([0.05, 0.02, 0.3])
    );
    assert!(paint.config.double_sided);
    assert_eq!(paint.config.render_order, -1);
    assert!(!floor.config.cast_shadow && floor.config.receive_shadow);
    assert_eq!(
        still_life.instances[2].tags,
        Some(Tags::from_iter(["opaque", "outlined"]))
    );

    let every_field = scene(EVERY_FIELD);
    let glass = &every_field.materials[0].config;
    assert!(glass.forward_shaded && !glass.bakes);
    assert_eq!(glass.max_layers, 4);
    assert_eq!(
        every_field.meshes[0].source,
        MeshSource::File {
            path: "car.glb".into(),
            primitive: Some(1)
        }
    );
    let environment = every_field.environment.expect("an environment");
    assert_eq!(environment.cameras.len(), 2);
    assert_eq!(
        environment.lights[0].kind,
        SceneLightKind::Spot {
            inner_angle: 0.2,
            outer_angle: 0.4
        }
    );
}

const SIZE: u32 = 128;
/// The picture is compared as the mean colour of this many cells a side:
/// coarse enough for two drivers to agree on, fine enough to notice a light,
/// a material or the camera moving.
const CELLS: u32 = 8;
/// How far a cell's channel may be from 0.1.0's, out of 255.
const TOLERANCE: i32 = 2;

/// The mean RGB of each cell, row by row.
fn cells(image: &[u8]) -> Vec<[u8; 3]> {
    let edge = SIZE / CELLS;
    let mut out = Vec::new();
    for row in 0..CELLS {
        for column in 0..CELLS {
            let mut sum = [0u32; 3];
            for y in row * edge..(row + 1) * edge {
                for x in column * edge..(column + 1) * edge {
                    let at = ((y * SIZE + x) * 4) as usize;
                    for (total, value) in sum.iter_mut().zip(&image[at..at + 3]) {
                        *total += u32::from(*value);
                    }
                }
            }
            out.push(sum.map(|total| (total / (edge * edge)) as u8));
        }
    }
    out
}

/// Draw the still life through a pipeline document.
fn draw(gpu: &GpuContext, pipeline: &str) -> Vec<u8> {
    let scene = scene(STILL_LIFE);
    let lighting = LightingSet::new(
        DEFAULT_MODELS
            .iter()
            .copied()
            .filter(|model| ["wxsl.pbr", "wxsl.sheen"].contains(&model.name)),
    )
    .expect("a set");
    let target = OffscreenTarget::new(&gpu.device, SIZE, SIZE);
    let mut renderer = Renderer::new(
        &gpu.device,
        wxsl::stdlib_library(),
        TargetConfig::new(SIZE, SIZE, target.format()),
    )
    .expect("a renderer");
    renderer.set_lighting(lighting).expect("shipped models");
    let passes = wxsl::render::compile_pipeline(
        &graph(pipeline),
        &wxsl::render::document_registry(renderer.effects()),
        renderer.effects(),
        renderer.pipeline_config(),
    )
    .expect("the pipeline compiles");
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
    renderer
        .render(
            &gpu.device,
            &gpu.queue,
            &RenderRequest {
                view: target.view(),
                environment: &environment,
                draws: &resources.draw_list(),
            },
        )
        .expect("renders");
    gpu.wait();
    target.read_rgba8(&gpu.device, &gpu.queue)
}

#[test]
fn a_scene_draws_the_picture_it_drew_in_0_1_0() {
    let gpu = match pollster::block_on(GpuContext::headless()) {
        Ok(gpu) => gpu,
        Err(error) => {
            eprintln!("skipping GPU test: {error}");
            return;
        }
    };
    for (pipeline, expected) in [
        (FORWARD, include_str!("fixtures/0.1.0/forward.cells.json")),
        (DEFERRED, include_str!("fixtures/0.1.0/deferred.cells.json")),
    ] {
        let expected: Vec<[u8; 3]> = serde_json::from_str(expected).expect("cells");
        let drawn = cells(&draw(&gpu, pipeline));
        let worst = drawn
            .iter()
            .flatten()
            .zip(expected.iter().flatten())
            .map(|(a, b)| (i32::from(*a) - i32::from(*b)).abs())
            .max();
        assert!(
            drawn.len() == expected.len() && worst.is_some_and(|worst| worst <= TOLERANCE),
            "off by {worst:?}; drew {drawn:?}"
        );
    }
}
