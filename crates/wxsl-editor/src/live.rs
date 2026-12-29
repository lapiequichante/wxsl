//! The graph the preview draws while its constants are being edited.
//!
//! A constant is a literal in the generated shader, so each step of a slider
//! would compile a new one. The preview draws the same graph with those
//! constants as parameters instead, which a step only writes to a buffer.
//! The generated code the editor shows, and what is saved, keep the literals.

use wxsl_core::graph::{Graph, Node, SocketRef};
use wxsl_core::node::{GraphDomain, NodeRegistry, Value, SETTING_NAME};

const PARAMETER: &str = "param.value";
/// What the names of the parameters made here start with.
const PREFIX: &str = "live_";

/// Whether `name` is a parameter the author never declared.
pub(crate) fn is_live(name: &str) -> bool {
    name.starts_with(PREFIX)
}

/// `graph` with the constants set on its unwired sockets as parameters, and
/// those parameters' values apart: two graphs of equal shape draw with the
/// same shader. `None` when it has no constant to turn, or one does not turn.
pub(crate) fn split(
    graph: &Graph,
    registry: &NodeRegistry,
) -> Option<(Graph, Vec<(String, Value)>)> {
    if graph.domain() != GraphDomain::Surface || registry.get(PARAMETER).is_none() {
        return None;
    }
    let reachable = graph.reachable_from(&graph.outputs(registry)?);
    let mut live = graph.clone();
    let mut values: Vec<(String, Value)> = Vec::new();
    for &id in &reachable {
        let node = graph.node(id)?;
        let def = registry.get(&node.def)?;
        for (socket, &value) in &node.params {
            let input = def.input(socket)?;
            let to = SocketRef::new(id, socket.as_str());
            if input.constant || graph.edge_into(&to).is_some() {
                continue;
            }
            let name = format!("{PREFIX}{}_{socket}", id.0);
            let parameter = live.add_resolved(
                registry,
                Node::new(PARAMETER).with_setting(SETTING_NAME, name.as_str()),
            );
            live.set_generic(registry, parameter, "T", value.ty())
                .ok()?;
            live.wire(registry, (parameter, "out"), (id, socket)).ok()?;
            live.node_mut(id)?.params.remove(socket);
            values.push((name, value));
        }
    }
    if values.is_empty() {
        return None;
    }
    // The author's own parameters: their value is no part of the shape either.
    for &id in &reachable {
        let node = live.node_mut(id)?;
        if node.def != PARAMETER {
            continue;
        }
        let name = node.settings.get(SETTING_NAME)?.clone();
        if let Some(value) = node.params.get_mut("value") {
            // The first declaration's value wins, as in the interface.
            if !values.iter().any(|(existing, _)| *existing == name) {
                values.push((name, *value));
            }
            *value = value.ty().zero()?;
        }
    }
    Some((live, values))
}
