use crate::{
    activity::ActivityCache,
    backend::{Choice, Entry, RecentCursor, RecentPage, Snapshot, Source, Timer},
    extra_backend::ActiveContext,
    team::TeamActivity,
    theme::Theme,
};
use ratatui::widgets::TableState;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq)]
pub enum Panel {
    Timers,
    Recent,
}

#[derive(Default)]
pub struct Recent {
    pub entries: Vec<Entry>,
    pub rows: TableState,
    pub error: Option<String>,
    cursors: Vec<RecentCursor>,
    next: Option<RecentCursor>,
}

impl Recent {
    pub fn page(&self) -> usize {
        self.cursors.len().saturating_sub(1)
    }

    pub fn has_older(&self) -> bool {
        self.next.is_some()
    }

    pub fn refresh_cursor(&self) -> RecentCursor {
        if self.page() == 0 {
            RecentCursor::newest()
        } else {
            self.cursors[self.page()]
        }
    }

    pub fn turn(&self, older: bool) -> Option<(usize, RecentCursor)> {
        if older {
            Some((self.page() + 1, self.next?))
        } else {
            let page = self.page().checked_sub(1)?;
            Some((page, self.cursors[page]))
        }
    }

    pub fn replace(&mut self, target: usize, page: RecentPage) {
        let selected = if self.page() == target {
            let current = self.rows.selected().unwrap_or_default();
            self.entries
                .get(current)
                .and_then(|previous| {
                    page.entries
                        .iter()
                        .position(|entry| entry.id == previous.id)
                })
                .or_else(|| (!page.entries.is_empty()).then(|| current.min(page.entries.len() - 1)))
        } else {
            self.rows = TableState::default();
            (!page.entries.is_empty()).then_some(0)
        };
        self.entries = page.entries;
        self.rows.select(selected);
        self.cursors.truncate(target);
        self.cursors.push(page.cursor);
        self.next = page.next;
        self.error = None;
    }

    pub fn finish_history(&mut self) {
        self.next = None;
    }
}

pub struct App {
    pub theme: Theme,
    pub timers: Vec<Timer>,
    pub recent: Recent,
    pub activity: ActivityCache,
    pub team: TeamActivity,
    pub projects: HashMap<String, Choice>,
    pub context: ActiveContext,
    pub timer_rows: TableState,
    pub panel: Panel,
    pub confirmation: Option<Timer>,
    pub refreshing: bool,
    pub stopping: bool,
    pub last_sync: Option<Instant>,
    pub server_error: Option<String>,
    pub local_error: Option<String>,
    pub notice: Option<(String, bool)>,
}

impl App {
    pub fn new(theme: Theme) -> Self {
        Self {
            theme,
            timers: Vec::new(),
            recent: Recent::default(),
            activity: ActivityCache::default(),
            team: TeamActivity::default(),
            projects: HashMap::new(),
            context: ActiveContext::default(),
            timer_rows: TableState::default(),
            panel: Panel::Timers,
            confirmation: None,
            refreshing: false,
            stopping: false,
            last_sync: None,
            server_error: None,
            local_error: None,
            notice: None,
        }
    }

    pub fn apply(&mut self, snapshot: Snapshot) {
        let selected = self.selected_timer().map(|timer| timer.key.clone());
        for (source, result, error) in [
            (Source::Server, snapshot.server, &mut self.server_error),
            (Source::Local, snapshot.local, &mut self.local_error),
        ] {
            match result {
                Ok(timers) => {
                    self.timers.retain(|timer| timer.key.source != source);
                    self.timers.extend(timers);
                    *error = None;
                }
                Err(message) => *error = Some(message),
            }
        }
        self.timers.sort_by(|a, b| {
            (a.key.source == Source::Local, a.start, &a.key.id).cmp(&(
                b.key.source == Source::Local,
                b.start,
                &b.key.id,
            ))
        });
        self.timer_rows.select(
            selected
                .and_then(|key| self.timers.iter().position(|timer| timer.key == key))
                .or_else(|| (!self.timers.is_empty()).then_some(0)),
        );

        match snapshot.recent {
            Ok(page) => self.recent.replace(self.recent.page(), page),
            Err(message) => self.recent.error = Some(message),
        }
        if let Some(Ok(projects)) = snapshot.projects {
            self.projects = projects;
        }
        if let Some(context) = snapshot.context {
            self.context = context;
        }
        if self.server_error.is_none() && self.recent.error.is_none() && self.local_error.is_none()
        {
            self.last_sync = Some(Instant::now());
        }
        self.refreshing = false;
    }

    pub fn selected_timer(&self) -> Option<&Timer> {
        self.timer_rows
            .selected()
            .and_then(|row| self.timers.get(row))
    }

    pub fn selected_entry(&self) -> Option<&Entry> {
        if self.panel != Panel::Recent || self.recent.error.is_some() {
            return None;
        }
        self.recent
            .rows
            .selected()
            .and_then(|row| self.recent.entries.get(row))
    }

    pub fn refresh_interval(&self, team_visible: bool) -> Duration {
        if self.timers.is_empty() && !(team_visible && self.team.has_running()) {
            Duration::from_secs(60)
        } else {
            Duration::from_secs(30)
        }
    }

    pub fn open_confirmation(&mut self) {
        if self.panel != Panel::Timers || self.stopping || self.refreshing {
            return;
        }
        if let Some(timer) = self.selected_timer() {
            let error = match timer.key.source {
                Source::Server => &self.server_error,
                Source::Local => &self.local_error,
            };
            if error.is_some() {
                self.notice = Some((
                    "Timer data is out of date. Press R to refresh.".into(),
                    true,
                ));
            } else {
                self.confirmation = Some(timer.clone());
            }
        }
    }

    pub fn move_row(&mut self, delta: isize) {
        let (rows, count) = match self.panel {
            Panel::Timers => (&mut self.timer_rows, self.timers.len()),
            Panel::Recent => (&mut self.recent.rows, self.recent.entries.len()),
        };
        if count > 0 {
            let current = rows.selected().unwrap_or_default();
            rows.select(Some(current.saturating_add_signed(delta).min(count - 1)));
        }
    }

    pub fn switch_panel(&mut self) {
        self.panel = match self.panel {
            Panel::Timers => Panel::Recent,
            Panel::Recent => Panel::Timers,
        };
    }
}

pub fn display_text(text: &str) -> String {
    let text = text
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>();
    if text.trim().is_empty() {
        "No description".to_owned()
    } else {
        text
    }
}
