use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crossterm::{
    event::{self, Event, KeyCode},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph},
    Terminal,
};

use crate::config::SimConfig;

/// Scan `config/` directory and return all `.yaml` files found.
fn list_configs(dir: &Path) -> Vec<PathBuf> {
    match fs::read_dir(dir) {
        Ok(entries) => {
            let mut files: Vec<PathBuf> = entries
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| {
                    p.extension()
                        .map(|ext| ext == "yaml" || ext == "yml")
                        .unwrap_or(false)
                })
                .collect();
            files.sort();
            files
        }
        Err(_) => vec![],
    }
}

/// If exactly one arg is passed use it directly.
/// If config/ has files, show picker.
/// Otherwise fall back to built-in demo.
pub fn pick(config_dir: &str) -> anyhow::Result<SimConfig> {
    // ── CLI arg takes priority ─────────────────────────────────────────────────
    if let Some(path) = std::env::args().nth(1) {
        let cfg = SimConfig::from_file(&path)?;
        return Ok(cfg);
    }

    // ── Scan config directory ──────────────────────────────────────────────────
    let dir = Path::new(config_dir);
    let files = list_configs(dir);

    if files.is_empty() {
        // No files found — use built-in demo
        return Ok(SimConfig::default());
    }

    if files.len() == 1 {
        // Only one file — load it directly, no picker needed
        return Ok(SimConfig::from_file(files[0].to_str().unwrap())?);
    }

    // ── Show interactive picker ────────────────────────────────────────────────
    let chosen = run_picker(&files)?;
    Ok(SimConfig::from_file(chosen.to_str().unwrap())?)
}

/// Run a small ratatui picker UI. Returns the chosen path.
fn run_picker(files: &[PathBuf]) -> anyhow::Result<PathBuf> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    let mut state = ListState::default();
    state.select(Some(0));

    let chosen = loop {
        terminal.draw(|f| draw_picker(f, files, &mut state))?;

        if event::poll(Duration::from_millis(200))? {
            if let Event::Key(key) = event::read()? {
                match key.code {
                    KeyCode::Up | KeyCode::Char('k') => {
                        let i = state.selected().unwrap_or(0);
                        state.select(Some(if i == 0 { files.len() - 1 } else { i - 1 }));
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        let i = state.selected().unwrap_or(0);
                        state.select(Some((i + 1) % files.len()));
                    }
                    KeyCode::Enter => {
                        let i = state.selected().unwrap_or(0);
                        break files[i].clone();
                    }
                    KeyCode::Char('q') | KeyCode::Esc => {
                        // Fall back to first file on quit
                        break files[0].clone();
                    }
                    _ => {}
                }
            }
        }
    };

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    Ok(chosen)
}

fn draw_picker(f: &mut ratatui::Frame, files: &[PathBuf], state: &mut ListState) {
    let area = f.size();

    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // title
            Constraint::Min(0),    // list
            Constraint::Length(1), // hint
        ])
        .split(area);

    // ── Title ─────────────────────────────────────────────────────────────────
    let title = Paragraph::new(" Select a session config to load")
        .style(
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Cyan)),
        );
    f.render_widget(title, outer[0]);

    // ── File list ─────────────────────────────────────────────────────────────
    let items: Vec<ListItem> = files
        .iter()
        .map(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("unknown");
            ListItem::new(Line::from(vec![
                Span::raw("  "),
                Span::styled(name, Style::default().fg(Color::White)),
            ]))
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .title(" Config files ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray)),
        )
        .highlight_style(
            Style::default()
                .bg(Color::DarkGray)
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");

    f.render_stateful_widget(list, outer[1], state);

    // ── Hint bar ──────────────────────────────────────────────────────────────
    let hint = Paragraph::new("  ↑↓ / j k  navigate    Enter  select    Q  use first")
        .style(Style::default().bg(Color::DarkGray).fg(Color::White));
    f.render_widget(hint, outer[2]);
}
