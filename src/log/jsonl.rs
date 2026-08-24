use crate::session::Session;
use serde_json::json;
use std::io::{self, Write};

/// Render one JSON line per turn.
///
/// Each line is a self-contained JSON object — easy to stream,
/// grep, or load into any log analysis tool.
///
/// Example line:
/// {
///   "session_key": "SIM-20240418-0000-a3f91c",
///   "msisdn": "254712000000",
///   "service_code": "*123#",
///   "turn": 2,
///   "direction": "SEND",
///   "timestamp": "2024-04-18T14:32:01.123+03:00",
///   "user_input": "1",
///   "raw_request": { ... },
///   "raw_response": "CON Account Services\n1. Balance",
///   "display_text": "Account Services\n1. Balance",
///   "response_type": "CON",
///   "latency_ms": 142,
///   "http_status": 200
/// }
pub fn render(session: &Session) -> String {
    let mut buf: Vec<u8> = Vec::new();
    // Writing into a Vec cannot fail, and every byte written is valid UTF-8.
    let _ = render_into(&mut buf, session);
    String::from_utf8_lossy(&buf).into_owned()
}

/// Streaming form of [`render`] — used by the native `LogStore` to write
/// straight to a file without buffering the whole log in memory.
pub fn render_into<W: Write>(w: &mut W, session: &Session) -> io::Result<()> {
    for turn in &session.turns {
        let line = json!({
            "session_key":   session.key,
            "msisdn":        session.msisdn,
            "service_code":  session.service_code,
            "session_state": session.state.to_string(),
            "turn":          turn.number,
            "direction":     turn.direction_label(),
            "timestamp":     turn.timestamp.to_rfc3339(),
            "user_input":    turn.user_input,
            "raw_request":   turn.raw_request,
            "raw_response":  turn.raw_response,
            "display_text":  turn.display_text,
            "response_type": turn.response_type.to_string(),
            "latency_ms":    turn.latency_ms,
            "http_status":   turn.http_status,
        });

        writeln!(w, "{}", line)?;
    }

    w.flush()
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::mock::MockAdapter;
    use crate::config::{MockFlow, MockNode};
    use crate::session::Session;
    use std::collections::HashMap;

    fn make_session_with_turns() -> Session {
        let mut nodes = HashMap::new();
        nodes.insert(
            "main".into(),
            MockNode {
                text: "CON Menu\n1. Go".into(),
                options: [("1", "end")]
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            },
        );
        nodes.insert(
            "end".into(),
            MockNode {
                text: "END Done.".into(),
                options: HashMap::new(),
            },
        );
        let flow = MockFlow {
            entry: "main".into(),
            nodes,
        };
        let adapter = MockAdapter::new(flow);
        let mut sess = Session::new(
            "SIM-TEST-LOG".into(),
            "254700000000".into(),
            "*123#".into(),
            120,
            crate::config::TextMode::Chained,
        );
        sess.dial(&adapter).unwrap();
        sess.send("1", &adapter).unwrap();
        sess
    }

    #[test]
    fn writes_one_line_per_turn() {
        let sess = make_session_with_turns();
        let content = render(&sess);
        assert_eq!(content.lines().count(), 2);
    }

    #[test]
    fn each_line_is_valid_json() {
        let sess = make_session_with_turns();
        let content = render(&sess);
        for line in content.lines() {
            let parsed: serde_json::Value = serde_json::from_str(line).unwrap();
            assert_eq!(parsed["session_key"], "SIM-TEST-LOG");
        }
    }

    #[test]
    fn turn_fields_are_correct() {
        let sess = make_session_with_turns();
        let content = render(&sess);
        let first: serde_json::Value =
            serde_json::from_str(content.lines().next().unwrap()).unwrap();
        assert_eq!(first["turn"], 1);
        assert_eq!(first["direction"], "DIAL");
        assert_eq!(first["response_type"], "CON");
    }

    #[test]
    fn render_matches_streaming_form() {
        let sess = make_session_with_turns();
        let mut buf: Vec<u8> = Vec::new();
        render_into(&mut buf, &sess).unwrap();
        assert_eq!(render(&sess), String::from_utf8(buf).unwrap());
    }
}
