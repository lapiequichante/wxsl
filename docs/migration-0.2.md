# Migrating from 0.1 to 0.2

Documents saved by 0.1 load unchanged. A scene saved by 0.2 is schema 3,
which 0.1 refuses by name. The C ABI keeps its functions and its version. A
WXSL lighting model or node written for 0.1 still compiles.

The Rust breaks, each with the code that replaces it. The snippets are
compiled as doctests, against these names:

```rust,no_run
use wxsl::core::{Graph, LightingSet, MaterialConfig, NodeRegistry, Projection};
use wxsl::render::{
    Camera, CompileMode, DrawList, Environment, Material, RenderRequest, Renderer,
    ShaderLibrary, TargetConfig,
};
```

## The renderer keeps its device and queue

`Renderer::new` takes both, and no other method does: drop the `&device` and
`&queue` arguments of `render`, `resize`, `prepare`, `material_bindings`,
`set_light_cookies`, `set_pass_timing` and the rest.
`SceneResources::set_material` takes the renderer.

A frame is described by `RenderRequest::new`, not a literal.

```rust,no_run
# use wxsl::render::*;
# fn frame(
#     device: wgpu::Device, queue: wgpu::Queue, library: ShaderLibrary, target: TargetConfig,
#     view: wgpu::TextureView, environment: Environment, draws: DrawList<'_>,
# ) -> Result<(), RenderError> {
let mut renderer = Renderer::new(&device, &queue, library, target)?;
renderer.render(&RenderRequest::new(&view, &environment, &draws))?;
# Ok(())
# }
```

## Compiling

| 0.1 | 0.2 |
|---|---|
| `prepare(&device, &material)`, shader modules only | `prepare(&[&a, &b])`, native pipelines too |
| `poll_swap(&device)` | `poll()` |
| `swap_progress()`, `SwapProgress` | `progress()`, `CompileProgress` |
| `cache_stats()`, `CacheStats` | `compile_stats()`, `CompileStats`: `misses` is `variants`, `hits` is `variant_hits` |
| `wxsl_render::pipeline::{PipelineConfig, StockPipeline, TargetConfig}` | the same names at the root |
| `wxsl_render::{swap, variants}` | private |

`render` still waits for what a frame needs. To never wait, and leave out the
draws whose pipeline is not ready:

```rust,no_run
# use wxsl::render::*;
# fn prepare(
#     renderer: &mut Renderer, environment: &Environment, draws: &DrawList<'_>,
#     a: &Material, b: &Material,
# ) -> Result<(), RenderError> {
renderer.prepare(&[a, b])?;
renderer.prepare_frame(environment, draws)?;
renderer.set_compile_mode(CompileMode::Progressive);
# Ok(())
# }
```

## Materials

`Material::from_graph` stays. `from_graph_with_macros`, `with_config` and
`with_lighting` are one constructor, `Material::new`:

```rust,no_run
# use wxsl::core::{Graph, LightingSet, NodeRegistry};
# use wxsl::core::material::MaterialConfig;
# use wxsl::render::{Material, RenderError};
# fn material(graph: &Graph, registry: &NodeRegistry) -> Result<(), RenderError> {
let config = MaterialConfig::default().with_model("clearcoat");
let lighting = wxsl::core::lighting::default_set().expect("shipped models");
let material = Material::new(graph, registry, &config, &lighting)?;
# Ok(())
# }
```

`MaterialConfig` has a `style`, the surface style of that material alone.

## Imported graphs

A glTF `KHR_texture_transform` is now parameters, `<slot>_uv_x`, `<slot>_uv_y`
and `<slot>_uv_offset`, rather than values set on the `vector.dot` and
`math.add` nodes. Code that rewrote those values finds nothing: set the
parameters' defaults in the graph, or their bindings.

## Cameras

`Camera` and `SceneCamera` have a `projection` in place of `fov_y`. A scene
document's `fov_y` is still read.

```rust
use wxsl::core::scene::Projection;
use wxsl::render::Camera;

let perspective = Camera {
    projection: Projection::Perspective { fov_y: 0.8 },
    ..Camera::default()
};
let plan = Camera {
    projection: Projection::Orthographic { height: 12.0 },
    ..Camera::default()
};
# let _ = (perspective, plan);
```

## Descriptors

`Effect`, `EffectInput`, `EffectOutput`, `EffectParameter`, `LightingModel`
and `SurfaceStyle` are `#[non_exhaustive]`: a literal becomes a `const`
constructor and the fields it needs.

```rust
use wxsl::core::Value;
use wxsl::render::effect::{Effect, EffectInput, EffectKind, EffectParameter, EffectShader};

const GRADE: Effect = Effect::new(
    "studio.grade",
    EffectKind::Screen {
        vertex_entry: "grade_vs",
        fragment_entry: "grade_fs",
    },
    EffectShader::Source {
        path: "package::studio::grade",
        wxsl: "// …",
    },
)
.label("grade")
.inputs(&[EffectInput::image("image", "The frame.")])
.parameters(&[EffectParameter::new("amount", Value::F32(1.0))]);
# let _ = GRADE;
```

## The WXSL compiler

The syntax tree, the parser, the emitter and `Span` are no longer at the
root of `wxsl-lang`, and are free to change: reach them through their modules.
`compile`, `Modules` and the diagnostics stay.

A clone of a `Modules` shares what is parsed. Keep one and clone it rather
than filling another.

## New root names

What an application commonly needed from a module is now at the crate root
and stable: `Projection`, `LightingModel`, `SurfaceStyle`, `MaterialStage`,
`Tags` and the scene types in `wxsl::core`, `LightClass` and the compile types
in `wxsl::render`. Prefer them to module paths. Modules that were only
implementation are private.
