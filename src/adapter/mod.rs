pub mod africas_talking;
pub mod custom_get;
pub mod custom_post;
pub mod mock;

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
