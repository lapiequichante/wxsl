//! What is compiled ahead of a frame draws the frame it would have: WGSL kept
//! from an earlier run, and pipelines created by `Renderer::prepare_frame`.

use std::time::Duration;

use wxsl::core::lighting::{LightingSet, DEFAULT_MODELS};
use wxsl::core::node::Value;
use wxsl::core::scene::Scene;
use wxsl::render::gpu::{GpuContext, OffscreenTarget};
use wxsl::render::{
    CompileStats, CompiledShaders, Environment, RenderRequest, Renderer, ShaderLibrary,
    TargetConfig,
};
use wxsl::scene::{SceneImage, SceneResources};

const STILL_LIFE: &str = include_str!("fixtures/0.1.0/still_life.scene.json");
const SIZE: u32 = 96;

mod probe;

struct Stage {
    renderer: Renderer,
    resources: SceneResources,
    environment: Environment,
    target: OffscreenTarget,
}

impl Stage {
    fn new(gpu: &GpuContext, library: ShaderLibrary) -> Self {
        let scene: Scene = serde_json::from_str(STILL_LIFE).expect("a scene");
        let target = OffscreenTarget::new(&gpu.device, SIZE, SIZE);
        let mut renderer = Renderer::new(
            &gpu.device,
            library,
            TargetConfig::new(SIZE, SIZE, target.format()),
        )
        .expect("a renderer");
        renderer
            .set_lighting(LightingSet::new(DEFAULT_MODELS.iter().copied()).expect("a set"))
            .expect("shipped models");
        let mut resources = SceneResources::load_with_lighting(
            &gpu.device,
            &scene,
            &wxsl::stdlib::registry(),
            None,
            renderer.lighting(),
        )
        .expect("the scene loads");
        resources.set_images(vec![SceneImage::Rgba8 {
            width: 1,
            height: 1,
            pixels: vec![230, 220, 200, 255],
        }]);
        resources
            .create_bindings(&gpu.device, &gpu.queue, &mut renderer)
            .expect("binds");
        resources.upload(&gpu.device, &gpu.queue).expect("uploads");
        resources
            .instance_attributes_mut(0)
            .expect("the cube")
            .set("instance_tint", Value::Vec3([0.9, 1.0, 0.8]));
        Stage {
            renderer,
            resources,
            environment: wxsl::scene::environment(&scene, 1.0).expect("an environment"),
            target,
        }
    }

    fn prepare(&mut self, gpu: &GpuContext) {
        self.renderer
            .prepare_frame(&gpu.device, &self.environment, &self.resources.draw_list())
            .expect("prepares");
    }

    fn draw(&mut self, gpu: &GpuContext) -> Vec<u8> {
        self.renderer
            .render(
                &gpu.device,
                &gpu.queue,
                &RenderRequest {
                    view: self.target.view(),
                    environment: &self.environment,
                    draws: &self.resources.draw_list(),
                },
            )
            .expect("renders");
        gpu.wait();
        self.target.read_rgba8(&gpu.device, &gpu.queue)
    }

    fn stats(&self) -> CompileStats {
        self.renderer.compile_stats()
    }
}

#[test]
fn a_prepared_frame_only_bakes_its_table_and_looks_the_same() {
    let Some(gpu) = probe::gpu() else { return };
    let expected = Stage::new(&gpu, wxsl::stdlib_library()).draw(&gpu);

    let mut stage = Stage::new(&gpu, wxsl::stdlib_library());
    stage.prepare(&gpu);
    while let Some(progress) = stage.renderer.preparing(&gpu.device) {
        assert!(progress.done <= progress.total);
        std::thread::sleep(Duration::from_millis(1));
    }
    let prepared = stage.stats();
    assert!(prepared.pipelines > 0);
    assert!(stage.draw(&gpu) == expected, "a prepared frame differs");
    let drawn = stage.stats();
    // The environment BRDF table is baked by the first render itself.
    assert_eq!(drawn.modules, prepared.modules + 1);
    assert_eq!(drawn.pipelines, prepared.pipelines + 1);

    // Dropped, the pipelines are made again from the shaders that are kept.
    stage.renderer.drop_pipelines();
    assert!(stage.draw(&gpu) == expected, "a frame drawn again differs");
    let again = stage.stats();
    assert_eq!(again.modules, drawn.modules);
    assert_eq!(again.pipelines, drawn.pipelines + prepared.pipelines);
}

#[test]
fn a_frame_drawn_at_once_waits_for_its_pipelines() {
    let Some(gpu) = probe::gpu() else { return };
    let expected = Stage::new(&gpu, wxsl::stdlib_library()).draw(&gpu);
    let mut stage = Stage::new(&gpu, wxsl::stdlib_library());
    stage.prepare(&gpu);
    assert!(stage.draw(&gpu) == expected);
}

#[test]
fn shaders_kept_from_a_run_are_not_compiled_in_the_next() {
    let Some(gpu) = probe::gpu() else { return };
    let library = wxsl::stdlib_library();
    library.record_compiled();
    let expected = Stage::new(&gpu, library.clone()).draw(&gpu);
    let file = library.compiled().to_bytes();
    let compiled = CompiledShaders::from_bytes(&file).expect("reads back");
    assert!(!compiled.is_empty());

    let mut library = wxsl::stdlib_library();
    library.use_compiled(compiled.clone());
    let mut stage = Stage::new(&gpu, library);
    assert!(stage.draw(&gpu) == expected, "the shaders kept differ");
    let stats = stage.stats();
    assert_eq!(stats.module_parses, 0);
    assert_eq!(stats.compiled_ahead, stats.modules);

    // A library that changed since, by a module no shader even uses, takes
    // nothing from the file.
    let mut library = wxsl::stdlib_library();
    library.use_compiled(compiled);
    library.insert("package::test::added", "fn added() -> f32 { return 1.0; }");
    let mut stage = Stage::new(&gpu, library);
    assert!(stage.draw(&gpu) == expected);
    let stats = stage.stats();
    assert_eq!(stats.compiled_ahead, 0);
    assert!(stats.module_parses > 0);
}
