# wxsl

Shader node graphs, a render pipeline you author as data, and an optional
visual editor, on [`wgpu`](https://wgpu.rs). WXSL is WGSL plus imports,
conditional compilation, macro constants and templates.

This crate is the facade over the WXSL workspace:

| Feature | Adds |
|---|---|
| `render` (default) | the wgpu renderer |
| `stdlib` (default) | the shader node library |
| `editor` | the visual node editor |
| `images` | PNG and JPEG scene textures |
| `gltf` | glTF/GLB scene import |
| `mcp` | an MCP server over the editor's commands |
| `webgl` | the WebGL2 fallback in a browser |

Without default features it is the graph model and code generation only,
with no wgpu.

- [Project and examples](https://github.com/lapiequichante/wxsl)
- [Using it from Rust](https://github.com/lapiequichante/wxsl/blob/main/docs/rust.md)
- [Migrating from 0.1 to 0.2](https://github.com/lapiequichante/wxsl/blob/main/docs/migration-0.2.md)
- [Changelog](https://github.com/lapiequichante/wxsl/blob/main/CHANGELOG.md)

Licensed under MIT or Apache-2.0. Shader ports keep their original notices.
