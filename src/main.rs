mod adapter;
mod config;
mod config_picker;
mod log;
mod session;
mod tui;

/// Resolve the config directory, in order of priority:
///   1. $USSD_CONFIG_DIR
///   2. ./config (if it exists in the current directory)
///   3. ~/.config/ussd-simulator
fn config_dir() -> String {
    if let Ok(dir) = std::env::var("USSD_CONFIG_DIR") {
        return dir;
    }
    if std::path::Path::new("config").is_dir() {
        return "config".into();
    }
    match std::env::var("HOME") {
        Ok(home) => format!("{home}/.config/ussd-simulator"),
        Err(_) => "config".into(),
    }
}

fn main() {
    let config = match config_picker::pick(&config_dir()) {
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
