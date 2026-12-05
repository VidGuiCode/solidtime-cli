use crate::{
    activity::{Activity, ActivityCache, WEEKS},
    app::{display_text, App},
    theme::Palette,
    ui::{bold, duration, overlay, panel, project_color, shortcut_footer},
    work::Week,
};
use chrono::{Datelike, Days, Local, NaiveDate};
use ratatui::{
    buffer::Buffer,
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    symbols::block,
    text::{Line, Span},
    widgets::{Paragraph, Widget, Wrap},
    Frame,
};

const HOURS: u64 = 3600;
const BAR_TAILS: [&str; 8] = [
    "",
    block::ONE_EIGHTH,
    block::ONE_QUARTER,
    block::THREE_EIGHTHS,
    block::HALF,
    block::FIVE_EIGHTHS,
    block::THREE_QUARTERS,
    block::SEVEN_EIGHTHS,
];

pub fn draw_dashboard_card(buffer: &mut Buffer, area: Rect, app: &App, graph: bool) {
    let palette = app.theme.palette();
    let data = current_data(&app.activity, Local::now().date_naive());
    draw_card(palette, buffer, area, &app.activity, data, None, graph);
}

pub fn draw_week_card(buffer: &mut Buffer, area: Rect, app: &App) {
    let palette = app.theme.palette();
    let cache = &app.activity;
    let block = panel(palette, &sync_title("This week", cache), false);
    let inner = block.inner(area);
    block.render(area, buffer);
    let Some(data) = current_data(cache, Local::now().date_naive()) else {
        draw_activity_status(palette, buffer, inner, cache);
        return;
    };

    let mut lines = vec![
        Line::from(vec![
            Span::styled("Spent time  ", Style::default().fg(palette.muted)),
            Span::styled(duration(data.week.total()), bold(palette.text)),
        ]),
        Line::default(),
    ];
    let limit = usize::from(inner.height.saturating_sub(3));
    lines.extend(project_chart(app, &data.week, inner.width, limit));
    Paragraph::new(lines).render(inner, buffer);
    Paragraph::new(Line::styled(
        "W  My week",
        Style::default().fg(palette.muted),
    ))
    .render(
        Rect::new(inner.x, inner.bottom() - 1, inner.width, 1),
        buffer,
    );
}

pub(crate) fn project_chart(
    app: &App,
    week: &Week,
    width: u16,
    limit: usize,
) -> Vec<Line<'static>> {
    let palette = app.theme.palette();
    if week.projects.is_empty() {
        return vec![Line::styled(
            "No completed time this week.",
            Style::default().fg(palette.muted),
        )];
    }
    let mut projects: Vec<_> = week.projects.iter().collect();
    projects.sort_unstable_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    let other = if projects.len() > limit {
        projects
            .drain(limit.saturating_sub(1)..)
            .fold(0_u64, |sum, (_, seconds)| sum.saturating_add(*seconds))
    } else {
        0
    };
    let total = week.total();
    let time_width = duration(total).len();
    let bar_width = (usize::from(width).saturating_sub(time_width + 4) / 3).min(22);
    let row = |name, color, seconds| {
        let [fill, track] = time_bar(palette, bar_width, seconds, total, color);
        Line::from(vec![
            Span::raw(format!("{:>time_width$}  ", duration(seconds))),
            fill,
            track,
            Span::raw(format!("  {name}")),
        ])
    };
    projects
        .into_iter()
        .map(|(id, seconds)| match id {
            None => row("No project".into(), palette.muted, *seconds),
            Some(id) => {
                let project = app.projects.get(id);
                let name = project.map_or_else(
                    || "Unknown project".into(),
                    |project| display_text(&project.name),
                );
                let color = project_color(palette, project.and_then(|p| p.color.as_deref()));
                row(name, color, *seconds)
            }
        })
        .chain((other > 0).then(|| row("Other entries".into(), palette.muted, other)))
        .collect()
}

pub fn draw_overlay(
    palette: &Palette,
    frame: &mut Frame,
    cache: &ActivityCache,
    selected: NaiveDate,
    graph: bool,
) {
    let wide = frame.area().width >= 78 && frame.area().height >= 18;
    let today = Local::now().date_naive();
    let data = current_data(cache, today);
    let mut title = card_title(cache, graph);
    if wide {
        title = "Activity".into();
    } else if graph && frame.area().height < 14 && cache.error.is_none() && !cache.loading {
        if let Some(data) = data {
            let date = selected.clamp(Activity::start(today), today);
            let seconds = data.day(date).unwrap_or(0);
            title = format!(
                "Activity Graph {} {}",
                date.format("%d/%m"),
                duration(seconds)
            );
        }
    }
    let area = overlay(frame, panel(palette, &title, true), 104, 17);
    let keys: &[(&str, &str)] = if wide {
        &[("↑↓←→", "Select day"), ("R", "Refresh"), ("Esc", "Back")]
    } else if graph {
        &[("Tab", "Days"), ("↑↓←→", ""), ("R", ""), ("Esc", "Back")]
    } else {
        &[("Tab", "Graph"), ("R", "Sync"), ("Esc", "Back")]
    };
    let content = shortcut_footer(palette, frame, area, keys);
    let buffer = frame.buffer_mut();
    if wide {
        draw_cards(palette, buffer, content, cache, Some(selected));
    } else {
        draw_content(palette, buffer, content, cache, data, Some(selected), graph);
    }
}

fn draw_cards(
    palette: &Palette,
    buffer: &mut Buffer,
    area: Rect,
    cache: &ActivityCache,
    selected: Option<NaiveDate>,
) {
    let today = Local::now().date_naive();
    let data = current_data(cache, today);
    let [days, graph] =
        Layout::horizontal([Constraint::Percentage(45), Constraint::Percentage(55)]).areas(area);
    draw_card(palette, buffer, days, cache, data, None, false);
    draw_card(palette, buffer, graph, cache, data, selected, true);
}

fn current_data(cache: &ActivityCache, today: NaiveDate) -> Option<&Activity> {
    cache.data.as_deref().filter(|data| data.today == today)
}

fn card_title(cache: &ActivityCache, graph: bool) -> String {
    let title = if graph {
        "Activity Graph"
    } else {
        "Last 7 Days"
    };
    sync_title(title, cache)
}

fn sync_title(title: &str, cache: &ActivityCache) -> String {
    match (&cache.error, cache.loading) {
        (_, true) => format!("{title} · Syncing"),
        (Some(_), false) => format!("{title} · Sync issue"),
        _ => title.to_owned(),
    }
}

fn draw_card(
    palette: &Palette,
    buffer: &mut Buffer,
    area: Rect,
    cache: &ActivityCache,
    data: Option<&Activity>,
    selected: Option<NaiveDate>,
    graph: bool,
) {
    let title = card_title(cache, graph);
    let block = panel(palette, &title, false);
    let inner = block.inner(area);
    block.render(area, buffer);
    draw_content(palette, buffer, inner, cache, data, selected, graph);
}

fn draw_content(
    palette: &Palette,
    buffer: &mut Buffer,
    inner: Rect,
    cache: &ActivityCache,
    data: Option<&Activity>,
    selected: Option<NaiveDate>,
    graph: bool,
) {
    if let Some(data) = data {
        if graph {
            draw_graph(palette, buffer, inner, data, selected);
        } else {
            draw_days(palette, buffer, inner, data);
        }
    } else {
        draw_activity_status(palette, buffer, inner, cache);
    }
}

fn draw_activity_status(palette: &Palette, buffer: &mut Buffer, area: Rect, cache: &ActivityCache) {
    let (message, color) = if let Some(error) = &cache.error {
        (display_text(error), palette.amber)
    } else {
        ("Loading activity…".into(), palette.muted)
    };
    Paragraph::new(message)
        .style(Style::default().fg(color))
        .wrap(Wrap { trim: true })
        .render(area, buffer);
}

fn time_bar(
    palette: &Palette,
    width: usize,
    seconds: u64,
    scale: u64,
    color: Color,
) -> [Span<'static>; 2] {
    let eighths = (u128::from(seconds.min(scale)) * width as u128 * 8)
        .div_ceil(u128::from(scale.max(1))) as usize;
    [
        Span::styled(
            format!(
                "{}{}",
                block::FULL.repeat(eighths / 8),
                BAR_TAILS[eighths % 8]
            ),
            Style::default().fg(color).bg(palette.chart_track),
        ),
        Span::styled(
            " ".repeat(width - eighths.div_ceil(8)),
            Style::default().bg(palette.chart_track),
        ),
    ]
}

fn draw_days(palette: &Palette, buffer: &mut Buffer, area: Rect, data: &Activity) {
    let days = (0..7).map(|offset| {
        let date = data.today - Days::new(offset);
        (date, data.day(date).unwrap_or(0))
    });
    let scale_hours = days
        .clone()
        .map(|(_, seconds)| seconds)
        .max()
        .unwrap_or_default()
        .div_ceil(HOURS)
        .max(1);
    let total = days
        .clone()
        .fold(0_u64, |sum, (_, seconds)| sum.saturating_add(seconds));
    let width = usize::from(area.width);
    let time_width = duration(total).len();
    let bar_width = width.saturating_sub(14 + time_width);
    let mut lines = Vec::with_capacity(9);
    if area.height >= 9 {
        let end = format!("{scale_hours}h");
        if bar_width >= end.len() + 3 {
            let axis = format!("            0h{:>space$}", end, space = bar_width - 2);
            lines.push(Line::styled(axis, Style::default().fg(palette.muted)));
        }
    }
    for (offset, (date, seconds)) in days.enumerate() {
        let label = match offset {
            0 => "Today".into(),
            1 => "Yesterday".into(),
            _ => date.format("%a %d %b").to_string(),
        };
        let [fill, track] = time_bar(
            palette,
            bar_width,
            seconds,
            scale_hours.saturating_mul(HOURS),
            palette.accent,
        );
        lines.push(Line::from(vec![
            Span::styled(
                format!("{label:<12}"),
                if offset == 0 {
                    bold(palette.text)
                } else {
                    Style::default().fg(palette.muted)
                },
            ),
            fill,
            track,
            Span::styled(
                format!("  {:>time_width$}", duration(seconds)),
                if seconds > 0 {
                    bold(palette.text)
                } else {
                    Style::default().fg(palette.muted)
                },
            ),
        ]));
    }
    if area.height > 7 {
        let time = duration(total);
        lines.push(Line::from(vec![
            Span::styled("7-day total", bold(palette.muted)),
            Span::raw(" ".repeat(usize::from(area.width).saturating_sub(11 + time.len()))),
            Span::styled(time, bold(palette.accent)),
        ]));
    }
    Paragraph::new(lines).render(area, buffer);
}

fn draw_graph(
    palette: &Palette,
    buffer: &mut Buffer,
    area: Rect,
    data: &Activity,
    selected: Option<NaiveDate>,
) {
    let start = Activity::start(data.today);
    let selected = selected.map(|date| date.clamp(start, data.today));
    let width = usize::from(area.width);
    let gap = if width > 3 * WEEKS { "  " } else { " " };
    let step = 1 + gap.len();
    let chart_width = 4 + (WEEKS - 1) * step;
    let padding = width.saturating_sub(chart_width) / 2;
    let mut axis = " ".repeat(padding);
    let mut lines = Vec::with_capacity(10);
    if area.height >= 8 && width >= 6 {
        let mut header = vec![b' '; width];
        let mut next_label = width + 1;
        for week in (0..WEEKS).rev() {
            let date = start + Days::new(7 * week as u64);
            let offset = (padding + 3 + week * step).min(width - 3);
            let first_of_month = week == 0 || (date - Days::new(7)).month() != date.month();
            if first_of_month && offset + 3 < next_label {
                header[offset..offset + 3]
                    .copy_from_slice(date.format("%b").to_string().as_bytes());
                next_label = offset;
            }
        }
        lines.push(Line::styled(
            String::from_utf8(header).expect("English month labels are ASCII"),
            Style::default().fg(palette.muted),
        ));
    }
    let labels = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
    for (day, label) in labels.into_iter().enumerate() {
        axis.truncate(padding);
        axis.push_str(label);
        axis.push(' ');
        let mut spans = vec![Span::styled(
            axis.clone(),
            Style::default().fg(palette.muted),
        )];
        for week in 0..WEEKS {
            let date = start + Days::new((week * 7 + day) as u64);
            let marked = selected == Some(date);
            let tile = if let Some(seconds) = data.day(date) {
                let intensity = match seconds {
                    0 => 0,
                    1..=7_199 => 1,
                    7_200..=14_399 => 2,
                    14_400..=25_199 => 3,
                    _ => 4,
                };
                if marked {
                    Span::styled("▣", bold(palette.accent))
                } else {
                    Span::styled("■", Style::default().fg(palette.graph[intensity]))
                }
            } else {
                Span::raw(" ")
            };
            spans.push(tile);
            if week < WEEKS - 1 {
                spans.push(Span::raw(gap));
            }
        }
        lines.push(Line::from(spans));
    }
    if let Some(date) = selected.filter(|_| area.height >= 9) {
        let seconds = data.day(date).unwrap_or(0);
        lines.push(
            Line::styled(
                format!("{} · {}", date.format("%a %d %b"), duration(seconds)),
                bold(palette.text),
            )
            .centered(),
        );
    }
    if lines.len() < usize::from(area.height) && area.height >= 9 {
        let mut legend = Vec::with_capacity(10);
        for (label, color) in [" 0  ", " <2h  ", " 2h+  ", " 4h+  ", " 7h+"]
            .into_iter()
            .zip(palette.graph)
        {
            legend.push(Span::styled("■", Style::default().fg(color)));
            legend.push(Span::styled(label, Style::default().fg(palette.muted)));
        }
        lines.push(Line::from(legend).centered());
    }
    Paragraph::new(lines).render(area, buffer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{backend::Choice, theme::Theme};

    #[test]
    fn project_chart_uses_saved_colors_and_preserves_totals_when_rows_are_grouped() {
        let project: Choice = serde_json::from_value(serde_json::json!({
            "id": "p1",
            "name": "Design",
            "color": "#0088bb"
        }))
        .unwrap();
        let mut app = App::new(Theme::Default);
        app.projects.insert(project.id.clone(), project);
        let mut week = Week::containing(Local::now().date_naive());
        week.days[0] = 3600;
        week.projects = [
            (Some("p1".into()), 2700),
            (Some("p2".into()), 600),
            (None, 300),
        ]
        .into();

        let compact = project_chart(&app, &week, 33, 2);
        assert_eq!(compact.len(), 2);
        assert_eq!(compact[0].spans[1].style.fg, Some(Color::Rgb(0, 136, 187)));
        assert_eq!(compact[0].spans[0].content.trim(), "00:45:00");
        assert_eq!(compact[1].spans[0].content.trim(), "00:15:00");
        assert_eq!(compact[1].spans[3].content.trim(), "Other entries");
        assert!(compact[0].width() <= 33 && compact[1].width() <= 33);

        let full = project_chart(&app, &week, 80, usize::MAX);
        assert_eq!(full.len(), 3);
        assert_eq!(full[2].spans[3].content.trim(), "No project");
        assert_eq!(full[2].spans[1].style.fg, Some(app.theme.palette().muted));
    }
}
