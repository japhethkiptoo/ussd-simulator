use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, List, ListItem, Paragraph, Wrap},
};

use super::app::App;
use crate::session::turn::ResponseType;
use crate::{session::SessionState, tui::pending::RequestState};

/// Entry point — called every frame
pub fn draw(f: &mut Frame, app: &App) {
    let area = f.area();

    // ── Outer layout: body + progress bar + status bar ───────────────────────
    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(0),    // body
            Constraint::Length(1), // progress bar (hidden when idle)
            Constraint::Length(1), // status bar
        ])
        .split(area);

    // ── Body: three columns ───────────────────────────────────────────────────
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(28), // left:  session info
            Constraint::Min(30),    // mid:   phone screen
            Constraint::Min(40),    // right: event log
        ])
        .split(outer[0]);

    draw_info_pane(f, app, columns[0]);
    draw_phone_pane(f, app, columns[1]);
    draw_log_pane(f, app, columns[2]);
    draw_progress_bar(f, app, outer[1]);
    draw_status_bar(f, app, outer[2]);

    // Draw error panel on top if toggled
    if app.show_errors {
        draw_error_panel(f, app);
    }
}

// ── Left pane: session info ───────────────────────────────────────────────────

fn draw_info_pane(f: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .title(" Session Info ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray));

    let (state_str, state_color) = match &app.session {
        None => ("IDLE", Color::DarkGray),
        Some(s) => match &s.state {
            SessionState::Active => ("ACTIVE", Color::Green),
            SessionState::Ended => ("ENDED", Color::Yellow),
            SessionState::TimedOut => ("TIMED OUT", Color::Red),
            SessionState::Error(_) => ("ERROR", Color::Red),
            SessionState::Idle => ("IDLE", Color::DarkGray),
        },
    };

    let key_str = app
        .session
        .as_ref()
        .map(|s| s.key.clone())
        .unwrap_or_else(|| "—".into());

    let turns_str = app
        .session
        .as_ref()
        .map(|s| s.turns.len().to_string())
        .unwrap_or_else(|| "0".into());

    let elapsed_str = app
        .session
        .as_ref()
        .map(|s| format!("{}s", s.elapsed_secs()))
        .unwrap_or_else(|| "—".into());

    let inactive_str = app
        .session
        .as_ref()
        .map(|s| format!("{}s", s.inactive_secs()))
        .unwrap_or_else(|| "—".into());

    let adapter_str = app.config.transport.adapter.to_string();
    let key_short = truncate(&key_str, 20);
    let time_left_str = app
        .session
        .as_ref()
        .map(|s| format!("{}s", s.time_left_secs()))
        .unwrap_or_else(|| "—".into());

    let lines: Vec<Line> = vec![
        Line::from(""),
        labeled("Config", &app.config.name),
        labeled("MSISDN", &app.config.msisdn),
        labeled("Code", &app.config.service_code),
        labeled("Adapter", &adapter_str),
        Line::from(""),
        Line::from(vec![
            Span::raw(" Status  "),
            Span::styled(
                state_str,
                Style::default()
                    .fg(state_color)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        labeled("Key", &key_short),
        labeled("Turns", &turns_str),
        labeled("Elapsed", &elapsed_str),
        labeled("Idle", &inactive_str),
        labeled("Time left", &time_left_str),
        Line::from(""),
        Line::from(Span::styled(
            " Keys",
            Style::default()
                .fg(Color::DarkGray)
                .add_modifier(Modifier::BOLD),
        )),
        hint("D", "Dial"),
        hint("Enter", "Send"),
        hint("T", "Terminate"),
        hint("S", "Save log"),
        hint("↑↓", "Scroll log"),
        hint("Q", "Quit"),
    ];

    let para = Paragraph::new(lines)
        .block(block)
        .wrap(Wrap { trim: false });

    f.render_widget(para, area);
}

// ── Middle pane: phone screen ─────────────────────────────────────────────────

fn draw_phone_pane(f: &mut Frame, app: &App, area: Rect) {
    // Split into display area + input row
    let split = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(0),    // display
            Constraint::Length(3), // input box
        ])
        .split(area);

    // ── Display block ─────────────────────────────────────────────────────────
    let (display_text, response_color) = match &app.session {
        None => (
            "Dial a service to begin.\n\nPress D to start.".to_string(),
            Color::DarkGray,
        ),
        Some(s) => {
            let color = match s.last_turn().map(|t| &t.response_type) {
                Some(ResponseType::End) => Color::Yellow,
                Some(ResponseType::Error) => Color::Red,
                _ => Color::White,
            };
            (s.current_display().to_string(), color)
        }
    };

    let display_block = Block::default()
        .title(" 📱 Phone Screen ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));

    let display_para = Paragraph::new(display_text)
        .block(display_block)
        .style(Style::default().fg(response_color))
        .wrap(Wrap { trim: false });

    f.render_widget(display_para, split[0]);

    // ── Input box ─────────────────────────────────────────────────────────────
    let can_input = app.session.as_ref().map(|s| s.is_active()).unwrap_or(false);

    let input_color = if can_input {
        Color::Green
    } else {
        Color::DarkGray
    };
    let input_title = if can_input {
        " > Input (Enter to send) "
    } else {
        " > Input (dial first) "
    };

    let input_block = Block::default()
        .title(input_title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(input_color));

    let input_para = Paragraph::new(app.input.as_str())
        .block(input_block)
        .style(Style::default().fg(Color::White));

    f.render_widget(input_para, split[1]);

    // Show cursor inside the input box
    if can_input {
        // f.set_cursor(split[1].x + app.input.len() as u16 + 1, split[1].y + 1);
        f.set_cursor_position((split[1].x + app.input.len() as u16 + 1, split[1].y + 1));
    }
}

// ── Right pane: event log ─────────────────────────────────────────────────────

fn draw_log_pane(f: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .title(" Event Log ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray));

    let items: Vec<ListItem> = match &app.session {
        None => vec![ListItem::new(Line::from(Span::styled(
            " No session yet.",
            Style::default().fg(Color::DarkGray),
        )))],
        Some(s) => {
            let mut items = Vec::new();

            for turn in &s.turns {
                // Direction line
                let dir_color = match turn.direction_label() {
                    "DIAL" => Color::Cyan,
                    _ => Color::Blue,
                };
                let rtype_color = match &turn.response_type {
                    ResponseType::Continue => Color::Green,
                    ResponseType::End => Color::Yellow,
                    ResponseType::Error => Color::Red,
                };

                let header = Line::from(vec![
                    Span::styled(
                        format!(" {} ", turn.timestamp.format("%H:%M:%S")),
                        Style::default().fg(Color::DarkGray),
                    ),
                    Span::styled(
                        format!("[{}] ", turn.direction_label()),
                        Style::default().fg(dir_color).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("[{}] ", turn.response_type),
                        Style::default().fg(rtype_color),
                    ),
                    Span::styled(
                        if turn.user_input.is_empty() {
                            "⬆ dial".into()
                        } else {
                            format!("⬆ \"{}\"", turn.user_input)
                        },
                        Style::default().fg(Color::White),
                    ),
                ]);
                items.push(ListItem::new(header));

                // Response lines — indented
                for line in turn.display_text.lines() {
                    items.push(ListItem::new(Line::from(Span::styled(
                        format!("   {}", line),
                        Style::default().fg(Color::Gray),
                    ))));
                }

                // Latency (skip mock 0ms)
                if turn.latency_ms > 0 {
                    items.push(ListItem::new(Line::from(Span::styled(
                        format!("   ⏱ {}ms  HTTP {}", turn.latency_ms, turn.http_status),
                        Style::default().fg(Color::DarkGray),
                    ))));
                }

                // Blank separator between turns
                items.push(ListItem::new(Line::from("")));
            }

            items
        }
    };

    // Apply scroll offset
    let visible: Vec<ListItem> = items.into_iter().skip(app.log_scroll).collect();

    let list = List::new(visible).block(block);
    f.render_widget(list, area);
}

// ── Bottom: status bar ────────────────────────────────────────────────────────

fn draw_status_bar(f: &mut Frame, app: &App, area: Rect) {
    let style = Style::default().bg(Color::DarkGray).fg(Color::White);
    let para = Paragraph::new(format!(" {}", app.status)).style(style);
    f.render_widget(Clear, area);
    f.render_widget(para, area);
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn labeled<'a>(label: &'a str, value: &'a str) -> Line<'a> {
    Line::from(vec![
        Span::styled(
            format!(" {:<9}", label),
            Style::default().fg(Color::DarkGray),
        ),
        Span::styled(value.to_string(), Style::default().fg(Color::White)),
    ])
}

fn hint<'a>(key: &'a str, desc: &'a str) -> Line<'a> {
    Line::from(vec![
        Span::styled(
            format!("  {:<7}", key),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(desc.to_string(), Style::default().fg(Color::DarkGray)),
    ])
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        format!("{}…", &s[..max])
    }
}

// ── Error panel overlay ───────────────────────────────────────────────────────

/// Draws a centred overlay panel showing all accumulated errors.
/// Called last so it renders on top of everything else.
pub fn draw_error_panel(f: &mut Frame, app: &App) {
    let area = f.area();

    // Centre: 80% wide, 60% tall
    let w = ((area.width as f32) * 0.80) as u16;
    let h = ((area.height as f32) * 0.60) as u16;
    let x = (area.width.saturating_sub(w)) / 2;
    let y = (area.height.saturating_sub(h)) / 2;
    let panel = Rect::new(x, y, w, h);

    // Clear the area so it sits on top cleanly
    f.render_widget(Clear, panel);

    let title = format!(
        " ⚠  Error Log  ({} entr{})  —  E / Esc = close   ↑ ↓ = scroll ",
        app.errors.len(),
        if app.errors.len() == 1 { "y" } else { "ies" }
    );

    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Red))
        .style(Style::default().bg(Color::Black));

    let items: Vec<ListItem> = if app.errors.is_empty() {
        vec![ListItem::new(Line::from(Span::styled(
            "  ✓  No errors recorded.",
            Style::default().fg(Color::Green),
        )))]
    } else {
        app.errors
            .iter()
            .enumerate()
            .map(|(i, entry)| {
                // entry format: "[HH:MM:SS] message text"
                // Split on first "] " to separate timestamp from message
                let (ts, msg) = if let Some(pos) = entry.find("] ") {
                    (&entry[..pos + 1], &entry[pos + 2..])
                } else {
                    ("", entry.as_str())
                };

                ListItem::new(Line::from(vec![
                    Span::styled(
                        format!("  {:>3} ", i + 1),
                        Style::default().fg(Color::DarkGray),
                    ),
                    Span::styled(format!("{} ", ts), Style::default().fg(Color::Yellow)),
                    Span::styled(msg.to_string(), Style::default().fg(Color::White)),
                ]))
            })
            .collect()
    };

    // Apply scroll offset
    let visible: Vec<ListItem> = items.into_iter().skip(app.error_scroll).collect();

    let list = List::new(visible).block(block);
    f.render_widget(list, panel);
}

// ── HTTP progress bar ─────────────────────────────────────────────────────────

/// Overlays a slim progress bar on the status bar when an HTTP request is in flight.
/// Hidden when idle — takes up no space.
fn draw_progress_bar(f: &mut Frame, app: &App, area: Rect) {
    let p = app.pending.lock().unwrap();

    let started_at = match &*p {
        Some(RequestState::InFlight { started_at }) => *started_at,
        _ => return, // nothing in flight — don't draw
    };

    drop(p); // release lock before rendering

    let elapsed_ms = started_at.elapsed().as_millis() as u64;
    let timeout_ms = app.config.transport.timeout_secs * 1000;

    // Fraction of timeout used so far — clamp to 0..1
    let fraction = (elapsed_ms as f64 / timeout_ms as f64).min(1.0);

    // Bar fills from left: ████████░░░░░░  (filled / empty)
    let bar_width = area.width.saturating_sub(2) as usize; // minus borders
    let filled = (fraction * bar_width as f64) as usize;
    let empty = bar_width.saturating_sub(filled);

    let bar_color = if fraction < 0.5 {
        Color::Green
    } else if fraction < 0.80 {
        Color::Yellow
    } else {
        Color::Red
    };

    let filled_str: String = "█".repeat(filled);
    let empty_str: String = "░".repeat(empty);

    let para = Paragraph::new(format!("{}{}", filled_str, empty_str))
        .style(Style::default().fg(bar_color).bg(Color::Black));

    f.render_widget(Clear, area);
    f.render_widget(para, area);
}
