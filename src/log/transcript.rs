use crate::session::Session;
use anyhow::Result;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

/// Write a human-readable session transcript to `path`.
///
/// Example output:
///
/// ════════════════════════════════════════════════════
/// USSD SESSION TRANSCRIPT
/// ════════════════════════════════════════════════════
/// Session Key  : SIM-20240418-0000-a3f91c
/// MSISDN       : 254712000000
/// Service Code : *123#
/// Status       : ENDED
/// Total Turns  : 5
/// Duration     : 3s
/// ────────────────────────────────────────────────────
///
/// [Turn 1] 14:32:00  DIAL  →  *123#
///   Request:  { "sessionId": "SIM-...", "text": "" }
///   Response: [CON] Welcome to SimBank
///             1. Account
///             2. Transfer
///
/// [Turn 2] 14:32:05  SEND  →  "1"
///   Request:  { "sessionId": "SIM-...", "text": "1" }
///   Response: [CON] Account Services
///             1. Balance
/// ...
/// ════════════════════════════════════════════════════
pub fn write(path: &Path, session: &Session) -> Result<()> {
    let file = File::create(path)?;
    let mut w = BufWriter::new(file);

    // ── Header ────────────────────────────────────────────────────────────────
    writeln!(w, "{}", "═".repeat(52))?;
    writeln!(w, "USSD SESSION TRANSCRIPT")?;
    writeln!(w, "{}", "═".repeat(52))?;
    writeln!(w, "Session Key  : {}", session.key)?;
    writeln!(w, "MSISDN       : {}", session.msisdn)?;
    writeln!(w, "Service Code : {}", session.service_code)?;
    writeln!(w, "Status       : {}", session.state)?;
    writeln!(w, "Total Turns  : {}", session.turns.len())?;
    writeln!(w, "Duration     : {}s", session.elapsed_secs())?;
    writeln!(w, "{}", "─".repeat(52))?;

    // ── Turns ─────────────────────────────────────────────────────────────────
    for turn in &session.turns {
        writeln!(w)?;
        writeln!(
            w,
            "[Turn {}] {}  {}  →  {}",
            turn.number,
            turn.timestamp.format("%H:%M:%S"),
            turn.direction_label(),
            if turn.user_input.is_empty() {
                session.service_code.clone()
            } else {
                format!("\"{}\"", turn.user_input)
            },
        )?;

        // Request payload (compact JSON)
        let req_compact = serde_json::to_string(&turn.raw_request).unwrap_or_else(|_| "{}".into());
        writeln!(w, "  Request  : {}", req_compact)?;

        // Response — each line indented
        writeln!(w, "  Response : [{}]", turn.response_type)?;
        for line in turn.display_text.lines() {
            writeln!(w, "             {}", line)?;
        }

        // Latency — skip for mock (0ms)
        if turn.latency_ms > 0 {
            writeln!(w, "  Latency  : {}ms", turn.latency_ms)?;
        }
        if turn.http_status > 0 {
            writeln!(w, "  HTTP     : {}", turn.http_status)?;
        }
    }

    // ── Footer ────────────────────────────────────────────────────────────────
    writeln!(w)?;
    writeln!(w, "{}", "═".repeat(52))?;

    w.flush()?;
    Ok(())
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::mock::MockAdapter;
    use crate::config::{MockFlow, MockNode};
    use crate::session::Session;
    use std::collections::HashMap;
    use tempfile::NamedTempFile;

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
            "SIM-TEST-TXT".into(),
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
    fn transcript_contains_session_key() {
        let sess = make_session_with_turns();
        let tmp = NamedTempFile::new().unwrap();
        write(tmp.path(), &sess).unwrap();
        let content = std::fs::read_to_string(tmp.path()).unwrap();
        assert!(content.contains("SIM-TEST-TXT"));
    }

    #[test]
    fn transcript_contains_all_turns() {
        let sess = make_session_with_turns();
        let tmp = NamedTempFile::new().unwrap();
        write(tmp.path(), &sess).unwrap();
        let content = std::fs::read_to_string(tmp.path()).unwrap();
        assert!(content.contains("[Turn 1]"));
        assert!(content.contains("[Turn 2]"));
    }

    #[test]
    fn transcript_shows_response_type() {
        let sess = make_session_with_turns();
        let tmp = NamedTempFile::new().unwrap();
        write(tmp.path(), &sess).unwrap();
        let content = std::fs::read_to_string(tmp.path()).unwrap();
        assert!(content.contains("[CON]"));
        assert!(content.contains("[END]"));
    }
}
