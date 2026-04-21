use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::json;

use super::{AdapterRequest, AdapterResponse, UssdAdapter};
use crate::config::MockFlow;

/// Offline adapter — drives a MockFlow without any network calls.
///
/// State (current node per session) is held in a Mutex<HashMap> so the
/// engine can call execute() multiple times on the same adapter instance.
pub struct MockAdapter {
    flow: MockFlow,
    /// session_key → current node id
    state: Mutex<HashMap<String, String>>,
}

impl MockAdapter {
    pub fn new(flow: MockFlow) -> Self {
        Self {
            flow,
            state: Mutex::new(HashMap::new()),
        }
    }
}

impl UssdAdapter for MockAdapter {
    fn execute(&self, req: &AdapterRequest) -> Result<AdapterResponse, String> {
        let mut state = self.state.lock().unwrap();

        // ── Determine current node ────────────────────────────────────────────
        let current_node_id = if req.turn_number == 1 {
            // First dial — always start at entry
            state.insert(req.session_key.clone(), self.flow.entry.clone());
            self.flow.entry.clone()
        } else {
            // Subsequent turn — look up where we are
            let current = state
                .get(&req.session_key)
                .cloned()
                .ok_or_else(|| format!("No state found for session {}", req.session_key))?;

            // Route to next node based on user input
            let node = self
                .flow
                .nodes
                .get(&current)
                .ok_or_else(|| format!("Node '{}' not found in mock flow", current))?;

            let next_id = node.options.get(req.user_input.trim()).ok_or_else(|| {
                let valid: Vec<&str> = node.options.keys().map(|s| s.as_str()).collect();
                format!(
                    "Invalid input '{}' at node '{}'. Valid options: {}",
                    req.user_input,
                    current,
                    valid.join(", ")
                )
            })?;

            state.insert(req.session_key.clone(), next_id.clone());
            next_id.clone()
        };

        // ── Fetch the node text ───────────────────────────────────────────────
        let node = self
            .flow
            .nodes
            .get(&current_node_id)
            .ok_or_else(|| format!("Node '{}' not found in mock flow", current_node_id))?;

        // ── Build a fake "request payload" for logging ────────────────────────
        let raw_request = json!({
            "sessionId":   req.session_key,
            "phoneNumber": req.msisdn,
            "serviceCode": req.service_code,
            "text":        req.user_input,
            "_mock_node":  current_node_id,
        });

        Ok(AdapterResponse {
            raw_body: node.text.clone(),
            raw_request,
            latency_ms: 0,  // no network
            http_status: 0, // no HTTP
        })
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{MockFlow, MockNode};
    use std::collections::HashMap;

    fn make_flow() -> MockFlow {
        let mut nodes = HashMap::new();

        nodes.insert(
            "main".into(),
            MockNode {
                text: "CON Main Menu\n1. Option A\n2. Option B".into(),
                options: [("1", "a"), ("2", "b")]
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            },
        );
        nodes.insert(
            "a".into(),
            MockNode {
                text: "END You chose A.".into(),
                options: HashMap::new(),
            },
        );
        nodes.insert(
            "b".into(),
            MockNode {
                text: "END You chose B.".into(),
                options: HashMap::new(),
            },
        );

        MockFlow {
            entry: "main".into(),
            nodes,
        }
    }

    fn req(turn: u32, input: &str) -> AdapterRequest {
        AdapterRequest {
            session_key: "SIM-TEST-0001".into(),
            msisdn: "254700000000".into(),
            service_code: "*123#".into(),
            turn_number: turn,
            user_input: input.into(),
        }
    }

    #[test]
    fn first_dial_returns_entry_node() {
        let adapter = MockAdapter::new(make_flow());
        let res = adapter.execute(&req(1, "")).unwrap();
        assert!(res.raw_body.starts_with("CON Main Menu"));
    }

    #[test]
    fn valid_input_routes_to_next_node() {
        let adapter = MockAdapter::new(make_flow());
        adapter.execute(&req(1, "")).unwrap();
        let res = adapter.execute(&req(2, "1")).unwrap();
        assert_eq!(res.raw_body, "END You chose A.");
    }

    #[test]
    fn invalid_input_returns_error() {
        let adapter = MockAdapter::new(make_flow());
        adapter.execute(&req(1, "")).unwrap();
        let err = adapter.execute(&req(2, "9")).unwrap_err();
        assert!(err.contains("Invalid input"));
    }

    #[test]
    fn http_status_is_zero_for_mock() {
        let adapter = MockAdapter::new(make_flow());
        let res = adapter.execute(&req(1, "")).unwrap();
        assert_eq!(res.http_status, 0);
    }
}
