pub mod app;
pub mod pending;
pub mod ui;

use std::io;
use std::time::Duration;

use crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyModifiers},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{Terminal, backend::CrosstermBackend};

use crate::config::SimConfig;
use app::App;

pub fn run(config: SimConfig) -> anyhow::Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    let mut app = App::new(config);

    loop {
        // Check if a background HTTP request has completed
        app.poll_pending();

        terminal.draw(|f| ui::draw(f, &app))?;

        if event::poll(Duration::from_millis(250))? {
            if let Event::Key(key) = event::read()? {
                // ── If error panel is open, only scroll/close keys work ────────
                if app.show_errors {
                    match key.code {
                        KeyCode::Char('e') | KeyCode::Char('E') | KeyCode::Esc => {
                            app.toggle_errors();
                        }
                        KeyCode::Up | KeyCode::Char('k') => app.scroll_errors_up(1),
                        KeyCode::Down | KeyCode::Char('j') => app.scroll_errors_down(1),
                        KeyCode::PageUp => app.scroll_errors_up(5),
                        KeyCode::PageDown => app.scroll_errors_down(5),
                        KeyCode::Char('q') | KeyCode::Char('Q') => {
                            app.should_quit = true;
                        }
                        _ => {}
                    }
                } else {
                    // ── Normal mode ───────────────────────────────────────────
                    let session_active =
                        app.session.as_ref().map(|s| s.is_active()).unwrap_or(false);
                    match key.code {
                        KeyCode::Char('c') if key.modifiers == KeyModifiers::CONTROL => {
                            app.should_quit = true;
                        }

                        KeyCode::Enter => {
                            app.send();
                        }
                        KeyCode::Backspace => {
                            app.pop_char();
                        }

                        // When session active, all chars go to input before shortcuts are checked
                        KeyCode::Char(c) if session_active => {
                            app.push_char(c);
                        }

                        // Shortcuts — only reachable when no active session
                        KeyCode::Char('q') | KeyCode::Char('Q') => {
                            app.should_quit = true;
                        }
                        KeyCode::Char('d') | KeyCode::Char('D') => {
                            app.dial();
                        }
                        KeyCode::Char('t') | KeyCode::Char('T') => {
                            app.terminate();
                        }
                        KeyCode::Char('s') | KeyCode::Char('S') => {
                            app.save_log();
                        }
                        KeyCode::Char('e') | KeyCode::Char('E') => {
                            app.toggle_errors();
                        }
                        KeyCode::Char(_) => {
                            app.set_status("Press D to dial first".to_string());
                        }

                        // Scroll event log
                        KeyCode::Up => app.scroll_log_up(1),
                        KeyCode::Down => app.scroll_log_down(1),
                        KeyCode::PageUp => app.scroll_log_up(5),
                        KeyCode::PageDown => app.scroll_log_down(5),

                        _ => {}
                    }
                }
            }
        }

        if app.should_quit {
            break;
        }
    }

    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;

    Ok(())
}
