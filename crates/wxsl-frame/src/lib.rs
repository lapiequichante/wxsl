//! Device-free frame descriptions and planning.
//!
//! Owns neutral pass/resource descriptions, graph scheduling, pipeline
//! document compilation, presets, effects, capability checks and frame
//! environment data. GPU allocation and recording belong to the backend.
//!
//! # Stability
//!
//! The names re-exported at this root are the stable surface, and
//! `wxsl-render` re-exports the same ones at its own; C and C++ hosts reach
//! them through `wxsl-ffi`'s C ABI. Modules reached only by path are unstable.

#![warn(missing_docs)]

pub mod effect;
pub mod environment;
pub mod graph;
pub mod ies;
pub mod light_grid;
pub mod pass;
pub mod pipeline;
pub mod pipeline_doc;
pub mod profile;
pub mod setup;
pub mod shadow_cache;
pub mod types;

pub use effect::ibl::BrdfLut;
pub use effect::{
    Downlevel, Effect, EffectInput, EffectInputKind, EffectKind, EffectOutput, EffectOutputShape,
    EffectParameter, EffectRegistry, EffectShader,
};
pub use environment::{
    Camera, Environment, InstanceRowSet, InstanceRows, Light, LightClass, LightKind, LocalProbe,
    Penumbra, Projection,
};
pub use graph::{FrameGraph, Schedule, ScheduleError};
pub use ies::IesProfile;
pub use pass::{
    Attachment, DepthAttachment, DepthBias, Dimension, DrawSource, Extent, PassDesc, PassKind,
    PassState, PassView, Persistence, Policy, Read, ResourceDesc, ResourceId,
};
pub use pipeline::{PipelineConfig, StockPipeline};
pub use pipeline_doc::{compile as compile_pipeline, document_registry, PipelineError};
pub use profile::Profile;
pub use setup::{check_scene, Capabilities, Incompatibility, RenderSetup};
pub use types::{BlendState, Color, CompareFunction, TextureFormat};

/// Generated fixed host-shared C/C++ layouts.
pub const HOST_HEADER: &str = include_str!(concat!(env!("OUT_DIR"), "/wxsl_host.h"));
