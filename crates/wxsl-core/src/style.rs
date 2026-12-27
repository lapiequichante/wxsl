//! Surface styles: other ways to render the surface a PBR graph describes.
//!
//! A *lighting model* answers how one surface responds to light, and its
//! material names it. A *style* restyles every surface of the frame, whatever
//! its model, without touching a material or a document. It is a row here and
//! a module under `package::lighting::styles`, with up to three hooks:
//!
//! * `surface`, `fn(surface: Surface, ctx: SurfaceContext) -> Surface`: changes
//!   the surface the graph produced, before it is shaded or stored;
//! * `light`, `fn(surface: Surface, ctx: SurfaceContext, light: LightSample) ->
//!   vec3f`: replaces the model's response to one light, and `ambient`,
//!   `fn(surface: Surface, ctx: SurfaceContext) -> vec3f`, its response to the
//!   environment. The shadow and the occlusion still multiply them;
//! * `resolve`, `fn(surface: Surface, ctx: SurfaceContext, lit: vec3f) ->
//!   vec3f`: turns their sum into radiance. It sees the shadow, which a model
//!   never does: that is where a toon's bands belong.
//!
//! [`crate::lighting::LightingSet::with_styles`] compiles styles in, and
//! `scene.surface_style` picks one per frame, so switching compiles nothing.
//! A set without styles generates exactly the code it did before they
//! existed. Everything stays linear radiance until the tonemap.

use std::fmt::Write as _;

/// The style every frame starts in, and id 0: surfaces shaded by their own
/// lighting model.
pub const PHOTOREAL: &str = "wxsl.photoreal";

/// One surface style: a registry entry. See the module's documentation for
/// the hooks' contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SurfaceStyle {
    /// What `scene.surface_style` holds for it; 0 is [`PHOTOREAL`].
    pub id: u32,
    /// Its name, `package.name`.
    pub name: &'static str,
    /// WXSL module path holding the hooks.
    pub module: &'static str,
    /// Changes the surface before it is shaded.
    pub surface: Option<&'static str>,
    /// Replaces the lighting model.
    pub lighting: Option<StyleLighting>,
    /// What the style is, for editors and diagnostics.
    pub doc: &'static str,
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
}

const CEL: StyleLighting = StyleLighting {
    light: "style_toon_light",
    ambient: "style_toon_ambient",
    resolve: "style_toon_resolve",
};

/// The styles this library ships, beside [`PHOTOREAL`].
pub const STYLES: &[SurfaceStyle] = &[
    SurfaceStyle {
        id: 1,
        name: "wxsl.toon",
        module: "package::lighting::styles::toon",
        surface: Some("style_toon_surface"),
        lighting: Some(CEL),
        doc: "Flat colour in a few bands of light, with hard-edged highlights.",
    },
    SurfaceStyle {
        id: 2,
        name: "wxsl.low_poly",
        module: "package::lighting::styles::low_poly",
        surface: Some("style_low_poly_surface"),
        lighting: None,
        doc: "Broad flat facets, shaded by the surface's own model.",
    },
    SurfaceStyle {
        id: 3,
        name: "wxsl.pixel_art",
        module: "package::lighting::styles::toon",
        surface: Some("style_toon_surface"),
        lighting: Some(CEL),
        doc: "The toon's light, meant to go through the pixelate effect.",
    },
    SurfaceStyle {
        id: 4,
        name: "wxsl.clay",
        module: "package::lighting::styles::clay",
        surface: Some("style_clay_surface"),
        lighting: None,
        doc: "Matte grey modelling clay, lit as usual; what emits keeps its colour.",
    },
];

/// `switch scene.surface_style` over the styles `hook` answers for, each
/// arm being the statement it answers; nothing when it answers for none.
pub(crate) fn switch(
    styles: &[SurfaceStyle],
    hook: impl Fn(&SurfaceStyle) -> Option<String>,
) -> String {
    let mut arms = String::new();
    for style in styles {
        if let Some(statement) = hook(style) {
            let _ = writeln!(arms, "        case {}u: {{ {statement} }}", style.id);
        }
    }
    match arms.is_empty() {
        true => arms,
        false => {
            format!("    switch scene.surface_style {{\n{arms}        default: {{}}\n    }}\n")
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
        refused(|style| style.name = "toon");
        refused(|style| style.name = STYLES[0].name);
        refused(|style| style.name = PHOTOREAL);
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
}
