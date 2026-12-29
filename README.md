# WXSL

Shader node graphs, a render pipeline you author as data, and a visual
editor, for Rust on [`wgpu`](https://wgpu.rs). The same documents also run
on C++ through [Dawn](dawn/README.md).

![One car at sunset, fading from shaded pencil through colored pencil to photoreal](docs/assets/styles.jpg)

*One scene in shaded pencil, colored pencil and photoreal, blended side by side.*

- **WXSL** is WGSL plus imports, conditional compilation, macro constants
  and templates. Graphs, hand-written shaders and the node library all
  compose through the same imports.
- **One material graph serves every pass.** It compiles separately for
  each pass that draws it (forward colour, G-buffer, depth, shadow,
  velocity), so switching between forward and deferred needs nothing from
  the graph's author.
- **Pipelines are documents.** A pipeline is a list of passes over
  resources, which the engine schedules, allocates and records. Forward and
  deferred are two shipped presets, and effects (bloom, TAA, depth of
  field, …) are nodes you wire in.
- **Surface styles.** The same materials drawn as toon, low poly, pixel art,
  watercolor, comic and more: 14 styles, for one material or the whole
  frame. Switching the frame's between those enabled compiles nothing.
- **A library of shader nodes:** math, colour, noise, SDFs, PBR and
  other lighting models, sky. They are original or audited permissive ports.
- **Scenes and glTF.** A scene document holds meshes, materials and
  lights; GLB files import into one, with their materials as node graphs.
- **An optional node editor.** It draws itself with the renderer, so it
  pulls in no GUI toolkit.
  It edits materials, pipelines and scenes, with debug views and a pixel
  probe, and an MCP server lets an agent drive it.
- **Targets:** native through wgpu, the browser on WebGPU or WebGL2, and
  C++ through a data-only C ABI.

Drive and the private website live in a separate repository; they consume WXSL as an application dependency.

## Try it

Install the [Rust toolchain](https://rustup.rs/) and run these commands from
the repository root. Windowed examples need a working GPU adapter.

```sh
cargo run -p wxsl --example pbr_cube                        # one material, F/D switch pipeline
cargo run -p wxsl --example gallery                         # every pipeline feature, arrow keys to browse
cargo run -p wxsl --features editor --example editor        # the node editor
cargo run -p wxsl --features editor --example editor -- --screenshot out.png
cargo run -p wxsl --features gltf --example viewer          # a GLB under an HDR environment
cargo run -p wxsl --features mcp --example editor -- --mcp 8765   # the editor, driven by an agent
```

`pbr_cube`'s material is
[a node graph in a JSON file](crates/wxsl/assets/pbr_cube.wxsl.json), with
comments explaining the format. Each example's `--help` lists its options.

## Use it

Needs Rust 1.90 or newer. Select one of the following:

```toml
[dependencies]
wxsl = "0.2"                                              # renderer + node library
wxsl = { version = "0.2", default-features = false }      # graph model and codegen only, no wgpu
wxsl = { version = "0.2", features = ["editor"] }         # plus the editor
wxsl = { version = "0.2", features = ["gltf"] }           # plus glTF/GLB scene import
wxsl = { version = "0.2", features = ["mcp"] }            # plus the editor's MCP server
```

The `wxsl` crate's documentation (`cargo doc -p wxsl --open`) starts with a
minimal program.

**Stability.** What each crate exports at its root, the document formats
and the C ABI are the stable surface; module paths and all of `wxsl-frame`
are not.
Changes are listed in [`CHANGELOG.md`](CHANGELOG.md); coming from 0.1, see
[`docs/migration-0.2.md`](docs/migration-0.2.md).

## Crates

| Crate | Role |
|---|---|
| [`wxsl-core`](crates/wxsl-core) | Graph model, documents, shader ABI, codegen. No wgpu. |
| [`wxsl-lang`](crates/wxsl-lang) | The WXSL → WGSL compiler. |
| [`wxsl-frame`](crates/wxsl-frame) | Device-free frame plans: pipeline documents, scheduling, effects. |
| [`wxsl-stdlib`](crates/wxsl-stdlib) | The node library, one `.wxsl` file per node. |
| [`wxsl-gltf`](crates/wxsl-gltf) | glTF/GLB import into scene documents. No wgpu. |
| [`wxsl-render`](crates/wxsl-render) | The wgpu renderer and its 2D UI layer. |
| [`wxsl-editor`](crates/wxsl-editor) | The visual editor. |
| [`wxsl-mcp`](crates/wxsl-mcp) | An MCP server over the editor's commands, for agents. |
| [`wxsl-prt`](crates/wxsl-prt) | Offline precomputed radiance transfer baking. |
| [`wxsl-ffi`](crates/wxsl-ffi) | The C ABI that C/C++ hosts and the Dawn backend use. |
| [`wxsl`](crates/wxsl) | The facade: re-exports the above behind features. |

## Documentation

- [`docs/architecture.md`](docs/architecture.md): how the pieces fit together.
- [`docs/glossary.md`](docs/glossary.md): the terms used throughout.
- [`docs/rust.md`](docs/rust.md) and [`docs/cpp.md`](docs/cpp.md): using the
  libraries from Rust, and from C or C++.
- [`docs/reference/nodes.md`](docs/reference/nodes.md): generated node reference.
- [`docs/adr/`](docs/adr/README.md): recorded architecture decisions.
- [`AGENTS.md`](AGENTS.md): working on the repo (commands, tests, rules),
  for humans and coding agents alike. See also
  [`CONTRIBUTING.md`](CONTRIBUTING.md).

## License

Workspace code is dual-licensed MIT / Apache-2.0
([`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE)). Shader
ports keep their original licenses and notices: see [`NOTICE`](NOTICE).
Applications can redistribute the attributions from
`wxsl_stdlib::THIRD_PARTY_NOTICES`.

The assets under [`resources/`](resources) are not part of any crate and
keep their own licenses, recorded beside them: the fonts are SIL OFL 1.1,
the glTF sample models are Khronos samples under their listed licenses,
and the HDR environment is CC0.
