# 0027. Compile shaders ahead, create pipelines together

Status: Accepted

## Context

A first frame waits for WXSL to become WGSL, then for the driver to compile
every pipeline. wgpu has no asynchronous pipeline creation, a driver compiles
on the thread that asks, and a browser gives wgpu a single thread.

## Decision

- WGSL can be kept as a `CompiledShaders` file. An entry is keyed on a hash
  of all it was compiled from, and one that is not found is compiled.
- A frame names all its pipelines before recording, and creates the missing
  ones on worker threads. `Renderer::prepare_frame` does so ahead of the frame.
- In a browser the page substitutes the asynchronous calls while
  `prepare_frame` runs, then calls `Renderer::drop_pipelines`. The renderer
  has no browser code for it.
- Draws are not replayed from render bundles. Measured in Chrome with 717
  draws replayed a frame, they changed neither the CPU time nor the frame
  rate; binding only what changes between draws was enough.

## Consequences

- A stale file costs time, never a wrong picture.
- A pipeline a worker is refused is created again by the caller, whose error
  scopes and handlers then see the error.
- What is prepared is one frame: a pass or material added later still waits.
