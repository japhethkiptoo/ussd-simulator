//! WebAssembly boundary for the browser frontend.
//!
//! Deliberately narrow: the browser gets a `Simulator` handle plus a few config
//! helpers, and everything behind it is the same engine the terminal build uses.
//! No logic lives on the JavaScript side, so a flow that behaves one way here
//! behaves the same way in the TUI.
//!
//! Both backends are reachable: mock flows run offline, and the HTTP adapters go
//! out over the browser's `fetch` (see `adapter/web_http.rs`). Because fetch
//! cannot be awaited synchronously, `dial` and `send` return promises — mock
//! turns resolve immediately, HTTP turns when the service answers.

use std::cell::RefCell;
use std::rc::Rc;

use js_sys::Promise;
use serde::Serialize;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::future_to_promise;

use crate::adapter::mock::MockAdapter;
use crate::adapter::web_http::HttpAdapter;
use crate::adapter::{AdapterRequest, AdapterResponse, UssdAdapter};
use crate::config::{AdapterKind, MockFlow, SimConfig};
use crate::log::{jsonl, transcript};
use crate::session::turn::Turn;
use crate::session::{Session, SessionState, key};
use crate::validate::check_flow;

#[wasm_bindgen(start)]
pub fn start() {
    // Turns Rust panics into readable console errors instead of "unreachable".
    console_error_panic_hook::set_once();
}

/// Serialise to a JS value.
///
/// Maps go out as plain objects rather than `Map`s — the default. `mock_flow.nodes`
/// and `transport.headers` are `HashMap`s, and a `Map` would survive the boundary
/// only to stringify as `{}`, silently emptying the flow on its way into
/// `localStorage`. Plain objects also match the YAML shape, so a config exported
/// from the browser is the same document the TUI reads.
fn to_js<T: Serialize>(value: &T) -> Result<JsValue, JsError> {
    let serializer = serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true);
    value
        .serialize(&serializer)
        .map_err(|e| JsError::new(&e.to_string()))
}

fn config_from_json(json: &str) -> Result<SimConfig, JsError> {
    serde_json::from_str(json).map_err(|e| JsError::new(&format!("Invalid config: {}", e)))
}

// ── Views handed to JavaScript ────────────────────────────────────────────────

/// One turn, flattened for the event log.
///
/// `Turn` is serialisable already, but its `latency_ms` is a `u128` that would
/// cross the boundary as a BigInt and complicate every arithmetic op in JS.
/// This projection keeps the JS side plain.
#[derive(Serialize)]
struct TurnView {
    number: u32,
    timestamp: String,
    /// Pre-formatted `HH:MM:SS` for the event log
    time: String,
    direction: String,
    user_input: String,
    raw_request: serde_json::Value,
    raw_response: String,
    display_text: String,
    response_type: String,
    latency_ms: u64,
    http_status: u16,
    /// The same one-line summary the TUI event log shows
    summary: String,
}

impl TurnView {
    fn new(turn: &Turn) -> Self {
        Self {
            number: turn.number,
            timestamp: turn.timestamp.to_rfc3339(),
            time: turn.timestamp.format("%H:%M:%S").to_string(),
            direction: turn.direction_label().to_string(),
            user_input: turn.user_input.clone(),
            raw_request: turn.raw_request.clone(),
            raw_response: turn.raw_response.clone(),
            display_text: turn.display_text.clone(),
            response_type: turn.response_type.to_string(),
            latency_ms: turn.latency_ms as u64,
            http_status: turn.http_status,
            summary: turn.summary(),
        }
    }
}

/// Everything the UI needs to paint the session-info pane and phone screen.
#[derive(Serialize)]
struct StateView {
    session_key: String,
    status: String,
    display_text: String,
    turn_count: usize,
    elapsed_secs: u64,
    inactive_secs: u64,
    time_left_secs: u64,
    is_active: bool,
    is_done: bool,
    /// Set when the session ended in `SessionState::Error`
    error: Option<String>,
}

impl StateView {
    fn new(session: Option<&Session>) -> Self {
        match session {
            None => Self {
                session_key: String::new(),
                status: SessionState::Idle.to_string(),
                display_text: String::new(),
                turn_count: 0,
                elapsed_secs: 0,
                inactive_secs: 0,
                time_left_secs: 0,
                is_active: false,
                is_done: false,
                error: None,
            },
            Some(s) => Self {
                session_key: s.key.clone(),
                status: s.state.to_string(),
                display_text: s.current_display().to_string(),
                turn_count: s.turns.len(),
                elapsed_secs: s.elapsed_secs(),
                inactive_secs: s.inactive_secs(),
                time_left_secs: s.time_left_secs(),
                is_active: s.is_active(),
                is_done: s.is_done(),
                error: match &s.state {
                    SessionState::Error(e) => Some(e.clone()),
                    _ => None,
                },
            },
        }
    }
}

/// Result of a dial or send.
///
/// A rejected input (bad menu option) is an expected outcome, not an exception —
/// it comes back as `ok: false` with the message, so the UI can show it in the
/// error panel without a `try/catch` around every keystroke.
#[derive(Serialize)]
struct TurnResult {
    ok: bool,
    error: Option<String>,
    state: StateView,
    turn: Option<TurnView>,
}

fn build_result(
    session: &Session,
    outcome: Result<String, String>,
    errors: &mut Vec<String>,
) -> TurnResult {
    let error = outcome.as_ref().err().cloned();
    if let Some(e) = &error {
        errors.push(e.clone());
    }

    TurnResult {
        ok: outcome.is_ok(),
        error,
        state: StateView::new(Some(session)),
        // On failure no turn was recorded, so don't echo the previous one.
        turn: outcome
            .is_ok()
            .then(|| session.last_turn().map(TurnView::new))
            .flatten(),
    }
}

// ── The simulator handle ──────────────────────────────────────────────────────

/// Where turns are sent.
///
/// `Mock` walks the YAML flow in-process. `Http` is the same three gateway
/// contracts the TUI speaks, over `fetch`.
enum Backend {
    Mock(MockAdapter),
    Http(HttpAdapter),
}

/// Everything the handle owns.
///
/// Held behind `Rc<RefCell<_>>` because an HTTP turn spans an `await`: the
/// promise returned to JavaScript outlives any borrow, so state is taken twice —
/// once to build the request, once to record the response — and never held across
/// the fetch itself.
struct Inner {
    config: SimConfig,
    backend: Backend,
    session: Option<Session>,
    errors: Vec<String>,
    /// True between the two halves of a turn.
    in_flight: bool,
}

impl Inner {
    fn start_session(&mut self) {
        self.session = Some(Session::new(
            key::generate(&self.config.msisdn),
            self.config.msisdn.clone(),
            self.config.service_code.clone(),
            self.config.transport.timeout_secs,
            self.config.transport.text_mode.clone(),
        ));
    }

    /// Report a turn the session would not take (ended, expired, already in
    /// flight) the same way a rejected menu selection is reported: `ok: false`
    /// with the message, no turn, and no exception for JavaScript to catch.
    fn refuse(&mut self, error: String) -> Result<JsValue, JsValue> {
        self.errors.push(error.clone());
        let result = TurnResult {
            ok: false,
            error: Some(error),
            state: StateView::new(self.session.as_ref()),
            turn: None,
        };
        to_js(&result).map_err(Into::into)
    }
}

#[wasm_bindgen]
pub struct Simulator {
    inner: Rc<RefCell<Inner>>,
}

impl Simulator {
    fn build(config: SimConfig) -> Result<Simulator, JsError> {
        let backend = if config.transport.adapter == AdapterKind::Mock {
            let flow = config.mock_flow.clone().ok_or_else(|| {
                JsError::new("Config sets adapter 'mock' but has no 'mock_flow' section.")
            })?;

            if !flow.nodes.contains_key(&flow.entry) {
                return Err(JsError::new(&format!(
                    "mock_flow.entry '{}' is not defined in mock_flow.nodes.",
                    flow.entry
                )));
            }

            Backend::Mock(MockAdapter::new(flow))
        } else {
            Backend::Http(HttpAdapter::from_config(&config).map_err(|e| JsError::new(&e))?)
        };

        Ok(Simulator {
            inner: Rc::new(RefCell::new(Inner {
                config,
                backend,
                session: None,
                errors: Vec::new(),
                in_flight: false,
            })),
        })
    }
}

/// Run one turn: `None` dials, `Some(input)` sends.
///
/// Three phases, and the borrow rules are the reason they are visible: advance
/// the state machine, release the borrow, await the adapter, then take the borrow
/// again to record the result. A rejected fetch is recorded too — it ends the
/// session in `Error`, exactly as it does in the TUI.
async fn run_turn(inner: Rc<RefCell<Inner>>, input: Option<String>) -> Result<JsValue, JsValue> {
    // ── Phase 1: state machine, on the borrow ──
    let (req, http): (AdapterRequest, Option<HttpAdapter>) = {
        let mut sim = inner.borrow_mut();

        if sim.in_flight {
            return sim.refuse("A request is already in flight.".into());
        }

        let begun = match &input {
            // Each dial gets a fresh session key, matching the TUI's `D`.
            None => {
                sim.start_session();
                sim.session
                    .as_mut()
                    .expect("just installed")
                    .begin_dial()
            }
            Some(text) => match sim.session.as_mut() {
                Some(session) => session.begin_send(text),
                None => return Err(JsError::new("No session — dial first.").into()),
            },
        };

        let req = match begun {
            Ok(req) => req,
            Err(e) => return sim.refuse(e),
        };

        let http = match &sim.backend {
            Backend::Http(adapter) => Some(adapter.clone()),
            Backend::Mock(_) => None,
        };

        sim.in_flight = true;
        (req, http)
    };

    // ── Phase 2: the request, off the borrow ──
    let outcome: Result<AdapterResponse, String> = match http {
        Some(adapter) => adapter.execute(&req).await,
        None => match &inner.borrow().backend {
            Backend::Mock(adapter) => adapter.execute(&req),
            Backend::Http(_) => unreachable!("cloned in phase 1"),
        },
    };

    // ── Phase 3: record it ──
    let mut sim = inner.borrow_mut();
    sim.in_flight = false;

    let Inner {
        session, errors, ..
    } = &mut *sim;

    let session = session.as_mut().expect("phase 1 installed a session");
    let outcome = session.finish_turn(&req, outcome);

    to_js(&build_result(session, outcome, errors)).map_err(Into::into)
}

#[wasm_bindgen]
impl Simulator {
    /// Build from a JSON config object — the shape kept in `localStorage`.
    #[wasm_bindgen(constructor)]
    pub fn new(config_json: &str) -> Result<Simulator, JsError> {
        Self::build(config_from_json(config_json)?)
    }

    /// Build from YAML — used when importing a file written for the TUI.
    pub fn from_yaml(yaml: &str) -> Result<Simulator, JsError> {
        let config =
            SimConfig::from_yaml_str(yaml).map_err(|e| JsError::new(&format!("{:#}", e)))?;
        Self::build(config)
    }

    /// Start a new session. Safe to call again to redial.
    ///
    /// Resolves with the same result shape as [`Simulator::send`]; rejects only
    /// when there was no turn to attempt.
    pub fn dial(&self) -> Promise {
        let inner = Rc::clone(&self.inner);
        future_to_promise(run_turn(inner, None))
    }

    /// Send one menu selection.
    pub fn send(&self, input: String) -> Promise {
        let inner = Rc::clone(&self.inner);
        future_to_promise(run_turn(inner, Some(input)))
    }

    pub fn terminate(&self) -> Result<JsValue, JsError> {
        let mut sim = self.inner.borrow_mut();
        let session = sim
            .session
            .as_mut()
            .ok_or_else(|| JsError::new("No session to terminate."))?;
        session.terminate();
        to_js(&StateView::new(Some(session)))
    }

    /// Current session state — cheap enough to poll for the elapsed/countdown
    /// display.
    pub fn state(&self) -> Result<JsValue, JsError> {
        to_js(&StateView::new(self.inner.borrow().session.as_ref()))
    }

    /// Every turn so far, for repainting the event log after a reload.
    pub fn turns(&self) -> Result<JsValue, JsError> {
        let sim = self.inner.borrow();
        let views: Vec<TurnView> = sim
            .session
            .as_ref()
            .map(|s| s.turns.iter().map(TurnView::new).collect())
            .unwrap_or_default();
        to_js(&views)
    }

    pub fn errors(&self) -> Result<JsValue, JsError> {
        to_js(&self.inner.borrow().errors)
    }

    pub fn clear_errors(&self) {
        self.inner.borrow_mut().errors.clear();
    }

    /// True while a request is in flight — the UI disables sending on it.
    #[wasm_bindgen(getter)]
    pub fn in_flight(&self) -> bool {
        self.inner.borrow().in_flight
    }

    #[wasm_bindgen(getter)]
    pub fn session_key(&self) -> String {
        self.inner
            .borrow()
            .session
            .as_ref()
            .map(|s| s.key.clone())
            .unwrap_or_default()
    }

    /// Byte-identical to the `.jsonl` the TUI writes for the same session.
    pub fn log_jsonl(&self) -> Result<String, JsError> {
        let sim = self.inner.borrow();
        let session = sim
            .session
            .as_ref()
            .ok_or_else(|| JsError::new("No session to log."))?;
        Ok(jsonl::render(session))
    }

    /// Byte-identical to the `.txt` transcript the TUI writes.
    pub fn log_transcript(&self) -> Result<String, JsError> {
        let sim = self.inner.borrow();
        let session = sim
            .session
            .as_ref()
            .ok_or_else(|| JsError::new("No session to log."))?;
        Ok(transcript::render(session))
    }

    /// Export the active config as YAML, ready to drop into `config/`.
    pub fn config_yaml(&self) -> Result<String, JsError> {
        self.inner
            .borrow()
            .config
            .to_yaml()
            .map_err(|e| JsError::new(&format!("{:#}", e)))
    }
}

// ── Config helpers ────────────────────────────────────────────────────────────

/// The built-in SimBank demo — gives the editor a working flow on first load.
#[wasm_bindgen]
pub fn default_config() -> Result<JsValue, JsError> {
    to_js(&SimConfig::default())
}

/// YAML → config object, for importing a file written for the TUI.
#[wasm_bindgen]
pub fn parse_yaml_config(yaml: &str) -> Result<JsValue, JsError> {
    let config = SimConfig::from_yaml_str(yaml).map_err(|e| JsError::new(&format!("{:#}", e)))?;
    to_js(&config)
}

/// Config object → YAML, for export.
#[wasm_bindgen]
pub fn config_to_yaml(config_json: &str) -> Result<String, JsError> {
    config_from_json(config_json)?
        .to_yaml()
        .map_err(|e| JsError::new(&format!("{:#}", e)))
}

/// Parse just the `mock_flow` section.
///
/// The flow editor holds YAML for the flow alone, so the surrounding config
/// stays the single source of truth for everything else and there's no
/// two-way sync to keep straight.
#[wasm_bindgen]
pub fn parse_flow_yaml(yaml: &str) -> Result<JsValue, JsError> {
    let flow: MockFlow =
        serde_yaml::from_str(yaml).map_err(|e| JsError::new(&format!("{}", e)))?;
    to_js(&flow)
}

/// The inverse of [`parse_flow_yaml`], for seeding the editor.
#[wasm_bindgen]
pub fn flow_to_yaml(flow_json: &str) -> Result<String, JsError> {
    let flow: MockFlow = serde_json::from_str(flow_json)
        .map_err(|e| JsError::new(&format!("Invalid flow: {}", e)))?;
    serde_yaml::to_string(&flow).map_err(|e| JsError::new(&format!("{}", e)))
}

// ── Flow validation ──────────────────────────────────────────────────────────

/// Static checks on a config's mock flow, for the editor's validation pane.
///
/// Returns a list of `FlowIssue` — see `crate::validate` for what's checked.
#[wasm_bindgen]
pub fn validate_config(config_json: &str) -> Result<JsValue, JsError> {
    let config = config_from_json(config_json)?;
    to_js(&check_flow(&config))
}
