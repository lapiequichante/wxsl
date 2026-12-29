//! What compiling shaders has cost, counted where the work happens.
//!
//! The WXSL half is counted by the [`crate::ShaderLibrary`] a compilation
//! reads, because its clones travel to the worker thread; the device half by
//! the caches that create modules and pipelines. [`CompileStats`] is the two
//! read together.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// What a renderer has spent compiling, since it was created.
///
/// Counts are exact and the same on every machine. Times are wall-clock, and
/// zero in a browser, which offers no clock here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct CompileStats {
    /// Shader variants compiled: a material for a stage, or an effect, under
    /// one set of macros.
    pub variants: u64,
    /// Variants asked for again and served from the cache.
    pub variant_hits: u64,
    /// Shader modules created on the device, one for each WGSL text.
    pub modules: u64,
    /// Bytes of WGSL handed to the device.
    pub wgsl_bytes: u64,
    /// WXSL modules parsed, each time one was.
    pub module_parses: u64,
    /// Shaders whose WGSL was compiled ahead ([`crate::CompiledShaders`]).
    pub compiled_ahead: u64,
    /// Native pipelines created.
    pub pipelines: u64,
    /// Time from WXSL to WGSL, on whichever thread it ran.
    pub wxsl_time: Duration,
    /// Time creating shader modules.
    pub module_time: Duration,
    /// Time creating native pipelines, summed over the threads that did.
    pub pipeline_time: Duration,
    /// The part of those times the thread that called the renderer worked or
    /// waited.
    pub blocking_time: Duration,
}

/// The WXSL half, shared by every clone of a library.
#[derive(Debug, Default)]
pub(crate) struct WxslCounters {
    parses: AtomicU64,
    ahead: AtomicU64,
    nanos: AtomicU64,
}

impl WxslCounters {
    pub(crate) fn record(&self, parses: u64, time: Duration) {
        self.parses.fetch_add(parses, Ordering::Relaxed);
        self.nanos
            .fetch_add(time.as_nanos() as u64, Ordering::Relaxed);
    }

    pub(crate) fn found_ahead(&self) {
        self.ahead.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn ahead(&self) -> u64 {
        self.ahead.load(Ordering::Relaxed)
    }

    pub(crate) fn parses(&self) -> u64 {
        self.parses.load(Ordering::Relaxed)
    }

    pub(crate) fn time(&self) -> Duration {
        Duration::from_nanos(self.nanos.load(Ordering::Relaxed))
    }
}

/// A clock that reads zero where `std` has none.
pub(crate) struct Stopwatch(#[cfg(not(target_arch = "wasm32"))] std::time::Instant);

impl Stopwatch {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn start() -> Self {
        Stopwatch(std::time::Instant::now())
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn start() -> Self {
        Stopwatch()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn elapsed(&self) -> Duration {
        self.0.elapsed()
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn elapsed(&self) -> Duration {
        Duration::ZERO
    }
}
