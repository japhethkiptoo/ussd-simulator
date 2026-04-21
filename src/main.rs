mod adapter;
mod config;
mod config_picker;
mod log;
mod session;
mod tui;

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
