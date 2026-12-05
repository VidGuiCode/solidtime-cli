use crate::{
    app::{display_text, App},
    team::TeamRow,
    theme::Palette,
    ui::{bold, overlay, panel, shortcut_footer},
};
use chrono::Local;
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Paragraph, Widget, Wrap},
    Frame,
};
use std::time::Duration;

pub const PULSE_STEP: Duration = Duration::from_millis(250);

pub fn working_color(palette: &Palette, elapsed: Duration) -> Color {
    let phase = (elapsed.as_millis() / PULSE_STEP.as_millis() % 8) as usize;
    palette.pulse[phase.min(8 - phase)]
}

pub fn draw_dashboard(buffer: &mut Buffer, area: Rect, app: &App, working_color: Color) {
    let palette = app.theme.palette();
    let block = panel(palette, "Team Activity", false);
    let content = block.inner(area);
    block.render(area, buffer);
    draw_content(buffer, content, app, None, working_color);
}

pub fn draw_overlay(frame: &mut Frame, app: &App, scroll: usize, working_color: Color) -> usize {
    let palette = app.theme.palette();
    let area = overlay(frame, panel(palette, "Team Activity", true), 72, 24);
    let content = shortcut_footer(
        palette,
        frame,
        area,
        &[("↑↓", "Scroll"), ("R", "Sync"), ("Esc", "Back")],
    );
    draw_content(
        frame.buffer_mut(),
        content,
        app,
        Some(scroll),
        working_color,
    )
}

fn draw_content(
    buffer: &mut Buffer,
    area: Rect,
    app: &App,
    scroll: Option<usize>,
    working_color: Color,
) -> usize {
    let palette = app.theme.palette();
    let (message, color) = match &app.team.result {
        Some(Ok(rows)) if !rows.is_empty() => {
            return draw_rows(buffer, area, app, rows, scroll, working_color);
        }
        Some(Ok(_)) => ("No timed team activity yet.".into(), palette.muted),
        Some(Err(error)) if !app.team.loading => (display_text(error), palette.amber),
        _ => ("Loading team activity…".into(), palette.muted),
    };
    Paragraph::new(message)
        .style(Style::default().fg(color))
        .wrap(Wrap { trim: true })
        .render(area, buffer);
    0
}

fn draw_rows(
    buffer: &mut Buffer,
    area: Rect,
    app: &App,
    rows: &[TeamRow],
    scroll: Option<usize>,
    working_color: Color,
) -> usize {
    let palette = app.theme.palette();
    let more = rows.len() > usize::from(area.height / 2);
    let capacity = usize::from((area.height - u16::from(more)) / 2);
    let start = scroll.unwrap_or(0).min(rows.len().saturating_sub(capacity));
    let end = (start + capacity).min(rows.len());
    let today = Local::now().date_naive();
    for (index, row) in rows[start..end].iter().enumerate() {
        let status = if let Some(end) = row.entry.end {
            let end = end.with_timezone(&Local);
            let format = if end.date_naive() == today {
                "Last active at %H:%M"
            } else {
                "Last active on %b %d"
            };
            Span::styled(
                end.format(format).to_string(),
                Style::default().fg(palette.muted),
            )
        } else {
            Span::styled("● Working", bold(working_color))
        };
        let y = area.y + index as u16 * 2;
        let name_width = area.width.saturating_sub(status.width() as u16 + 2);
        Paragraph::new(Line::styled(display_text(&row.name), bold(palette.text)))
            .render(Rect::new(area.x, y, name_width, 1), buffer);
        Paragraph::new(Line::from(status).right_aligned()).render(
            Rect::new(area.x + name_width, y, area.width - name_width, 1),
            buffer,
        );
        let description = row
            .entry
            .description
            .as_deref()
            .filter(|description| !description.trim().is_empty())
            .or_else(|| {
                row.entry
                    .project_id
                    .as_ref()
                    .and_then(|id| app.projects.get(id).map(|project| project.name.as_str()))
            })
            .unwrap_or("No description");
        Paragraph::new(Line::styled(
            display_text(description),
            Style::default().fg(palette.muted),
        ))
        .render(Rect::new(area.x, y + 1, area.width, 1), buffer);
    }
    if more {
        let detail = if scroll.is_some() {
            format!("{}–{end} of {}", start + 1, rows.len())
        } else {
            format!("T  View all ({})", rows.len())
        };
        Paragraph::new(Line::styled(detail, Style::default().fg(palette.muted)))
            .render(Rect::new(area.x, area.bottom() - 1, area.width, 1), buffer);
    }
    start
}
