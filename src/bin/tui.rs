//! Terminal frontend — the original simulator binary.
//!
//! Picks a config from `config/` (or falls back to the built-in demo) and hands
//! it to the ratatui render loop.

use ussd_simulator::{config_picker, tui};

fn main() {
    let config = match config_picker::pick("config") {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("Failed to load config: {}", e);
            std::process::exit(1);
        }
    };

    if let Err(e) = tui::run(config) {
        eprintln!("Error: {}", e);
        std::process::exit(1);
    }
}
