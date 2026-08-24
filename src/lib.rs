//! `ussd-simulator` core.
//!
//! The session engine, adapters, and config types are shared by both frontends:
//!
//! - the **terminal UI** (`src/bin/tui.rs`), which can drive real gateways over HTTP
//! - the **browser build** (wasm32), which runs mock flows client-side and drives
//!   real gateways through the browser's `fetch`
//!
//! Anything touching the filesystem or the terminal is native-only and gated behind
//! the `native` feature. Networking is split by target rather than excluded: the
//! reqwest adapters are native, `adapter::web_http` is their wasm counterpart. See
//! `platform` for the per-target shims.

pub mod adapter;
pub mod config;
pub mod log;
pub mod platform;
pub mod session;
pub mod validate;

// ── Browser frontend ──────────────────────────────────────────────────────────

#[cfg(target_arch = "wasm32")]
pub mod web;

// ── Native-only frontends and I/O ─────────────────────────────────────────────

#[cfg(feature = "native")]
pub mod config_picker;

#[cfg(feature = "native")]
pub mod tui;
