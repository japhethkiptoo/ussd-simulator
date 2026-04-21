use std::sync::{Arc, Mutex};
use std::time::Instant;

use chrono::Local;

use crate::adapter::UssdAdapter;
use crate::adapter::africas_talking::AfricasTalkingAdapter;
use crate::adapter::custom_get::CustomGetAdapter;
use crate::adapter::custom_post::CustomPostAdapter;
use crate::adapter::mock::MockAdapter;
use crate::config::{AdapterKind, SimConfig};
use crate::log::LogStore;
use crate::session::Session;
use crate::session::key;
use crate::tui::pending::{Pending, RequestState, new_pending, spinner_frame};

#[derive(Debug, Clone, PartialEq)]
pub enum Focus {
    Input,
    Log,
}

pub struct App {
    pub config: SimConfig,
    pub session: Option<Session>,
    pub input: String,
    pub focus: Focus,
    pub log_scroll: usize,
    pub status: String,
    pub should_quit: bool,
    /// Accumulated error log entries — never cleared during a run
    pub errors: Vec<String>,
    /// Whether the error panel overlay is visible
    pub show_errors: bool,
    pub error_scroll: usize,
    adapter: Option<Box<dyn UssdAdapter>>,

    /// Shared state for in-flight HTTP request
    pub pending: Pending,
}

impl App {
    pub fn new(config: SimConfig) -> Self {
        Self {
            config,
            session: None,
            input: String::new(),
            focus: Focus::Input,
            log_scroll: 0,
            status: "Press D to dial  |  Q to quit".into(),
            should_quit: false,
            errors: Vec::new(),
            show_errors: false,
            error_scroll: 0,
            adapter: None,
            pending: new_pending(),
        }
    }

    // ── Error log ─────────────────────────────────────────────────────────────

    /// Push a timestamped error into the error log and update the status bar.
    pub fn push_error(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        let entry = format!("[{}] {}", Local::now().format("%H:%M:%S"), msg);
        self.errors.push(entry.clone());
        // Always surface it in the status bar too
        self.status = format!("⚠ {}  |  E=view errors", msg);
    }

    pub fn toggle_errors(&mut self) {
        self.show_errors = !self.show_errors;
        if self.show_errors {
            // Scroll to bottom so latest error is visible
            self.error_scroll = self.errors.len().saturating_sub(1);
            self.status = "Error log  |  ↑↓ scroll  E=close".into();
        } else {
            self.status = "Press D to dial  |  E=errors  Q=quit".into();
        }
    }

    pub fn scroll_errors_down(&mut self, n: usize) {
        self.error_scroll = self.error_scroll.saturating_add(n);
    }

    pub fn scroll_errors_up(&mut self, n: usize) {
        self.error_scroll = self.error_scroll.saturating_sub(n);
    }

    // ── Input editing ─────────────────────────────────────────────────────────

    pub fn push_char(&mut self, c: char) {
        self.input.push(c);
    }

    pub fn pop_char(&mut self) {
        self.input.pop();
    }

    pub fn clear_input(&mut self) {
        self.input.clear();
    }

    // ── Dial ──────────────────────────────────────────────────────────────────

    pub fn dial(&mut self) {
        let adapter: Box<dyn UssdAdapter> = match self.config.transport.adapter {
            // ── Mock ──────────────────────────────────────────────────────────
            AdapterKind::Mock => match &self.config.mock_flow {
                Some(flow) => Box::new(MockAdapter::new(flow.clone())),
                None => {
                    self.push_error("adapter=mock but no mock_flow defined in config");
                    return;
                }
            },

            // ── Africa's Talking ──────────────────────────────────────────────
            AdapterKind::AfricasTalking => match &self.config.transport.url {
                Some(url) => {
                    // Validate URL is not a placeholder
                    if url.contains("example.com") || url.contains("your-service") {
                        self.push_error(format!(
                            "URL looks like a placeholder: '{}' — update config with real URL",
                            url
                        ));
                        return;
                    }
                    Box::new(AfricasTalkingAdapter::new(
                        url.clone(),
                        self.config.transport.fields.clone(),
                        self.config.transport.headers.clone(),
                        self.config.transport.timeout_secs,
                    ))
                }
                None => {
                    self.push_error("africas_talking adapter requires transport.url in config");
                    return;
                }
            },

            // ── Custom POST JSON ──────────────────────────────────────────────
            AdapterKind::CustomPost => match &self.config.transport.url {
                Some(url) => {
                    if url.contains("example.com") || url.contains("your-service") {
                        self.push_error(format!(
                            "URL looks like a placeholder: '{}' — update config with real URL",
                            url
                        ));
                        return;
                    }
                    Box::new(CustomPostAdapter::new(
                        url.clone(),
                        self.config.transport.fields.clone(),
                        self.config.transport.headers.clone(),
                        self.config.transport.timeout_secs,
                    ))
                }
                None => {
                    self.push_error("custom_post adapter requires transport.url in config");
                    return;
                }
            },

            // ── Custom GET ────────────────────────────────────────────────────
            AdapterKind::CustomGet => match &self.config.transport.url {
                Some(url) => {
                    if url.contains("example.com") || url.contains("your-service") {
                        self.push_error(format!(
                            "URL looks like a placeholder: '{}' — update config with real URL",
                            url
                        ));
                        return;
                    }
                    Box::new(CustomGetAdapter::new(
                        url.clone(),
                        self.config.transport.fields.clone(),
                        self.config.transport.headers.clone(),
                        self.config.transport.timeout_secs,
                    ))
                }
                None => {
                    self.push_error("custom_get adapter requires transport.url in config");
                    return;
                }
            },
        };

        // ── Create and dial session ───────────────────────────────────────────
        let skey = key::generate(&self.config.msisdn);
        let mut session = Session::new(
            skey.clone(),
            self.config.msisdn.clone(),
            self.config.service_code.clone(),
            self.config.transport.timeout_secs,
            self.config.transport.text_mode.clone(),
        );

        let result = session.dial(adapter.as_ref());
        self.session = Some(session);
        self.adapter = Some(adapter);
        self.clear_input();

        match result {
            Ok(_) => {
                self.status = format!("Session {}  |  Enter=send  T=terminate  S=save", skey);
                self.scroll_to_bottom();
            }
            Err(e) => {
                self.push_error(format!("Dial failed: {}", e));
            }
        }
    }

    // ── Send ──────────────────────────────────────────────────────────────────

    pub fn send(&mut self) {
        let input = self.input.trim().to_string();
        if input.is_empty() {
            self.status = "Type something first then press Enter".into();
            return;
        }
        if self.adapter.is_none() || self.session.is_none() {
            self.push_error("send() called but no active session — press D to dial first");
            return;
        }

        // Check if a request is already in flight
        {
            let p = self.pending.lock().unwrap();
            if matches!(&*p, Some(RequestState::InFlight { .. })) {
                self.status = "Request in flight — please wait...".into();
                return;
            }
        }

        // For mock adapter, execute synchronously (no network, instant)
        let is_mock = matches!(
            self.config.transport.adapter,
            crate::config::AdapterKind::Mock
        );

        if is_mock {
            let adapter = self.adapter.as_ref().unwrap();
            let session = self.session.as_mut().unwrap();
            let result = session.send(&input, adapter.as_ref());
            let is_done = session.is_done();
            let state = session.state.to_string();
            self.clear_input();
            match result {
                Ok(_) => {
                    self.scroll_to_bottom();
                    if is_done {
                        self.status = format!("{}  |  S=save log  D=new session  E=errors", state);
                    } else {
                        self.status = "Enter=send  T=terminate  S=save  E=errors".into();
                    }
                }
                Err(e) => self.push_error(format!("Turn failed: {}", e)),
            }
            return;
        }

        // HTTP adapters — spawn background thread
        // Build the AdapterRequest here so we can move it into the thread
        let session = self.session.as_mut().unwrap();
        if let Err(e) = session.prepare_send(&input) {
            self.push_error(format!("Send error: {}", e));
            return;
        }
        let req = session.build_request(&input);
        self.clear_input();

        // Clone what the thread needs
        let adapter: Box<dyn crate::adapter::UssdAdapter + Send> = self.adapter_clone_send();
        let pending = Arc::clone(&self.pending);
        let started = Instant::now();

        // Mark as in-flight
        {
            let mut p = pending.lock().unwrap();
            *p = Some(RequestState::InFlight {
                started_at: started,
            });
        }

        self.status = "Sending request...".into();

        std::thread::spawn(move || {
            let result = adapter.execute(&req).map(|res| res.raw_body);
            let mut p = pending.lock().unwrap();
            *p = Some(RequestState::Done(result));
        });
    }

    /// Called every frame from the render loop to check if a pending request finished.
    pub fn poll_pending(&mut self) {
        let state = {
            let p = self.pending.lock().unwrap();
            p.clone()
        };

        match state {
            Some(RequestState::Done(result)) => {
                // Clear the pending slot
                {
                    let mut p = self.pending.lock().unwrap();
                    *p = None;
                }

                let session = match self.session.as_mut() {
                    Some(s) => s,
                    None => return,
                };

                match result {
                    Ok(raw_body) => {
                        let apply_result = session.apply_response(raw_body);
                        let is_done = session.is_done();
                        let state = session.state.to_string();
                        match apply_result {
                            Ok(_) => {
                                self.scroll_to_bottom();
                                if is_done {
                                    self.status = format!(
                                        "{}  |  S=save log  D=new session  E=errors",
                                        state
                                    );
                                } else {
                                    self.status =
                                        "Enter=send  T=terminate  S=save  E=errors".into();
                                }
                            }
                            Err(e) => self.push_error(format!("Response error: {}", e)),
                        }
                    }
                    Err(e) => {
                        self.push_error(format!("HTTP request failed: {}", e));
                    }
                }
            }
            Some(RequestState::InFlight { started_at }) => {
                let elapsed = started_at.elapsed().as_millis();
                let frame = spinner_frame(started_at);
                self.status = format!(
                    "{} Waiting for response... {}ms  |  T=cancel",
                    frame, elapsed
                );
            }
            None => {}
        }
    }

    /// Returns a Send-able clone of the current adapter for use in threads.
    fn adapter_clone_send(&self) -> Box<dyn crate::adapter::UssdAdapter + Send> {
        use crate::config::AdapterKind;
        match self.config.transport.adapter {
            AdapterKind::AfricasTalking => {
                Box::new(crate::adapter::africas_talking::AfricasTalkingAdapter::new(
                    self.config.transport.url.clone().unwrap_or_default(),
                    self.config.transport.fields.clone(),
                    self.config.transport.headers.clone(),
                    self.config.transport.timeout_secs,
                ))
            }
            AdapterKind::CustomPost => {
                Box::new(crate::adapter::custom_post::CustomPostAdapter::new(
                    self.config.transport.url.clone().unwrap_or_default(),
                    self.config.transport.fields.clone(),
                    self.config.transport.headers.clone(),
                    self.config.transport.timeout_secs,
                ))
            }
            AdapterKind::CustomGet => Box::new(crate::adapter::custom_get::CustomGetAdapter::new(
                self.config.transport.url.clone().unwrap_or_default(),
                self.config.transport.fields.clone(),
                self.config.transport.headers.clone(),
                self.config.transport.timeout_secs,
            )),
            AdapterKind::Mock => unreachable!("mock is handled synchronously"),
        }
    }

    // ── Terminate ─────────────────────────────────────────────────────────────

    pub fn terminate(&mut self) {
        match &mut self.session {
            Some(s) if s.is_active() => {
                s.terminate();
                self.status = "Session terminated  |  S=save log  D=new session".into();
            }
            Some(_) => self.push_error("terminate() called but session is not active"),
            None => self.push_error("terminate() called but no session exists"),
        }
        self.adapter = None;
    }

    // ── Save log ──────────────────────────────────────────────────────────────

    pub fn save_log(&mut self) {
        let log_dir = self.config.log_dir();
        let session = match &self.session {
            Some(s) => s,
            None => {
                self.push_error("save_log() called but no session exists");
                return;
            }
        };
        match LogStore::new(&log_dir) {
            Ok(store) => match store.write(session) {
                Ok(paths) => {
                    self.status = format!("Saved → {}  |  {}", paths.jsonl, paths.txt);
                }
                Err(e) => self.push_error(format!("Failed to write log files: {}", e)),
            },
            Err(e) => self.push_error(format!(
                "Failed to create log directory '{}': {}",
                log_dir, e
            )),
        }
    }

    // ── Scroll ────────────────────────────────────────────────────────────────

    pub fn scroll_log_down(&mut self, n: usize) {
        self.log_scroll = self.log_scroll.saturating_add(n);
    }

    pub fn scroll_log_up(&mut self, n: usize) {
        self.log_scroll = self.log_scroll.saturating_sub(n);
    }

    fn scroll_to_bottom(&mut self) {
        let lines = self
            .session
            .as_ref()
            .map(|s| {
                s.turns
                    .iter()
                    .map(|t| t.display_text.lines().count() + 2)
                    .sum::<usize>()
            })
            .unwrap_or(0);
        self.log_scroll = lines.saturating_sub(10);
    }

    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status = msg.into();
    }
}
