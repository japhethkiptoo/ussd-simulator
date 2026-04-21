use std::sync::{Arc, Mutex};
use std::time::Instant;

/// State of an in-flight HTTP request.
#[derive(Debug, Clone, PartialEq)]
pub enum RequestState {
    /// Request is in flight
    InFlight { started_at: Instant },
    /// Request completed — carries the result
    Done(Result<String, String>),
}

/// Shared between the TUI render loop and the worker thread.
pub type Pending = Arc<Mutex<Option<RequestState>>>;

/// Create a new shared pending slot.
pub fn new_pending() -> Pending {
    Arc::new(Mutex::new(None))
}

/// Spinner frames — cycles through these while request is in flight.
const FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// Returns the current spinner frame based on elapsed milliseconds.
pub fn spinner_frame(started_at: Instant) -> &'static str {
    let idx = (started_at.elapsed().as_millis() / 100) as usize % FRAMES.len();
    FRAMES[idx]
}
