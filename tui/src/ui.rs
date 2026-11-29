use crate::{
    activity_ui,
    app::{display_text, App, Panel},
    backend::Source,
    dashboard::{Dashboard, DashboardLayout, Section},
    team_ui,
    theme::Palette,
};
use chrono::{Local, Utc};
use ratatui::{
    buffer::Buffer,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{
        Block, BorderType, Borders, Cell, Clear, Padding, Paragraph, Row, StatefulWidget, Table,
        Widget, Wrap,
    },
    Frame,
};
use std::time::Duration;

pub const MIN_WIDTH: u16 = 37;
pub const MIN_HEIGHT: u16 = 12;

pub fn draw(
    frame: &mut Frame,
    app: &mut App,
    dashboard: &mut Dashboard,
    working_color: Color,
    refresh_interval: Duration,
) {
    let palette = app.theme.palette();
    let area = frame.area();
    frame.buffer_mut().set_style(
        area,
        Style::default().fg(palette.text).bg(palette.background),
    );
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        frame.render_widget(
            Paragraph::new("Resize the terminal to continue").centered(),
            area,
        );
        return;
    }
    let layout = DashboardLayout::new(area, app);
    let viewport = layout.viewport;
    dashboard.scroll = dashboard.scroll.min(layout.max_scroll());

    let signal = if app.stopping {
        Span::styled("■  Stopping…", Style::default().fg(palette.amber))
    } else if app.refreshing {
        Span::styled("○  Loading…", Style::default().fg(palette.muted))
    } else if app.server_error.is_some() || app.recent.error.is_some() || app.local_error.is_some()
    {
        Span::styled("●  Sync issue", Style::default().fg(palette.amber))
    } else {
        Span::styled("●  Synced", Style::default().fg(palette.green))
    };
    let title_row = Rect::new(viewport.x, viewport.y - 1, viewport.width, 1);
    let [title, sync] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(17)]).areas(title_row);
    let mut heading = vec![Span::styled("Solidtime", bold(palette.text))];
    if let Some(account) = &app.context.account {
        heading.push(Span::styled(
            format!("  ·  {}", display_text(&account.name)),
            Style::default().fg(palette.muted),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(heading)), title);
    frame.render_widget(Paragraph::new(Line::from(signal).right_aligned()), sync);
    let buffer = frame.buffer_mut();
    dashboard.paint(buffer, &layout, Section::Timers, |buffer, area| {
        draw_timers(buffer, app, area);
    });
    for (section, graph) in [(Section::Days, false), (Section::Graph, true)] {
        dashboard.paint(buffer, &layout, section, |buffer, area| {
            activity_ui::draw_dashboard_card(buffer, area, app, graph);
        });
    }
    dashboard.paint(buffer, &layout, Section::Team, |buffer, area| {
        team_ui::draw_dashboard(buffer, area, app, working_color);
    });
    dashboard.paint(buffer, &layout, Section::Recent, |buffer, area| {
        if layout.full_recent_page {
            *app.recent.rows.offset_mut() = 0;
        }
        draw_recent(buffer, app, area);
    });
    let status = Rect::new(viewport.x, viewport.bottom(), viewport.width, 1);
    let keys = Rect::new(viewport.x, status.bottom(), viewport.width, 1);
    draw_status(
        frame,
        app,
        status,
        keys,
        refresh_interval,
        layout.max_scroll() > 0,
    );

    if app.confirmation.is_some() {
        draw_confirmation(frame, app);
    }
}

pub(crate) fn bold(color: Color) -> Style {
    Style::default().fg(color).add_modifier(Modifier::BOLD)
}

pub(crate) fn panel(palette: &Palette, title: &str, focused: bool) -> Block<'static> {
    let color = if focused {
        palette.accent
    } else {
        palette.muted
    };
    Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(if focused {
            palette.accent
        } else {
            palette.border
        }))
        .style(Style::default().fg(palette.text).bg(palette.surface))
        .title(Line::styled(format!(" {title} "), bold(color)))
        .padding(Padding::horizontal(1))
}

pub(crate) fn overlay(
    frame: &mut Frame,
    block: Block<'_>,
    max_width: u16,
    max_height: u16,
) -> Rect {
    let area = frame.area();
    let vertical_margin = if area.height >= 16 { 2 } else { 1 };
    let width = area.width.saturating_sub(4).min(max_width);
    let height = area
        .height
        .saturating_sub(vertical_margin * 2)
        .min(max_height);
    let outer = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    let content = block.inner(outer);
    frame.render_widget(Clear, outer);
    frame.render_widget(block, outer);
    content
}

pub(crate) fn shortcut_footer(
    palette: &Palette,
    frame: &mut Frame,
    area: Rect,
    hints: &[(&str, &str)],
) -> Rect {
    let mut lines = Vec::new();
    let mut spans = Vec::new();
    let mut width = 0;
    for (key, action) in hints {
        let key = Span::styled(*key, bold(palette.text));
        let label = Span::raw(if action.is_empty() {
            String::new()
        } else {
            format!(" {action}")
        });
        let next = key.width() + label.width();
        if !spans.is_empty() && width + 2 + next > usize::from(area.width) {
            lines.push(Line::from(std::mem::take(&mut spans)));
            width = 0;
        }
        if !spans.is_empty() {
            spans.push(Span::raw("  "));
            width += 2;
        }
        spans.extend([key, label]);
        width += next;
    }
    if !spans.is_empty() {
        lines.push(Line::from(spans));
    }
    let footer_height = lines.len().min(usize::from(area.height)) as u16;
    let [content, footer] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(footer_height)]).areas(area);
    frame.render_widget(
        Paragraph::new(lines).style(Style::default().fg(palette.muted)),
        footer,
    );
    content
}

fn table_header<'a>(palette: &Palette, cells: Vec<&'a str>) -> Row<'a> {
    Row::new(cells).style(bold(palette.muted))
}

fn selection_style(palette: &Palette, focused: bool) -> Style {
    if focused {
        bold(palette.text).bg(palette.highlight)
    } else {
        Style::default()
    }
}

fn draw_timers(buffer: &mut Buffer, app: &mut App, area: Rect) {
    let palette = app.theme.palette();
    let focused = app.panel == Panel::Timers;
    let title = format!("Running timers · {}", app.timers.len());
    let block = panel(palette, &title, focused);
    if app.timers.is_empty() {
        let message = if app.refreshing {
            "Loading timers…"
        } else if app.server_error.is_some() || app.local_error.is_some() {
            "Could not load all timers."
        } else {
            "No timers running."
        };
        Paragraph::new(message)
            .style(Style::default().fg(palette.muted))
            .block(block)
            .render(area, buffer);
        return;
    }

    let show_project = area.width >= 63;
    let now = Utc::now();
    let rows = app.timers.iter().map(|timer| {
        let is_local = timer.key.source == Source::Local;
        let failed = if is_local {
            app.local_error.is_some()
        } else {
            app.server_error.is_some()
        };
        let (source, color) = match (is_local, timer.stale, failed) {
            (_, _, true) => ("Outdated", palette.amber),
            (true, true, _) => ("Local !", palette.amber),
            (true, false, _) => ("Local", palette.accent),
            (false, _, _) => ("Server", palette.green),
        };
        let mut cells = vec![Cell::from(display_text(&timer.description))];
        if show_project {
            cells.push(project_cell(app, timer.project_id.as_deref()));
        }
        let elapsed = (now - timer.start).num_seconds().max(0) as u64;
        let separator = if elapsed.is_multiple_of(2) { ':' } else { ' ' };
        cells.extend([
            Cell::from(source).style(bold(color)),
            Cell::from(Line::raw(format_duration(elapsed, separator)).right_aligned())
                .style(bold(palette.text)),
        ]);
        Row::new(cells)
    });
    let mut widths = vec![Constraint::Min(10)];
    let mut headings = vec!["Description"];
    if show_project {
        widths.push(Constraint::Length((area.width / 4).min(26)));
        headings.push("Project");
    }
    widths.extend([Constraint::Length(8), Constraint::Length(10)]);
    headings.extend(["Source", "   Elapsed"]);
    let table = Table::new(rows, widths)
        .header(table_header(palette, headings))
        .block(block)
        .highlight_symbol(if focused { "› " } else { "  " })
        .row_highlight_style(selection_style(palette, focused));
    StatefulWidget::render(table, area, buffer, &mut app.timer_rows);
}

fn draw_recent(buffer: &mut Buffer, app: &mut App, area: Rect) {
    let palette = app.theme.palette();
    let focused = app.panel == Panel::Recent;
    let page = app.recent.page();
    let nav_style = bold(palette.accent);
    let mut page_label = vec![
        Span::raw(" "),
        if page > 0 {
            Span::styled("← ", nav_style)
        } else {
            Span::raw("  ")
        },
        Span::styled(
            format!("Page {}", page + 1),
            Style::default().fg(palette.muted),
        ),
        if app.recent.has_older() {
            Span::styled(" →", nav_style)
        } else {
            Span::raw("  ")
        },
    ];
    if area.width >= 54 {
        page_label.extend([Span::styled("  /", nav_style), Span::raw(" Search")]);
    }
    page_label.push(Span::raw(" "));
    let block =
        panel(palette, "Recent entries", focused).title(Line::from(page_label).right_aligned());
    if app.recent.entries.is_empty() {
        let message = if app.refreshing {
            "Loading entries…"
        } else if app.recent.error.is_some() {
            "Could not load entries."
        } else {
            "No completed entries."
        };
        Paragraph::new(message)
            .style(Style::default().fg(palette.muted))
            .block(block)
            .render(area, buffer);
        return;
    }

    let wide = area.width >= 63;
    let rows = app.recent.entries.iter().enumerate().map(|(idx, entry)| {
        let format = if wide { "%b %d %H:%M" } else { "%b %d" };
        let mut cells = vec![
            Cell::from(entry.start.with_timezone(&Local).format(format).to_string())
                .style(Style::default().fg(palette.muted)),
            Cell::from(display_text(
                entry.description.as_deref().unwrap_or_default(),
            )),
        ];
        if wide {
            cells.push(project_cell(app, entry.project_id.as_deref()));
        }
        cells.push(
            Cell::from(Line::raw(duration(entry.duration())).right_aligned())
                .style(bold(palette.text)),
        );
        let row = Row::new(cells);
        if idx % 2 == 0 {
            row
        } else {
            row.style(Style::default().bg(palette.alternate_row))
        }
    });
    let mut widths = vec![
        Constraint::Length(if wide { 12 } else { 6 }),
        Constraint::Min(10),
    ];
    let mut headings = vec!["Start", "Description"];
    if wide {
        widths.push(Constraint::Length((area.width / 4).min(26)));
        headings.push("Project");
    }
    widths.push(Constraint::Length(10));
    headings.push("  Duration");
    let table = Table::new(rows, widths)
        .header(table_header(palette, headings))
        .block(block)
        .highlight_symbol(if focused { "› " } else { "  " })
        .row_highlight_style(selection_style(palette, focused));
    StatefulWidget::render(table, area, buffer, &mut app.recent.rows);
}

fn project_cell(app: &App, id: Option<&str>) -> Cell<'static> {
    let palette = app.theme.palette();
    match id {
        Some(id) => Cell::from(
            app.projects
                .get(id)
                .map_or_else(|| "Unnamed project".to_owned(), |name| display_text(name)),
        )
        .style(Style::default().fg(palette.accent)),
        None => Cell::from("—").style(Style::default().fg(palette.muted)),
    }
}

pub(crate) fn duration(seconds: u64) -> String {
    format_duration(seconds, ':')
}

fn format_duration(seconds: u64, separator: char) -> String {
    format!(
        "{:02}{separator}{:02}{separator}{:02}",
        seconds / 3600,
        (seconds / 60) % 60,
        seconds % 60
    )
}

fn draw_status(
    frame: &mut Frame,
    app: &App,
    status: Rect,
    keys: Rect,
    refresh_interval: Duration,
    scrollable: bool,
) {
    let palette = app.theme.palette();
    let error = app
        .server_error
        .as_ref()
        .or(app.recent.error.as_ref())
        .or(app.local_error.as_ref());
    if let Some((message, failed)) = &app.notice {
        frame.render_widget(
            Paragraph::new(display_text(message)).style(Style::default().fg(if *failed {
                palette.red
            } else {
                palette.green
            })),
            status,
        );
    } else if let Some(error) = error {
        frame.render_widget(
            Paragraph::new(display_text(error)).style(Style::default().fg(palette.amber)),
            status,
        );
    } else if app.last_sync.is_some() {
        frame.render_widget(
            Paragraph::new(format!(
                "Auto-refresh every {}s",
                refresh_interval.as_secs()
            ))
            .style(Style::default().fg(palette.muted)),
            status,
        );
    }

    let show_stop = app.panel == Panel::Timers && app.selected_timer().is_some() && !app.stopping;
    if scrollable && keys.width < 77 {
        let compact = keys.width < 54;
        let mut hints = vec![
            ("Pg↑↓", if compact { "" } else { "Scroll" }),
            ("Tab", ""),
            ("Y", "Settings"),
            (":", if compact { "" } else { "Actions" }),
        ];
        if app.panel == Panel::Recent {
            hints.extend([
                ("←→", if compact { "" } else { "Pages" }),
                ("/", if compact { "Find" } else { "Search" }),
            ]);
        } else {
            hints.extend([
                ("G", if compact { "" } else { "Activity" }),
                ("T", if compact { "" } else { "Team" }),
            ]);
            if show_stop {
                hints.push(("S", ""));
            }
        }
        hints.push(("Q", ""));
        shortcut_footer(palette, frame, keys, &hints);
        return;
    }
    if keys.width < 54 && app.panel == Panel::Recent {
        shortcut_footer(
            palette,
            frame,
            keys,
            &[
                ("↑↓", ""),
                ("Tab", ""),
                ("←→", "Pages"),
                ("/", "Search"),
                ("Y", "Settings"),
                (":", "Actions"),
                ("R", ""),
                ("Q", ""),
            ],
        );
        return;
    }
    if keys.width < 65 {
        let mut hints = vec![
            Span::styled("↑↓ Tab ", bold(palette.text)),
            Span::styled("G", bold(palette.text)),
            Span::raw(" Activity  "),
            Span::styled("T", bold(palette.text)),
            Span::raw(" Team  "),
            Span::styled("Y", bold(palette.text)),
            Span::raw(if keys.width >= 43 {
                " Settings  "
            } else {
                "  "
            }),
        ];
        if show_stop {
            hints.push(Span::styled("S  ", bold(palette.red)));
        }
        hints.push(Span::styled(":  R  Q", bold(palette.text)));
        frame.render_widget(
            Paragraph::new(Line::from(hints)).style(Style::default().fg(palette.muted)),
            keys,
        );
        return;
    }
    let mut hints = vec![
        Span::styled("↑↓", bold(palette.text)),
        Span::raw(" Move "),
        Span::styled("Tab", bold(palette.text)),
        Span::raw(" Pane "),
    ];
    if scrollable {
        hints.extend([
            Span::styled("Pg↑↓", bold(palette.text)),
            Span::raw(" Scroll "),
        ]);
    }
    if show_stop {
        hints.extend([Span::styled("S", bold(palette.red)), Span::raw(" Stop ")]);
    }
    if app.panel == Panel::Recent
        || app
            .selected_timer()
            .is_some_and(|timer| timer.key.source == Source::Local)
    {
        hints.extend([
            Span::styled("D", bold(palette.text)),
            Span::raw(if app.panel == Panel::Recent {
                " Delete "
            } else {
                " Discard "
            }),
        ]);
    }
    hints.extend([
        Span::styled("R", bold(palette.text)),
        Span::raw(" Sync "),
        Span::styled("Q", bold(palette.text)),
        Span::raw(" Quit "),
        Span::styled("G", bold(palette.text)),
        Span::raw(" Activity"),
        Span::styled("  T", bold(palette.text)),
        Span::raw(" Team"),
        Span::styled("  Y", bold(palette.text)),
        Span::raw(" Settings"),
        Span::styled("  :", bold(palette.text)),
        Span::raw(" Actions"),
        Span::styled("  V", bold(palette.text)),
        Span::raw(" Report"),
    ]);
    let hint_width = keys.width - if scrollable { 12 } else { 0 };
    if hint_width >= 83 {
        hints.extend([
            Span::styled("  N", bold(palette.text)),
            Span::raw(" New "),
            Span::styled("B", bold(palette.text)),
            Span::raw(" Log "),
            Span::styled("W", bold(palette.text)),
            Span::raw(" Week"),
        ]);
    }
    if hint_width >= 121 {
        hints.extend([
            Span::styled("  H", bold(palette.text)),
            Span::raw(" History "),
            Span::styled("A", bold(palette.text)),
            Span::raw(" Account "),
            Span::styled("P", bold(palette.text)),
            Span::raw(" Projects"),
        ]);
    }
    if hint_width >= 137 && app.panel == Panel::Recent {
        hints.extend([
            Span::styled("  Enter", bold(palette.text)),
            Span::raw(" Details "),
            Span::styled("E", bold(palette.text)),
            Span::raw(" Edit"),
        ]);
    }
    frame.render_widget(
        Paragraph::new(Line::from(hints)).style(Style::default().fg(palette.muted)),
        keys,
    );
}

fn draw_confirmation(frame: &mut Frame, app: &App) {
    let palette = app.theme.palette();
    let Some(timer) = app.confirmation.as_ref() else {
        return;
    };
    let elapsed = duration((Utc::now() - timer.start).num_seconds().max(0) as u64);
    let source = match timer.key.source {
        Source::Server => "Server timer".to_owned(),
        Source::Local => timer.label.as_ref().map_or_else(
            || "Local timer".to_owned(),
            |label| format!("Local timer · {}", display_text(label)),
        ),
    };
    let identity = format!("{source} · {elapsed}");
    let message = if timer.stale {
        "This timer has been running for a long time. Stop and log it now?"
    } else {
        "Stop and log this timer now?"
    };
    let description = Paragraph::new(display_text(&timer.description)).style(bold(palette.text));
    let block = panel(palette, "Stop timer", true).border_style(Style::default().fg(palette.red));
    let content = overlay(frame, block, 64, 10);
    let content = shortcut_footer(
        palette,
        frame,
        content,
        &[("Enter", "Stop"), ("E", "End time"), ("Esc", "Cancel")],
    );
    let [name, detail, question] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(2),
    ])
    .areas(content);
    frame.render_widget(description, name);
    frame.render_widget(
        Paragraph::new(identity).style(Style::default().fg(palette.muted)),
        detail,
    );
    frame.render_widget(
        Paragraph::new(Text::from(vec![Line::default(), Line::from(message)]))
            .wrap(Wrap { trim: true }),
        question,
    );
}
