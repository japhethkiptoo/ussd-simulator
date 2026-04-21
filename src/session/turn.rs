use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

/// Whether the session continues or ends after this turn.
/// This comes from the CON/END prefix in the USSD response body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ResponseType {
    /// CON — session continues, user must send another input
    Continue,
    /// END — session is over, no more input expected
    End,
    /// Could not determine from response (network error, bad format)
    Error,
}

impl std::fmt::Display for ResponseType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ResponseType::Continue => write!(f, "CON"),
            ResponseType::End => write!(f, "END"),
            ResponseType::Error => write!(f, "ERR"),
        }
    }
}

/// Parses the CON/END prefix out of a raw USSD response string.
///
/// "CON Choose option:\n1. Foo"  →  (Continue, "Choose option:\n1. Foo")
/// "END Thank you. Goodbye!"     →  (End,      "Thank you. Goodbye!")
/// "anything else"               →  (Error,    "anything else")
pub fn parse_response(raw: &str) -> (ResponseType, String) {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("CON ") {
        (ResponseType::Continue, rest.to_string())
    } else if let Some(rest) = trimmed.strip_prefix("END ") {
        (ResponseType::End, rest.to_string())
    } else if trimmed == "END" {
        (ResponseType::End, String::new())
    } else {
        (ResponseType::Error, trimmed.to_string())
    }
}

/// One full request → response exchange within a USSD session.
///
/// Turn 1 is always the dial (empty user_input).
/// Turn 2+ are the user's menu selections.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Turn {
    /// 1-based counter within the session
    pub number: u32,

    /// Links this turn back to its session
    pub session_key: String,

    /// When this turn was executed
    pub timestamp: DateTime<Local>,

    /// What the user typed — empty string on the first dial
    pub user_input: String,

    /// The full request payload we sent (serialised to JSON for logging)
    pub raw_request: serde_json::Value,

    /// The full raw HTTP response body string
    pub raw_response: String,

    /// The display text after stripping the CON/END prefix
    pub display_text: String,

    /// CON | END | ERR
    pub response_type: ResponseType,

    /// How long the service took to respond
    pub latency_ms: u128,

    /// HTTP status code — 0 for mock/offline turns
    pub http_status: u16,
}

impl Turn {
    /// Label used in the event log: "DIAL" for turn 1, "SEND" for the rest
    pub fn direction_label(&self) -> &str {
        if self.number == 1 { "DIAL" } else { "SEND" }
    }

    /// One-line summary for the TUI event log
    pub fn summary(&self) -> String {
        format!(
            "[{}] [{}] [{}] {} → {}",
            self.timestamp.format("%H:%M:%S"),
            self.direction_label(),
            self.response_type,
            if self.user_input.is_empty() {
                self.session_key.clone()
            } else {
                self.user_input.clone()
            },
            self.display_text.lines().next().unwrap_or(""),
        )
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_con_response() {
        let (rt, text) = parse_response("CON Choose:\n1. Foo");
        assert_eq!(rt, ResponseType::Continue);
        assert_eq!(text, "Choose:\n1. Foo");
    }

    #[test]
    fn parse_end_response() {
        let (rt, text) = parse_response("END Thank you!");
        assert_eq!(rt, ResponseType::End);
        assert_eq!(text, "Thank you!");
    }

    #[test]
    fn parse_bare_end() {
        let (rt, text) = parse_response("END");
        assert_eq!(rt, ResponseType::End);
        assert_eq!(text, "");
    }

    #[test]
    fn parse_unknown_is_error() {
        let (rt, _) = parse_response("something random");
        assert_eq!(rt, ResponseType::Error);
    }

    #[test]
    fn turn_direction_label() {
        let turn = Turn {
            number: 1,
            session_key: "SIM-x".into(),
            timestamp: Local::now(),
            user_input: "".into(),
            raw_request: serde_json::Value::Null,
            raw_response: "CON Hi".into(),
            display_text: "Hi".into(),
            response_type: ResponseType::Continue,
            latency_ms: 0,
            http_status: 0,
        };
        assert_eq!(turn.direction_label(), "DIAL");

        let turn2 = Turn {
            number: 2,
            user_input: "1".into(),
            ..turn
        };
        assert_eq!(turn2.direction_label(), "SEND");
    }
}
