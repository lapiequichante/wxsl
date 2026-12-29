//! `wxsl-core`: the shader node graph model.
//!
//! This crate owns the data model shared by every other crate in the
//! workspace: node/socket definitions, the graph itself, and the code that
//! turns a graph into composable WXSL source. It intentionally depends on
//! neither `wgpu` (runtime rendering, see `wxsl-render`) nor any GUI
//! toolkit (visual editing, see `wxsl-editor`), so that anything built on
//! top of `wxsl-core` alone stays headless and dependency-light.
//!
//! See `docs/architecture.md` for the workspace boundaries and language design.
//!
//! # The shape of a material graph
//!
//! ```text
//!  input.* nodes            math / color / lighting nodes           output.surface
//!  (read the per-fragment   (arithmetic as inline WXSL, anything    (the Surface
//!   SurfaceContext)          real as an imported WXSL function)      struct)
//! ```
//!
//! A graph describes a *surface*, not a whole shader: [`codegen`] wraps it in
//! the entry points and imports of the shader ABI ([`abi`]), emitting one
//! WXSL module per [`abi::MaterialStage`]. The same graph therefore drives
//! every pipeline with no pipeline-specific authoring.
//!
//! A graph also *declares what it needs from outside itself* — uniform
//! parameters, textures, samplers, and a block the application supplies —
//! and [`resources::MaterialInterface`] is what codegen emits and the
//! renderer binds.
//!
//! # Example
//!
//! Build a two-node graph and compile it to WXSL. `wxsl-stdlib` supplies
//! the registry in a real program; here it is spelled out to show what a node
//! definition is.
//!
//! ```
//! use wxsl_core::abi;
//! use wxsl_core::graph::{Graph, Node};
//! use wxsl_core::node::{NodeDefinition, NodeRegistry, Socket, Value, ValueType};
//!
//! let mut registry = NodeRegistry::new();
//! registry.register(abi::surface_output_def());
//! registry.register_all(abi::context_node_defs());
//! registry.register(
//!     NodeDefinition::builder("math.multiply.f32", "Multiply")
//!         .input(Socket::new("a", ValueType::F32).with_splat_default(1.0))
//!         .input(Socket::new("b", ValueType::F32).with_splat_default(1.0))
//!         .output(Socket::new("out", ValueType::F32))
//!         .expr("{a} * {b}"),
//! );
//!
//! let mut graph = Graph::new("pulsing roughness");
//! let time = graph.add_node("input.time");
//! let scale = graph.add(Node::new("math.multiply.f32").with_param("b", Value::F32(0.25)));
//! let output = graph.add_node(abi::SURFACE_OUTPUT_ID);
//! graph.wire(&registry, (time, "out"), (scale, "a"))?;
//! graph.wire(&registry, (scale, "out"), (output, "roughness"))?;
//!
//! let shader = wxsl_core::codegen::generate(&graph, &registry, &Default::default())?;
//! assert!(shader.source.contains("surface.roughness = n2_out;"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Stability
//!
//! The names re-exported at this root are the stable surface:
//! the graph, nodes and registry, macros, the material configuration, the
//! lighting models and surface styles, the computed resource layouts, and the
//! scene document. Everything reached only
//! through a module path (`codegen`, `host`, `pipeline`, …) is unstable: documented, usable, and free to change
//! in any minor version.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod abi;
pub mod codegen;
pub mod error;
pub mod graph;
pub mod host;
pub mod identity;
pub mod lighting;
pub mod macros;
pub mod material;
pub mod node;
pub mod pipeline;
pub mod reflection;
pub mod resources;
pub mod scene;
pub mod stages;
pub mod style;
mod template;
pub mod wxsl;

pub use abi::{MaterialStage, MAX_LIGHTS, SURFACE_OUTPUT_ID};
pub use error::{CodegenError, GraphError, GraphErrors};
pub use graph::{AttributeDecl, Edge, Graph, Node, NodeId, SocketRef, StageConstraint};
pub use lighting::{LightingModel, LightingSet, ModelExtra};
pub use macros::{MacroDef, MacroKind, MacroSet, MacroValue};
pub use material::{MaterialConfig, ResolvedMaterialConfig};
pub use node::{GraphDomain, NodeDefinition, NodeRegistry, Socket, Value, ValueType, WxslFunction};
pub use reflection::PlanarReflection;
pub use resources::{BufferLayout, FieldLayout, MaterialInterface, ResourceBinding, UserBlock};
pub use scene::{
    Instance, MaterialEntry, MeshEntry, MeshSource, Projection, SamplerEntry, Scene, SceneCamera,
    SceneEnvironment, SceneLight, TagExpr, Tags, TextureEntry, TextureSource,
};
pub use style::{StyleLighting, SurfaceStyle};
