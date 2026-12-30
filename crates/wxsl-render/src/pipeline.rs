//! wgpu pipeline caches and adapters for shared pipeline plans.

use crate::graph::PassBinding;
use crate::mesh::{AttributeValues, Vertex};
use crate::pass::PassState;
use crate::stats::Stopwatch;
use crate::types::{self, WgpuType};
#[cfg(not(target_arch = "wasm32"))]
use crate::variants::ready;
use crate::variants::ShaderVariant;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;
use wxsl_core::abi::{self, GBufferPrecision};
use wxsl_core::resources::VertexAttributeBinding;

pub use wxsl_frame::pipeline::{
    gbuffer_bytes_per_sample, gbuffer_layout_bytes_per_sample, PipelineConfig, StockPipeline,
    MAX_GBUFFER_BYTES_PER_SAMPLE,
};

/// Size, format and clear colour of what is being rendered into, in `wgpu`
/// types: the device-side mirror of [`wxsl_frame::pipeline::TargetDesc`],
/// which [`PipelineConfig::target`] holds. Each converts into the other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TargetConfig {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Format of the final colour target.
    ///
    /// A non-`Srgb` format is expected: the `tonemap` effect every stock
    /// chain ends in encodes sRGB itself, so that the forward path and the
    /// deferred lighting pass produce identical values.
    pub format: wgpu::TextureFormat,
    /// Colour to clear to where nothing is drawn, as **linear radiance**.
    ///
    /// It is what the head of the chain clears to, so it goes through the
    /// display transform like everything else drawn — which is why the
    /// default below is a much smaller number than the near-black it
    /// produces on screen.
    pub clear_color: wgpu::Color,
}

impl TargetConfig {
    /// A config for `width` x `height` in `format`, cleared to a near-black
    /// with a little blue in it.
    pub fn new(width: u32, height: u32, format: wgpu::TextureFormat) -> Self {
        TargetConfig {
            width: width.max(1),
            height: height.max(1),
            format,
            clear_color: wgpu::Color {
                r: 0.001,
                g: 0.001,
                b: 0.0015,
                a: 1.0,
            },
        }
    }
}

impl From<TargetConfig> for wxsl_frame::pipeline::TargetDesc {
    fn from(target: TargetConfig) -> Self {
        Self {
            width: target.width,
            height: target.height,
            format: types::TextureFormat::from_wgpu(target.format),
            clear_color: types::Color::from_wgpu(target.clear_color),
        }
    }
}

impl From<wxsl_frame::pipeline::TargetDesc> for TargetConfig {
    fn from(target: wxsl_frame::pipeline::TargetDesc) -> Self {
        Self {
            width: target.width,
            height: target.height,
            format: target.format.to_wgpu(),
            clear_color: target.clear_color.to_wgpu(),
        }
    }
}

/// Native format for a shared G-buffer precision.
pub fn gbuffer_format(precision: GBufferPrecision) -> wgpu::TextureFormat {
    wxsl_frame::pipeline::gbuffer_format(precision).to_wgpu()
}

/// The bind group layouts a material's interface asks for, and the shape
/// they came from.
///
/// Borrowed rather than owned because they live in
/// [`crate::bindings::BindingLayouts`], which shares one layout between
/// every material of the same shape.
#[derive(Clone, Copy)]
pub struct MaterialGroups<'a> {
    /// The per-vertex streams the material declares, which decide the
    /// pipeline's vertex buffer layout. Empty for a material that
    /// declares none, and then the layout is exactly `Vertex::LAYOUT` and
    /// nothing else.
    pub vertex: &'a [VertexAttributeBinding],
    /// `abi::GROUP_MATERIAL`, or `None` for a material declaring neither
    /// a parameter nor a texture.
    pub material: Option<&'a wgpu::BindGroupLayout>,
    /// `abi::GROUP_USER`, or `None` for a material declaring no block.
    pub user: Option<&'a wgpu::BindGroupLayout>,
    /// [`wxsl_core::resources::MaterialInterface::signature`], which is
    /// what the caches are keyed on.
    pub signature: &'a str,
}

impl MaterialGroups<'_> {
    /// A material that declares nothing at all — and what a pass with no
    /// material behind it uses.
    pub const NONE: MaterialGroups<'static> = MaterialGroups {
        vertex: &[],
        material: None,
        user: None,
        signature: "",
    };
}

/// Identity of one `wgpu` pipeline.
///
/// The module alone is not enough: the same compiled shader is a different
/// pipeline in a pass that culls front faces, in one that blends, and in one
/// writing a different set of formats. Variants whose WGSL is the same share a
/// module, so materials that differ by their values alone share a pipeline.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct PipelineKey {
    module: wgpu::ShaderModule,
    /// The vertex or compute entry point, then the fragment one.
    entries: (String, Option<String>),
    /// `None` for a compute pipeline.
    state: Option<PassState>,
    /// [`PassShape::key`].
    pass: u64,
    /// [`Material::signature_key`](crate::Material): the shape of the
    /// material's groups, and never a value, so two materials with the same
    /// parameters at different settings share this pipeline.
    material: u64,
    /// Rasterized as lines: a camera pass under the wireframe view.
    lines: bool,
}

/// What a pass contributes to its pipelines, resolved once a frame.
pub(crate) struct PassShape {
    /// Format and blend of each colour target. The blend is per target: a
    /// peel resolve under-blends one accumulator and over-blends the other.
    pub(crate) targets: Vec<Option<wgpu::ColorTargetState>>,
    /// The shape of the pass group. Two passes may run the same shader over
    /// different inputs, and a pipeline built for one cannot be used with the
    /// other's bind group.
    pub(crate) bindings: Vec<PassBinding>,
    pub(crate) layout: Option<wgpu::BindGroupLayout>,
    key: u64,
}

impl PassShape {
    pub(crate) fn new(
        targets: Vec<Option<wgpu::ColorTargetState>>,
        bindings: Vec<PassBinding>,
        layout: Option<wgpu::BindGroupLayout>,
    ) -> Self {
        let mut hasher = DefaultHasher::new();
        targets.hash(&mut hasher);
        bindings.hash(&mut hasher);
        PassShape {
            key: hasher.finish(),
            targets,
            bindings,
            layout,
        }
    }
}

/// A pipeline of a [`PipelineCache`], until the cache is cleared.
pub(crate) type PipelineId = usize;

/// A pipeline to create: a descriptor that owns what it names, so any thread
/// can build it.
struct Job {
    id: PipelineId,
    label: String,
    layout: wgpu::PipelineLayout,
    module: wgpu::ShaderModule,
    kind: JobKind,
}

enum JobKind {
    Render {
        vertex_entry: String,
        /// The entry point and its targets. `None` where the stage has no
        /// fragment program, which is why a depth prepass is cheap.
        fragment: Option<(String, Vec<Option<wgpu::ColorTargetState>>)>,
        /// The declared attributes' formats and strides, one buffer each
        /// after the mesh's own; `None` for a pass without geometry.
        attributes: Option<Vec<(wgpu::VertexAttribute, u64)>>,
        state: PassState,
        lines: bool,
    },
    Compute {
        entry: String,
    },
}

#[derive(Clone)]
enum Built {
    Render(wgpu::RenderPipeline),
    Compute(wgpu::ComputePipeline),
}

impl Job {
    #[cfg(target_arch = "wasm32")]
    fn call(&self) -> crate::web::Call {
        match self.kind {
            JobKind::Render { .. } => crate::web::Call::Render,
            JobKind::Compute { .. } => crate::web::Call::Compute,
        }
    }

    fn build(&self, device: &wgpu::Device) -> Built {
        match &self.kind {
            JobKind::Render {
                vertex_entry,
                fragment,
                attributes,
                state,
                lines,
            } => {
                let mut buffers: Vec<Option<wgpu::VertexBufferLayout>> = Vec::new();
                if let Some(attributes) = attributes {
                    buffers.push(Some(Vertex::LAYOUT));
                    buffers.extend(attributes.iter().map(|(attribute, stride)| {
                        Some(wgpu::VertexBufferLayout {
                            array_stride: *stride,
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: std::slice::from_ref(attribute),
                        })
                    }));
                }
                Built::Render(
                    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some(&self.label),
                        layout: Some(&self.layout),
                        vertex: wgpu::VertexState {
                            module: &self.module,
                            entry_point: Some(vertex_entry),
                            buffers: &buffers,
                            compilation_options: Default::default(),
                        },
                        fragment: fragment
                            .as_ref()
                            .map(|(entry, targets)| wgpu::FragmentState {
                                module: &self.module,
                                entry_point: Some(entry),
                                targets,
                                compilation_options: Default::default(),
                            }),
                        primitive: wgpu::PrimitiveState {
                            cull_mode: state.cull_mode.map(WgpuType::to_wgpu),
                            polygon_mode: match lines {
                                true => wgpu::PolygonMode::Line,
                                false => wgpu::PolygonMode::Fill,
                            },
                            ..Default::default()
                        },
                        depth_stencil: types::depth_stencil(*state),
                        multisample: Default::default(),
                        multiview_mask: None,
                        cache: None,
                    }),
                )
            }
            JobKind::Compute { entry } => Built::Compute(device.create_compute_pipeline(
                &wgpu::ComputePipelineDescriptor {
                    label: Some(&self.label),
                    layout: Some(&self.layout),
                    module: &self.module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    cache: None,
                },
            )),
        }
    }
}

/// Pipelines being created by worker threads.
struct Building {
    /// Every job, kept so that one a worker could not do is done here.
    jobs: Arc<Vec<Job>>,
    results: Receiver<(PipelineId, Built, Duration)>,
    done: usize,
}

/// Pipelines the browser is creating (`crate::web`).
#[cfg(target_arch = "wasm32")]
#[derive(Default)]
struct Requested {
    waiting: Vec<(Job, crate::web::Request, Stopwatch)>,
    /// Those done since there were last none.
    done: usize,
    pace: crate::web::Pace,
}

/// One `wgpu` pipeline per (variant, pass state, target formats).
///
/// Shared by every pass in a frame, so a forward pass and a shadow pass
/// drawing the same material each pay one pipeline creation, once. A pipeline
/// is asked for before the frame is recorded, which gives an id and queues
/// what is missing; the queue is then built by several threads at once, for
/// a driver compiles a pipeline on the thread that creates it.
#[derive(Default)]
pub struct PipelineCache {
    ids: HashMap<PipelineKey, PipelineId>,
    built: Vec<Option<Built>>,
    queued: Vec<Job>,
    building: Option<Building>,
    #[cfg(target_arch = "wasm32")]
    requested: Requested,
    layouts: HashMap<LayoutKey, wgpu::PipelineLayout>,
    /// Pipelines ever created, which [`PipelineCache::clear`] keeps.
    created: u64,
    creating: Duration,
    waiting: Duration,
}

/// Which four bind group layouts a pipeline layout was built from.
///
/// Groups 1 and 2 are the material's, and both may be absent; group 3 is
/// the pass's, described by its bindings' shapes. Group 0 is the frame's,
/// which has one shape for draws and one for passes without geometry.
type LayoutKey = (Vec<PassBinding>, String, bool);

impl PipelineCache {
    /// An empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Count a pipeline the calling thread took `time` to create.
    pub(crate) fn record_creation(&mut self, time: Duration) {
        self.created += 1;
        self.creating += time;
        self.waiting += time;
    }

    /// How many pipelines were ever created, in how long over every thread,
    /// and how long the caller waited for them.
    pub(crate) fn created(&self) -> (u64, Duration, Duration) {
        (self.created, self.creating, self.waiting)
    }

    /// How many pipelines are cached.
    pub fn len(&self) -> usize {
        self.built.iter().flatten().count()
    }

    /// Forget everything, e.g. because the frame group's layout changed.
    pub fn clear(&mut self) {
        self.ids.clear();
        self.built.clear();
        self.queued.clear();
        self.building = None;
        #[cfg(target_arch = "wasm32")]
        {
            self.requested = Requested::default();
        }
        self.layouts.clear();
    }

    /// The pipeline layout for a draw: the frame group, whatever the
    /// material declares, and the pass group if the pass reads anything.
    ///
    /// `wgpu` takes `Option`s, so a hole is expressible rather than
    /// needing a filler layout — which matters because a material that
    /// declares no parameters really does leave group 1 empty, while a
    /// pass that reads a G-buffer occupies group 3 above it.
    /// Trailing `None`s are trimmed, because a layout that stops at the
    /// last group it uses is the same layout.
    fn layout(
        &mut self,
        device: &wgpu::Device,
        frame: &wgpu::BindGroupLayout,
        material: &MaterialGroups<'_>,
        pass: &PassShape,
        geometry: bool,
    ) -> wgpu::PipelineLayout {
        // Keyed on *shapes*: layouts with the same entries are
        // interchangeable to `wgpu`, and layouts with different ones must
        // not share a pipeline layout.
        let key = (
            pass.bindings.clone(),
            material.signature.to_string(),
            geometry,
        );
        self.layouts
            .entry(key)
            .or_insert_with(|| {
                let mut groups: Vec<Option<&wgpu::BindGroupLayout>> = vec![
                    Some(frame),
                    material.material,
                    material.user,
                    pass.layout.as_ref(),
                ];
                while matches!(groups.last(), Some(None)) {
                    groups.pop();
                }
                device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("wxsl pass"),
                    bind_group_layouts: &groups,
                    immediate_size: 0,
                })
            })
            .clone()
    }

    /// The id under `key`, and whether its pipeline has yet to be queued.
    fn id(&mut self, key: PipelineKey) -> (PipelineId, bool) {
        if let Some(&id) = self.ids.get(&key) {
            return (id, false);
        }
        let id = self.built.len();
        self.ids.insert(key, id);
        self.built.push(None);
        (id, true)
    }

    /// The pipeline for drawing `variant`'s geometry in a pass of this shape.
    ///
    /// `fragment_entry` is the *module's*, not the stage's: whether a
    /// depth or shadow stage has a fragment program is a property of the
    /// material.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn geometry(
        &mut self,
        device: &wgpu::Device,
        frame: &wgpu::BindGroupLayout,
        material: &MaterialGroups<'_>,
        material_key: u64,
        pass: &PassShape,
        variant: &ShaderVariant,
        fragment_entry: Option<&str>,
        state: PassState,
        lines: bool,
    ) -> PipelineId {
        let (id, missing) = self.id(PipelineKey {
            module: variant.module.clone(),
            entries: (
                abi::VERTEX_ENTRY.to_string(),
                fragment_entry.map(str::to_string),
            ),
            state: Some(state),
            pass: pass.key,
            material: material_key,
            lines,
        });
        if missing {
            let layout = self.layout(device, frame, material, pass, true);
            // One buffer per declared attribute, at the slot the
            // interface numbered it — not a widened interleaved struct,
            // so a mesh can serve a material that wants colours and one
            // that does not without re-uploading its positions.
            let attributes = material
                .vertex
                .iter()
                .filter_map(|attribute| {
                    Some((
                        wgpu::VertexAttribute {
                            format: AttributeValues::format(attribute.ty)?,
                            offset: 0,
                            shader_location: attribute.location,
                        },
                        u64::from(attribute.ty.buffer_size().unwrap_or(4)),
                    ))
                })
                .collect();
            self.queued.push(Job {
                id,
                label: variant.label.clone(),
                layout,
                module: variant.module.clone(),
                kind: JobKind::Render {
                    vertex_entry: abi::VERTEX_ENTRY.to_string(),
                    fragment: fragment_entry.map(|entry| (entry.to_string(), pass.targets.clone())),
                    attributes: Some(attributes),
                    state,
                    lines,
                },
            });
        }
        id
    }

    /// The pipeline for a fullscreen pass running `variant` — the module
    /// of some effect, whose entry points name the stages here.
    ///
    /// No vertex buffer: the triangle comes from `@builtin(vertex_index)`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn screen(
        &mut self,
        device: &wgpu::Device,
        frame: &wgpu::BindGroupLayout,
        pass: &PassShape,
        variant: &ShaderVariant,
        vertex_entry: &str,
        fragment_entry: &str,
        state: PassState,
    ) -> PipelineId {
        let (id, missing) = self.id(PipelineKey {
            module: variant.module.clone(),
            entries: (vertex_entry.to_string(), Some(fragment_entry.to_string())),
            state: Some(state),
            pass: pass.key,
            material: 0,
            lines: false,
        });
        if missing {
            // No material, and therefore no material groups: by the time this
            // pass runs the material has already been resolved into the
            // G-buffer.
            let layout = self.layout(device, frame, &MaterialGroups::NONE, pass, false);
            self.queued.push(Job {
                id,
                label: variant.label.clone(),
                layout,
                module: variant.module.clone(),
                kind: JobKind::Render {
                    vertex_entry: vertex_entry.to_string(),
                    fragment: Some((fragment_entry.to_string(), pass.targets.clone())),
                    attributes: None,
                    state,
                    lines: false,
                },
            });
        }
        id
    }

    /// The pipeline for a compute effect's variant.
    ///
    /// The layout is the pass group and nothing else: a compute effect
    /// declares only `@group(3)`, having no draws to transform and — so
    /// far — no uniforms of its own.
    pub(crate) fn compute(
        &mut self,
        device: &wgpu::Device,
        pass: &PassShape,
        variant: &ShaderVariant,
        entry: &str,
    ) -> PipelineId {
        let (id, missing) = self.id(PipelineKey {
            module: variant.module.clone(),
            entries: (entry.to_string(), None),
            state: None,
            pass: pass.key,
            material: 0,
            lines: false,
        });
        if missing {
            // Groups 0–2 absent, the pass group at `abi::GROUP_PASS` —
            // where the effect's shader declares it.
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(&variant.label),
                bind_group_layouts: &[None, None, None, pass.layout.as_ref()],
                immediate_size: 0,
            });
            self.queued.push(Job {
                id,
                label: variant.label.clone(),
                layout,
                module: variant.module.clone(),
                kind: JobKind::Compute {
                    entry: entry.to_string(),
                },
            });
        }
        id
    }

    /// Create what is queued on worker threads, once those already busy are
    /// done, or have the browser do it on WebGPU; where there is neither, now.
    pub(crate) fn start(&mut self, device: &wgpu::Device) {
        #[cfg(target_arch = "wasm32")]
        if self.request(device) {
            return;
        }
        if self.queued.is_empty() || self.building.is_some() {
            return;
        }
        let threads = threads(device);
        if threads < 2 {
            while self.create_one(device) {}
            return;
        }
        let threads = threads.min(self.queued.len());
        let jobs = Arc::new(std::mem::take(&mut self.queued));
        let results = work(device, &jobs, threads);
        self.building = Some(Building {
            jobs,
            results,
            done: 0,
        });
    }

    /// [`PipelineCache::start`], except that without worker threads a call
    /// creates one pipeline: what a frame can afford.
    pub(crate) fn advance(&mut self, device: &wgpu::Device) {
        #[cfg(target_arch = "wasm32")]
        if self.request(device) {
            return;
        }
        if threads(device) < 2 {
            self.create_one(device);
        } else {
            self.start(device);
        }
    }

    /// Ask the browser for what is queued, as many at once as it bears: the
    /// rest waits for a poll. False if it has no call for it.
    #[cfg(target_arch = "wasm32")]
    fn request(&mut self, device: &wgpu::Device) -> bool {
        let Some(web) = device.as_webgpu() else {
            return false;
        };
        let room = self
            .requested
            .pace
            .at_once()
            .saturating_sub(self.requested.waiting.len())
            .min(self.queued.len());
        for job in self.queued.drain(..room).collect::<Vec<_>>() {
            let watch = Stopwatch::start();
            match crate::web::Request::new(web, job.call(), || job.build(device)) {
                Some(request) => self.requested.waiting.push((job, request, watch)),
                None => {
                    self.queued.push(job);
                    return false;
                }
            }
        }
        true
    }

    /// Take what the browser has answered, or with `all`, everything: what it
    /// has not is created here, for it cannot be waited for.
    #[cfg(target_arch = "wasm32")]
    fn collect(&mut self, device: &wgpu::Device, all: bool) {
        let Some(web) = device.as_webgpu() else {
            return;
        };
        if self.requested.waiting.is_empty() {
            return;
        }
        let answered = self.requested.waiting.iter();
        let answered = answered.filter(|(_, request, _)| request.is_answered());
        let answered = answered.count();
        self.requested.pace.polled(answered);
        for (job, request, watch) in std::mem::take(&mut self.requested.waiting) {
            if !all && !request.is_answered() {
                self.requested.waiting.push((job, request, watch));
                continue;
            }
            let built = request.finish(web, || job.build(device));
            self.take((job.id, built, watch.elapsed()));
            self.requested.done += 1;
        }
        if !all {
            self.request(device);
        }
        if self.requested.waiting.is_empty() {
            self.requested.done = 0;
            self.requested.pace.rest();
        }
    }

    /// Create the first queued pipeline here. False when there is none.
    fn create_one(&mut self, device: &wgpu::Device) -> bool {
        if self.queued.is_empty() {
            return false;
        }
        let job = self.queued.remove(0);
        let watch = Stopwatch::start();
        self.built[job.id] = Some(job.build(device));
        self.record_creation(watch.elapsed());
        true
    }

    /// Whether the pipeline `id` can be drawn with.
    pub(crate) fn is_built(&self, id: PipelineId) -> bool {
        self.built.get(id).is_some_and(Option::is_some)
    }

    /// `(done, total)` of the pipelines being created or queued, or `None`
    /// when there are none.
    pub(crate) fn progress(&self) -> Option<(usize, usize)> {
        let (done, total) = self
            .building
            .as_ref()
            .map_or((0, 0), |building| (building.done, building.jobs.len()));
        #[cfg(target_arch = "wasm32")]
        let (done, total) = (
            done + self.requested.done,
            total + self.requested.done + self.requested.waiting.len(),
        );
        let total = total + self.queued.len();
        (total > 0).then_some((done, total))
    }

    fn take(&mut self, (id, built, time): (PipelineId, Built, Duration)) {
        self.built[id] = Some(built);
        self.created += 1;
        self.creating += time;
    }

    /// Collect what the workers, or the browser, have finished.
    pub(crate) fn poll(&mut self, device: &wgpu::Device) {
        #[cfg(target_arch = "wasm32")]
        self.collect(device, false);
        while let Some(building) = self.building.as_mut() {
            match building.results.try_recv() {
                Ok(result) => {
                    building.done += 1;
                    self.take(result);
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.finish_building(device),
            }
        }
    }

    /// Wait for the workers, then create what they left.
    fn finish_building(&mut self, device: &wgpu::Device) {
        let Some(building) = self.building.take() else {
            return;
        };
        let watch = Stopwatch::start();
        while let Ok(result) = building.results.recv() {
            self.take(result);
        }
        self.waiting += watch.elapsed();
        for job in building.jobs.iter() {
            if self.built[job.id].is_none() {
                let watch = Stopwatch::start();
                self.built[job.id] = Some(job.build(device));
                self.record_creation(watch.elapsed());
            }
        }
    }

    /// Have every pipeline asked for so far.
    pub(crate) fn finish(&mut self, device: &wgpu::Device) {
        // What a browser was not asked for yet, its blocking call does at once.
        #[cfg(target_arch = "wasm32")]
        {
            self.collect(device, true);
            while self.create_one(device) {}
        }
        self.finish_building(device);
        self.start(device);
        self.finish_building(device);
    }

    /// The render pipeline `id`, after [`PipelineCache::finish`].
    pub(crate) fn render(&self, id: PipelineId) -> &wgpu::RenderPipeline {
        match &self.built[id] {
            Some(Built::Render(pipeline)) => pipeline,
            _ => unreachable!("a render pipeline asked for and finished"),
        }
    }

    /// The compute pipeline `id`, after [`PipelineCache::finish`].
    pub(crate) fn compute_pipeline(&self, id: PipelineId) -> &wgpu::ComputePipeline {
        match &self.built[id] {
            Some(Built::Compute(pipeline)) => pipeline,
            _ => unreachable!("a compute pipeline asked for and finished"),
        }
    }
}

/// How many threads create pipelines. One on GL, whose context belongs to a
/// thread at a time, and in a browser, which has none to give.
fn threads(device: &wgpu::Device) -> usize {
    if cfg!(target_arch = "wasm32") || device.adapter_info().backend == wgpu::Backend::Gl {
        return 1;
    }
    std::thread::available_parallelism().map_or(1, usize::from)
}

/// Create `jobs` on `threads` threads, answering as each is done.
#[cfg(not(target_arch = "wasm32"))]
fn work(
    device: &wgpu::Device,
    jobs: &Arc<Vec<Job>>,
    threads: usize,
) -> Receiver<(PipelineId, Built, Duration)> {
    let next = Arc::new(AtomicUsize::new(0));
    let (sender, results) = mpsc::channel();
    for _ in 0..threads {
        let (jobs, next) = (Arc::clone(jobs), Arc::clone(&next));
        let (device, sender) = (device.clone(), sender.clone());
        std::thread::spawn(move || {
            while let Some(job) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                let watch = Stopwatch::start();
                // Error scopes belong to a thread, so a pipeline the
                // device refuses is left out here: the caller's thread
                // creates it again, where the application hears of it.
                let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
                let built = job.build(&device);
                let refused = !matches!(ready(scope.pop()), Some(None));
                if refused {
                    continue;
                }
                if sender.send((job.id, built, watch.elapsed())).is_err() {
                    return;
                }
            }
        });
    }
    results
}

/// A device stays on its thread in a browser: every job is left to the caller.
#[cfg(target_arch = "wasm32")]
fn work(_: &wgpu::Device, _: &Arc<Vec<Job>>, _: usize) -> Receiver<(PipelineId, Built, Duration)> {
    mpsc::channel().1
}
