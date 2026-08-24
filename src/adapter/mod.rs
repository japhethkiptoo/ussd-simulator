pub mod mock;

// These HTTP adapters use reqwest, which has no blocking client on wasm32.
// The browser reaches the same endpoints through `fetch` instead — see
// `web_http`, which covers all three kinds in one adapter.
#[cfg(feature = "native")]
pub mod africas_talking;
#[cfg(feature = "native")]
pub mod custom_get;
#[cfg(feature = "native")]
pub mod custom_post;

#[cfg(target_arch = "wasm32")]
pub mod web_http;

use crate::session::turn::{Turn, parse_response};
use chrono::Local;
use serde_json::Value;

// ── Shared request input ──────────────────────────────────────────────────────

/// Everything an adapter needs to build and send one USSD request.
#[derive(Debug)]
pub struct AdapterRequest {
    pub session_key: String,
    pub msisdn: String,
    pub service_code: String,
    /// Turn number (1 = first dial)
    pub turn_number: u32,
    /// User input — empty string on first dial
    pub user_input: String,

    /// All User inputs in-order
    pub all_inputs: Vec<String>,

    /// How build the text-field (chained | latest)
    pub text_mode: crate::config::TextMode,
}

impl AdapterRequest {
    pub fn text_value(&self) -> String {
        match self.text_mode {
            crate::config::TextMode::Chained => {
                let chain: Vec<&str> = self.all_inputs.iter()
                    .filter(|s| !s.is_empty())
                    .map(|s| s.as_str())
                    .collect();
                chain.join("*")
            }
            crate::config::TextMode::Latest => self.user_input.clone(),
        }
    }
}

// ── Shared response output ────────────────────────────────────────────────────

/// Raw result returned by every adapter before it becomes a Turn.
#[derive(Debug)]
pub struct AdapterResponse {
    /// The full raw body returned by the service (or mock)
    pub raw_body: String,
    /// The request payload we sent, serialised for logging
    pub raw_request: Value,
    /// How long the round-trip took
    pub latency_ms: u128,
    /// HTTP status code — 0 for mock
    pub http_status: u16,
}

// ── The trait ─────────────────────────────────────────────────────────────────

/// Every adapter (Mock, AfricasTalking, CustomPost, CustomGet) implements this.
/// One method: take a request, return a response.
pub trait UssdAdapter {
    fn execute(&self, req: &AdapterRequest) -> Result<AdapterResponse, String>;
}

// ── Helper: convert AdapterResponse into a Turn ───────────────────────────────

/// Called by the session engine after getting an AdapterResponse.
/// Parses the CON/END prefix and builds the full Turn record.
pub fn into_turn(req: &AdapterRequest, res: AdapterResponse) -> Turn {
    let (response_type, display_text) = parse_response(&res.raw_body);

    Turn {
        number: req.turn_number,
        session_key: req.session_key.clone(),
        timestamp: Local::now(),
        user_input: req.user_input.clone(),
        raw_request: res.raw_request,
        raw_response: res.raw_body,
        display_text,
        response_type,
        latency_ms: res.latency_ms,
        http_status: res.http_status,
    }
}
