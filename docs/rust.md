# Using WXSL from Rust

The reference documentation is rustdoc:

```sh
cargo doc -p wxsl --all-features --open
```

Start at the `wxsl` crate page. It has the feature table and a complete
frame in two short examples. Each crate's root page describes its scope and
has a **Stability** section.

## The main types

In the order a program meets them:

| Type | Crate path | Role |
|---|---|---|
| `Graph` | `wxsl::core` | A material, screen effect or pipeline, as nodes and edges. Loads from the JSON node format. |
| `NodeRegistry` | `wxsl::core` | The node vocabulary. `wxsl::stdlib::registry()` is the shipped one. |
| `ShaderLibrary` | `wxsl::render` | The WXSL modules the renderer compiles against. `wxsl::stdlib_library()` is the shipped one. |
| `CompiledShaders` | `wxsl::render` | WGSL compiled in an earlier run, as a file. Record it with `ShaderLibrary::record_compiled`, ship it, and give it back with `ShaderLibrary::use_compiled`: what still matches is not compiled again. |
| `Material` | `wxsl::render` | A graph compiled for the renderer, plus its `MaterialConfig`. |
| `Renderer` | `wxsl::render` | Owns the pass list, pipelines and variant cache, and renders a frame. `prepare_frame` creates what a first frame needs in the background. |
| `StockPipeline` | `wxsl::render` | The shipped forward and deferred pipelines. Use `Renderer::set_pipeline`, or `request_pipeline` to swap without a hitch. |
| `compile_pipeline` | `wxsl::render` | A pipeline document compiled to a `RenderGraph`, which you install with `Renderer::set_graph`. |
| `Effect` | `wxsl::render` | A declared screen or compute pass. Register more with `Renderer::add_effect`. |
| `Mesh`, `MeshData` | `wxsl::render` | Geometry on the GPU, and on the CPU. |
| `Environment`, `Camera`, `Light` | `wxsl::render` | The frame's camera (perspective or orthographic), lights, exposure and time. |
| `LightClass` | `wxsl::render` | The kinds of light the shaders are compiled for. `Renderer::set_light_class` with `Sun` or `Punctual` compiles and runs less. |
| `SurfaceStyle` | `wxsl::core` | A look, such as toon or clay: enabled by `LightingSet::with_styles`, chosen for a frame by `Renderer::set_surface_style` or for a material by `MaterialConfig::with_style`. |
| `DrawList`, `DrawItem` | `wxsl::render` | What one frame draws: a mesh, a material, a transform, tags and bindings. |
| `Scene` | `wxsl::core` | The scene document: meshes, materials, instances, and since v2 textures, bindings, nodes and an optional environment. |
| `SceneResources` | `wxsl::scene` | A scene loaded onto the GPU (the loader lives in `wxsl_render::scene`). `create_bindings()` uploads its textures and applies its bindings; `draw_list()` turns it into a `DrawList`; `wxsl::scene::environment` turns its environment block into an `Environment`. |
| `import_gltf`, `ImportedScene` | `wxsl::asset` | A `.gltf`/`.glb` file as a scene document with generated `gltf_pbr` materials, its geometry and images, and named warnings (`gltf` feature). `SceneResources::load_imported` uploads it. The device-free crate under it is `wxsl-gltf`. |
| `Editor` | `wxsl::editor` | The visual editor, behind the `editor` feature. |
| `Server`, `Frame`, `Root` | `wxsl::mcp` | An MCP server over the editor's commands, for agents (`mcp` feature). Call `Server::serve` after each frame. |

The examples in `crates/wxsl/examples/` are complete programs:

- `pbr_cube`: one material, both pipelines;
- `scene_check`: a scene document;
- `viewer`: a glTF file under an HDR environment (`--features gltf`;
  `damaged-helmet`, `car-concept` and `glam-velvet-sofa` are the samples in
  `resources/glb/`);
- `gallery`: pipeline documents and effects;
- `editor`: embedding the editor in a winit loop, and with `--features mcp`
  serving it to an agent (`--mcp <PORT>`, or `--mcp-stdio --headless`).
  An agent starts from `crates/wxsl-mcp/authoring.md` and
  `docs/reference/nodes.md`.

## Stability

The public surface comes in three tiers:

- **stable:** the names each crate exports at its root, the document
  formats and the C ABI;
- **unstable:** everything reached only through a module path, and the
  whole of `wxsl-frame`;
- **internal:** private.

Every public item is listed in `api/<crate>.txt`. A change to the public
API shows up as a diff of those files, which `bash
scripts/public-api.sh --bless` regenerates.

Coming from 0.1, see [`migration-0.2.md`](migration-0.2.md).

For C and C++, see [`cpp.md`](cpp.md).
