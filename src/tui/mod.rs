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
                    match key.code {
                        // Quit
                        KeyCode::Char('q') | KeyCode::Char('Q') => {
                            app.should_quit = true;
                        }
                        KeyCode::Char('c') if key.modifiers == KeyModifiers::CONTROL => {
                            app.should_quit = true;
                        }

                        // Dial
                        KeyCode::Char('d') | KeyCode::Char('D') => {
                            app.dial();
                        }

                        // Send
                        KeyCode::Enter => {
                            app.send();
                        }

                        // Terminate
                        KeyCode::Char('t') | KeyCode::Char('T') => {
                            app.terminate();
                        }

                        // Save log
                        KeyCode::Char('s') | KeyCode::Char('S') => {
                            app.save_log();
                        }

                        // Toggle error panel
                        KeyCode::Char('e') | KeyCode::Char('E') => {
                            app.toggle_errors();
                        }

                        // Input editing — only when session active
                        KeyCode::Char(c) => {
                            if app.session.as_ref().map(|s| s.is_active()).unwrap_or(false) {
                                app.push_char(c);
                            } else {
                                app.set_status(format!("Press D to dial first  |  got: '{}'", c));
                            }
                        }

                        KeyCode::Backspace => {
                            app.pop_char();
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
