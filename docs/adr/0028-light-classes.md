# 0028. Compile lit shaders for a class of lights

Status: Accepted

## Context

A lit shader carries every kind of light, and the code for lamps and
rectangles is a large part of what a driver compiles and of what it runs.
Many scenes only have a sun.

## Decision

`LightClass` is what a renderer compiles for: `Sun`, `Punctual` or `Full`, the
default. It pins two ABI macros, `wxsl_punctual_lights` and
`wxsl_area_lights`, on the stages that shade. A frame with a light outside
the class widens it; only `Renderer::set_light_class` narrows it.

## Consequences

- A class never changes a picture. Too narrow a one costs a compilation when
  the light arrives.
- A host that never sets one compiles what it did before.
- A lighting model does not see the class: the light loop around it does.
