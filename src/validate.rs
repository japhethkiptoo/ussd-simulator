//! Static checks on a mock flow.
//!
//! Catches the mistakes that are otherwise only found by clicking into them:
//! options pointing at nodes that don't exist, nodes no path reaches, and text
//! missing the `CON `/`END ` prefix the real gateway contract requires.
//!
//! Lives outside the wasm boundary so it can be tested on native and reused by
//! the terminal build later.

use serde::Serialize;
use std::collections::{HashSet, VecDeque};

use crate::config::SimConfig;
use crate::session::turn::{ResponseType, parse_response};

/// A problem found in a flow.
///
/// `severity` is `"error"` when the flow would fail at runtime, `"warning"`
/// when it is merely suspect.
#[derive(Debug, Clone, Serialize)]
pub struct FlowIssue {
    pub severity: String,
    pub node: Option<String>,
    pub message: String,
}

impl FlowIssue {
    fn error(node: Option<&str>, message: String) -> Self {
        Self {
            severity: "error".into(),
            node: node.map(str::to_string),
            message,
        }
    }

    fn warning(node: Option<&str>, message: String) -> Self {
        Self {
            severity: "warning".into(),
            node: node.map(str::to_string),
            message,
        }
    }

    pub fn is_error(&self) -> bool {
        self.severity == "error"
    }
}

/// Check a config's mock flow. An empty result means no problems found.
pub fn check_flow(config: &SimConfig) -> Vec<FlowIssue> {
    let mut issues = Vec::new();

    let Some(flow) = &config.mock_flow else {
        issues.push(FlowIssue::error(
            None,
            "No 'mock_flow' section — the browser build needs one.".into(),
        ));
        return issues;
    };

    if flow.nodes.is_empty() {
        issues.push(FlowIssue::error(None, "'mock_flow.nodes' is empty.".into()));
        return issues;
    }

    if !flow.nodes.contains_key(&flow.entry) {
        issues.push(FlowIssue::error(
            None,
            format!("Entry node '{}' is not defined.", flow.entry),
        ));
    }

    // ── Per-node checks: the CON/END contract and dangling targets ────────────
    let mut node_ids: Vec<&String> = flow.nodes.keys().collect();
    node_ids.sort();

    for id in node_ids {
        let node = &flow.nodes[id];
        let (response_type, _) = parse_response(&node.text);

        match response_type {
            ResponseType::Error => issues.push(FlowIssue::warning(
                Some(id),
                "Text does not start with 'CON ' or 'END ' — a real gateway would reject it."
                    .into(),
            )),
            ResponseType::End if !node.options.is_empty() => issues.push(FlowIssue::warning(
                Some(id),
                "END node has options, which can never be reached.".into(),
            )),
            ResponseType::Continue if node.options.is_empty() => issues.push(FlowIssue::warning(
                Some(id),
                "CON node has no options, so the session cannot continue past it.".into(),
            )),
            _ => {}
        }

        let mut options: Vec<(&String, &String)> = node.options.iter().collect();
        options.sort();

        for (input, target) in options {
            if !flow.nodes.contains_key(target) {
                issues.push(FlowIssue::error(
                    Some(id),
                    format!("Option '{}' points at undefined node '{}'.", input, target),
                ));
            }
        }
    }

    // ── Reachability from the entry node ──────────────────────────────────────
    let mut reached: HashSet<&str> = HashSet::new();
    let mut queue: VecDeque<&str> = VecDeque::new();

    if flow.nodes.contains_key(&flow.entry) {
        queue.push_back(flow.entry.as_str());
        reached.insert(flow.entry.as_str());
    }

    while let Some(id) = queue.pop_front() {
        if let Some(node) = flow.nodes.get(id) {
            for target in node.options.values() {
                if flow.nodes.contains_key(target) && reached.insert(target.as_str()) {
                    queue.push_back(target.as_str());
                }
            }
        }
    }

    let mut unreachable: Vec<&String> = flow
        .nodes
        .keys()
        .filter(|id| !reached.contains(id.as_str()))
        .collect();
    unreachable.sort();

    for id in unreachable {
        issues.push(FlowIssue::warning(
            Some(id),
            "No path from the entry node reaches this node.".into(),
        ));
    }

    issues
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{MockFlow, MockNode, SimConfig};
    use std::collections::HashMap;

    fn node(text: &str, options: &[(&str, &str)]) -> MockNode {
        MockNode {
            text: text.into(),
            options: options
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        }
    }

    fn config_with(entry: &str, nodes: Vec<(&str, MockNode)>) -> SimConfig {
        let mut map: HashMap<String, MockNode> = HashMap::new();
        for (id, n) in nodes {
            map.insert(id.to_string(), n);
        }
        SimConfig {
            mock_flow: Some(MockFlow {
                entry: entry.into(),
                nodes: map,
            }),
            ..SimConfig::default()
        }
    }

    #[test]
    fn built_in_demo_is_clean() {
        let issues = check_flow(&SimConfig::default());
        assert!(issues.is_empty(), "demo flow has issues: {:?}", issues);
    }

    #[test]
    fn missing_mock_flow_is_an_error() {
        let config = SimConfig {
            mock_flow: None,
            ..SimConfig::default()
        };
        let issues = check_flow(&config);
        assert_eq!(issues.len(), 1);
        assert!(issues[0].is_error());
    }

    #[test]
    fn undefined_entry_is_an_error() {
        let config = config_with("nope", vec![("main", node("END Bye.", &[]))]);
        let issues = check_flow(&config);
        assert!(
            issues
                .iter()
                .any(|i| i.is_error() && i.message.contains("Entry node 'nope'"))
        );
    }

    #[test]
    fn dangling_option_target_is_an_error() {
        let config = config_with("main", vec![("main", node("CON Menu", &[("1", "ghost")]))]);
        let issues = check_flow(&config);
        assert!(
            issues
                .iter()
                .any(|i| i.is_error() && i.message.contains("undefined node 'ghost'"))
        );
    }

    #[test]
    fn unreachable_node_is_a_warning() {
        let config = config_with(
            "main",
            vec![
                ("main", node("CON Menu\n1. Go", &[("1", "bye")])),
                ("bye", node("END Bye.", &[])),
                ("orphan", node("END Nobody gets here.", &[])),
            ],
        );
        let issues = check_flow(&config);
        let orphan: Vec<_> = issues
            .iter()
            .filter(|i| i.node.as_deref() == Some("orphan"))
            .collect();
        assert_eq!(orphan.len(), 1);
        assert!(!orphan[0].is_error());
        assert!(orphan[0].message.contains("No path"));
    }

    #[test]
    fn missing_con_end_prefix_is_a_warning() {
        let config = config_with("main", vec![("main", node("Welcome, no prefix", &[]))]);
        let issues = check_flow(&config);
        assert!(
            issues
                .iter()
                .any(|i| !i.is_error() && i.message.contains("CON "))
        );
    }

    #[test]
    fn con_node_without_options_is_a_warning() {
        let config = config_with("main", vec![("main", node("CON Dead end", &[]))]);
        let issues = check_flow(&config);
        assert!(
            issues
                .iter()
                .any(|i| !i.is_error() && i.message.contains("cannot continue"))
        );
    }

    #[test]
    fn end_node_with_options_is_a_warning() {
        let config = config_with(
            "main",
            vec![
                ("main", node("END Done.", &[("1", "other")])),
                ("other", node("END Other.", &[])),
            ],
        );
        let issues = check_flow(&config);
        assert!(
            issues
                .iter()
                .any(|i| !i.is_error() && i.message.contains("can never be reached"))
        );
    }
}
