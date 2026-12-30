//! Pipelines the browser creates without holding anything up.
//!
//! wgpu has only the blocking calls (gfx-rs/wgpu#10438 adds the others). On
//! WebGPU those compile in the GPU process every tab draws through: even
//! from a worker, no page shows a frame until they are done. So a pipeline is
//! built by wgpu twice, around `create*PipelineAsync`: once to describe it,
//! once to wrap what the browser made of the description. Neither compiles.

use std::cell::RefCell;
use std::rc::Rc;

use js_sys::{Function, Object, Promise, Reflect};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

/// How many pipelines to have the browser create at once.
///
/// Some compile them one after the other where they also draw the page: all
/// asked for together, they stop it until the last. Others compile several
/// side by side. The host polls once a frame, so frames that come late tell.
pub(crate) struct Pace {
    at_once: usize,
    /// What `at_once` may grow to: less each time that held the page up.
    most: usize,
    /// When it was last polled with some being created, in milliseconds.
    last: Option<f64>,
}

impl Default for Pace {
    fn default() -> Self {
        Pace {
            at_once: 1,
            most: 4,
            last: None,
        }
    }
}

impl Pace {
    /// A frame this late, in milliseconds, was held up by the compilation:
    /// loading and drawing alone make shorter gaps.
    const LATE: f64 = 500.0;

    pub(crate) fn at_once(&self) -> usize {
        self.at_once
    }

    /// A poll that found `answered` pipelines created.
    pub(crate) fn polled(&mut self, answered: usize) {
        let now = js_sys::Date::now();
        if self.last.is_some_and(|last| now - last > Self::LATE) {
            self.most = (self.at_once - 1).max(1);
        }
        self.at_once = (self.at_once + answered).min(self.most);
        self.last = Some(now);
    }

    /// Nothing is being created: the time to the next poll says nothing.
    pub(crate) fn rest(&mut self) {
        self.last = None;
    }
}

/// Which of the device's calls creates a pipeline.
#[derive(Clone, Copy)]
pub(crate) enum Call {
    Render,
    Compute,
}

impl Call {
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Call::Render => ("createRenderPipeline", "createRenderPipelineAsync"),
            Call::Compute => ("createComputePipeline", "createComputePipelineAsync"),
        }
    }
}

/// A pipeline the browser is creating.
pub(crate) struct Request {
    call: Call,
    answer: Rc<RefCell<Option<Result<JsValue, JsValue>>>>,
}

impl Request {
    /// Ask for the pipeline `build` creates with one `call`. `None` where the
    /// browser lacks the asynchronous one.
    pub(crate) fn new<T>(
        device: &wgpu::webgpu::GpuDevice,
        call: Call,
        build: impl FnOnce() -> T,
    ) -> Option<Self> {
        let create = Reflect::get(device.as_ref(), &call.names().1.into())
            .ok()?
            .dyn_into::<Function>()
            .ok()?;
        let (_, descriptor) = answering(device, call, Object::new().into(), build);
        let promise = create
            .call1(device.as_ref(), &descriptor?)
            .ok()?
            .dyn_into::<Promise>()
            .ok()?;
        let answer = Rc::new(RefCell::new(None));
        let slot = Rc::clone(&answer);
        wasm_bindgen_futures::spawn_local(async move {
            let result = JsFuture::from(promise).await;
            *slot.borrow_mut() = Some(result);
        });
        Some(Request { call, answer })
    }

    pub(crate) fn is_answered(&self) -> bool {
        self.answer.borrow().is_some()
    }

    /// `build` again, around the pipeline the browser made. One it refused is
    /// created by the blocking call, whose error the application hears of.
    pub(crate) fn finish<T>(
        self,
        device: &wgpu::webgpu::GpuDevice,
        build: impl FnOnce() -> T,
    ) -> T {
        match self.answer.take() {
            Some(Ok(pipeline)) => answering(device, self.call, pipeline, build).0,
            _ => build(),
        }
    }
}

/// Run `build` with `call` answering `pipeline`, and what it was asked for.
/// Only this device is touched, and only meanwhile: its own property hides
/// the prototype's method.
fn answering<T>(
    device: &wgpu::webgpu::GpuDevice,
    call: Call,
    pipeline: JsValue,
    build: impl FnOnce() -> T,
) -> (T, Option<JsValue>) {
    let asked = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&asked);
    let answer = Closure::<dyn FnMut(JsValue) -> JsValue>::new(move |descriptor| {
        *slot.borrow_mut() = Some(descriptor);
        pipeline.clone()
    });
    let (object, name) = (device.unchecked_ref::<Object>(), call.names().0.into());
    let hidden = Reflect::set(object, &name, answer.as_ref()).unwrap_or(false);
    let built = build();
    if hidden {
        let _ = Reflect::delete_property(object, &name);
    }
    let asked = asked.take();
    (built, asked)
}
