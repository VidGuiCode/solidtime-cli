use crate::{
    app::display_text,
    commands::{Catalog, Form, Lookup, Scope},
    theme::Palette,
    ui::{bold, duration, overlay, panel, shortcut_footer},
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
    if let Some(lookup) = catalog.form.as_ref().and_then(|form| form.lookup.as_ref()) {
        draw_lookup(palette, frame, lookup, working);
        return;
    }
    let name = catalog.form.as_ref().map(|form| {
        catalog
            .shortcut(&form.spec)
            .map_or_else(|| form.spec.path.join(" "), |item| item.label.to_owned())
    });
    let title = match (&catalog.outcome, &name) {
        (Some(outcome), Some(name)) if outcome.failed => format!("Action failed · {name}"),
        (Some(_), Some(name)) => format!("Result · {name}"),
        (None, Some(name)) => name.clone(),
        _ => catalog
            .scope
            .as_ref()
            .map_or_else(|| "Actions".into(), |scope| display_text(&scope.title)),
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
        if let Some(scope) = catalog
            .scope
            .as_ref()
            .filter(|scope| form.confirming && !scope.entries.is_empty())
        {
            draw_batch_review(palette, frame, area, form, scope, working || syncing);
        } else {
            let context = catalog
                .scope
                .as_ref()
                .filter(|scope| scope.entries.is_empty())
                .map(|scope| {
                    catalog
                        .shortcut(&form.spec)
                        .and_then(|item| item.target.as_deref())
                        .unwrap_or(&scope.title)
                });
            draw_form(palette, frame, area, form, working, syncing, context);
        }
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
            let name = catalog
                .shortcut(spec)
                .map_or_else(|| spec.path.join(" "), |item| item.label.to_owned());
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
    context: Option<&str>,
) {
    let hints: &[(&str, &str)] = if syncing || working {
        &[("Tab", "Next field"), ("Esc", "Back")]
    } else if form.confirming {
        &[("Enter", "Confirm"), ("Esc", "Back")]
    } else if form.lookup_target().is_some() {
        &[
            ("Tab", "Next field"),
            ("F2", "Choose by name"),
            ("Enter", "Run"),
            ("Esc", "Back"),
        ]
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

    let mut heading = vec![Line::styled(
        if form.confirming {
            "Run this action and apply changes?"
        } else {
            &form.spec.description
        },
        Style::default().fg(if form.confirming {
            palette.red
        } else {
            palette.muted
        }),
    )];
    if let Some(context) = context {
        heading.push(Line::styled(display_text(context), bold(palette.accent)));
    }
    frame.render_widget(Paragraph::new(heading).wrap(Wrap { trim: true }), intro);
    let visible = usize::from(rows.height);
    let focus = form
        .visible_fields()
        .position(|index| index == form.focused)
        .unwrap_or(0);
    let first = focus.saturating_sub(visible.saturating_sub(1));
    let label_width = (rows.width / 2).min(40);
    let lines: Vec<_> = form
        .visible_fields()
        .skip(first)
        .take(visible)
        .map(|index| {
            let field = &form.spec.fields[index];
            let value = &form.values[index];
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
            } else if let Some(label) = &form.labels[index] {
                parts.push(Span::raw(display_text(label)));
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
    } else if let Some(field) = form
        .visible_fields()
        .find(|index| *index == form.focused)
        .map(|i| &form.spec.fields[i])
    {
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

fn draw_batch_review(
    palette: &Palette,
    frame: &mut Frame,
    area: Rect,
    form: &Form,
    scope: &Scope,
    busy: bool,
) {
    let hints: &[(&str, &str)] = if busy {
        &[("Esc", "Back")]
    } else {
        &[("↑↓", "Scroll"), ("Enter", "Confirm"), ("Esc", "Back")]
    };
    let area = shortcut_footer(palette, frame, area, hints);
    let [summary, list] = Layout::vertical([Constraint::Length(4), Constraint::Min(1)]).areas(area);
    let total: u64 = scope.entries.iter().map(|entry| entry.duration()).sum();
    let changes: Vec<_> = form
        .visible_fields()
        .filter_map(|i| {
            let field = &form.spec.fields[i];
            let value = &form.values[i];
            if value.is_empty() || matches!(field.name.as_str(), "--json" | "--compact") {
                return None;
            }
            Some(if field.toggle() {
                display_text(field.name.trim_start_matches("--"))
            } else {
                format!(
                    "{} · {}",
                    field.name.trim_start_matches("--"),
                    display_text(form.labels[i].as_deref().unwrap_or(value))
                )
            })
        })
        .collect();
    let state = if busy {
        "Working…"
    } else if scope.shortcuts[0].path.ends_with(&["bulk-delete"]) {
        "Permanently delete the selected entries?"
    } else {
        "Apply these changes to the selected entries?"
    };
    frame.render_widget(
        Paragraph::new(vec![
            Line::styled(state, bold(palette.accent)),
            Line::raw(format!(
                "{} selected · {} total",
                scope.entries.len(),
                duration(total)
            )),
            Line::raw(changes.join("  /  ")),
        ])
        .wrap(Wrap { trim: true }),
        summary,
    );

    let visible = usize::from(list.height);
    let first = form
        .review_scroll
        .min(scope.entries.len().saturating_sub(visible));
    let entries: Vec<_> = scope
        .entries
        .iter()
        .skip(first)
        .take(visible)
        .map(|entry| {
            let description = entry.description.as_deref().unwrap_or_default();
            Line::from(vec![
                Span::styled(
                    format!("{:>10}  ", duration(entry.duration())),
                    Style::default().fg(palette.muted),
                ),
                Span::raw(if description.trim().is_empty() {
                    "(no description)".into()
                } else {
                    display_text(description)
                }),
            ])
        })
        .collect();
    frame.render_widget(Paragraph::new(entries), list);
}

fn draw_lookup(palette: &Palette, frame: &mut Frame, lookup: &Lookup, loading: bool) {
    let area = overlay(
        frame,
        panel(palette, &format!("Choose {}", lookup.target.title()), true),
        76,
        24,
    );
    let hints: &[(&str, &str)] = if lookup.multiple {
        &[
            ("↑↓", "Select"),
            ("Tab", "Mark"),
            ("Enter", "Use selection"),
            ("Esc", "Back"),
        ]
    } else {
        &[("↑↓", "Select"), ("Enter", "Choose"), ("Esc", "Back")]
    };
    let area = shortcut_footer(palette, frame, area, hints);
    let [search, list, status] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(1),
        Constraint::Length(u16::from(lookup.multiple)),
    ])
    .areas(area);
    if lookup.multiple && !loading && lookup.error.is_none() {
        let mut note = format!("{} marked", lookup.checked.len());
        if !lookup.unresolved.is_empty() {
            note.push_str(&format!(" · {} typed values kept", lookup.unresolved.len()));
        }
        frame.render_widget(
            Paragraph::new(note).style(Style::default().fg(palette.muted)),
            status,
        );
    }
    frame.render_widget(
        Paragraph::new(Line::from(
            [Span::styled("Find  ", bold(palette.accent))]
                .into_iter()
                .chain(edit_line(
                    palette,
                    &lookup.query,
                    lookup.caret,
                    search.width.saturating_sub(6),
                ))
                .collect::<Vec<_>>(),
        )),
        search,
    );
    let choices = lookup.filtered();
    if loading || lookup.error.is_some() || choices.is_empty() {
        let message = if loading {
            "Loading choices…"
        } else {
            lookup.error.as_deref().unwrap_or("No matching choices.")
        };
        frame.render_widget(Paragraph::new(message).wrap(Wrap { trim: true }), list);
        return;
    }

    let visible = usize::from(list.height);
    let first = lookup.selection.saturating_sub(visible.saturating_sub(1));
    let lines: Vec<_> = choices
        .iter()
        .enumerate()
        .skip(first)
        .take(visible)
        .map(|(index, choice)| {
            let focused = index == lookup.selection;
            let marked = lookup.checked.contains(&choice.id);
            let marker = match (focused, marked) {
                (true, true) => "◆",
                (true, false) => "›",
                (false, true) => "✓",
                _ => " ",
            };
            let mut label = format!("{marker} {}", display_text(&choice.name));
            if choices
                .iter()
                .filter(|other| other.name.eq_ignore_ascii_case(&choice.name))
                .count()
                > 1
            {
                label.push_str(&format!(
                    " · {}",
                    choice
                        .id
                        .chars()
                        .rev()
                        .take(8)
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .collect::<String>()
                ));
            }
            Line::styled(
                label,
                if focused {
                    bold(palette.accent).bg(palette.highlight)
                } else {
                    Style::default().fg(palette.text)
                },
            )
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), list);
}
