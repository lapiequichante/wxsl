//! [`ShaderLibrary`]: the WXSL modules imports are resolved against.
//!
//! This crate compiles WXSL but ships none: the shader ABI and the node
//! library live in `wxsl-stdlib`, which this crate must not depend on
//! (
//! the dependency arrow only points into `wxsl-core`). So the application
//! hands the modules in, and a consumer can substitute its own ABI
//! implementation or add hand-written WXSL of its own the same way:
//!
//! ```text
//! let mut library = ShaderLibrary::new();
//! library.insert_all(wxsl_stdlib::MODULES.iter().copied());
//! library.insert("package::game::water", include_str!("water.wxsl"));
//! ```

use std::borrow::Cow;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use wxsl_core::abi;
use wxsl_core::macros::MacroSet;
use wxsl_core::wxsl::stable_hash;
use wxsl_lang::Modules;

use crate::compiled::CompiledShaders;
use crate::error::RenderError;
use crate::stats::WxslCounters;

/// A set of WXSL modules, keyed by module path.
#[derive(Clone, Debug, Default)]
pub struct ShaderLibrary {
    modules: Modules,
    /// Shared by clones: a background compile reads one.
    counters: Arc<WxslCounters>,
    /// Hash of every module, taken once per edit.
    fingerprint: OnceLock<u64>,
    compiled: Arc<CompiledShaders>,
    /// What compiling against this library or a clone of it made, once
    /// asked to keep it.
    recorded: Arc<Mutex<Option<CompiledShaders>>>,
}

impl ShaderLibrary {
    /// An empty library.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a module, returning the source it replaced.
    pub fn insert(
        &mut self,
        path: impl Into<String>,
        source: impl Into<Cow<'static, str>>,
    ) -> Option<Cow<'static, str>> {
        self.fingerprint = OnceLock::new();
        let path = path.into();
        let replaced = self
            .modules
            .get(&path)
            .map(|source| source.to_string().into());
        self.modules.insert(path, source.into());
        replaced
    }

    /// Add many modules, e.g. all of `wxsl_stdlib::MODULES`.
    pub fn insert_all<P, S>(&mut self, modules: impl IntoIterator<Item = (P, S)>)
    where
        P: Into<String>,
        S: Into<Cow<'static, str>>,
    {
        for (path, source) in modules {
            self.insert(path, source);
        }
    }

    /// The source of one module.
    pub fn get(&self, path: &str) -> Option<&str> {
        self.modules.get(path)
    }

    /// Whether `path` is present.
    pub fn contains(&self, path: &str) -> bool {
        self.modules.contains(path)
    }

    /// Number of modules.
    pub fn len(&self) -> usize {
        self.modules.len()
    }

    /// Whether the library is empty.
    pub fn is_empty(&self) -> bool {
        self.modules.is_empty()
    }

    /// Iterate over `(path, source)` in path order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.modules
            .paths()
            .map(|path| (path, self.modules.get(path).unwrap_or_default()))
    }

    /// Take the WGSL of the shaders in `compiled` instead of compiling them.
    /// One compiled from anything else than what this library and the
    /// materials hold is ignored.
    pub fn use_compiled(&mut self, compiled: CompiledShaders) {
        self.compiled = Arc::new(compiled);
    }

    /// Keep what is compiled against this library, or a clone of it, from
    /// here on.
    pub fn record_compiled(&self) {
        self.recorded().get_or_insert_default();
    }

    /// What was compiled since [`ShaderLibrary::record_compiled`].
    pub fn compiled(&self) -> CompiledShaders {
        self.recorded().clone().unwrap_or_default()
    }

    fn recorded(&self) -> MutexGuard<'_, Option<CompiledShaders>> {
        self.recorded.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The WGSL of `root` with `extra` mounted and `macros` bound, from what
    /// was compiled ahead or from `compile`.
    pub(crate) fn wgsl(
        &self,
        extra: &[(&str, Cow<'_, str>)],
        root: &str,
        macros: &MacroSet,
        compile: impl FnOnce() -> Result<String, RenderError>,
    ) -> Result<String, RenderError> {
        let recording = self.recorded().is_some();
        if !recording && self.compiled.is_empty() {
            return compile();
        }
        let mut inputs = format!("{}|{root}|{}", self.fingerprint(), macros.signature());
        for (path, source) in extra {
            let _ = write!(inputs, "|{path}|{}|{source}", source.len());
        }
        let key = stable_hash(inputs.as_bytes());
        let ahead = self.compiled.get(key).map(str::to_string);
        if ahead.is_some() {
            self.counters.found_ahead();
        }
        let wgsl = ahead.map_or_else(compile, Ok)?;
        if let Some(recorded) = self.recorded().as_mut() {
            recorded.insert(key, wgsl.clone());
        }
        Ok(wgsl)
    }

    fn fingerprint(&self) -> u64 {
        *self.fingerprint.get_or_init(|| {
            let mut hash = stable_hash(env!("CARGO_PKG_VERSION").as_bytes());
            for (path, source) in self.iter() {
                for text in [path, source] {
                    hash =
                        stable_hash(format!("{hash}|{}", stable_hash(text.as_bytes())).as_bytes());
                }
            }
            hash
        })
    }

    /// How many WXSL module parses compiling against this library, or a
    /// clone of it, has cost.
    pub fn parse_count(&self) -> u64 {
        self.counters.parses()
    }

    /// The modules and, once compiled against, their trees.
    pub(crate) fn modules(&self) -> &Modules {
        &self.modules
    }

    pub(crate) fn counters(&self) -> &Arc<WxslCounters> {
        &self.counters
    }

    /// The same modules, counted by `counters` from here on.
    pub(crate) fn counted_by(mut self, counters: Arc<WxslCounters>) -> Self {
        self.counters = counters;
        self
    }

    /// Check that every module the shader ABI names is present.
    ///
    /// Worth calling once at startup: the failure mode otherwise is a
    /// a "no module" error on the first material compiled, which is
    /// both later and less obvious than being told the library is incomplete.
    ///
    /// The shading function and the lighting pass are *generated* now, from
    /// the enabled lighting models, so they are not in any
    /// library — and a lighting model's module is checked by
    /// `Renderer::set_lighting`, which knows the set to check.
    pub fn check_abi(&self) -> Result<(), RenderError> {
        for module in [abi::SURFACE_MODULE, abi::VERTEX_MODULE, abi::SHADOW_MODULE] {
            if !self.contains(module) {
                return Err(RenderError::MissingModule {
                    module: module.to_string(),
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_abi_names_the_module_that_is_missing() {
        let mut library = ShaderLibrary::new();
        library.insert(abi::SURFACE_MODULE, "// stub");
        let error = library.check_abi().expect_err("incomplete library");
        match error {
            RenderError::MissingModule { module } => assert_eq!(module, abi::VERTEX_MODULE),
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn insert_replaces_and_reports_the_previous_source() {
        let mut library = ShaderLibrary::new();
        assert!(library.insert("package::a", "one").is_none());
        assert_eq!(library.insert("package::a", "two").as_deref(), Some("one"));
        assert_eq!(library.get("package::a"), Some("two"));
        assert_eq!(library.len(), 1);
    }
}
