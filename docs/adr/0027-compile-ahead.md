# 0027. Compile shaders ahead, create pipelines together

Status: Accepted

## Context

A first frame waits for WXSL to become WGSL, then for the driver to compile
every pipeline. wgpu has no asynchronous pipeline creation, a driver compiles
on the thread that asks, and a browser gives wgpu a single thread. A browser's
blocking call compiles in the process that draws every page: made from a
worker, it still stops them all.

## Decision

- WGSL can be kept as a `CompiledShaders` file. An entry is keyed on a hash
  of all it was compiled from, and one that is not found is compiled.
- A frame names all its pipelines before recording, and creates the missing
  ones on worker threads. `Renderer::prepare_frame` does so ahead of the frame.
- On WebGPU the renderer calls `create*PipelineAsync` itself, in `web.rs`, and
  gives wgpu the pipelines the browser made. The calls wgpu makes on its
  device are answered in the browser's place only while it describes or wraps
  one. It asks for a few at a time: Firefox compiles them one after the other
  where it draws the page, so a hundred asked for together stop it for as
  long as they all take. The count grows to four while polls come every
  frame, and its limit drops each time one comes late. The module goes away once wgpu has such calls (gfx-rs/wgpu#10438).
- WebGL2 creates one pipeline per poll in `CompileMode::Progressive`. A page
  can link the programs ahead, then call `Renderer::drop_pipelines`.
- Draws are not replayed from render bundles. Measured in Chrome with 717
  draws replayed a frame, they changed neither the CPU time nor the frame
  rate; binding only what changes between draws was enough.

## Consequences

- A stale file costs time, never a wrong picture.
- A pipeline a worker is refused is created again by the caller, whose error
  scopes and handlers then see the error.
- A browser cannot wait. A `CompileMode::Blocking` frame drawn before
  `Renderer::is_ready` has the missing pipelines created by the blocking calls.
- A page polls from `requestAnimationFrame`: a timer keeps running while no
  frame is shown, and hides that the browser is held up.
- What is prepared is one frame: a pass or material added later still waits.
