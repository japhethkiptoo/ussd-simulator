pub mod key;
pub mod turn;

use chrono::Local;

use crate::adapter::{AdapterRequest, AdapterResponse, UssdAdapter, into_turn};
use crate::config::TextMode;
use crate::platform::Instant;
use crate::session::turn::{ResponseType, Turn, parse_response};

// ── Session state ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub enum SessionState {
    /// Not yet started
    Idle,
    /// Waiting for user input (last response was CON)
    Active,
    /// Service returned END — session complete
    Ended,
    /// Session exceeded timeout
    TimedOut,
    /// Adapter or routing error
    Error(String),
}

impl std::fmt::Display for SessionState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SessionState::Idle => write!(f, "IDLE"),
            SessionState::Active => write!(f, "ACTIVE"),
            SessionState::Ended => write!(f, "ENDED"),
            SessionState::TimedOut => write!(f, "TIMED OUT"),
            SessionState::Error(e) => write!(f, "ERROR: {}", e),
        }
    }
}

// ── Session ───────────────────────────────────────────────────────────────────

pub struct Session {
    pub key: String,
    pub msisdn: String,
    pub service_code: String,
    pub state: SessionState,
    pub turns: Vec<Turn>,
    pub text_mode: TextMode,
    started_at: Option<Instant>,
    /// Reset on every turn — inactivity clock
    last_activity_at: Option<Instant>,

    timeout_secs: u64,
    turn_counter: u32,

    ///all inputs in-order
    input_history: Vec<String>,
}

impl Session {
    pub fn new(
        key: String,
        msisdn: String,
        service_code: String,
        timeout_secs: u64,
        text_mode: TextMode,
    ) -> Self {
        Self {
            key,
            msisdn,
            service_code,
            state: SessionState::Idle,
            turns: Vec::new(),
            started_at: None,
            last_activity_at: None,
            timeout_secs,
            turn_counter: 0,
            text_mode,
            input_history: Vec::new(),
        }
    }

    // ── Public API ────────────────────────────────────────────────────────────

    pub fn dial(&mut self, adapter: &dyn UssdAdapter) -> Result<String, String> {
        let req = self.begin_dial()?;
        let res = adapter.execute(&req);
        self.finish_turn(&req, res)
    }

    pub fn send(&mut self, input: &str, adapter: &dyn UssdAdapter) -> Result<String, String> {
        let req = self.begin_send(input)?;
        let res = adapter.execute(&req);
        self.finish_turn(&req, res)
    }

    // ── Split-phase turns ─────────────────────────────────────────────────────
    //
    // `dial`/`send` above are these three calls in a row. They are separate for
    // frontends that cannot block while the request is in flight: the browser
    // build awaits `fetch` between `begin_*` and `finish_turn`, and the state
    // machine advances at exactly the same two points either way.

    /// Open a session and return the request for its first turn.
    pub fn begin_dial(&mut self) -> Result<AdapterRequest, String> {
        if matches!(self.state, SessionState::Active) {
            return Err("Session already active".into());
        }
        self.turns.clear();
        self.turn_counter = 0;
        self.input_history.clear();
        self.started_at = Some(Instant::now());
        self.last_activity_at = Some(Instant::now());
        self.state = SessionState::Active;
        Ok(self.begin_turn(""))
    }

    /// Return the request for the next turn, refusing one the session can't take.
    pub fn begin_send(&mut self, input: &str) -> Result<AdapterRequest, String> {
        match &self.state {
            SessionState::Active => {}
            other => return Err(format!("Cannot send — session is {}", other)),
        }
        if self.check_timeout() {
            return Err("Session timed out".into());
        }
        Ok(self.begin_turn(input))
    }

    /// Record the outcome of the request `begin_dial`/`begin_send` handed out.
    ///
    /// An adapter error puts the session in `Error` — a request that never got a
    /// response leaves nothing to continue from.
    pub fn finish_turn(
        &mut self,
        req: &AdapterRequest,
        res: Result<AdapterResponse, String>,
    ) -> Result<String, String> {
        let res = res.map_err(|e| {
            self.state = SessionState::Error(e.clone());
            e
        })?;

        let turn = into_turn(req, res);
        let display = turn.display_text.clone();
        let rtype = turn.response_type.clone();

        self.turns.push(turn);

        match rtype {
            ResponseType::Continue => self.state = SessionState::Active,
            ResponseType::End => self.state = SessionState::Ended,
            ResponseType::Error => {
                self.state = SessionState::Error("Bad response from service".into());
            }
        }

        Ok(display)
    }

    pub fn prepare_send(&mut self, input: &str) -> Result<(), String> {
        match &self.state {
            SessionState::Active => {}
            other => return Err(format!("Cannot send - session is {:?}", other)),
        }

        if self.check_timeout() {
            return Err("Session timed out".into());
        }

        self.turn_counter += 1;
        self.last_activity_at = Some(Instant::now());
        self.input_history.push(input.to_string());

        Ok(())
    }

    pub fn build_request(&mut self, input: &str) -> AdapterRequest {
        AdapterRequest {
            session_key: self.key.clone(),
            msisdn: self.msisdn.clone(),
            service_code: self.service_code.clone(),
            turn_number: self.turn_counter,
            user_input: input.to_string(),
            all_inputs: self.input_history.clone(),
            text_mode: self.text_mode.clone(),
        }
    }

    pub fn apply_response(&mut self, raw_body: String) -> Result<String, String> {
        let (response_type, display_text) = parse_response(&raw_body);

        let turn = crate::session::turn::Turn {
            number: self.turn_counter,
            session_key: self.key.clone(),
            timestamp: Local::now(),
            user_input: self.input_history.last().cloned().unwrap_or_default(),
            raw_request: serde_json::Value::Null,
            raw_response: raw_body,
            display_text: display_text.clone(),
            response_type: response_type.clone(),
            latency_ms: 0,
            http_status: 0,
        };

        self.turns.push(turn);

        match response_type {
            crate::session::turn::ResponseType::Continue => {
                self.state = SessionState::Active;
                Ok(display_text)
            }
            crate::session::turn::ResponseType::End => {
                self.state = SessionState::Ended;
                Ok(display_text)
            }
            crate::session::turn::ResponseType::Error => {
                self.state = SessionState::Error("Bad response from service".into());
                Err(display_text)
            }
        }
    }

    pub fn terminate(&mut self) {
        if matches!(self.state, SessionState::Active) {
            self.state = SessionState::Ended;
        }
    }

    // ── Accessors ─────────────────────────────────────────────────────────────

    pub fn current_display(&self) -> &str {
        self.turns
            .last()
            .map(|t| t.display_text.as_str())
            .unwrap_or("")
    }

    pub fn last_turn(&self) -> Option<&Turn> {
        self.turns.last()
    }

    pub fn elapsed_secs(&self) -> u64 {
        self.started_at.map(|s| s.elapsed().as_secs()).unwrap_or(0)
    }

    /// Seconds since the last turn — the inactivity clock
    pub fn inactive_secs(&self) -> u64 {
        self.last_activity_at
            .map(|s| s.elapsed().as_secs())
            .unwrap_or(0)
    }

    pub fn time_left_secs(&self) -> u64 {
        self.timeout_secs.saturating_sub(self.elapsed_secs())
    }

    pub fn is_active(&self) -> bool {
        matches!(self.state, SessionState::Active)
    }

    pub fn is_done(&self) -> bool {
        matches!(
            self.state,
            SessionState::Ended | SessionState::TimedOut | SessionState::Error(_)
        )
    }

    // ── Internal ──────────────────────────────────────────────────────────────

    /// Count the turn, reset the inactivity clock, and build its request.
    fn begin_turn(&mut self, input: &str) -> AdapterRequest {
        self.turn_counter += 1;
        self.last_activity_at = Some(Instant::now());
        self.input_history.push(input.to_string());

        AdapterRequest {
            session_key: self.key.clone(),
            msisdn: self.msisdn.clone(),
            service_code: self.service_code.clone(),
            turn_number: self.turn_counter,
            user_input: input.to_string(),
            all_inputs: self.input_history.clone(),
            text_mode: self.text_mode.clone(),
        }
    }

    fn check_timeout(&mut self) -> bool {
        if let Some(start) = self.last_activity_at {
            if start.elapsed().as_secs() >= self.timeout_secs {
                self.state = SessionState::TimedOut;
                return true;
            }
        }
        false
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::mock::MockAdapter;
    use crate::config::{MockFlow, MockNode};
    use std::collections::HashMap;

    fn make_flow() -> MockFlow {
        let mut nodes = HashMap::new();
        nodes.insert(
            "main".into(),
            MockNode {
                text: "CON Main Menu\n1. Balance\n2. Exit".into(),
                options: [("1", "balance"), ("2", "bye")]
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            },
        );
        nodes.insert(
            "balance".into(),
            MockNode {
                text: "CON Balance: KES 100\n0. Back".into(),
                options: [("0", "main")]
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            },
        );
        nodes.insert(
            "bye".into(),
            MockNode {
                text: "END Goodbye!".into(),
                options: HashMap::new(),
            },
        );
        MockFlow {
            entry: "main".into(),
            nodes,
        }
    }

    fn make_session() -> Session {
        Session::new(
            "SIM-TEST-0001".into(),
            "254700000000".into(),
            "*123#".into(),
            120,
            TextMode::Chained,
        )
    }

    #[test]
    fn dial_starts_session() {
        let adapter = MockAdapter::new(make_flow());
        let mut sess = make_session();
        let text = sess.dial(&adapter).unwrap();
        assert!(text.contains("Main Menu"));
        assert_eq!(sess.state, SessionState::Active);
    }

    #[test]
    fn send_valid_input_advances_session() {
        let adapter = MockAdapter::new(make_flow());
        let mut sess = make_session();
        sess.dial(&adapter).unwrap();
        let text = sess.send("1", &adapter).unwrap();
        assert!(text.contains("Balance"));
        assert_eq!(sess.state, SessionState::Active);
    }

    #[test]
    fn end_node_transitions_to_ended() {
        let adapter = MockAdapter::new(make_flow());
        let mut sess = make_session();
        sess.dial(&adapter).unwrap();
        sess.send("2", &adapter).unwrap();
        assert_eq!(sess.state, SessionState::Ended);
    }

    #[test]
    fn invalid_input_returns_error() {
        let adapter = MockAdapter::new(make_flow());
        let mut sess = make_session();
        sess.dial(&adapter).unwrap();
        let result = sess.send("9", &adapter);
        assert!(result.is_err());
    }

    #[test]
    fn turns_are_recorded() {
        let adapter = MockAdapter::new(make_flow());
        let mut sess = make_session();
        sess.dial(&adapter).unwrap();
        sess.send("1", &adapter).unwrap();
        assert_eq!(sess.turns.len(), 2);
        assert_eq!(sess.turns[0].number, 1);
        assert_eq!(sess.turns[1].number, 2);
    }

    #[test]
    fn terminate_ends_active_session() {
        let adapter = MockAdapter::new(make_flow());
        let mut sess = make_session();
        sess.dial(&adapter).unwrap();
        sess.terminate();
        assert_eq!(sess.state, SessionState::Ended);
    }

    #[test]
    fn cannot_send_when_idle() {
        let adapter = MockAdapter::new(make_flow());
        let mut sess = make_session();
        let result = sess.send("1", &adapter);
        assert!(result.is_err());
    }

    #[test]
    fn redial_resets_session() {
        let adapter = MockAdapter::new(make_flow());
        let mut sess = make_session();
        sess.dial(&adapter).unwrap();
        sess.send("2", &adapter).unwrap();
        assert_eq!(sess.state, SessionState::Ended);
        sess.dial(&adapter).unwrap();
        assert_eq!(sess.state, SessionState::Active);
        assert_eq!(sess.turns.len(), 1);
    }
}
