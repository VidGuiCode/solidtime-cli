use crate::{
    theme::{Appearance, Mode, Theme},
    ui::{bold, overlay, panel, shortcut_footer},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

pub struct ThemePicker {
    selected: Theme,
    query: String,
    pub error: Option<String>,
}

impl ThemePicker {
    pub fn new(appearance: Appearance) -> Self {
        Self {
            selected: appearance.active(),
            query: String::new(),
            error: None,
        }
    }

    fn matches(&self, theme: Theme) -> bool {
        theme.name().to_ascii_lowercase().contains(&self.query)
    }

    fn matching(&self) -> impl Iterator<Item = Theme> + '_ {
        self.selected
            .mode()
            .themes()
            .iter()
            .copied()
            .filter(|&theme| self.matches(theme))
    }

    pub fn selection(&self) -> Option<Theme> {
        self.matches(self.selected).then_some(self.selected)
    }

    pub fn key(&mut self, key: KeyEvent, appearance: Appearance) {
        match key.code {
            KeyCode::Tab | KeyCode::BackTab => {
                self.selected = appearance.theme(self.selected.mode().other());
                self.query.clear();
            }
            KeyCode::Up | KeyCode::Down | KeyCode::Left | KeyCode::Right => {
                let themes: Vec<_> = self.matching().collect();
                if let Some(index) = themes.iter().position(|&theme| theme == self.selected) {
                    let backwards = matches!(key.code, KeyCode::Up | KeyCode::Left);
                    let step = if backwards { themes.len() - 1 } else { 1 };
                    self.selected = themes[(index + step) % themes.len()];
                }
            }
            KeyCode::Backspace => {
                self.query.pop();
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.query.clear();
            }
            KeyCode::Char(ch)
                if ch.is_ascii_alphanumeric()
                    && self.query.len() < 16
                    && !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.query.push(ch.to_ascii_lowercase());
            }
            _ => return,
        }
        let first_match = self.matching().next();
        if let Some(theme) = first_match.filter(|_| self.selection().is_none()) {
            self.selected = theme;
        }
        self.error = None;
    }
}

pub fn draw(frame: &mut Frame, picker: &ThemePicker, active: Theme) {
    let area = frame.area();
    if area.width < crate::ui::MIN_WIDTH || area.height < crate::ui::MIN_HEIGHT {
        return;
    }
    let palette = picker.selected.palette();
    let inner = overlay(frame, panel(palette, "Settings · Appearance", true), 94, 13);
    let inner = shortcut_footer(
        palette,
        frame,
        inner,
        &[
            ("Tab", "Mode"),
            ("←→", "Browse"),
            ("Enter", "Apply"),
            ("Esc", "Cancel"),
        ],
    );
    let [modes, search, _, previews, error] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(u16::from(inner.height >= 8)),
        Constraint::Min(3),
        Constraint::Length(u16::from(picker.error.is_some())),
    ])
    .areas(inner);

    let mode = picker.selected.mode();
    let mode_tab = |label, tab| {
        if tab == mode {
            Span::styled(
                format!("[ {label} ]"),
                bold(palette.accent).bg(palette.highlight),
            )
        } else {
            Span::styled(format!("  {label}  "), Style::default().fg(palette.muted))
        }
    };
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("Mode  ", Style::default().fg(palette.muted)),
            mode_tab("Dark", Mode::Dark),
            Span::raw(" "),
            mode_tab("Light", Mode::Light),
        ])),
        modes,
    );

    let themes: Vec<_> = picker.matching().collect();
    let index = themes.iter().position(|&theme| theme == picker.selected);
    let filter = if picker.query.is_empty() {
        Span::styled("Type a name", Style::default().fg(palette.muted))
    } else {
        Span::styled(&picker.query, bold(palette.text))
    };
    let [input, position] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(5)]).areas(search);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("Filter  ", bold(palette.text)),
            filter,
        ])),
        input,
    );
    if let Some(index) = index {
        frame.render_widget(
            Paragraph::new(format!("{}/{}", index + 1, themes.len()))
                .right_aligned()
                .style(Style::default().fg(palette.muted)),
            position,
        );
        if previews.width >= 68 && themes.len() >= 3 {
            let [previous, center, next] = Layout::horizontal([
                Constraint::Ratio(1, 3),
                Constraint::Ratio(1, 3),
                Constraint::Ratio(1, 3),
            ])
            .spacing(1)
            .areas(previews);
            let before = themes[(index + themes.len() - 1) % themes.len()];
            let after = themes[(index + 1) % themes.len()];
            preview(frame, previous, before, active, "‹ ", false);
            preview(frame, center, picker.selected, active, "● ", true);
            preview(frame, next, after, active, "› ", false);
        } else {
            preview(frame, previews, picker.selected, active, "● ", true);
        }
    } else {
        frame.render_widget(
            Paragraph::new("No matching themes")
                .centered()
                .style(Style::default().fg(palette.muted)),
            previews,
        );
    }
    if let Some(message) = &picker.error {
        frame.render_widget(
            Paragraph::new(message.as_str()).style(bold(palette.red)),
            error,
        );
    }
}

fn preview(
    frame: &mut Frame,
    area: Rect,
    theme: Theme,
    active: Theme,
    prefix: &str,
    selected: bool,
) {
    let palette = theme.palette();
    let active_mark = if theme == active { " ✓" } else { "" };
    let title = format!("{prefix}{}{active_mark}", theme.name());
    let card = panel(palette, &title, selected);
    let content = card.inner(area);
    frame.render_widget(card, area);
    let timer = Line::from(vec![
        Span::styled(" 01:24:36 ", bold(palette.accent)),
        Span::styled("● Running ", Style::default().fg(palette.green)),
    ])
    .style(Style::default().bg(palette.highlight));
    let chart = Line::from(
        ["▂", "▄", "▃", "▆", "█"]
            .into_iter()
            .zip(palette.graph)
            .map(|(bar, color)| {
                Span::styled(bar, Style::default().fg(color).bg(palette.chart_track))
            })
            .chain([
                Span::raw("  "),
                Span::styled("■ ", bold(palette.accent)),
                Span::styled("■ ", bold(palette.green)),
                Span::styled("■ ", bold(palette.amber)),
                Span::styled("■", bold(palette.red)),
            ])
            .collect::<Vec<_>>(),
    );
    let lines = if content.height >= 4 {
        vec![Line::default(), timer, Line::default(), chart]
    } else {
        vec![timer, chart]
    };
    frame.render_widget(Paragraph::new(lines), content);
}
