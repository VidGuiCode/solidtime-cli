use crate::{
    app::display_text,
    backend::Choice,
    extras::{AccountView, ExtraView, FilterForm, History, Projects, StopAt, FILTER_FIELDS},
    theme::Palette,
    ui::{bold, duration, overlay, panel, project_label, project_marker, shortcut_footer},
    work::{Work, DATE_INPUT},
    work_ui::edit_line,
};
use chrono::Local;
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Cell, Paragraph, Row, Table, Wrap},
    Frame,
};
use std::collections::HashMap;

pub fn draw(
    palette: &Palette,
    frame: &mut Frame,
    projects_by_id: &HashMap<String, Choice>,
    work: &Work,
    view: &ExtraView,
) {
    let (title, width, height) = match view {
        ExtraView::Commands(_) | ExtraView::Report(_) => return,
        ExtraView::Removal(target) => (target.title(), 70, 12),
        ExtraView::History(history) if history.form.is_some() => ("History filters", 76, 15),
        ExtraView::History(_) => ("History", 118, 40),
        ExtraView::Account(_) => ("Account & organizations", 76, 23),
        ExtraView::Projects(projects) if projects.status_confirmation.is_some() => {
            let reopen = projects
                .status_confirmation
                .as_ref()
                .is_some_and(|task| task.is_done);
            (
                if reopen {
                    "Reopen task?"
                } else {
                    "Mark task done?"
                },
                76,
                12,
            )
        }
        ExtraView::Projects(projects) if projects.form.is_some() => (
            if projects
                .form
                .as_ref()
                .is_some_and(|form| form.original.is_some())
            {
                "Edit task"
            } else {
                "New task"
            },
            76,
            13,
        ),
        ExtraView::Projects(projects) if projects.detail.is_some() => ("Project & tasks", 100, 32),
        ExtraView::Projects(_) => ("Projects", 100, 32),
        ExtraView::StopAt(_) => ("Stop at a time", 69, 13),
    };
    let area = overlay(frame, panel(palette, title, true), width, height);
    match view {
        ExtraView::Commands(_) | ExtraView::Report(_) => {}
        ExtraView::Removal(target) => {
            let content = shortcut_footer(
                palette,
                frame,
                area,
                &[("Enter", "Confirm"), ("Esc", "Back")],
            );
            let message = if work.saving {
                "Working…"
            } else if let Some(error) = &target.error {
                error
            } else if target.local_timer {
                "This timer will be discarded without recording time."
            } else {
                "This entry will be permanently deleted."
            };
            frame.render_widget(
                Paragraph::new(vec![
                    Line::styled(display_text(&target.description), bold(palette.text)),
                    Line::raw(&target.id),
                    Line::default(),
                    Line::raw(message),
                ])
                .wrap(Wrap { trim: true })
                .style(Style::default().fg(palette.muted)),
                content,
            );
        }
        ExtraView::History(history) => match history.form.as_ref() {
            Some(form) => filters(palette, frame, area, form),
            None => history_screen(palette, frame, area, projects_by_id, history, work.loading),
        },
        ExtraView::Account(view) => account(palette, frame, area, view, work),
        ExtraView::Projects(view) if view.status_confirmation.is_some() => {
            task_status(palette, frame, area, view, work.saving)
        }
        ExtraView::Projects(view) => projects(palette, frame, area, view, work),
        ExtraView::StopAt(view) => stop_at(palette, frame, area, view, work.saving),
    }
}

fn history_screen(
    palette: &Palette,
    frame: &mut Frame,
    area: Rect,
    projects_by_id: &HashMap<String, Choice>,
    history: &History,
    loading: bool,
) {
    let active = FILTER_FIELDS
        .iter()
        .enumerate()
        .filter_map(|(idx, label)| {
            if history.filters.scope_label.is_some() && matches!(idx, 2 | 3) {
                return None;
            }
            let value = history.filters.value(idx);
            (!value.is_empty() && !(idx == FILTER_FIELDS.len() - 1 && value == "Any"))
                .then(|| format!("{label} {value}"))
        })
        .collect::<Vec<_>>();
    let criteria_label = if let Some(label) = &history.filters.scope_label {
        format!(
            "{} · All members  {}",
            display_text(label),
            active.join("  ·  ")
        )
    } else if active.is_empty() {
        "All dates and projects".to_owned()
    } else {
        active.join("  ·  ")
    };
    let hints: &[(&str, &str)] = if history.search.is_some() {
        &[("Enter", "Search"), ("Esc", "Cancel")]
    } else if area.width < 58 {
        &[
            ("/", "Search"),
            ("F", "Filters"),
            ("Enter", "Details"),
            ("Space", "Mark"),
            ("B/D", "Edit/Delete"),
            ("Esc", "Back"),
        ]
    } else {
        &[
            ("/", "Search"),
            ("F", "Filters"),
            ("Enter", "Details"),
            ("E", "Edit"),
            ("Space", "Mark"),
            ("B", "Edit marked"),
            ("D", "Delete"),
            ("X", "Reset"),
            ("Esc", "Back"),
        ]
    };
    let area = shortcut_footer(palette, frame, area, hints);
    let [search, criteria, list, status] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(if active.is_empty() || area.height < 10 {
            1
        } else {
            2
        }),
        Constraint::Min(2),
        Constraint::Length(1),
    ])
    .areas(area);
    let search_value = if let Some((value, caret)) = &history.search {
        Line::from(
            [Span::styled("/  ", bold(palette.accent))]
                .into_iter()
                .chain(edit_line(
                    palette,
                    value,
                    *caret,
                    search.width.saturating_sub(3),
                ))
                .collect::<Vec<_>>(),
        )
    } else {
        let value = if history.filters.search.is_empty() {
            "Search descriptions"
        } else {
            &history.filters.search
        };
        Line::from(vec![
            Span::styled("/  ", bold(palette.accent)),
            Span::raw(value),
        ])
    };
    frame.render_widget(Paragraph::new(search_value), search);

    frame.render_widget(
        Paragraph::new(criteria_label)
            .style(Style::default().fg(palette.muted))
            .wrap(Wrap { trim: true }),
        criteria,
    );

    let show_project = list.width >= 62;
    let visible = usize::from(list.height.saturating_sub(1));
    let offset = history.selection.saturating_sub(visible.saturating_sub(1));
    let rows = history
        .entries
        .iter()
        .enumerate()
        .skip(offset)
        .take(visible)
        .map(|(idx, entry)| {
            let date = entry.start.with_timezone(&Local);
            let marker = match (idx == history.selection, history.marked.contains(&entry.id)) {
                (true, true) => "◆",
                (true, false) => "›",
                (false, true) => "✓",
                _ => " ",
            };
            let date = date.format(if show_project { "%b %d %H:%M" } else { "%b %d" });
            let mut cells = vec![
                Cell::from(format!("{marker} {date}")).style(Style::default().fg(palette.muted)),
                Cell::from(display_text(
                    entry.description.as_deref().unwrap_or_default(),
                )),
            ];
            if show_project {
                let id = entry.project_id.as_deref();
                cells.push(Cell::from(project_label(
                    palette,
                    id,
                    id.and_then(|id| projects_by_id.get(id)),
                )));
            }
            cells.push(Cell::from(
                Line::raw(duration(entry.duration())).right_aligned(),
            ));
            Row::new(cells).style(selected(palette, idx == history.selection))
        });
    let mut widths = vec![
        Constraint::Length(if show_project { 14 } else { 8 }),
        Constraint::Min(8),
    ];
    let mut headers = vec!["  Start", "Description"];
    if show_project {
        widths.push(Constraint::Length((list.width / 4).min(25)));
        headers.push("Project");
    }
    widths.push(Constraint::Length(9));
    headers.push(" Duration");
    let table = Table::new(rows, widths).header(Row::new(headers).style(bold(palette.muted)));
    frame.render_widget(table, list);

    if loading {
        message(frame, status, "Loading history…", palette.muted);
    } else if let Some(error) = &history.error {
        message(frame, status, error, palette.red);
    } else if history.entries.is_empty() && history.search.is_some() {
        message(
            frame,
            status,
            "Enter a description to search.",
            palette.muted,
        );
    } else if history.entries.is_empty() && history.next.is_some() {
        message(
            frame,
            status,
            "No matches here. L Search older",
            palette.muted,
        );
    } else if history.entries.is_empty() {
        message(
            frame,
            status,
            "No matching completed entries.",
            palette.muted,
        );
    } else {
        let hint = if history.next.is_some() {
            " · L Load more"
        } else {
            ""
        };
        message(
            frame,
            status,
            &format!(
                "{} loaded{}{hint}",
                history.entries.len(),
                if history.marked.is_empty() {
                    String::new()
                } else {
                    format!(" · {} marked", history.marked.len())
                }
            ),
            palette.muted,
        );
    }
}

fn filters(palette: &Palette, frame: &mut Frame, area: Rect, form: &FilterForm) {
    let area = shortcut_footer(
        palette,
        frame,
        area,
        &[("Tab", "Next"), ("Enter", "Apply"), ("Esc", "Cancel")],
    );
    let [list, note] = Layout::vertical([Constraint::Min(1), Constraint::Length(2)]).areas(area);
    let visible = usize::from(list.height);
    let offset = form.field.saturating_sub(visible.saturating_sub(1));
    let lines = FILTER_FIELDS
        .iter()
        .enumerate()
        .skip(offset)
        .take(visible)
        .map(|(idx, label)| {
            let value = form.draft.value(idx);
            field(
                palette,
                label,
                value,
                (idx == form.field).then_some(form.caret),
                list.width,
                idx < 6,
            )
        })
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(lines), list);
    let hint = match form.field {
        0 | 1 => "YYYY-MM-DD · Local date",
        6 => "Space switches Any / Billable / Non-billable",
        _ => "Enter an exact name or ID",
    };
    message(
        frame,
        note,
        form.error.as_deref().unwrap_or(hint),
        if form.error.is_some() {
            palette.red
        } else {
            palette.muted
        },
    );
}

fn account(palette: &Palette, frame: &mut Frame, area: Rect, view: &AccountView, work: &Work) {
    let mut hints = vec![("Tab", "Switch list")];
    if view.data.as_ref().is_some_and(|data| !data.switch_blocked) {
        hints.push(("Enter", "Use"));
    }
    if view.managed_organization().is_some() {
        hints.push(("M", "Manage"));
    }
    hints.push(("Esc", "Back"));
    let area = shortcut_footer(palette, frame, area, &hints);
    let [head, list, note] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(1),
        Constraint::Length(2),
    ])
    .areas(area);
    let account_tab = if view.organization {
        palette.muted
    } else {
        palette.accent
    };
    let org_tab = if view.organization {
        palette.accent
    } else {
        palette.muted
    };
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(" Accounts ", bold(account_tab)),
            Span::raw("  "),
            Span::styled(" Organizations ", bold(org_tab)),
        ])),
        head,
    );
    if let Some(data) = &view.data {
        let items = if view.organization {
            data.organizations.as_ref().map(|orgs| {
                orgs.iter()
                    .map(|org| (org.name.as_str(), org.active))
                    .collect::<Vec<_>>()
            })
        } else {
            let current = data
                .current
                .account
                .as_ref()
                .map(|profile| profile.name.as_str());
            data.accounts.as_ref().map(|accounts| {
                accounts
                    .iter()
                    .map(|account| (account.name.as_str(), current == Some(&account.name)))
                    .collect::<Vec<_>>()
            })
        };
        match items {
            Ok(items) if items.is_empty() => message(
                frame,
                list,
                "No saved choices. Run solidtime login to add an account.",
                palette.muted,
            ),
            Ok(items) => {
                let visible = usize::from(list.height);
                let offset = view.selection.saturating_sub(visible.saturating_sub(1));
                let rows = items
                    .iter()
                    .enumerate()
                    .skip(offset)
                    .take(visible)
                    .map(|(idx, (name, active))| {
                        let mark = if *active { "●" } else { "○" };
                        let marker = if idx == view.selection { "›" } else { " " };
                        Line::styled(
                            format!(
                                "{marker} {mark}  {}{}",
                                display_text(name),
                                if *active { "  ·  Active" } else { "" }
                            ),
                            selected(palette, idx == view.selection),
                        )
                    })
                    .collect::<Vec<_>>();
                frame.render_widget(Paragraph::new(rows), list);
            }
            Err(error) => message(frame, list, error, palette.red),
        }
        if work.saving {
            message(frame, note, "Switching context…", palette.amber);
        } else if data.switch_blocked {
            message(
                frame,
                note,
                "Solidtime environment variables control this session.",
                palette.muted,
            );
        } else {
            message(
                frame,
                note,
                "Switching also changes the context used by the CLI.",
                palette.muted,
            );
        }
    } else {
        message(
            frame,
            list,
            "Loading accounts and organizations…",
            palette.muted,
        );
    }
}

fn task_status(palette: &Palette, frame: &mut Frame, area: Rect, view: &Projects, saving: bool) {
    let Some(task) = view.status_confirmation.as_ref() else {
        return;
    };
    let (transition, action) = if task.is_done {
        ("Done → Open", "Reopen")
    } else {
        ("Open → Done", "Mark done")
    };
    let area = shortcut_footer(
        palette,
        frame,
        area,
        &[("Enter", action), ("Esc", "Cancel")],
    );
    let [name, status, note] = Layout::vertical([
        Constraint::Min(2),
        Constraint::Length(1),
        Constraint::Length(2),
    ])
    .areas(area);
    message(frame, name, &display_text(&task.name), palette.text);
    message(frame, status, transition, palette.accent);
    if saving {
        message(frame, note, "Saving task status…", palette.amber);
    } else if let Some(error) = view.error.as_deref() {
        message(frame, note, error, palette.red);
    }
}

fn projects(palette: &Palette, frame: &mut Frame, area: Rect, view: &Projects, work: &Work) {
    let hints: &[(&str, &str)] = match (&view.form, &view.detail) {
        (Some(_), _) => &[("Tab", "Next"), ("Enter", "Save"), ("Esc", "Cancel")],
        (_, Some(detail)) if detail.project.is_archived => &[("R", "Refresh"), ("Esc", "Projects")],
        (_, Some(_)) => &[
            ("N", "New"),
            ("E", "Edit"),
            ("Space", "Change status"),
            ("M", "Manage"),
            ("Esc", "Back"),
        ],
        _ => &[
            ("↑↓", "Select"),
            ("Enter", "Open"),
            ("R", "Refresh"),
            ("M", "Manage"),
            ("Esc", "Back"),
        ],
    };
    let area = shortcut_footer(palette, frame, area, hints);
    let [heading, list, note] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(1),
        Constraint::Length(2),
    ])
    .areas(area);
    if let (Some(form), Some(detail)) = (&view.form, &view.detail) {
        message(
            frame,
            heading,
            &display_text(&detail.project.name),
            palette.accent,
        );
        frame.render_widget(
            Paragraph::new(vec![
                field(
                    palette,
                    "Name",
                    &form.name,
                    (form.field == 0).then_some(form.caret),
                    list.width,
                    true,
                ),
                field(
                    palette,
                    "Estimate",
                    &form.estimate,
                    (form.field == 1).then_some(form.caret),
                    list.width,
                    true,
                ),
            ]),
            list,
        );
    } else if let Some(detail) = &view.detail {
        let total = format!(
            "{} · {} tracked{}",
            display_text(&detail.project.name),
            duration(detail.project.spent_time),
            detail
                .project
                .estimated_time
                .map(|t| format!(" / {} estimated", duration(t)))
                .unwrap_or_default(),
        );
        message(frame, heading, &total, palette.accent);
        let visible = usize::from(list.height.saturating_sub(1));
        let offset = view
            .task_selection
            .saturating_sub(visible.saturating_sub(1));
        let wide = list.width >= 55;
        let rows = detail
            .tasks
            .iter()
            .enumerate()
            .skip(offset)
            .take(visible)
            .map(|(idx, task)| {
                let status = if task.is_done { "Done" } else { "Open" };
                let mut cells = vec![
                    Cell::from(format!(
                        "{} {}",
                        if idx == view.task_selection {
                            "›"
                        } else {
                            " "
                        },
                        display_text(&task.name)
                    )),
                    Cell::from(status).style(Style::default().fg(if task.is_done {
                        palette.green
                    } else {
                        palette.muted
                    })),
                ];
                if wide {
                    cells.push(Cell::from(duration(task.spent_time)));
                }
                cells.push(Cell::from(
                    task.estimated_time
                        .map(duration)
                        .unwrap_or_else(|| "—".to_owned()),
                ));
                Row::new(cells).style(selected(palette, idx == view.task_selection))
            });
        let mut widths = vec![Constraint::Min(8), Constraint::Length(5)];
        let mut titles = vec!["  Task", "State"];
        if wide {
            widths.push(Constraint::Length(10));
            titles.push("Tracked");
        }
        widths.push(Constraint::Length(10));
        titles.push("Estimate");
        frame.render_widget(
            Table::new(rows, widths).header(Row::new(titles).style(bold(palette.muted))),
            list,
        );
    } else {
        message(
            frame,
            heading,
            "Select a project to view its tasks",
            palette.muted,
        );
        let visible = usize::from(list.height.saturating_sub(1));
        let offset = view
            .project_selection
            .saturating_sub(visible.saturating_sub(1));
        let rows = view
            .list
            .iter()
            .enumerate()
            .skip(offset)
            .take(visible)
            .map(|(idx, project)| {
                Row::new([
                    Cell::from(Line::from(vec![
                        Span::raw(if idx == view.project_selection {
                            "› "
                        } else {
                            "  "
                        }),
                        project_marker(palette, project.color.as_deref()),
                        Span::raw(display_text(&project.name)),
                    ])),
                    Cell::from(if project.is_archived { "Archived" } else { "" })
                        .style(Style::default().fg(palette.muted)),
                    Cell::from(Line::raw(duration(project.spent_time)).right_aligned()),
                ])
                .style(selected(palette, idx == view.project_selection))
            });
        frame.render_widget(
            Table::new(
                rows,
                [
                    Constraint::Min(8),
                    Constraint::Length(8),
                    Constraint::Length(10),
                ],
            )
            .header(Row::new(["  Project", "Status", "   Tracked"]).style(bold(palette.muted))),
            list,
        );
    }
    let status = if work.saving {
        Some(("Saving task…", palette.amber))
    } else if work.loading {
        Some(("Loading…", palette.muted))
    } else if let Some(error) = view.error.as_deref() {
        Some((error, palette.red))
    } else if view.form.is_some() {
        Some((
            "Estimate examples: 90m, 1h30m, or 0 to reset",
            palette.muted,
        ))
    } else if view
        .detail
        .as_ref()
        .is_some_and(|detail| detail.tasks.is_empty())
    {
        Some(("No tasks in this project.", palette.muted))
    } else if view.detail.is_none() && view.list.is_empty() {
        Some(("No projects found.", palette.muted))
    } else {
        None
    };
    if let Some((text, color)) = status {
        message(frame, note, text, color);
    }
}

fn stop_at(palette: &Palette, frame: &mut Frame, area: Rect, view: &StopAt, saving: bool) {
    let area = shortcut_footer(
        palette,
        frame,
        area,
        &[("Enter", "Stop"), ("Esc", "Cancel")],
    );
    let [label, form, note] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(2),
        Constraint::Length(2),
    ])
    .areas(area);
    frame.render_widget(
        Paragraph::new(Line::styled(
            display_text(&view.timer.description),
            bold(palette.text),
        )),
        label,
    );
    let start = view
        .timer
        .start
        .with_timezone(&Local)
        .format(DATE_INPUT)
        .to_string();
    frame.render_widget(
        Paragraph::new(vec![
            field(palette, "Start", &start, None, form.width, false),
            field(
                palette,
                "End",
                &view.text,
                Some(view.caret),
                form.width,
                true,
            ),
        ]),
        form,
    );
    let (text, color) = if saving {
        ("Stopping timer…", palette.amber)
    } else if let Some(error) = view.error.as_deref() {
        (error, palette.red)
    } else {
        ("HH:MM today or YYYY-MM-DD HH:MM", palette.muted)
    };
    message(frame, note, text, color);
}

fn field<'a>(
    palette: &Palette,
    label: &str,
    value: &'a str,
    cursor: Option<usize>,
    width: u16,
    editable: bool,
) -> Line<'a> {
    let style = if cursor.is_some() {
        bold(palette.accent)
    } else {
        Style::default().fg(palette.muted)
    };
    let label = Span::styled(format!("{label:<12}"), style);
    let values = if let Some(caret) = cursor.filter(|_| editable) {
        edit_line(palette, value, caret, width.saturating_sub(12))
    } else {
        vec![Span::raw(value)]
    };
    Line::from([label].into_iter().chain(values).collect::<Vec<_>>())
        .style(selected(palette, cursor.is_some()))
}

fn selected(palette: &Palette, active: bool) -> Style {
    if active {
        Style::default().fg(palette.text).bg(palette.highlight)
    } else {
        Style::default()
    }
}

fn message(frame: &mut Frame, area: Rect, text: &str, color: ratatui::style::Color) {
    frame.render_widget(
        Paragraph::new(display_text(text))
            .style(Style::default().fg(color))
            .wrap(Wrap { trim: true }),
        area,
    );
}
