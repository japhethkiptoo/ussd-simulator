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
