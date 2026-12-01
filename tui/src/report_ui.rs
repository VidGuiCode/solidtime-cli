use crate::{
    app::display_text,
    reports::{Group, Report},
    theme::Palette,
    ui::{bold, duration, overlay, panel, shortcut_footer},
    work_ui::edit_line,
};
use ratatui::{
    layout::{Constraint, Layout},
    style::Style,
    text::{Line, Span},
    widgets::{Cell, Paragraph, Row, Table, Wrap},
    Frame,
};

pub fn draw(palette: &Palette, frame: &mut Frame, report: &Report, loading: bool) {
    let area = overlay(frame, panel(palette, "Reports", true), 104, 31);
    if let Some(dates) = &report.dates {
        let area = shortcut_footer(
            palette,
            frame,
            area,
            &[("Tab", "Next"), ("Enter", "Apply"), ("Esc", "Back")],
        );
        let fields = [("From", &dates.from), ("Through", &dates.through)];
        let mut lines: Vec<_> = fields
            .into_iter()
            .enumerate()
            .map(|(index, (label, value))| {
                let mut spans = vec![Span::styled(format!("{label:<12}"), bold(palette.muted))];
                if (index == 1) == dates.end {
                    spans.extend(edit_line(
                        palette,
                        value,
                        dates.caret,
                        area.width.saturating_sub(12),
                    ));
                } else {
                    spans.push(Span::raw(value));
                }
                Line::from(spans)
            })
            .collect();
        lines.push(Line::default());
        lines.push(Line::styled(
            dates
                .error
                .as_deref()
                .unwrap_or("YYYY-MM-DD · Leave either date empty for an open range."),
            Style::default().fg(if dates.error.is_some() {
                palette.red
            } else {
                palette.muted
            }),
        ));
        frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), area);
        return;
    }

    let area = shortcut_footer(
        palette,
        frame,
        area,
        &[
            ("↑↓", "Select"),
            ("F", "Dates"),
            ("G", "Group"),
            ("Enter", "Entries"),
            ("Esc", "Back"),
        ],
    );
    let [header, table, footer] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(1),
        Constraint::Length(1),
    ])
    .areas(area);
    let date_label = match (
        report.criteria.from.as_str(),
        report.criteria.through.as_str(),
    ) {
        ("", "") => "All dates".to_owned(),
        (from, "") => format!("From {from}"),
        ("", through) => format!("Through {through}"),
        (from, through) => format!("{from} through {through}"),
    };
    frame.render_widget(
        Paragraph::new(format!(
            "{date_label} · Grouped by {}",
            report.criteria.group.label()
        ))
        .style(bold(palette.accent)),
        header,
    );
    if loading || report.error.is_some() || report.rows.is_empty() {
        let message = if loading {
            "Loading report…"
        } else {
            report
                .error
                .as_deref()
                .unwrap_or("No time entries in this period.")
        };
        frame.render_widget(
            Paragraph::new(message)
                .wrap(Wrap { trim: true })
                .style(Style::default().fg(if report.error.is_some() {
                    palette.red
                } else {
                    palette.muted
                })),
            table,
        );
        return;
    }

    let detailed = table.width >= 66 && report.criteria.group == Group::Project;
    let mut labels = vec![report.criteria.group.label()];
    let mut constraints = vec![Constraint::Min(8)];
    if detailed {
        labels.extend(["Human", "Agent", "Other"]);
        constraints.extend([Constraint::Length(10); 3]);
    }
    labels.push("Total");
    constraints.push(Constraint::Length(11));
    let visible = usize::from(table.height.saturating_sub(1));
    let first = report.selection.saturating_sub(visible.saturating_sub(1));
    let rows = report
        .rows
        .iter()
        .enumerate()
        .skip(first)
        .take(visible)
        .map(|(index, row)| {
            let selected = index == report.selection;
            let mut cells = vec![Cell::from(format!(
                "{} {}",
                if selected { "›" } else { " " },
                display_text(&row.name)
            ))];
            if detailed {
                cells.extend(
                    [row.human_seconds, row.agent_seconds, row.other_seconds]
                        .map(|seconds| Cell::from(duration(seconds))),
                );
            }
            cells.push(Cell::from(duration(row.total_seconds)));
            Row::new(cells).style(if selected {
                bold(palette.accent).bg(palette.highlight)
            } else {
                Style::default().fg(palette.text)
            })
        });
    frame.render_widget(
        Table::new(rows, constraints).header(Row::new(labels).style(bold(palette.muted))),
        table,
    );
    let total = report.rows.iter().map(|row| row.total_seconds).sum();
    frame.render_widget(
        Paragraph::new(format!("Total · {}", duration(total))).style(bold(palette.accent)),
        footer,
    );
}
