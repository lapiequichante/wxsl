//! What is compiled ahead of a frame draws the frame it would have: WGSL kept
//! from an earlier run, and pipelines created by `Renderer::prepare_frame`.

use std::time::Duration;

use wxsl::core::lighting::{LightingSet, DEFAULT_MODELS};
use wxsl::core::node::Value;
use wxsl::core::scene::Scene;
use wxsl::render::gpu::{GpuContext, OffscreenTarget};
use wxsl::render::{
    CompileMode, CompileStats, CompiledShaders, Environment, Light, LightClass, RenderRequest,
    Renderer, ShaderLibrary, StockPipeline, TargetConfig,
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
        let scene = serde_json::from_str(STILL_LIFE).expect("a scene");
        Self::of(gpu, library, scene)
    }

    fn of(gpu: &GpuContext, library: ShaderLibrary, scene: Scene) -> Self {
        let target = OffscreenTarget::new(&gpu.device, SIZE, SIZE);
        let mut renderer = Renderer::new(
            &gpu.device,
            &gpu.queue,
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

    fn prepare(&mut self) {
        self.renderer
            .prepare_frame(&self.environment, &self.resources.draw_list())
            .expect("prepares");
    }

    fn draw(&mut self, gpu: &GpuContext) -> Vec<u8> {
        self.renderer
            .render(&RenderRequest::new(
                self.target.view(),
                &self.environment,
                &self.resources.draw_list(),
            ))
            .expect("renders");
        gpu.wait();
        self.target.read_rgba8(&gpu.device, &gpu.queue)
    }

    fn stats(&self) -> CompileStats {
        self.renderer.compile_stats()
    }
}

#[test]
fn a_prepared_frame_compiles_nothing_more_and_looks_the_same() {
    let Some(gpu) = probe::gpu() else { return };
    let expected = Stage::new(&gpu, wxsl::stdlib_library()).draw(&gpu);

    let mut stage = Stage::new(&gpu, wxsl::stdlib_library());
    stage.prepare();
    while let Some(progress) = stage.renderer.progress() {
        stage.renderer.poll().expect("nothing to refuse");
        assert!(progress.done <= progress.total);
        std::thread::sleep(Duration::from_millis(1));
    }
    let prepared = stage.stats();
    assert!(prepared.pipelines > 0);
    assert!(stage.draw(&gpu) == expected, "a prepared frame differs");
    let drawn = stage.stats();
    assert_eq!(drawn.modules, prepared.modules);
    assert_eq!(drawn.pipelines, prepared.pipelines);

    // Dropped, the pipelines are made again from the shaders that are kept.
    stage.renderer.drop_pipelines();
    assert!(stage.draw(&gpu) == expected, "a frame drawn again differs");
    let again = stage.stats();
    assert_eq!(again.modules, drawn.modules);
    // All but the environment BRDF table's, which is baked.
    assert_eq!(again.pipelines, 2 * drawn.pipelines - 1);
}

#[test]
fn materials_with_the_same_shader_share_their_pipelines() {
    let Some(gpu) = probe::gpu() else { return };
    let twice = |other: bool| {
        let mut json: serde_json::Value = serde_json::from_str(STILL_LIFE).expect("json");
        let mut material = json["materials"][0].clone();
        if other {
            // The name is in the generated WXSL, as a comment.
            material["graph"]["name"] = "another".into();
        }
        json["materials"][1] = material;
        let scene = serde_json::from_value(json).expect("a scene");
        let mut stage = Stage::of(&gpu, wxsl::stdlib_library(), scene);
        for instance in 0..stage.resources.draw_list().items().len() {
            let attributes = stage.resources.instance_attributes_mut(instance);
            attributes
                .expect("an instance")
                .set("instance_tint", Value::Vec3([1.0; 3]));
        }
        stage.draw(&gpu);
        stage.stats()
    };
    let (same, other) = (twice(false), twice(true));
    assert!(
        other.variants > same.variants,
        "the graphs are not told apart"
    );
    assert_eq!(other.pipelines, same.pipelines);
}

#[test]
fn a_frame_drawn_at_once_waits_for_its_pipelines() {
    let Some(gpu) = probe::gpu() else { return };
    let expected = Stage::new(&gpu, wxsl::stdlib_library()).draw(&gpu);
    let mut stage = Stage::new(&gpu, wxsl::stdlib_library());
    stage.prepare();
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
    assert_eq!(stats.compiled_ahead, stats.variants);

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

#[test]
fn a_progressive_frame_never_waits_and_ends_up_the_same() {
    let Some(gpu) = probe::gpu() else { return };
    let expected = Stage::new(&gpu, wxsl::stdlib_library()).draw(&gpu);

    let mut stage = Stage::new(&gpu, wxsl::stdlib_library());
    stage.renderer.set_compile_mode(CompileMode::Progressive);
    assert!(
        stage.draw(&gpu) != expected,
        "nothing was created ahead, so the first frame cannot be complete"
    );
    assert!(!stage.renderer.is_ready());
    // Each may find more to create: the passes behind the environment table.
    for _ in 0..3 {
        stage.renderer.wait_ready().expect("nothing to refuse");
        stage.draw(&gpu);
    }
    assert!(stage.renderer.is_ready());
    assert!(stage.draw(&gpu) == expected, "a progressive frame differs");
}

#[test]
fn materials_prepared_without_a_scene_are_what_a_frame_draws() {
    let Some(gpu) = probe::gpu() else { return };
    let mut stage = Stage::new(&gpu, wxsl::stdlib_library());
    let draws = stage.resources.draw_list();
    let materials: Vec<_> = draws.items().iter().map(|item| item.material).collect();
    stage.renderer.prepare(&materials).expect("prepares");
    stage.renderer.wait_ready().expect("nothing to refuse");
    let prepared = stage.stats();
    stage.draw(&gpu);
    // Only the environment table is left to the first frame.
    assert_eq!(stage.stats().pipelines, prepared.pipelines + 1);
}

#[test]
fn a_light_class_leaves_the_picture_alone_and_a_light_outside_it_widens_it() {
    let Some(gpu) = probe::gpu() else { return };
    let mut full = Stage::new(&gpu, wxsl::stdlib_library());
    let mut narrow = Stage::new(&gpu, wxsl::stdlib_library());
    narrow.renderer.set_light_class(LightClass::Sun);
    let sun = Light::directional(glam::Vec3::new(0.4, 1.0, 0.5), glam::Vec3::ONE, 2.0)
        .casting_shadow(6.0);
    let lamp = Light::point(glam::Vec3::new(1.0, 2.0, 1.0), glam::Vec3::ONE, 4.0);
    let local = lamp.clone().with_range(5.0);
    let tube = Light::tube(
        glam::Vec3::new(0.0, 2.0, 0.0),
        glam::Vec3::X,
        0.1,
        glam::Vec3::ONE,
        4.0,
    );
    for (lights, class) in [
        (vec![sun.clone()], LightClass::Sun),
        (vec![sun.clone(), lamp, local], LightClass::Punctual),
        (vec![sun.clone(), tube], LightClass::Full),
        (vec![sun], LightClass::Full),
    ] {
        for pipeline in [StockPipeline::Forward, StockPipeline::Deferred] {
            let mut pictures = Vec::new();
            for stage in [&mut full, &mut narrow] {
                stage.environment.lights = lights.clone();
                stage.renderer.set_pipeline(pipeline);
                pictures.push(stage.draw(&gpu));
            }
            let worst = pictures[0]
                .iter()
                .zip(&pictures[1])
                .map(|(a, b)| a.abs_diff(*b))
                .max();
            assert!(worst <= Some(1), "{class:?}: off by {worst:?}");
            assert_eq!(narrow.renderer.light_class(), class);
        }
    }
    let bytes = |stage: &Stage| stage.renderer.compile_stats().wgsl_bytes;
    println!(
        "{} bytes of WGSL full, {} by class",
        bytes(&full),
        bytes(&narrow)
    );
}
