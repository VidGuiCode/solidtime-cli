use crate::{
    app::{App, Panel},
    ui::{MIN_HEIGHT, MIN_WIDTH},
};
use ratatui::{
    buffer::Buffer,
    layout::{Constraint, Layout, Rect},
};

const CARD_HEIGHT: u16 = 11;

#[derive(Clone, Copy)]
pub enum Section {
    Timers,
    Days,
    Graph,
    Team,
    Week,
    Recent,
}

#[derive(Default)]
pub struct DashboardLayout {
    pub viewport: Rect,
    pub full_recent_page: bool,
    sections: [Rect; 6],
}

impl DashboardLayout {
    pub fn new(area: Rect, app: &App) -> Self {
        if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
            return Self::default();
        }
        let margin = u16::from(area.width >= 60);
        let viewport = Rect::new(
            area.x + margin,
            area.y + 2,
            area.width - 2 * margin,
            area.height - 4,
        );
        let panel = |y, height| Rect::new(viewport.x, y, viewport.width, height);
        let timers = panel(0, app.timers.len().clamp(1, 5) as u16 + 3);
        let top = timers.bottom();
        let chart_row = panel(top, CARD_HEIGHT);
        let single_row = area.width >= 108 && area.height >= 27;
        let [days, graph, mut team] = if single_row {
            Layout::horizontal([
                Constraint::Percentage(32),
                Constraint::Percentage(37),
                Constraint::Percentage(31),
            ])
            .areas(chart_row)
        } else if area.width >= 76 {
            let [days, graph] =
                Layout::horizontal([Constraint::Percentage(50); 2]).areas(chart_row);
            [days, graph, panel(graph.bottom(), CARD_HEIGHT)]
        } else {
            [
                chart_row,
                panel(top + CARD_HEIGHT, CARD_HEIGHT),
                panel(top + CARD_HEIGHT * 2, CARD_HEIGHT),
            ]
        };
        let full_recent_page = !single_row;
        let mut week = panel(team.bottom(), CARD_HEIGHT);
        let mut recent_top = week.bottom();
        if single_row {
            recent_top = team.bottom();
        } else if area.width >= 76 {
            [team, week] = Layout::horizontal([Constraint::Percentage(50); 2]).areas(team);
            recent_top = team.bottom();
        }
        let recent_min = if full_recent_page {
            (app.recent.entries.len() as u16 + 3).max(4)
        } else {
            4
        };
        let mut recent = panel(
            recent_top,
            viewport.height.saturating_sub(recent_top).max(recent_min),
        );
        if single_row {
            let [entries, summary] =
                Layout::horizontal([Constraint::Min(0), Constraint::Length(42)]).areas(recent);
            recent = entries;
            week = Rect {
                height: summary.height.max(CARD_HEIGHT),
                ..summary
            };
        }
        Self {
            viewport,
            full_recent_page,
            sections: [timers, days, graph, team, week, recent],
        }
    }

    fn section(&self, section: Section) -> Rect {
        self.sections[section as usize]
    }

    pub fn max_scroll(&self) -> u16 {
        self.section(Section::Recent)
            .bottom()
            .max(self.section(Section::Week).bottom())
            .saturating_sub(self.viewport.height)
    }

    fn visible_part(&self, section: Section, scroll: u16) -> Rect {
        self.section(section).intersection(Rect {
            y: scroll,
            ..self.viewport
        })
    }

    pub fn visible(&self, section: Section, scroll: u16) -> bool {
        !self.visible_part(section, scroll).is_empty()
    }
}

#[derive(Default)]
pub struct Dashboard {
    pub scroll: u16,
    scratch: Buffer,
}

impl Dashboard {
    pub fn page(&mut self, layout: &DashboardLayout, down: bool) {
        let step = layout.viewport.height.saturating_sub(1);
        self.scroll = if down {
            self.scroll.saturating_add(step)
        } else {
            self.scroll.saturating_sub(step)
        }
        .min(layout.max_scroll());
    }

    pub fn reveal_selection(&mut self, layout: &DashboardLayout, app: &App, focus: bool) {
        if layout.max_scroll() == 0 {
            return;
        }
        let (pane, row, offset) = match app.panel {
            Panel::Timers => (
                layout.section(Section::Timers),
                app.timer_rows.selected(),
                app.timer_rows.offset(),
            ),
            Panel::Recent => (
                layout.section(Section::Recent),
                app.recent.rows.selected(),
                0,
            ),
        };
        if focus {
            self.scroll = pane.y.min(layout.max_scroll());
        }
        let row_y = row.map_or(pane.y, |row| {
            let visible_rows = usize::from(pane.height.saturating_sub(3));
            let offset = offset.min(row).max((row + 1).saturating_sub(visible_rows));
            pane.y + 2 + (row - offset) as u16
        });
        if row_y < self.scroll {
            self.scroll = row_y;
        } else if row_y >= self.scroll + layout.viewport.height {
            self.scroll = (row_y + 1 - layout.viewport.height).min(layout.max_scroll());
        }
    }

    pub fn paint(
        &mut self,
        target: &mut Buffer,
        layout: &DashboardLayout,
        section: Section,
        render: impl FnOnce(&mut Buffer, Rect),
    ) {
        let area = layout.section(section);
        let visible = layout.visible_part(section, self.scroll);
        if visible.is_empty() {
            return;
        }
        let y = layout.viewport.y + visible.y - self.scroll;
        if visible == area {
            render(target, Rect { y, ..area });
            return;
        }

        // Keep borders, chart scales, and table rows intact when a pane is clipped vertically.
        let scratch_area = Rect::new(0, 0, area.width, area.height);
        self.scratch.resize(scratch_area);
        self.scratch.reset();
        render(&mut self.scratch, scratch_area);
        let width = usize::from(visible.width);
        for row in 0..visible.height {
            let source = self
                .scratch
                .index_of(visible.x - area.x, visible.y - area.y + row);
            let destination = target.index_of(visible.x, y + row);
            target.content[destination..destination + width]
                .clone_from_slice(&self.scratch.content[source..source + width]);
        }
    }
}
