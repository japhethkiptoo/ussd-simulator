//! Session logging.
//!
//! Both formats render to a `String`, which is what the browser build hands to
//! a download. The native build streams the same bytes to disk via [`LogStore`],
//! so a transcript saved from the terminal and one saved from the browser are
//! byte-identical for the same session.

pub mod jsonl;
pub mod transcript;

#[cfg(feature = "native")]
mod store;

#[cfg(feature = "native")]
pub use store::{LogPaths, LogStore};
