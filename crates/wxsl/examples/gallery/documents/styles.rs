//! The styled demos: one scene, a style and the passes that go with it.

use super::super::*;

/// The scene lit into an HDR target, then `finish` between it and the
/// screen: the passes a style adds, each reading the one before.
fn styled(
    name: &str,
    finish: impl Fn(&mut Graph, &wxsl::core::node::NodeRegistry, NodeId, NodeId) -> NodeId,
) -> Graph {
    let registry = wxsl::render::document_registry(&EffectRegistry::shipped());
    let mut graph = wxsl::core::pipeline::document(name);
    let scene = graph.add_node(doc::SOURCE_SCENE);
    let depth = graph.add_node(doc::RESOURCE_DEPTH);
    let linear = color(&mut graph, "scene");
    let pass = graph.add_node(doc::PASS_GEOMETRY);
    for (from, to) in [
        ((scene, "draws"), (pass, "draws")),
        ((depth, "depth"), (pass, "depth")),
        ((linear, "color"), (pass, "into")),
    ] {
        graph.wire(&registry, from, to).expect("gallery wiring");
    }
    let head = finish(&mut graph, &registry, linear, depth);
    let present = graph.add_node(doc::PRESENT);
    graph
        .wire(&registry, (head, "color"), (present, "surface"))
        .expect("gallery wiring");
    graph
}

fn color(graph: &mut Graph, label: &str) -> NodeId {
    graph.add(
        wxsl::core::graph::Node::new(doc::RESOURCE_COLOR)
            .with_label(label)
            .with_setting(doc::SETTING_PRECISION, "hdr"),
    )
}

/// A screen pass of `effect` reading `inputs`, into a target of its own
/// when another pass reads it.
fn screen(
    graph: &mut Graph,
    registry: &wxsl::core::node::NodeRegistry,
    effect: &str,
    inputs: &[(NodeId, &str, &str)],
    into: Option<NodeId>,
) -> NodeId {
    let label = effect.trim_start_matches("wxsl.");
    // An effect of one image is a setting of the plain screen pass.
    let own = format!("{}{effect}", doc::PASS_SCREEN_PREFIX);
    let node = if registry.get(&own).is_some() {
        wxsl::core::graph::Node::new(own)
    } else {
        wxsl::core::graph::Node::new(doc::PASS_SCREEN).with_setting(doc::SETTING_EFFECT, effect)
    };
    let pass = graph.add(node.with_label(label));
    for (node, output, input) in inputs {
        graph
            .wire(registry, (*node, output), (pass, input))
            .expect("gallery wiring");
    }
    if let Some(into) = into {
        graph
            .wire(registry, (into, "color"), (pass, "into"))
            .expect("gallery wiring");
    }
    pass
}

/// Nothing but the display transform.
pub(crate) fn styled_document() -> Graph {
    styled("styled", |graph, registry, linear, _| {
        screen(
            graph,
            registry,
            "wxsl.tonemap",
            &[(linear, "color", "image")],
            None,
        )
    })
}

/// Ink over the shaded frame.
pub(crate) fn styled_outline_document() -> Graph {
    styled("styled outline", |graph, registry, linear, depth| {
        let inked = color(graph, "inked");
        let inputs = [(linear, "color", "color"), (depth, "depth", "depth")];
        screen(graph, registry, "wxsl.outline", &inputs, Some(inked));
        screen(
            graph,
            registry,
            "wxsl.tonemap",
            &[(inked, "color", "image")],
            None,
        )
    })
}

/// A drawing on paper.
pub(crate) fn styled_paper_document() -> Graph {
    finished("styled paper", "wxsl.paper")
}

/// Washes that bleed.
pub(crate) fn styled_watercolor_document() -> Graph {
    finished("styled watercolor", "wxsl.watercolor")
}

/// Inks out of line.
pub(crate) fn styled_risograph_document() -> Graph {
    finished("styled risograph", "wxsl.misregister")
}

/// `effect` over the shaded frame.
fn finished(name: &str, effect: &str) -> Graph {
    styled(name, |graph, registry, linear, _| {
        let paper = color(graph, "sheet");
        screen(
            graph,
            registry,
            effect,
            &[(linear, "color", "image")],
            Some(paper),
        );
        screen(
            graph,
            registry,
            "wxsl.tonemap",
            &[(paper, "color", "image")],
            None,
        )
    })
}

/// Pixels after the display transform: a palette is of display colours.
pub(crate) fn styled_pixels_document() -> Graph {
    styled("styled pixels", |graph, registry, linear, _| {
        let encoded = color(graph, "encoded");
        screen(
            graph,
            registry,
            "wxsl.tonemap",
            &[(linear, "color", "image")],
            Some(encoded),
        );
        screen(
            graph,
            registry,
            "wxsl.pixelate",
            &[(encoded, "color", "image")],
            None,
        )
    })
}
