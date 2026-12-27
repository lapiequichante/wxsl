//! What a scene's shaders cost to compile, step by step.
//!
//! ```text
//! cargo run --release -p wxsl --features gltf --example compile_bench
//! cargo run --release -p wxsl --features gltf --example compile_bench -- \
//!     --deferred --json resources/glb/DamagedHelmet/DamagedHelmet.glb
//! ```
//!
//! Drivers keep compiled shaders on disk, so a second run of an unchanged
//! scene measures that cache and not the compiler. Each run therefore salts
//! the shader library with a constant of its own, a factor within 1% of
//! one. `--warm` leaves the library alone: from its second run on, it
//! measures the cache.
//!
//! `--sun` compiles for directional lights only, all this scene has.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use serde_json::json;
use wxsl::render::gpu::{GpuContext, OffscreenTarget};
use wxsl::render::{
    glam::Vec3, Light, LightClass, RenderRequest, Renderer, ShaderLibrary, StockPipeline,
    TargetConfig,
};
use wxsl::scene::SceneResources;

const SIZE: u32 = 512;
const FRAMES: usize = 4;

/// Where the salt goes: one expression every material's vertex stage
/// evaluates, one every lit fragment does, one every G-buffer fragment does.
/// The first scales a homogeneous position, so nothing moves.
const SALTED: [(&str, &str); 3] = [
    (
        "package::wxsl::vertex",
        "out.clip_position = camera.view_proj * world;",
    ),
    (
        "package::wxsl::bindings",
        "return camera.position - world_origin();",
    ),
    ("package::wxsl::gbuffer", "return p;"),
];

struct Options {
    model: PathBuf,
    pipeline: StockPipeline,
    warm: bool,
    sun: bool,
    json: bool,
}

fn options() -> Result<Options, String> {
    let mut options = Options {
        model: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../resources/glb/CarConcept/CarConcept.glb"),
        pipeline: StockPipeline::Forward,
        warm: false,
        sun: false,
        json: false,
    };
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "--forward" => options.pipeline = StockPipeline::Forward,
            "--deferred" => options.pipeline = StockPipeline::Deferred,
            "--warm" => options.warm = true,
            "--sun" => options.sun = true,
            "--json" => options.json = true,
            flag if flag.starts_with("--") => {
                return Err(format!(
                    "unknown option {flag}; usage: compile_bench \
                     [--forward | --deferred] [--warm] [--sun] [--json] [MODEL.glb]"
                ))
            }
            path => options.model = PathBuf::from(path),
        }
    }
    Ok(options)
}

/// The shipped library with every [`SALTED`] expression scaled by a factor
/// this run alone uses.
fn salted_library() -> Result<ShaderLibrary, String> {
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    // A whole number of steps above one, so no two salts round to the same
    // `f32`.
    let salt = 1.0 + ((nanos / 1000) % 65_536 + 1) as f32 * f32::EPSILON;
    let mut library = wxsl::stdlib_library();
    for (module, text) in SALTED {
        let source = library
            .get(module)
            .ok_or_else(|| format!("no module `{module}` to salt"))?;
        if source.matches(text).count() != 1 {
            return Err(format!("`{module}` no longer has one `{text}` to salt"));
        }
        let (left, right) = text
            .split_once("= ")
            .map(|(left, right)| (format!("{left}= "), right))
            .unwrap_or_else(|| ("return ".to_string(), &text["return ".len()..]));
        let value = right.trim_end_matches(';');
        let source = source.replace(text, &format!("{left}({value}) * {salt:?};"));
        library.insert(module, source);
    }
    Ok(library)
}

/// Milliseconds, to a tenth.
fn ms(time: Duration) -> f64 {
    (time.as_secs_f64() * 1e4).round() / 10.0
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = options()?;
    let library = match options.warm {
        true => wxsl::stdlib_library(),
        false => salted_library()?,
    };
    let gpu = pollster::block_on(GpuContext::headless())?;
    let imported = wxsl::asset::import_gltf(&options.model)?;
    let registry = wxsl::stdlib::registry();
    let target = OffscreenTarget::new(&gpu.device, SIZE, SIZE);
    let mut renderer = Renderer::new(
        &gpu.device,
        &gpu.queue,
        library,
        TargetConfig::new(SIZE, SIZE, target.format()),
    )?;
    renderer.set_pipeline(options.pipeline);
    if options.sun {
        renderer.set_light_class(LightClass::Sun);
    }
    renderer.set_lighting(imported.lighting()?)?;

    // Codegen, with the meshes and textures the scene uploads.
    let started = Instant::now();
    let mut resources =
        SceneResources::load_imported(&gpu.device, &imported, &registry, renderer.lighting(), &[])?;
    resources.create_bindings(&gpu.device, &gpu.queue, &mut renderer)?;
    resources.upload(&gpu.device, &gpu.queue)?;
    let load = started.elapsed();

    let started = Instant::now();
    for material in resources.materials() {
        renderer.prepare(&[material])?;
    }
    let prepare = started.elapsed();

    let mut environment = wxsl::scene::environment(&imported.scene, 1.0).unwrap_or_default();
    environment.lights = vec![Light::directional(Vec3::new(1.0, 2.0, 1.0), Vec3::ONE, 3.0)];
    let mut frames = Vec::with_capacity(FRAMES);
    for _ in 0..FRAMES {
        let draws = resources.draw_list();
        let started = Instant::now();
        renderer.render(&RenderRequest::new(target.view(), &environment, &draws))?;
        frames.push(ms(started.elapsed()));
        gpu.wait();
    }

    let stats = renderer.compile_stats();
    let adapter = gpu.adapter.get_info();
    let report = json!({
        "model": options.model.file_name().map(|name| name.to_string_lossy()),
        "pipeline": options.pipeline.to_string(),
        "driver_cache": if options.warm { "as found" } else { "cold" },
        "adapter": format!("{} ({:?})", adapter.name, adapter.backend),
        "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
        "materials": resources.materials().len(),
        "ms": {
            "load": ms(load),
            "prepare": ms(prepare),
            "frames": frames,
            "wxsl": ms(stats.wxsl_time),
            "modules": ms(stats.module_time),
            "pipelines": ms(stats.pipeline_time),
            "blocking": ms(stats.blocking_time),
        },
        "counts": {
            "module_parses": stats.module_parses,
            "modules": stats.modules,
            "wgsl_bytes": stats.wgsl_bytes,
            "pipelines": stats.pipelines,
        },
    });
    if options.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    for key in [
        "model",
        "pipeline",
        "driver_cache",
        "adapter",
        "profile",
        "materials",
    ] {
        println!("{key:>14}  {}", report[key]);
    }
    for section in ["ms", "counts"] {
        println!("{section}");
        for (name, value) in report[section].as_object().into_iter().flatten() {
            println!("{name:>14}  {value}");
        }
    }
    Ok(())
}
