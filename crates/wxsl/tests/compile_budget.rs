//! How much compiling a real scene asks for, held to a budget. No device:
//! these are the counts behind a slow first frame, and unlike a time they
//! are the same on every machine.
//!
//! The counts are exact on purpose. One that grows is a regression to
//! explain; one that shrinks is a gain to lock in, by lowering it here.
//! `cargo run -p wxsl --features gltf --example compile_bench` measures what
//! they cost on a device.

use std::collections::HashSet;
use std::path::Path;

use wxsl::render::pass::PassKind;
use wxsl::render::variants::{EffectRequest, MaterialRequest};
use wxsl::render::{
    wgpu, EffectRegistry, Material, PipelineConfig, RenderGraph, ShaderLibrary, StockPipeline,
    TargetConfig,
};

#[derive(Debug, PartialEq, Eq)]
struct Counts {
    /// Shader modules asked for, once per variant key.
    variants: usize,
    /// Different WGSL texts among them.
    distinct_wgsl: usize,
    /// WXSL modules parsed to get there.
    module_parses: u64,
}

/// Compile everything `pipeline` draws the car with, the way
/// `Renderer::prepare` does; answer the counts and the bytes of WGSL.
fn compile_car(pipeline: StockPipeline) -> (Counts, usize) {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/glb/CarConcept/CarConcept.glb");
    let imported = wxsl::asset::import_gltf(path).expect("the sample imports");
    let registry = wxsl::stdlib::registry();
    let mut config = PipelineConfig::new(TargetConfig::new(
        64,
        64,
        wgpu::TextureFormat::Rgba8UnormSrgb,
    ));
    config.lighting = imported.lighting().expect("a lighting set");
    let graph: RenderGraph = pipeline.graph(&config).into();
    let materials: Vec<Material> = imported
        .scene
        .materials
        .iter()
        .map(|entry| {
            Material::with_lighting(&entry.graph, &registry, &entry.config, &config.lighting)
                .expect("the sample's materials generate")
        })
        .collect();

    let library: ShaderLibrary = wxsl::stdlib_library();
    let effects = EffectRegistry::shipped();
    let mut keys = HashSet::new();
    let mut texts = HashSet::new();
    let mut bytes = 0;
    let mut add = |label: String, wgsl: Result<String, wxsl::render::RenderError>| {
        let wgsl = wgsl.unwrap_or_else(|error| panic!("{label}: {error}"));
        bytes += wgsl.len();
        texts.insert(wgsl);
    };
    for pass in graph.passes() {
        for material in &materials {
            match &pass.kind {
                PassKind::Geometry { stage, .. } => {
                    let request = MaterialRequest::new(material, *stage);
                    if keys.insert(request.key) {
                        let (label, wgsl) = request.compile(&library);
                        add(label, wgsl);
                    }
                }
                PassKind::Screen { effect } | PassKind::Compute { effect } => {
                    let effect = effects
                        .get_on(config.profile, effect)
                        .expect("a stock pass runs a shipped effect");
                    let request = EffectRequest::new(
                        effect,
                        material.macros(),
                        &config.lighting,
                        &config.features,
                    );
                    if keys.insert(request.key) {
                        let (label, wgsl) = request.compile(&library);
                        add(label, wgsl);
                    }
                }
            }
        }
    }
    let counts = Counts {
        variants: keys.len(),
        distinct_wgsl: texts.len(),
        module_parses: library.parse_count(),
    };
    (counts, bytes)
}

fn assert_budget(pipeline: StockPipeline, budget: Counts, max_bytes: usize) {
    let (counts, bytes) = compile_car(pipeline);
    assert_eq!(
        counts, budget,
        "{pipeline}: the compile counts moved; see this file's header"
    );
    assert!(
        bytes <= max_bytes,
        "{pipeline}: {bytes} bytes of WGSL, over the {max_bytes} allowed"
    );
}

#[test]
fn the_car_forward_stays_within_its_compile_budget() {
    assert_budget(
        StockPipeline::Forward,
        Counts {
            variants: 39,
            distinct_wgsl: 25,
            module_parses: 340,
        },
        1_150_000,
    );
}

#[test]
fn the_car_deferred_stays_within_its_compile_budget() {
    assert_budget(
        StockPipeline::Deferred,
        Counts {
            variants: 29,
            distinct_wgsl: 26,
            module_parses: 198,
        },
        325_000,
    );
}
