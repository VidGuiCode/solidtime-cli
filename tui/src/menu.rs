use crate::{
    app::{App, Panel},
    backend::Source,
    ui::{bold, overlay, panel, shortcut_footer, MIN_HEIGHT, MIN_WIDTH},
};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use ratatui::{
    layout::{Constraint, Layout},
    style::Style,
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
    Frame,
};

const SECTIONS: [&str; 3] = ["Views", "Time", "Workspace"];

#[derive(Default)]
pub struct Menu {
    section: usize,
    rows: ListState,
}

struct Item {
    label: &'static str,
    shortcut: &'static str,
    key: KeyCode,
    enabled: bool,
}

impl Menu {
    fn items(&self, app: &App, idle: bool, ready: bool) -> Vec<Item> {
        let item = |label, shortcut, key, enabled| Item {
            label,
            shortcut,
            key,
            enabled,
        };
        let action = |label, shortcut, key| item(label, shortcut, KeyCode::Char(key), ready);
        match self.section {
            0 => vec![
                action("History", "H", 'h'),
                action("Search history", "/", '/'),
                action("My week", "W", 'w'),
                action("Reports", "V", 'v'),
                item("Activity", "G", KeyCode::Char('g'), idle),
                item("Team activity", "T", KeyCode::Char('t'), idle),
            ],
            1 => {
                let mut items = vec![
                    action("New timer", "N", 'n'),
                    action("Log past time", "B", 'b'),
                ];
                if app.panel == Panel::Timers {
                    if let Some(timer) = app.selected_timer() {
                        items.push(action("Stop timer", "S", 's'));
                        if timer.key.source == Source::Local {
                            items.push(action("Discard local timer", "D", 'd'));
                        }
                    }
                } else if app.selected_entry().is_some() {
                    items.extend([
                        item("Entry details", "Enter", KeyCode::Enter, ready),
                        action("Edit entry", "E", 'e'),
                        action("Delete entry", "D", 'd'),
                    ]);
                }
                items
            }
            _ => vec![
                action("Projects", "P", 'p'),
                item(
                    "Accounts & organizations",
                    "A",
                    KeyCode::Char('a'),
                    ready && !app.activity.loading && !app.team.loading,
                ),
                item("Appearance", "Y", KeyCode::Char('y'), true),
                item("Command actions", ":", KeyCode::Char(':'), idle),
                action("Sync now", "R", 'r'),
            ],
        }
    }

    pub fn key(&mut self, key: KeyEvent, app: &App, idle: bool, ready: bool) -> Option<KeyCode> {
        let items = self.items(app, idle, ready);
        let selected = self.rows.selected().unwrap_or(0).min(items.len() - 1);
        match key.code {
            KeyCode::Left | KeyCode::Right | KeyCode::Tab | KeyCode::BackTab => {
                let forward = matches!(key.code, KeyCode::Right | KeyCode::Tab);
                let step = if forward { 1 } else { SECTIONS.len() - 1 };
                self.section = (self.section + step) % SECTIONS.len();
                self.rows = ListState::default();
            }
            KeyCode::Up | KeyCode::Char('k') => self.rows.select(Some(selected.saturating_sub(1))),
            KeyCode::Down | KeyCode::Char('j') => {
                self.rows.select(Some((selected + 1).min(items.len() - 1)));
            }
            KeyCode::Enter if key.kind == KeyEventKind::Press && items[selected].enabled => {
                return Some(items[selected].key);
            }
            _ => {}
        }
        None
    }

    pub fn draw(&mut self, frame: &mut Frame, app: &App, idle: bool, ready: bool) {
        if frame.area().width < MIN_WIDTH || frame.area().height < MIN_HEIGHT {
            return;
        }
        let palette = app.theme.palette();
        let area = overlay(frame, panel(palette, "Menu", true), 47, 12);
        let area = shortcut_footer(
            palette,
            frame,
            area,
            &[
                ("←→", "Section"),
                ("↑↓", "Select"),
                ("Enter", "Open"),
                ("Esc", "Back"),
            ],
        );
        let [tabs, _, list] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
        ])
        .areas(area);
        let mut sections = Vec::new();
        for (index, section) in SECTIONS.iter().enumerate() {
            if index > 0 {
                sections.push(Span::raw("  "));
            }
            sections.push(Span::styled(
                format!(" {section} "),
                if index == self.section {
                    bold(palette.accent).bg(palette.highlight)
                } else {
                    Style::default().fg(palette.muted)
                },
            ));
        }
        frame.render_widget(Paragraph::new(Line::from(sections)), tabs);
        let items = self.items(app, idle, ready);
        let selected = self.rows.selected().unwrap_or(0).min(items.len() - 1);
        self.rows.select(Some(selected));
        let rows = items.into_iter().map(|item| {
            let padding =
                usize::from(list.width).saturating_sub(2 + item.label.len() + item.shortcut.len());
            ListItem::new(Line::from(vec![
                Span::styled(
                    item.label,
                    Style::default().fg(if item.enabled {
                        palette.text
                    } else {
                        palette.muted
                    }),
                ),
                Span::raw(" ".repeat(padding)),
                Span::styled(item.shortcut, Style::default().fg(palette.muted)),
            ]))
        });
        let list_widget = List::new(rows)
            .highlight_symbol("› ")
            .highlight_style(Style::default().bg(palette.highlight));
        frame.render_stateful_widget(list_widget, list, &mut self.rows);
    }
}
