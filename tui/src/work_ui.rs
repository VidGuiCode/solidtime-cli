use crate::{
    app::{display_text, App},
    backend::{Directory, Entry},
    theme::Palette,
    ui::{bold, duration, overlay, panel, shortcut_footer},
    work::{choice_name, picker_rows, tag_names, Field, Form, View, Week, Work},
};
use chrono::{Days, Local, NaiveDate};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
    Frame,
};

pub fn draw(frame: &mut Frame, app: &App, work: &Work, working_color: Color) -> Option<usize> {
    let palette = app.theme.palette();
    let view = work.view.as_ref()?;
    let area = frame.area();
    if area.width < crate::ui::MIN_WIDTH || area.height < crate::ui::MIN_HEIGHT {
        return None;
    }
    if let View::Extra(extra) = view {
        match extra.as_ref() {
            crate::extras::ExtraView::Commands(catalog) => crate::command_ui::draw(
                palette,
                frame,
                catalog,
                work.loading || work.saving,
                app.refreshing || app.activity.loading || app.team.loading,
            ),
            crate::extras::ExtraView::Report(report) => {
                crate::report_ui::draw(palette, frame, report, work.loading)
            }
            _ => crate::extra_ui::draw(palette, frame, &app.projects, work, extra),
        }
        return None;
    }
    if let View::Activity { selected, graph } = view {
        crate::activity_ui::draw_overlay(palette, frame, &app.activity, *selected, *graph);
        return None;
    }
    if let View::Team { scroll } = view {
        return Some(crate::team_ui::draw_overlay(
            frame,
            app,
            *scroll,
            working_color,
        ));
    }
    let (title, ideal_height) = match view {
        View::Extra(_) | View::Activity { .. } | View::Team { .. } => return None,
        View::Form(form) if form.picker.is_some() => ("Select a value", 19),
        View::Form(form) => (form.title(), form.fields().len() as u16 + 6),
        View::Details { .. } => ("Entry details", 16),
        View::Week { .. } => ("My week", 25),
    };
    let inner = overlay(frame, panel(palette, title, true), 84, ideal_height);
    match view {
        View::Extra(_) | View::Activity { .. } | View::Team { .. } => None,
        View::Form(form) => {
            if form.picker.is_some() {
                draw_picker(palette, frame, inner, form, work);
            } else {
                draw_form(palette, frame, inner, form, work);
            }
            None
        }
        View::Details { entry, scroll } => Some(draw_details(
            frame,
            inner,
            app,
            entry,
            work.directory.as_ref(),
            *scroll,
        )),
        View::Week {
            start,
            data,
            scroll,
            error,
        } => Some(draw_week(
            frame,
            inner,
            app,
            *start,
            data.as_ref(),
            *scroll,
            error.as_deref(),
        )),
    }
}

fn draw_form(palette: &Palette, frame: &mut Frame, area: Rect, form: &Form, work: &Work) {
    let area = shortcut_footer(
        palette,
        frame,
        area,
        &[("Tab", "Next"), ("Ctrl+S", "Save"), ("Esc", "Cancel")],
    );
    let [fields, status] =
        Layout::vertical([Constraint::Min(1), Constraint::Length(2)]).areas(area);
    let rows = form.fields();
    let visible = usize::from(fields.height);
    let offset = form.focused.saturating_sub(visible.saturating_sub(1));
    let directory = work.directory.as_ref();
    let form_rows = rows
        .iter()
        .enumerate()
        .skip(offset)
        .take(visible)
        .map(|(i, field)| {
            let selected = i == form.focused;
            let prefix = if selected { "› " } else { "  " };
            let label = format!("{prefix}{:<12}", field.label());
            let draft = &form.draft;
            let value = match field {
                Field::Description | Field::Start | Field::End => {
                    let value = match field {
                        Field::Description => &draft.description,
                        Field::Start => &draft.start,
                        _ => &draft.end,
                    };
                    if selected {
                        return Line::from(
                            [Span::styled(label, bold(palette.accent))]
                                .into_iter()
                                .chain(edit_line(
                                    palette,
                                    value,
                                    form.caret,
                                    fields.width.saturating_sub(14),
                                ))
                                .collect::<Vec<_>>(),
                        )
                        .style(Style::default().bg(palette.highlight));
                    }
                    value.clone()
                }
                Field::Project => choice_name(
                    directory.map(|d| d.projects.as_slice()),
                    draft.project.as_deref(),
                )
                .to_owned(),
                Field::Task => {
                    choice_name(directory.map(|d| d.tasks.as_slice()), draft.task.as_deref())
                        .to_owned()
                }
                Field::Tags => tag_names(directory, &draft.tags),
                Field::Billable => if draft.billable { "Yes" } else { "No" }.to_owned(),
                Field::Source => if draft.local { "Local" } else { "Server" }.to_owned(),
                Field::Submit => {
                    return Line::styled(
                        format!("  [ {} ]", form.submit_label()),
                        bold(palette.green),
                    )
                    .style(if selected {
                        Style::default().bg(palette.highlight)
                    } else {
                        Style::default()
                    });
                }
            };
            Line::from(vec![
                Span::styled(
                    label,
                    if selected {
                        bold(palette.accent)
                    } else {
                        Style::default().fg(palette.muted)
                    },
                ),
                Span::raw(value),
            ])
            .style(if selected {
                Style::default().bg(palette.highlight)
            } else {
                Style::default()
            })
        })
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(form_rows), fields);

    let current = rows[form.focused];
    let hint = match current {
        Field::Start | Field::End => "Local time · YYYY-MM-DD HH:MM",
        Field::Project | Field::Task | Field::Tags => "Enter opens the picker",
        Field::Source | Field::Billable => "Enter or Space changes the value",
        _ => "",
    };
    let (message, color) = if work.saving {
        ("Saving…", palette.amber)
    } else if work.loading {
        ("Loading project, task and tag choices…", palette.muted)
    } else if let Some(message) = form.error.as_deref().or(work.directory_error.as_deref()) {
        (message, palette.red)
    } else {
        (hint, palette.muted)
    };
    frame.render_widget(
        Paragraph::new(message)
            .style(Style::default().fg(color))
            .wrap(Wrap { trim: true }),
        status,
    );
}

pub(crate) fn edit_line<'a>(
    palette: &Palette,
    value: &'a str,
    caret: usize,
    width: u16,
) -> Vec<Span<'a>> {
    let cursor = value
        .char_indices()
        .nth(caret)
        .map_or(value.len(), |(idx, _)| idx);
    let mut before = &value[..cursor];
    let cursor_room = usize::from(width.saturating_sub(2));
    while Span::raw(before).width() > cursor_room {
        before = &before[before.chars().next().unwrap().len_utf8()..];
    }
    let tail = &value[cursor..];
    let marker_len = tail.chars().next().map_or(0, char::len_utf8);
    let marker = if marker_len > 0 {
        &tail[..marker_len]
    } else {
        " "
    };
    vec![
        Span::raw(before),
        Span::styled(
            marker,
            Style::default().fg(palette.highlight).bg(palette.text),
        ),
        Span::raw(&tail[marker_len..]),
    ]
}

fn draw_picker(palette: &Palette, frame: &mut Frame, area: Rect, form: &Form, work: &Work) {
    let Some(picker) = &form.picker else {
        return;
    };
    let action = if picker.field == Field::Tags {
        "Toggle"
    } else {
        "Select"
    };
    let area = shortcut_footer(
        palette,
        frame,
        area,
        &[("↑↓", "Move"), ("Enter", action), ("Esc", "Back")],
    );
    let [search, list] = Layout::vertical([Constraint::Length(2), Constraint::Min(1)]).areas(area);
    frame.render_widget(
        Paragraph::new(vec![
            Line::styled(picker.field.label(), bold(palette.accent)),
            Line::raw(format!("/ {}", picker.query)),
        ]),
        search,
    );
    let choices = picker_rows(work.directory.as_ref(), &form.draft, picker);
    let visible = usize::from(list.height);
    let offset = picker.selected.saturating_sub(visible.saturating_sub(1));
    let rows = choices
        .iter()
        .enumerate()
        .skip(offset)
        .take(visible)
        .map(|(i, (id, name))| {
            let prefix = if i == picker.selected { "›" } else { " " };
            let checked = if picker.field == Field::Tags {
                if id.as_ref().is_some_and(|id| form.draft.tags.contains(id)) {
                    "[x] "
                } else {
                    "[ ] "
                }
            } else {
                ""
            };
            Line::styled(
                format!("{prefix} {checked}{name}"),
                if i == picker.selected {
                    bold(palette.text).bg(palette.highlight)
                } else {
                    Style::default().fg(palette.text)
                },
            )
        })
        .collect::<Vec<_>>();
    if rows.is_empty() {
        frame.render_widget(Paragraph::new("No matching choices."), list);
    } else {
        frame.render_widget(Paragraph::new(rows), list);
    }
}

fn draw_details(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    entry: &Entry,
    directory: Option<&Directory>,
    scroll: u16,
) -> usize {
    let palette = app.theme.palette();
    let date = |date: chrono::DateTime<chrono::Utc>| {
        date.with_timezone(&Local)
            .format("%b %d, %Y %H:%M:%S")
            .to_string()
    };
    let project = entry
        .project_id
        .as_ref()
        .and_then(|id| app.projects.get(id))
        .map(String::as_str)
        .unwrap_or_else(|| {
            choice_name(
                directory.map(|d| d.projects.as_slice()),
                entry.project_id.as_deref(),
            )
        });
    let task = choice_name(
        directory.map(|d| d.tasks.as_slice()),
        entry.task_id.as_deref(),
    );
    let content = shortcut_footer(
        palette,
        frame,
        area,
        &[
            ("R", "Repeat"),
            ("E", "Edit"),
            ("D", "Delete"),
            ("↑↓", "Scroll"),
            ("Esc", "Back"),
        ],
    );
    let lines = vec![
        Line::styled(
            display_text(entry.description.as_deref().unwrap_or_default()),
            bold(palette.text),
        ),
        Line::default(),
        detail(palette, "Project", display_text(project)),
        detail(palette, "Task", display_text(task)),
        detail(palette, "Tags", tag_names(directory, &entry.tags)),
        detail(palette, "Start", date(entry.start)),
        detail(palette, "End", entry.end.map_or("Running".into(), date)),
        detail(palette, "Duration", duration(entry.duration())),
        detail(
            palette,
            "Billable",
            if entry.billable { "Yes" } else { "No" }.to_owned(),
        ),
    ];
    let paragraph = Paragraph::new(lines).wrap(Wrap { trim: false });
    let offset = usize::from(scroll).min(
        paragraph
            .line_count(content.width)
            .saturating_sub(usize::from(content.height)),
    );
    frame.render_widget(paragraph.scroll((offset as u16, 0)), content);
    offset
}

fn detail(palette: &Palette, label: &str, value: String) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("{label:<10}"), Style::default().fg(palette.muted)),
        Span::raw(value),
    ])
}

fn draw_week(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    start: NaiveDate,
    week: Option<&Week>,
    scroll: usize,
    error: Option<&str>,
) -> usize {
    let palette = app.theme.palette();
    let area = shortcut_footer(
        palette,
        frame,
        area,
        &[("←→", "Week"), ("↑↓", "Scroll"), ("Esc", "Back")],
    );
    let [head, view] = Layout::vertical([Constraint::Length(2), Constraint::Min(1)]).areas(area);
    let range = format!(
        "{} – {}",
        start.format("%b %d"),
        (start + Days::new(6)).format("%b %d, %Y")
    );
    let header = week.map_or_else(
        || range.clone(),
        |week| format!("{range}   ·   {} logged", duration(week.days.iter().sum())),
    );
    frame.render_widget(
        Paragraph::new(Line::styled(header, bold(palette.accent))).wrap(Wrap { trim: true }),
        head,
    );
    let mut lines = Vec::new();
    if let Some(week) = week {
        let max = week.days.iter().copied().max().unwrap_or_default().max(1);
        let bar_width = usize::from(view.width.saturating_sub(23).min(26));
        for (idx, seconds) in week.days.iter().copied().enumerate() {
            let day = start + Days::new(idx as u64);
            let bar_len = (seconds * bar_width as u64).div_ceil(max) as usize;
            lines.push(Line::from(vec![
                Span::styled(
                    format!("{}  ", day.format("%a %d")),
                    Style::default().fg(palette.muted),
                ),
                Span::raw(format!("{}  ", duration(seconds))),
                Span::styled("━".repeat(bar_len), bold(palette.accent)),
            ]));
        }
        lines.push(Line::default());
        lines.push(Line::styled("By project", bold(palette.text)));
        let mut projects: Vec<_> = week.projects.iter().collect();
        projects.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        if projects.is_empty() {
            lines.push(Line::raw("No completed entries this week."));
        }
        for (id, seconds) in projects {
            let name = id.as_ref().map_or("No project", |id| {
                app.projects
                    .get(id)
                    .map_or("Unnamed project", String::as_str)
            });
            lines.push(Line::raw(format!(
                "{}  {}",
                duration(*seconds),
                display_text(name)
            )));
        }
    } else if let Some(error) = error {
        lines.push(Line::styled(error, bold(palette.red)));
    } else {
        lines.push(Line::raw("Loading completed entries…"));
    }
    let paragraph = Paragraph::new(lines).wrap(Wrap { trim: false });
    let offset = scroll.min(
        paragraph
            .line_count(view.width)
            .saturating_sub(usize::from(view.height)),
    );
    frame.render_widget(paragraph.scroll((offset as u16, 0)), view);
    offset
}
