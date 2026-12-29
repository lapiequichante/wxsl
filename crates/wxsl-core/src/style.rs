//! Surface styles: other ways to render the surface a PBR graph describes.
//!
//! A *lighting model* answers how one surface responds to light, and its
//! material names it. A *style* restyles every surface of the frame, whatever
//! its model, without touching a material or a document. It is a row here and
//! a module under `package::lighting::styles`, with these hooks, all optional:
//!
//! * `surface`, `fn(surface: Surface, ctx: SurfaceContext) -> Surface`: changes
//!   the surface the graph produced, before it is shaded or stored;
//! * `glass`, `fn(surface: Surface, ctx: SurfaceContext, style: u32) ->
//!   Surface`: the same for a refractive one, whose base colour tints what is
//!   behind it. `style` is the id;
//! * `unlit`, `fn(color: vec4f, ctx: SurfaceContext, style: u32) -> vec4f`:
//!   changes the colour of a material whose graph writes it without lighting,
//!   except an [`crate::material::MaterialConfig::overlay`];
//! * `light`, `fn(surface: Surface, ctx: SurfaceContext, light: LightSample) ->
//!   vec3f`: replaces the model's response to one light, and `ambient`,
//!   `fn(surface: Surface, ctx: SurfaceContext) -> vec3f`, its response to the
//!   environment. The shadow and the occlusion still multiply them;
//! * `resolve`, `fn(surface: Surface, ctx: SurfaceContext, lit: vec3f) ->
//!   vec3f`: turns their sum into radiance. It sees the shadow, which a model
//!   never does: that is where a toon's bands belong. The emission is added to
//!   it, unless [`StyleLighting::emission`] leaves that to the hook.
//!
//! [`crate::lighting::LightingSet::with_styles`] compiles styles in. A surface
//! is then in, first of these to be given: the frame's
//! (`scene.surface_style`, so switching compiles nothing), its material's
//! ([`crate::material::MaterialConfig::style`]), or that of its graph's output
//! node ([`SurfaceStyle::output_def`]).
//! A set without styles generates exactly the code it did before they
//! existed. Everything stays linear radiance until the tonemap.

use std::fmt::Write as _;

use crate::abi;
use crate::graph::Graph;
use crate::identity;
use crate::node::{NodeDefinition, NodeRegistry};

/// The style every frame starts in, and id 0: surfaces shaded by their own
/// lighting model.
pub const PHOTOREAL: &str = "wxsl.photoreal";

/// One past the highest id a style may have.
pub const MAX_STYLES: u32 = 32;

/// One surface style: a registry entry. See the module's documentation for
/// the hooks' contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct SurfaceStyle {
    /// What `scene.surface_style` holds for it; 0 is [`PHOTOREAL`].
    pub id: u32,
    /// Its name, `package.name`.
    pub name: &'static str,
    /// WXSL module path holding the hooks.
    pub module: &'static str,
    /// Changes the surface before it is shaded.
    pub surface: Option<&'static str>,
    /// Changes a refractive surface instead, before the glass is composed
    /// over the frame; without one, `surface` does.
    pub glass: Option<&'static str>,
    /// Changes the colour of a material that is not lit.
    pub unlit: Option<&'static str>,
    /// Replaces the lighting model.
    pub lighting: Option<StyleLighting>,
    /// What the style is, for editors and diagnostics.
    pub doc: &'static str,
}

impl SurfaceStyle {
    /// The style `name`, whose hooks are in `module`. It changes nothing
    /// until it is given one.
    pub const fn new(id: u32, name: &'static str, module: &'static str, doc: &'static str) -> Self {
        SurfaceStyle {
            id,
            name,
            module,
            surface: None,
            glass: None,
            unlit: None,
            lighting: None,
            doc,
        }
    }

    /// Change the surface before it is shaded.
    pub const fn surface(mut self, surface: &'static str) -> Self {
        self.surface = Some(surface);
        self
    }

    /// Change a refractive surface before the glass is composed.
    pub const fn glass(mut self, glass: &'static str) -> Self {
        self.glass = Some(glass);
        self
    }

    /// Change the colour of a material that is not lit.
    pub const fn unlit(mut self, unlit: &'static str) -> Self {
        self.unlit = Some(unlit);
        self
    }

    /// The hook that changes the surface in `stage`, and whether it is
    /// `glass`, which also takes the style's id.
    pub(crate) fn surface_in(&self, stage: abi::MaterialStage) -> Option<(&'static str, bool)> {
        match (stage, self.glass) {
            (abi::MaterialStage::REFRACTION_SURFACE, Some(glass)) => Some((glass, true)),
            _ => self.surface.map(|surface| (surface, false)),
        }
    }

    /// Replace the lighting model.
    pub const fn lighting(mut self, lighting: StyleLighting) -> Self {
        self.lighting = Some(lighting);
        self
    }

    /// The surface output that puts a material in this style, whatever set
    /// it is compiled against as long as the style is enabled. Its sockets are
    /// [`abi::surface_output_def`]'s, so one replaces the other. Its id is
    /// `output.` and the style's name, without the shipped package.
    pub fn output_def(&self) -> NodeDefinition {
        let short = identity::resolve(self.name)
            .strip_prefix(&format!("{}.", identity::PACKAGE))
            .map_or(self.name.to_string(), str::to_string);
        let spoken = short.replace(['_', '.'], " ");
        let (first, rest) = spoken.split_at(1);
        abi::surface_output(
            &format!("{OUTPUT_PREFIX}{short}"),
            &format!("{}{rest} output", first.to_uppercase()),
            &format!(
                "The surface output, in the `{}` style. {} The pipeline's \
                 lighting set must enable it; a style the frame is drawn in \
                 wins over it.",
                self.name, self.doc
            ),
        )
    }
}

const OUTPUT_PREFIX: &str = "output.";

/// The shipped style named `name`; a bare name is this package's.
pub fn shipped(name: &str) -> Option<SurfaceStyle> {
    let name = identity::resolve(name);
    STYLES.iter().find(|style| style.name == name).copied()
}

/// The style `graph`'s surface output asks for, by name, or `None` for the
/// plain output and for one of the host's own.
pub fn of_graph<'a>(graph: &'a Graph, registry: &NodeRegistry) -> Option<&'a str> {
    let output = *graph.surface_outputs(registry).first()?;
    let id = graph.node(output)?.def.as_str();
    id.strip_prefix(OUTPUT_PREFIX)
        .filter(|_| id != abi::SURFACE_OUTPUT_ID)
}

/// The functions that stand in for a lighting model, all or none: a style's
/// `resolve` only makes sense of what its own `light` and `ambient` sum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StyleLighting {
    /// The response to one light.
    pub light: &'static str,
    /// The response to the environment.
    pub ambient: &'static str,
    /// The radiance their sum stands for.
    pub resolve: &'static str,
    /// Whether `resolve` also answers for `surface.emissive`, which is
    /// otherwise added to it.
    pub emission: bool,
}

const CEL: StyleLighting = StyleLighting {
    light: "style_toon_light",
    ambient: "style_toon_ambient",
    resolve: "style_toon_resolve",
    emission: false,
};

/// The lighting of a style drawn on paper, which only differs by its `resolve`.
const fn on_paper(resolve: &'static str) -> StyleLighting {
    StyleLighting {
        light: "style_paper_light",
        ambient: "style_paper_ambient",
        resolve,
        emission: true,
    }
}

/// The styles this library ships, beside [`PHOTOREAL`].
pub const STYLES: &[SurfaceStyle] = &[
    SurfaceStyle {
        id: 1,
        name: "wxsl.toon",
        module: "package::lighting::styles::toon",
        surface: Some("style_toon_surface"),
        glass: None,
        unlit: None,
        lighting: Some(CEL),
        doc: "Flat colour in a few bands of light, with hard-edged highlights.",
    },
    SurfaceStyle {
        id: 2,
        name: "wxsl.low_poly",
        module: "package::lighting::styles::low_poly",
        surface: Some("style_low_poly_surface"),
        glass: None,
        unlit: None,
        lighting: None,
        doc: "Broad flat facets, shaded by the surface's own model.",
    },
    SurfaceStyle {
        id: 3,
        name: "wxsl.pixel_art",
        module: "package::lighting::styles::toon",
        surface: Some("style_toon_surface"),
        glass: None,
        unlit: None,
        lighting: Some(CEL),
        doc: "The toon's light, meant to go through the pixelate effect.",
    },
    SurfaceStyle {
        id: 4,
        name: "wxsl.clay",
        module: "package::lighting::styles::clay",
        surface: Some("style_clay_surface"),
        glass: None,
        unlit: None,
        lighting: None,
        doc: "Matte grey modelling clay, lit as usual; what emits keeps its colour.",
    },
    SurfaceStyle {
        id: 5,
        name: "wxsl.graphite",
        module: "package::lighting::styles::paper",
        surface: Some("style_graphite_surface"),
        glass: Some("style_paper_glass"),
        unlit: Some("style_paper_unlit"),
        lighting: Some(on_paper("style_graphite_resolve")),
        doc: "White clay drawn in pencil: strokes laid along the uv, closer and crossed in shadow.",
    },
    SurfaceStyle {
        id: 6,
        name: "wxsl.shaded_graphite",
        module: "package::lighting::styles::paper",
        surface: Some("style_graphite_surface"),
        glass: Some("style_paper_glass"),
        unlit: Some("style_paper_unlit"),
        lighting: Some(on_paper("style_shaded_graphite_resolve")),
        doc: "The graphite's strokes over greys that follow the light.",
    },
    SurfaceStyle {
        id: 7,
        name: "wxsl.watercolor",
        module: "package::lighting::styles::paper",
        surface: Some("style_watercolor_surface"),
        glass: Some("style_paper_glass"),
        unlit: Some("style_paper_unlit"),
        lighting: Some(on_paper("style_watercolor_resolve")),
        doc: "Pale washes on white paper, denser at bends, grazing angles and in shade.",
    },
    SurfaceStyle {
        id: 8,
        name: "wxsl.colored_pencil",
        module: "package::lighting::styles::paper",
        surface: Some("style_colored_pencil_surface"),
        glass: Some("style_paper_glass"),
        unlit: Some("style_paper_unlit"),
        lighting: Some(on_paper("style_colored_pencil_resolve")),
        doc: "Colour filled in with faint slanted strokes, pressed harder at bends and grazing angles.",
    },
    SurfaceStyle {
        id: 9,
        name: "wxsl.crayon",
        module: "package::lighting::styles::paper",
        surface: Some("style_crayon_surface"),
        glass: Some("style_paper_glass"),
        unlit: Some("style_paper_unlit"),
        lighting: Some(on_paper("style_crayon_resolve")),
        doc: "Wax crayon rubbed over the paper's tooth, which only the shade fills.",
    },
    SurfaceStyle {
        id: 10,
        name: "wxsl.blueprint",
        module: "package::lighting::styles::paper",
        surface: Some("style_graphite_surface"),
        glass: Some("style_paper_glass"),
        unlit: Some("style_paper_unlit"),
        lighting: Some(on_paper("style_blueprint_resolve")),
        doc: "White lines and hatching on blue paper; the shade alone sets how many.",
    },
    SurfaceStyle {
        id: 11,
        name: "wxsl.neon",
        module: "package::lighting::styles::paper",
        surface: Some("style_colored_pencil_surface"),
        glass: Some("style_paper_glass"),
        unlit: Some("style_paper_unlit"),
        lighting: Some(on_paper("style_neon_resolve")),
        doc: "Black surfaces edged with cyan and magenta light; what emits keeps its colour.",
    },
    SurfaceStyle {
        id: 12,
        name: "wxsl.comic",
        module: "package::lighting::styles::paper",
        surface: Some("style_colored_pencil_surface"),
        glass: Some("style_paper_glass"),
        unlit: Some("style_paper_unlit"),
        lighting: Some(on_paper("style_comic_resolve")),
        doc: "Flat, pure colours with shadows in halftone dots.",
    },
    SurfaceStyle {
        id: 13,
        name: "wxsl.manga",
        module: "package::lighting::styles::paper",
        surface: Some("style_colored_pencil_surface"),
        glass: Some("style_paper_glass"),
        unlit: Some("style_paper_unlit"),
        lighting: Some(on_paper("style_manga_resolve")),
        doc: "Black ink on white paper, greys in halftone dots.",
    },
    SurfaceStyle {
        id: 14,
        name: "wxsl.risograph",
        module: "package::lighting::styles::paper",
        surface: Some("style_colored_pencil_surface"),
        glass: Some("style_paper_glass"),
        unlit: Some("style_paper_unlit"),
        lighting: Some(on_paper("style_riso_resolve")),
        doc: "Fluorescent pink, teal and yellow inks over each other, two of them in dots.",
    },
];

/// The styles a generated function can shade in, and the expression that
/// answers which.
#[derive(Clone, Debug, Default)]
pub(crate) struct StyleChoice<'a> {
    pub(crate) styles: &'a [SurfaceStyle],
    pub(crate) pick: String,
}

impl<'a> StyleChoice<'a> {
    /// The frame's style, or `own` when the frame imposes none.
    pub(crate) fn of_material(styles: &'a [SurfaceStyle], own: u32) -> Self {
        let pick = match own {
            0 => "scene.surface_style".to_string(),
            own => {
                format!("select(scene.surface_style, {own}u, scene.surface_style == 0u)")
            }
        };
        StyleChoice { styles, pick }
    }

    /// A `switch` over the styles `hook` answers for, each arm being the
    /// statement it answers; nothing when it answers for none.
    pub(crate) fn switch(&self, hook: impl Fn(&SurfaceStyle) -> Option<String>) -> String {
        // Styles that share a hook share its arm: a backend inlines each one.
        let mut hooks: Vec<(String, String)> = Vec::new();
        for style in self.styles {
            if let Some(statement) = hook(style) {
                match hooks.iter_mut().find(|(_, known)| *known == statement) {
                    Some((ids, _)) => {
                        let _ = write!(ids, ", {}u", style.id);
                    }
                    None => hooks.push((format!("{}u", style.id), statement)),
                }
            }
        }
        let mut arms = String::new();
        for (ids, statement) in hooks {
            let _ = writeln!(arms, "        case {ids}: {{ {statement} }}");
        }
        match arms.is_empty() {
            true => arms,
            false => format!(
                "    switch {} {{\n{arms}        default: {{}}\n    }}\n",
                self.pick
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lighting::{default_set, shade_surface, Dispatch, LightingError};

    #[test]
    fn a_set_names_its_styles_and_keeps_its_identity_without_any() {
        let plain = default_set().unwrap();
        let none = plain.clone().with_styles([]).unwrap();
        assert_eq!(plain.signature(), none.signature());
        assert_eq!(plain.style_id("photoreal"), Ok(0));
        assert!(matches!(
            plain.style_id("toon"),
            Err(LightingError::UnknownStyle { .. })
        ));

        let styled = plain.clone().with_styles(STYLES.iter().copied()).unwrap();
        assert_ne!(plain.stable_id(), styled.stable_id());
        for style in STYLES {
            assert_eq!(styled.style_id(style.name), Ok(style.id));
        }
    }

    #[test]
    fn a_style_needs_a_package_and_an_id_of_its_own() {
        let refused = |edit: fn(&mut SurfaceStyle)| {
            let mut style = STYLES[1];
            edit(&mut style);
            let set = default_set().unwrap().with_styles([STYLES[0], style]);
            assert!(
                matches!(set, Err(LightingError::InvalidStyle { .. })),
                "{style:?}"
            );
        };
        refused(|style| style.id = 0);
        refused(|style| style.id = STYLES[0].id);
        refused(|style| style.id = MAX_STYLES);
        refused(|style| style.name = "toon");
        refused(|style| style.name = STYLES[0].name);
        refused(|style| style.name = PHOTOREAL);
    }

    #[test]
    fn a_style_may_answer_for_emission_and_glass() {
        let styled = |name| {
            let set = default_set().unwrap();
            let set = set.with_styles([shipped(name).unwrap()]).unwrap();
            shade_surface(&Dispatch::Switch(set)).source
        };
        assert!(styled("crayon").contains("return vec4f(style_crayon_resolve("));
        assert!(styled("toon").contains("lit = style_toon_resolve("));

        let glass = abi::MaterialStage::REFRACTION_SURFACE;
        let crayon = shipped("crayon").unwrap();
        assert_eq!(crayon.surface_in(glass), Some(("style_paper_glass", true)));
        let gbuffer = abi::MaterialStage::GBUFFER;
        assert_eq!(
            crayon.surface_in(gbuffer),
            Some(("style_crayon_surface", false))
        );
        let toon = shipped("toon").unwrap();
        assert_eq!(toon.surface_in(glass), Some(("style_toon_surface", false)));
    }

    #[test]
    fn a_style_reaches_a_material_that_is_not_lit_unless_it_is_an_overlay() {
        use crate::codegen::{generate, CodegenOptions};
        use crate::material::MaterialConfig;
        use crate::{NodeDefinition, Socket, ValueType};

        let mut registry = NodeRegistry::new();
        registry.register(abi::surface_output_def());
        registry.register(abi::fragment_output_def());
        registry.register(
            NodeDefinition::builder("test.glow", "Glow")
                .output(Socket::new("out", ValueType::Vec4))
                .expr("vec4f(1.0)"),
        );
        let mut graph = Graph::new("sign");
        graph.add_node(abi::SURFACE_OUTPUT_ID);
        let output = graph.add_node(abi::FRAGMENT_OUTPUT_ID);
        let glow = graph.add_node("test.glow");
        let color = (output, abi::SOCKET_FRAGMENT_COLOR);
        graph.wire(&registry, (glow, "out"), color).unwrap();
        let set = default_set().unwrap();
        let set = set.with_styles(STYLES.iter().copied()).unwrap();
        let source = |overlay| {
            let config = MaterialConfig::default().with_overlay(overlay);
            let options = CodegenOptions {
                material: config.resolve(&set).unwrap(),
                ..CodegenOptions::default()
            };
            generate(&graph, &registry, &options).unwrap().source
        };
        let call = "return style_paper_unlit(color, ctx, scene.surface_style);";
        assert_eq!(source(false).matches(call).count(), 1);
        assert!(!source(true).contains(call));
    }

    #[test]
    fn only_a_styled_set_generates_a_switch() {
        let plain = default_set().unwrap();
        let source = |set| shade_surface(&Dispatch::Switch(set)).source;
        assert!(!source(plain.clone()).contains("style"));
        let styled = source(plain.with_styles(STYLES.iter().copied()).unwrap());
        // The light, the area, the ambient and the resolve.
        assert_eq!(styled.matches("switch scene.surface_style").count(), 4);
    }

    #[test]
    fn a_material_asks_for_a_style_and_its_pixels_carry_it() {
        use crate::codegen::{generate, CodegenOptions};
        use crate::error::CodegenError;
        use crate::material::MaterialConfig;

        let set = default_set()
            .unwrap()
            .with_styles(STYLES.iter().copied())
            .unwrap();
        let mut registry = crate::NodeRegistry::new();
        registry.register(abi::surface_output_def());
        for style in STYLES {
            registry.register(style.output_def());
        }
        let source = |node: &str, style: Option<&str>, stage| {
            let mut graph = crate::Graph::new("styled");
            graph.add_node(node);
            let config = MaterialConfig {
                style: style.map(str::to_string),
                ..MaterialConfig::default()
            };
            let options = CodegenOptions {
                stage,
                material: config.resolve(&set).unwrap(),
                ..CodegenOptions::default()
            };
            generate(&graph, &registry, &options).unwrap().source
        };
        let forward = abi::MaterialStage::FORWARD_LIT;
        let gbuffer = abi::MaterialStage::GBUFFER;
        let plain = source(abi::SURFACE_OUTPUT_ID, None, forward);
        assert!(plain.contains("switch scene.surface_style {"));
        let picked = |id: u32| format!("switch select(scene.surface_style, {id}u,");
        assert!(source("output.toon", None, forward).contains(&picked(1)));
        assert!(source("output.toon", None, gbuffer).contains("(ctx), 66u);"));
        // The configuration's wins, and photoreal is one like another.
        assert!(source("output.toon", Some("clay"), forward).contains(&picked(4)));
        assert_eq!(source("output.toon", Some("photoreal"), forward), plain);
        assert_eq!(
            source(abi::SURFACE_OUTPUT_ID, Some("toon"), forward),
            source("output.toon", None, forward)
        );

        // A set without the style refuses both by its name.
        let plain = default_set().unwrap();
        let config = MaterialConfig {
            style: Some("toon".to_string()),
            ..MaterialConfig::default()
        };
        assert!(config
            .resolve(&plain)
            .unwrap_err()
            .to_string()
            .contains("toon"));
        let mut graph = crate::Graph::new("styled");
        graph.add_node("output.toon");
        let options = CodegenOptions {
            material: MaterialConfig::default().resolve(&plain).unwrap(),
            ..CodegenOptions::default()
        };
        let error = generate(&graph, &registry, &options).unwrap_err();
        assert!(matches!(error, CodegenError::Lighting(_)), "{error}");
    }
}
