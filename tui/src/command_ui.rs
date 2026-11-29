use crate::{
    commands::{Catalog, Form},
    theme::Palette,
    ui::{bold, overlay, panel, shortcut_footer},
    work_ui::edit_line,
};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
    Frame,
};

pub fn draw(palette: &Palette, frame: &mut Frame, catalog: &Catalog, working: bool, syncing: bool) {
    let name = catalog.form.as_ref().map(|form| form.spec.path.join(" "));
    let title = match (&catalog.outcome, &name) {
        (Some(outcome), Some(name)) if outcome.failed => format!("Action failed · {name}"),
        (Some(_), Some(name)) => format!("Result · {name}"),
        (None, Some(name)) => name.clone(),
        _ => "Actions".into(),
    };
    let area = overlay(frame, panel(palette, &title, true), 108, 34);

    if let Some(outcome) = &catalog.outcome {
        let area = shortcut_footer(
            palette,
            frame,
            area,
            &[("↑↓ ←→", "Scroll"), ("Esc", "Back")],
        );
        let text = if outcome.text.is_empty() {
            "Done."
        } else {
            &outcome.text
        };
        let lines = text
            .lines()
            .count()
            .saturating_sub(1)
            .min(usize::from(u16::MAX)) as u16;
        let columns = text
            .lines()
            .map(|line| line.chars().count())
            .max()
            .unwrap_or(0)
            .saturating_sub(1)
            .min(usize::from(u16::MAX)) as u16;
        frame.render_widget(
            Paragraph::new(text)
                .scroll((outcome.scroll.min(lines), outcome.column.min(columns)))
                .style(Style::default().fg(if outcome.failed {
                    palette.red
                } else {
                    palette.text
                })),
            area,
        );
    } else if let Some(form) = &catalog.form {
        draw_form(palette, frame, area, form, working, syncing);
    } else {
        draw_list(palette, frame, area, catalog, working);
    }
}

fn draw_list(palette: &Palette, frame: &mut Frame, area: Rect, catalog: &Catalog, loading: bool) {
    let area = shortcut_footer(
        palette,
        frame,
        area,
        &[("↑↓", "Select"), ("Enter", "Open"), ("Esc", "Back")],
    );
    let [search, rows] = Layout::vertical([Constraint::Length(2), Constraint::Min(1)]).areas(area);
    frame.render_widget(
        Paragraph::new(Line::from(
            [Span::styled("Find  ", bold(palette.accent))]
                .into_iter()
                .chain(edit_line(
                    palette,
                    &catalog.query,
                    catalog.caret,
                    search.width.saturating_sub(6),
                ))
                .collect::<Vec<_>>(),
        )),
        search,
    );
    let commands = catalog.filtered();
    if loading || catalog.error.is_some() || commands.is_empty() {
        let message = if loading {
            "Loading actions…"
        } else {
            catalog.error.as_deref().unwrap_or("No matching actions.")
        };
        frame.render_widget(Paragraph::new(message).wrap(Wrap { trim: true }), rows);
        return;
    }

    let visible = usize::from(rows.height);
    let first = catalog.selection.saturating_sub(visible.saturating_sub(1));
    let lines: Vec<_> = commands
        .iter()
        .enumerate()
        .skip(first)
        .take(visible)
        .map(|(index, spec)| {
            let focused = index == catalog.selection;
            let name = spec.path.join(" ");
            let mut parts = vec![Span::styled(
                format!("{} {name}", if focused { "›" } else { " " }),
                bold(if focused {
                    palette.accent
                } else {
                    palette.text
                }),
            )];
            if rows.width >= 65 {
                parts.push(Span::styled(
                    format!("  {}", spec.description),
                    Style::default().fg(palette.muted),
                ));
            }
            Line::from(parts).style(if focused {
                Style::default().bg(palette.highlight)
            } else {
                Style::default()
            })
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), rows);
}

fn draw_form(
    palette: &Palette,
    frame: &mut Frame,
    area: Rect,
    form: &Form,
    working: bool,
    syncing: bool,
) {
    let hints: &[(&str, &str)] = if syncing || working {
        &[("Tab", "Next field"), ("Esc", "Back")]
    } else if form.confirming {
        &[("Enter", "Confirm"), ("Esc", "Back")]
    } else {
        &[
            ("Tab", "Next field"),
            ("Space", "Toggle"),
            ("Enter", "Run"),
            ("Esc", "Back"),
        ]
    };
    let area = shortcut_footer(palette, frame, area, hints);
    let [intro, rows, status] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(1),
        Constraint::Length(2),
    ])
    .areas(area);

    frame.render_widget(
        Paragraph::new(if form.confirming {
            "Run this action and apply changes?"
        } else {
            &form.spec.description
        })
        .wrap(Wrap { trim: true })
        .style(Style::default().fg(if form.confirming {
            palette.red
        } else {
            palette.muted
        })),
        intro,
    );
    let visible = usize::from(rows.height);
    let first = form.focused.saturating_sub(visible.saturating_sub(1));
    let label_width = (rows.width / 2).min(40);
    let lines: Vec<_> = form
        .spec
        .fields
        .iter()
        .zip(&form.values)
        .enumerate()
        .skip(first)
        .take(visible)
        .map(|(index, (field, value))| {
            let focused = index == form.focused && !form.confirming;
            let marker = if field.required { "*" } else { "" };
            let name = format!("{}{marker}", field.name.trim_start_matches("--"));
            let name = name
                .chars()
                .take(usize::from(label_width.saturating_sub(1)))
                .collect::<String>();
            let label = format!("{:<width$}", name, width = usize::from(label_width));
            let mut parts = vec![Span::styled(
                label,
                bold(if focused {
                    palette.accent
                } else {
                    palette.muted
                }),
            )];
            if field.secret {
                parts.push(Span::raw("•".repeat(value.chars().count())));
            } else if field.toggle() {
                parts.push(Span::raw(if value.is_empty() { "[ ]" } else { "[✓]" }));
            } else if focused {
                parts.extend(edit_line(
                    palette,
                    value,
                    form.caret,
                    rows.width.saturating_sub(label_width),
                ));
            } else {
                parts.push(Span::raw(value));
            }
            Line::from(parts).style(if focused {
                Style::default().bg(palette.highlight)
            } else {
                Style::default()
            })
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), rows);

    let note = if working {
        String::from("Running…")
    } else if syncing {
        String::from("Waiting for dashboard sync…")
    } else if let Some(error) = &form.error {
        error.clone()
    } else if let Some(field) = form.spec.fields.get(form.focused) {
        if field.multiple {
            format!("{} · Use commas or a JSON array.", field.help)
        } else {
            field.help.clone()
        }
    } else {
        String::new()
    };
    frame.render_widget(
        Paragraph::new(note)
            .wrap(Wrap { trim: true })
            .style(Style::default().fg(if form.error.is_some() {
                palette.red
            } else {
                palette.muted
            })),
        status,
    );
}
