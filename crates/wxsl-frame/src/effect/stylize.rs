//! The screen half of the surface styles (`wxsl_core::style`): ink outlines,
//! warm paper, the pixels of pixel art and a sky to match.
//!
//! [`sky`] goes over the background. [`outline`] and [`paper`] go over the
//! shaded frame before the tonemap, and so do [`watercolor`] and
//! [`misregister`]. [`pixelate`]
//! goes after it, because a palette is made of display colours.

use super::{
    Downlevel, Effect, EffectInput, EffectInputKind, EffectKind, EffectParameter, EffectShader,
};
use crate::graph::FrameGraph;
use crate::pass::{Attachment, PassDesc, Read, ResourceDesc, ResourceId};
use crate::types::{Color, TextureFormat};
use wxsl_core::node::Value;

/// Ink where the depth breaks: silhouettes and sharp creases, `width` pixels
/// wide, `color` mixed in by `strength`. A plane never inks itself, however
/// grazing, and distant lines fade out past `reach` world units. `texture`
/// also inks the edges in the textures of a frame in the graphite style.
pub const OUTLINE: Effect = Effect {
    id: "wxsl.outline",
    label: "outline",
    description:
        "Ink silhouettes and creases found in the depth, and a graphite drawing's textures.",
    kind: EffectKind::Screen {
        vertex_entry: "outline_vs",
        fragment_entry: "outline_fs",
    },
    inputs: &[
        EffectInput {
            name: "color",
            kind: EffectInputKind::Image,
            description: "The frame, as linear radiance.",
            history: 0,
        },
        EffectInput {
            name: "depth",
            kind: EffectInputKind::DepthImage,
            description: "The opaque depth the lines are found in.",
            history: 0,
        },
    ],
    outputs: &[],
    parameters: &[
        EffectParameter {
            name: "color",
            default: Value::Vec4([0.0, 0.0, 0.0, 1.0]),
        },
        EffectParameter {
            name: "width",
            default: Value::F32(1.5),
        },
        EffectParameter {
            name: "strength",
            default: Value::F32(1.0),
        },
        EffectParameter {
            name: "reach",
            default: Value::F32(200.0),
        },
        EffectParameter {
            name: "texture",
            default: Value::F32(0.0),
        },
    ],
    shader: EffectShader::Source {
        path: "package::wxsl::outline",
        wxsl: include_str!("../../shaders/outline.wxsl"),
    },
    downlevel: Downlevel::Portable,
};

/// A monochrome drawing on warm paper. The paper's grain is the style's own,
/// laid on the surfaces.
/// `strength` also darkens the light side of every change in value, which
/// thickens a pencil's strokes.
pub const PAPER: Effect = Effect {
    id: "wxsl.paper",
    label: "paper",
    description: "Finish a graphite drawing on warm paper, with lines at changes in value.",
    kind: EffectKind::Screen {
        vertex_entry: "paper_vs",
        fragment_entry: "paper_fs",
    },
    inputs: &[EffectInput {
        name: "color",
        kind: EffectInputKind::Image,
        description: "The complete frame in linear radiance.",
        history: 0,
    }],
    outputs: &[],
    parameters: &[EffectParameter {
        name: "strength",
        default: Value::F32(0.0),
    }],
    shader: EffectShader::Source {
        path: "package::wxsl::paper",
        wxsl: include_str!("../../shaders/paper.wxsl"),
    },
    downlevel: Downlevel::Portable,
};

/// A frame in the watercolor style left to bleed, `bleed` pixels far, with
/// a dark `rim` inside each wash.
/// Before the tonemap, and after any ink that should run too.
pub const WATERCOLOR: Effect = Effect {
    id: "wxsl.watercolor",
    label: "watercolor",
    description: "Let a watercolor's washes bleed and dry with a rim.",
    kind: EffectKind::Screen {
        vertex_entry: "watercolor_vs",
        fragment_entry: "watercolor_fs",
    },
    inputs: &[EffectInput {
        name: "color",
        kind: EffectInputKind::Image,
        description: "The frame, as linear radiance.",
        history: 0,
    }],
    outputs: &[],
    parameters: &[
        EffectParameter {
            name: "bleed",
            default: Value::F32(5.0),
        },
        EffectParameter {
            name: "rim",
            default: Value::F32(1.0),
        },
    ],
    shader: EffectShader::Source {
        path: "package::wxsl::watercolor",
        wxsl: include_str!("../../shaders/watercolor.wxsl"),
    },
    downlevel: Downlevel::Portable,
};

/// A risograph's plates out of line by `offset` pixels: a fringe of pink and
/// one of teal beside every edge. Before the tonemap, and after any ink.
pub const MISREGISTER: Effect = Effect {
    id: "wxsl.misregister",
    label: "misregister",
    description: "Lay two of a print's inks a little to a side.",
    kind: EffectKind::Screen {
        vertex_entry: "misregister_vs",
        fragment_entry: "misregister_fs",
    },
    inputs: &[EffectInput {
        name: "color",
        kind: EffectInputKind::Image,
        description: "The frame, as linear radiance.",
        history: 0,
    }],
    outputs: &[],
    parameters: &[EffectParameter {
        name: "offset",
        default: Value::F32(2.0),
    }],
    shader: EffectShader::Source {
        path: "package::wxsl::misregister",
        wxsl: include_str!("../../shaders/misregister.wxsl"),
    },
    downlevel: Downlevel::Portable,
};

/// One flat colour per `size` pixels square, in a palette of `levels`
/// lightnesses, ordered-dithered by `dither`. A `palette` of 1 to 3 is one of
/// sixteen drawn colours instead (ember, meadow, dusk). Reads and writes
/// display values.
pub const PIXELATE: Effect = Effect {
    id: "wxsl.pixelate",
    label: "pixelate",
    description: "Turn the displayed frame into large pixels of a small, dithered palette.",
    kind: EffectKind::Screen {
        vertex_entry: "pixelate_vs",
        fragment_entry: "pixelate_fs",
    },
    inputs: &[EffectInput {
        name: "image",
        kind: EffectInputKind::Image,
        description: "The frame after the tonemap, encoded for the display.",
        history: 0,
    }],
    outputs: &[],
    parameters: &[
        EffectParameter {
            name: "size",
            default: Value::F32(4.0),
        },
        EffectParameter {
            name: "levels",
            default: Value::F32(10.0),
        },
        EffectParameter {
            name: "dither",
            default: Value::F32(0.6),
        },
        EffectParameter {
            name: "palette",
            default: Value::F32(0.0),
        },
    ],
    shader: EffectShader::Source {
        path: "package::wxsl::pixelate",
        wxsl: include_str!("../../shaders/pixelate.wxsl"),
    },
    downlevel: Downlevel::Portable,
};

/// The background redrawn from its radiance cube in flat bands of `bands`
/// stops, in flat triangles, `facets` across half a cube face, or both. Zero
/// leaves either out. The styles do not reach it, as no surface is there; in
/// a frame in one that draws on paper, this draws the background to match.
pub const SKY: Effect = Effect {
    id: "wxsl.style_sky",
    label: "stylized sky",
    description:
        "Redraw the background in flat bands or facets, or as the frame's style draws on paper.",
    kind: EffectKind::Screen {
        vertex_entry: "style_sky_vs",
        fragment_entry: "style_sky_fs",
    },
    inputs: &[
        EffectInput {
            name: "color",
            kind: EffectInputKind::Image,
            description: "The frame, as linear radiance.",
            history: 0,
        },
        EffectInput {
            name: "depth",
            kind: EffectInputKind::DepthImage,
            description: "The opaque depth the background shows past.",
            history: 0,
        },
        EffectInput {
            name: "radiance",
            kind: EffectInputKind::Image,
            description: "The background's radiance cube.",
            history: 0,
        },
    ],
    outputs: &[],
    parameters: &[
        EffectParameter {
            name: "bands",
            default: Value::F32(0.5),
        },
        EffectParameter {
            name: "facets",
            default: Value::F32(0.0),
        },
    ],
    shader: EffectShader::Source {
        path: "package::wxsl::style_sky",
        wxsl: include_str!("../../shaders/style_sky.wxsl"),
    },
    downlevel: Downlevel::Portable,
};

/// `color` with its background, `radiance`, redrawn in `bands` and
/// `facets`, by the pass labelled `name`; answers the new image.
pub fn sky(
    graph: &mut FrameGraph,
    color: ResourceId,
    depth: ResourceId,
    radiance: ResourceId,
    [bands, facets]: [f32; 2],
    name: &str,
) -> ResourceId {
    let into = graph.resource(ResourceDesc::color(name, TextureFormat::Rgba16Float));
    graph.pass(
        PassDesc::screen(name, SKY.id)
            .with_color(Attachment::clear(into, Color::TRANSPARENT))
            .with_reads([
                Read::current(color),
                Read::current(depth),
                Read::current(radiance),
            ])
            .with_parameter("bands", Value::F32(bands))
            .with_parameter("facets", Value::F32(facets)),
    );
    into
}

/// `color` inked into `into`, by the pass labelled `name`.
pub fn outline(
    graph: &mut FrameGraph,
    color: ResourceId,
    depth: ResourceId,
    into: ResourceId,
    width: f32,
    name: &str,
) {
    graph.pass(
        PassDesc::screen(name, OUTLINE.id)
            .with_color(Attachment::clear(into, Color::TRANSPARENT))
            .with_reads([Read::current(color), Read::current(depth)])
            .with_parameter("width", Value::F32(width)),
    );
}

/// Finish `color` on paper in the pass labelled `name`.
pub fn paper(graph: &mut FrameGraph, color: ResourceId, name: &str) -> ResourceId {
    let into = graph.resource(ResourceDesc::color(name, TextureFormat::Rgba16Float));
    graph.pass(
        PassDesc::screen(name, PAPER.id)
            .with_color(Attachment::clear(into, Color::TRANSPARENT))
            .with_reads([Read::current(color)]),
    );
    into
}

/// Let the washes of `color` bleed in the pass labelled `name`.
pub fn watercolor(graph: &mut FrameGraph, color: ResourceId, name: &str) -> ResourceId {
    let into = graph.resource(ResourceDesc::color(name, TextureFormat::Rgba16Float));
    graph.pass(
        PassDesc::screen(name, WATERCOLOR.id)
            .with_color(Attachment::clear(into, Color::TRANSPARENT))
            .with_reads([Read::current(color)]),
    );
    into
}

/// Shift the plates of `color` in the pass labelled `name`.
pub fn misregister(graph: &mut FrameGraph, color: ResourceId, name: &str) -> ResourceId {
    let into = graph.resource(ResourceDesc::color(name, TextureFormat::Rgba16Float));
    graph.pass(
        PassDesc::screen(name, MISREGISTER.id)
            .with_color(Attachment::clear(into, Color::TRANSPARENT))
            .with_reads([Read::current(color)]),
    );
    into
}

/// The displayed `image` in pixels of `size`, into `into`, by the pass
/// labelled `name`.
pub fn pixelate(
    graph: &mut FrameGraph,
    image: ResourceId,
    into: Attachment,
    size: f32,
    name: &str,
) {
    graph.pass(
        PassDesc::screen(name, PIXELATE.id)
            .with_color(into)
            .with_reads([Read::current(image)])
            .with_parameter("size", Value::F32(size)),
    );
}
