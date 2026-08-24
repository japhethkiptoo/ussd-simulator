//! Per-target shims.
//!
//! Kept in one place so call sites elsewhere can import these names without
//! caring which target they're being compiled for.

/// A monotonic clock.
///
/// `std::time::Instant` has no implementation on `wasm32-unknown-unknown` — it
/// compiles, then panics at runtime the first time it's called. `web_time`
/// is API-compatible and reads the browser's monotonic clock instead, so
/// session timing and the inactivity clock behave the same in both frontends.
#[cfg(not(target_arch = "wasm32"))]
pub use std::time::Instant;

#[cfg(target_arch = "wasm32")]
pub use web_time::Instant;
