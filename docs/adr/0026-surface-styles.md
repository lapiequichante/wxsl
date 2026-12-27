# 0026. Select surface styles at runtime

Status: Accepted

## Context

The same PBR materials should render as photoreal, toon, low poly, pixel
art or clay, and a host wants to move between them with a slider.

## Decision

A style is a row of `wxsl_core::style::STYLES` and a WXSL module of hooks.
`LightingSet::with_styles` compiles the wanted ones into every lit shader, and
`SceneUniform::surface_style` selects one. Screen-space parts, the outline,
the pixels and the sky, are effects the host adds to its pass list.

## Consequences

- Switching costs a uniform write and compiles no pipeline.
- Lit shaders carry every style compiled in; a set without styles generates
  the code it did before.
- A style applies to the whole frame, not to one material.
- Low poly facets the shading, not the geometry: silhouettes stay smooth.
