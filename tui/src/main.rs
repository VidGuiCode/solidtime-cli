mod activity;
mod activity_ui;
mod app;
mod backend;
mod command_ui;
mod commands;
mod dashboard;
mod extra_backend;
mod extra_ui;
mod extras;
mod menu;
mod report_ui;
mod reports;
mod settings;
mod team;
mod team_ui;
mod theme;
mod ui;
mod work;
mod work_ui;

use activity::Activity;
use app::{display_text, App, Panel};
use backend::{Backend, BackendResult, Directory, RecentPage, Snapshot, Source, Timer};
use chrono::Local;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use dashboard::{Dashboard, DashboardLayout, Section};
use extras::{ExtraUpdate, ExtraView, Removal};
use menu::Menu;
use ratatui::layout::Rect;
use settings::ThemePicker;
use std::{
    error::Error,
    io::{self, IsTerminal},
    sync::mpsc::{self, Sender},
    thread,
    time::{Duration, Instant},
};
use team::TeamSnapshot;
use theme::{Appearance, Theme};
use work::{Mode, Request, View, Week, Work};

type AppResult = Result<(), Box<dyn Error>>;
enum Update {
    Refreshed(Box<Snapshot>),
    Recent(usize, BackendResult<RecentPage>),
    Stopped(Timer, BackendResult<()>),
    Directory(BackendResult<Directory>),
    Week(BackendResult<Week>),
    Activity(BackendResult<Box<Activity>>),
    Team(u64, TeamSnapshot),
    Saved(&'static str, BackendResult<()>),
    Extra(Box<ExtraUpdate>),
}

fn refresh(app: &mut App, backend: &Backend, tx: &Sender<Update>, projects: bool) {
    app.refreshing = true;
    let cursor = app.recent.refresh_cursor();
    let backend = backend.clone();
    let tx = tx.clone();
    thread::spawn(move || {
        let _ = tx.send(Update::Refreshed(Box::new(
            backend.snapshot(projects, cursor),
        )));
    });
}

fn turn_recent_page(app: &mut App, backend: &Backend, tx: &Sender<Update>, older: bool) {
    let Some((target, cursor)) = app.recent.turn(older) else {
        return;
    };
    app.refreshing = true;
    app.notice = None;
    let backend = backend.clone();
    let tx = tx.clone();
    thread::spawn(move || {
        let _ = tx.send(Update::Recent(target, backend.recent_entries(cursor)));
    });
}

fn stop(app: &mut App, backend: &Backend, tx: &Sender<Update>, timer: Timer) {
    app.stopping = true;
    app.notice = None;
    let backend = backend.clone();
    let tx = tx.clone();
    thread::spawn(move || {
        let result = backend.stop(&timer);
        let _ = tx.send(Update::Stopped(timer, result));
    });
}

fn run_request(work: &mut Work, backend: &Backend, tx: &Sender<Update>, request: Request) {
    work.saving = match &request {
        Request::Save(_) => true,
        Request::Extra(request) => request.writes(),
        _ => false,
    };
    work.loading = !work.saving;
    let backend = backend.clone();
    let tx = tx.clone();
    thread::spawn(move || {
        let update = match request {
            Request::Directory => Update::Directory(backend.directory()),
            Request::Week(date) => Update::Week(backend.week(date)),
            Request::Save(draft) => Update::Saved(draft.success(), backend.save(*draft)),
            Request::Extra(request) => Update::Extra(Box::new(request.run(&backend))),
        };
        let _ = tx.send(update);
    });
}

fn apply_extra_view(app: &mut App, work: &mut Work, update: ExtraUpdate) {
    match (work.extra_mut(), update) {
        (Some(ExtraView::History(view)), ExtraUpdate::History(result)) => view.apply(result),
        (Some(ExtraView::Report(view)), ExtraUpdate::Report(result)) => view.apply(result),
        (Some(ExtraView::Account(view)), ExtraUpdate::Accounts(data)) => {
            app.context = data.current.clone();
            view.data = Some(data);
        }
        (Some(ExtraView::Projects(view)), ExtraUpdate::Projects(result)) => match result {
            Ok(projects) => {
                view.project_selection =
                    view.project_selection.min(projects.len().saturating_sub(1));
                view.list = projects;
                view.error = None;
            }
            Err(error) => view.error = Some(error),
        },
        (Some(ExtraView::Projects(view)), ExtraUpdate::Project(result)) => match result {
            Ok(detail) => {
                view.task_selection = 0;
                view.detail = Some(detail);
                view.error = None;
            }
            Err(error) => view.error = Some(error),
        },
        (Some(ExtraView::Projects(view)), ExtraUpdate::Task(result)) => {
            let saved = result.is_ok();
            view.apply_task(result);
            if saved {
                work.directory = None;
            }
        }
        _ => {}
    }
}

fn run(
    terminal: &mut ratatui::DefaultTerminal,
    backend: Backend,
    mut appearance: Appearance,
    theme_override: Option<Theme>,
) -> AppResult {
    let (tx, rx) = mpsc::channel();
    let mut app = App::new(theme_override.unwrap_or_else(|| appearance.active()));
    let mut dashboard = Dashboard::default();
    let mut work = Work::default();
    let mut settings: Option<ThemePicker> = None;
    let mut menu: Option<Menu> = None;
    let animation_started = Instant::now();
    let mut last_refresh = None;
    let mut next_tick = animation_started;
    let mut next_pulse = animation_started;
    let mut redraw = true;
    let mut size = terminal.size()?;
    refresh(&mut app, &backend, &tx, true);

    loop {
        while let Ok(update) = rx.try_recv() {
            redraw = true;
            match update {
                Update::Refreshed(snapshot) => {
                    app.apply(*snapshot);
                    last_refresh = Some(Instant::now());
                }
                Update::Recent(target, result) => {
                    app.refreshing = false;
                    match result {
                        Ok(page) if target > app.recent.page() && page.entries.is_empty() => {
                            app.recent.finish_history();
                            app.notice = Some(("No older entries.".into(), false));
                        }
                        Ok(page) => {
                            app.recent.replace(target, page);
                            if app.panel == Panel::Recent {
                                let layout = DashboardLayout::new(
                                    Rect::new(0, 0, size.width, size.height),
                                    &app,
                                );
                                dashboard.reveal_selection(&layout, &app, true);
                            }
                        }
                        Err(error) => {
                            app.notice = Some((
                                format!("Could not load page {} · {error}", target + 1),
                                true,
                            ));
                        }
                    }
                }
                Update::Stopped(timer, result) => {
                    app.stopping = false;
                    app.notice = Some(match result {
                        Ok(()) => {
                            app.activity.invalidate();
                            app.team.invalidate();
                            app.timers.retain(|other| other.key != timer.key);
                            (
                                format!("Stopped · {}", display_text(&timer.description)),
                                false,
                            )
                        }
                        Err(message) => (format!("Could not stop timer · {message}"), true),
                    });
                    refresh(&mut app, &backend, &tx, false);
                }
                Update::Directory(result) => {
                    work.loading = false;
                    match result {
                        Ok(directory) => {
                            app.projects.extend(
                                directory
                                    .projects
                                    .iter()
                                    .map(|p| (p.id.clone(), p.name.clone())),
                            );
                            work.directory = Some(directory);
                            work.directory_error = None;
                        }
                        Err(message) => work.directory_error = Some(message),
                    }
                }
                Update::Week(result) => {
                    work.loading = false;
                    if let Some(View::Week { data, error, .. }) = work.view.as_mut() {
                        match result {
                            Ok(week) => *data = Some(week),
                            Err(message) => *error = Some(message),
                        }
                    }
                }
                Update::Activity(result) => app.activity.apply(result),
                Update::Team(generation, snapshot) => app.team.apply(generation, snapshot),
                Update::Saved(message, result) => {
                    work.saving = false;
                    match result {
                        Ok(()) => {
                            work.invalidate_saved_report();
                            app.activity.invalidate();
                            app.team.invalidate();
                            app.notice = Some((message.into(), false));
                            if let Some(request) = work.resume_history(true) {
                                last_refresh = None;
                                run_request(&mut work, &backend, &tx, request);
                            } else {
                                refresh(&mut app, &backend, &tx, false);
                            }
                        }
                        Err(message) => {
                            if let Some(View::Form(form)) = work.view.as_mut() {
                                form.error = Some(message);
                            }
                        }
                    }
                }
                Update::Extra(extra) => {
                    work.loading = false;
                    work.saving = false;
                    match *extra {
                        ExtraUpdate::Switched(result) => {
                            // The CLI persists context across calls. Purge data and choices
                            // before displaying entries from the selected context.
                            work = Work::default();
                            app = App::new(app.theme);
                            dashboard.scroll = 0;
                            app.notice = Some(match result {
                                Ok(()) => ("Solidtime context changed".into(), false),
                                Err(error) => (error, true),
                            });
                            refresh(&mut app, &backend, &tx, true);
                        }
                        ExtraUpdate::Stopped(timer, result) => match result {
                            Ok(()) => {
                                app.activity.invalidate();
                                app.team.invalidate();
                                work.view = None;
                                app.timers.retain(|other| other.key != timer.key);
                                app.notice = Some((
                                    format!("Stopped · {}", display_text(&timer.description)),
                                    false,
                                ));
                                refresh(&mut app, &backend, &tx, false);
                            }
                            Err(error) => {
                                if let Some(ExtraView::StopAt(view)) = work.extra_mut() {
                                    view.error = Some(error);
                                }
                            }
                        },
                        ExtraUpdate::Removed(target, result) => match result {
                            Ok(()) => {
                                work.invalidate_saved_report();
                                app.activity.invalidate();
                                app.team.invalidate();
                                app.notice = Some((target.success().into(), false));
                                if let Some(request) = work.resume_history(true) {
                                    run_request(&mut work, &backend, &tx, request);
                                }
                                refresh(&mut app, &backend, &tx, false);
                            }
                            Err(error) => {
                                if let Some(ExtraView::Removal(view)) = work.extra_mut() {
                                    view.error = Some(error);
                                }
                            }
                        },
                        ExtraUpdate::Catalog(result) => {
                            if let Some(ExtraView::Commands(catalog)) = work.extra_mut() {
                                catalog.load(result);
                            }
                        }
                        ExtraUpdate::Lookup(result) => {
                            if let Some(ExtraView::Commands(catalog)) = work.extra_mut() {
                                catalog.apply_lookup(result);
                            }
                        }
                        ExtraUpdate::Executed(effect, result) => {
                            if result.is_ok() && effect != commands::Effect::Read {
                                work.invalidate_saved_report();
                                work.directory = None;
                                if effect == commands::Effect::Context {
                                    app = App::new(app.theme);
                                    dashboard.scroll = 0;
                                } else {
                                    app.activity.invalidate();
                                    app.team.invalidate();
                                }
                                refresh(&mut app, &backend, &tx, true);
                            }
                            if let Some(ExtraView::Commands(catalog)) = work.extra_mut() {
                                catalog.changed |=
                                    result.is_ok() && effect != commands::Effect::Read;
                                catalog.finish(result);
                            }
                        }
                        result => apply_extra_view(&mut app, &mut work, result),
                    }
                }
            }
            if let Some(request) = work.refresh_visible_report() {
                run_request(&mut work, &backend, &tx, request);
            }
        }

        let layout = DashboardLayout::new(Rect::new(0, 0, size.width, size.height), &app);
        dashboard.scroll = dashboard.scroll.min(layout.max_scroll());
        let visible_team_scroll = match work.view {
            Some(View::Team { scroll })
                if size.width >= ui::MIN_WIDTH && size.height >= ui::MIN_HEIGHT =>
            {
                Some(scroll)
            }
            None if layout.visible(Section::Team, dashboard.scroll)
                && app.confirmation.is_none() =>
            {
                Some(0)
            }
            _ => None,
        };
        let refresh_interval = app.refresh_interval(visible_team_scroll.is_some());
        let now = Instant::now();
        let next_refresh = last_refresh.map_or(now, |time| time + refresh_interval);
        if !app.refreshing
            && !app.stopping
            && !app.activity.loading
            && !app.team.loading
            && app.confirmation.is_none()
            && work.view.is_none()
            && !work.loading
            && now >= next_refresh
        {
            refresh(&mut app, &backend, &tx, false);
            redraw = true;
        }
        let can_refresh_panels = !app.refreshing
            && !app.stopping
            && !work.loading
            && !work.saving
            && app.confirmation.is_none();
        if can_refresh_panels {
            let show_activity = matches!(work.view, Some(View::Activity { .. }))
                || (work.view.is_none()
                    && (layout.visible(Section::Days, dashboard.scroll)
                        || layout.visible(Section::Graph, dashboard.scroll)));
            if visible_team_scroll.is_some()
                && app.team.due(refresh_interval)
                && !app.activity.loading
            {
                let (generation, roster) = app.team.begin(now);
                let backend = backend.clone();
                let tx = tx.clone();
                thread::spawn(move || {
                    let _ = tx.send(Update::Team(generation, backend.team_activity(roster)));
                });
                redraw = true;
            } else if show_activity && !app.team.loading {
                let today = Local::now().date_naive();
                if app.activity.due(today) {
                    app.activity.begin(today);
                    let backend = backend.clone();
                    let tx = tx.clone();
                    thread::spawn(move || {
                        let _ = tx.send(Update::Activity(backend.activity(today)));
                    });
                    redraw = true;
                }
            }
        }
        let now = Instant::now();
        // Working rows sort first, so the first visible row determines whether to animate.
        let pulse_visible = visible_team_scroll.is_some_and(|scroll| {
            app.team
                .result
                .as_ref()
                .and_then(|result| result.as_ref().ok())
                .and_then(|rows| rows.get(scroll))
                .is_some_and(|row| row.entry.end.is_none())
        });
        if pulse_visible && now >= next_pulse {
            redraw = true;
            next_pulse = now + team_ui::PULSE_STEP;
        }
        let timers_visible = !app.timers.is_empty()
            && (layout.visible(Section::Timers, dashboard.scroll) || app.confirmation.is_some());
        if timers_visible && now >= next_tick {
            redraw = true;
            next_tick = now + Duration::from_secs(1);
        }
        let idle = !app.stopping && !work.loading;
        let ready = idle && !app.refreshing;
        if redraw {
            let working_color =
                team_ui::working_color(app.theme.palette(), now.duration_since(animation_started));
            terminal.draw(|frame| {
                ui::draw(
                    frame,
                    &mut app,
                    &mut dashboard,
                    working_color,
                    refresh_interval,
                    ready,
                );
                if let Some(offset) = work_ui::draw(frame, &app, &work, working_color) {
                    match work.view.as_mut() {
                        Some(View::Details { scroll, .. }) => *scroll = offset as u16,
                        Some(View::Week { scroll, .. }) => *scroll = offset,
                        Some(View::Team { scroll }) => *scroll = offset,
                        _ => {}
                    }
                }
                if let Some(picker) = &settings {
                    settings::draw(frame, picker, app.theme);
                }
                if let Some(menu) = &mut menu {
                    menu.draw(frame, &app, idle, ready);
                }
            })?;
            redraw = false;
        }

        let mut wait = if app.refreshing
            || app.stopping
            || app.activity.loading
            || app.team.loading
            || work.loading
            || work.saving
        {
            Duration::from_millis(125)
        } else if app.confirmation.is_some() || work.view.is_some() {
            Duration::from_secs(1)
        } else {
            next_refresh.saturating_duration_since(now)
        };
        if timers_visible {
            wait = wait.min(next_tick.saturating_duration_since(now));
        }
        if pulse_visible {
            wait = wait.min(next_pulse.saturating_duration_since(now));
        }
        if can_refresh_panels
            && visible_team_scroll.is_some()
            && !app.team.loading
            && !app.activity.loading
        {
            wait = wait.min(app.team.until_due(refresh_interval));
        }
        if !event::poll(wait)? {
            continue;
        }
        redraw = true;
        let mut key = match event::read()? {
            Event::Key(key) => key,
            Event::Resize(width, height) => {
                size = ratatui::layout::Size::new(width, height);
                continue;
            }
            _ => continue,
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        if app.confirmation.is_some() {
            match key.code {
                KeyCode::Enter if key.kind == KeyEventKind::Press && usable_size(terminal)? => {
                    if let Some(timer) = app.confirmation.take() {
                        stop(&mut app, &backend, &tx, timer);
                    }
                }
                KeyCode::Char('e' | 'E')
                    if key.kind == KeyEventKind::Press && usable_size(terminal)? =>
                {
                    if let Some(timer) = app.confirmation.take() {
                        work.open_stop_at(timer);
                    }
                }
                KeyCode::Esc | KeyCode::Char('n' | 'q') => app.confirmation = None,
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    app.confirmation = None;
                }
                _ => {}
            }
            continue;
        }
        if work.view.is_some() {
            if (key.code == KeyCode::Esc || usable_size(terminal)?) && !app.stopping {
                if matches!(key.code, KeyCode::Char('r' | 'R')) {
                    match work.view {
                        Some(View::Activity { .. }) if !app.activity.loading => {
                            app.activity.invalidate();
                        }
                        Some(View::Team { .. }) if !app.team.loading => {
                            app.team.invalidate_roster();
                        }
                        _ => {}
                    }
                }
                let command_submission = matches!(
                    work.extra_mut(),
                    Some(ExtraView::Commands(catalog))
                        if catalog.form.as_ref().is_some_and(|form| form.lookup.is_none()) && catalog.outcome.is_none()
                ) && (key.code == KeyCode::Enter
                    || (key.code == KeyCode::Char('s')
                        && key.modifiers.contains(KeyModifiers::CONTROL)));
                if !command_submission
                    || !(app.refreshing || app.activity.loading || app.team.loading)
                {
                    if let Some(request) = work.key(key) {
                        run_request(&mut work, &backend, &tx, request);
                    }
                }
            }
            continue;
        }
        if let Some(picker) = &mut settings {
            if key.code == KeyCode::Esc
                || (key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL))
            {
                settings = None;
            } else if usable_size(terminal)? {
                if key.code == KeyCode::Enter && key.kind == KeyEventKind::Press {
                    if let Some(theme) = picker.selection() {
                        let preferences = appearance.select(theme);
                        match preferences.save() {
                            Ok(()) => {
                                appearance = preferences;
                                app.theme = theme;
                                app.notice = Some((format!("Theme · {}", theme.name()), false));
                                settings = None;
                            }
                            Err(error) => {
                                picker.error = Some(format!("Could not save theme: {error}"))
                            }
                        }
                    }
                } else {
                    picker.key(key, appearance.select(app.theme));
                }
            }
            continue;
        }
        if let Some(picker) = &mut menu {
            if matches!(key.code, KeyCode::Esc | KeyCode::Char('?'))
                || (key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL))
            {
                menu = None;
                continue;
            }
            if !usable_size(terminal)? {
                continue;
            }
            let Some(action) = picker.key(key, &app, idle, ready) else {
                continue;
            };
            menu = None;
            key.code = action;
        } else if key.code == KeyCode::Char('?')
            && key.kind == KeyEventKind::Press
            && !app.stopping
            && usable_size(terminal)?
        {
            menu = Some(Menu::default());
            continue;
        }
        if matches!(key.code, KeyCode::Char('g' | 'G' | 't' | 'T'))
            && key.kind == KeyEventKind::Press
            && idle
            && usable_size(terminal)?
        {
            work.view = Some(if matches!(key.code, KeyCode::Char('t' | 'T')) {
                View::Team { scroll: 0 }
            } else {
                View::Activity {
                    selected: Local::now().date_naive(),
                    graph: false,
                }
            });
            continue;
        }
        if key.code == KeyCode::Char(':')
            && key.kind == KeyEventKind::Press
            && idle
            && usable_size(terminal)?
        {
            let request = work.open_commands();
            run_request(&mut work, &backend, &tx, request);
            continue;
        }
        if ready && key.kind == KeyEventKind::Press && usable_size(terminal)? {
            let request = match key.code {
                KeyCode::Char('n' | 'N') => work.open_form(Mode::Timer, None),
                KeyCode::Char('b' | 'B') => work.open_form(Mode::Backfill, None),
                KeyCode::Char('w' | 'W') => Some(work.open_week()),
                KeyCode::Char('h' | 'H') => Some(work.open_history()),
                KeyCode::Char('/') => {
                    work.open_history_search();
                    None
                }
                KeyCode::Left | KeyCode::Right if app.panel == Panel::Recent => {
                    turn_recent_page(&mut app, &backend, &tx, key.code == KeyCode::Right);
                    None
                }
                KeyCode::Char('a' | 'A') if !app.activity.loading && !app.team.loading => {
                    Some(work.open_accounts())
                }
                KeyCode::Char('p' | 'P') => Some(work.open_projects()),
                KeyCode::Char('v' | 'V') => Some(work.open_report()),
                KeyCode::Char('d' | 'D') => {
                    let target = if app.panel == Panel::Timers {
                        app.selected_timer()
                            .filter(|timer| timer.key.source == Source::Local)
                            .map(Removal::timer)
                    } else {
                        app.selected_entry().map(Removal::entry)
                    };
                    if let Some(target) = target {
                        work.open_removal(target);
                    }
                    None
                }
                KeyCode::Enter => app
                    .selected_entry()
                    .and_then(|entry| work.open_details(entry.clone())),
                KeyCode::Char('e' | 'E') => app
                    .selected_entry()
                    .and_then(|entry| work.open_form(Mode::Edit(entry.clone()), Some(entry))),
                _ => None,
            };
            if let Some(request) = request {
                run_request(&mut work, &backend, &tx, request);
            }
            if work.view.is_some() {
                continue;
            }
        }
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc if !app.stopping => return Ok(()),
            KeyCode::Char('c')
                if key.modifiers.contains(KeyModifiers::CONTROL) && !app.stopping =>
            {
                return Ok(());
            }
            KeyCode::Tab | KeyCode::BackTab => {
                app.switch_panel();
                dashboard.reveal_selection(&layout, &app, true);
            }
            KeyCode::Up | KeyCode::Down | KeyCode::Char('k' | 'j') => {
                let up = matches!(key.code, KeyCode::Up | KeyCode::Char('k'));
                app.move_row(if up { -1 } else { 1 });
                dashboard.reveal_selection(&layout, &app, false);
            }
            KeyCode::PageUp | KeyCode::PageDown if layout.max_scroll() > 0 => {
                dashboard.page(&layout, key.code == KeyCode::PageDown);
            }
            KeyCode::Char('u' | 'd')
                if key.modifiers.contains(KeyModifiers::CONTROL) && layout.max_scroll() > 0 =>
            {
                dashboard.page(&layout, key.code == KeyCode::Char('d'));
            }
            KeyCode::PageUp => app.move_row(-5),
            KeyCode::PageDown => app.move_row(5),
            KeyCode::Char('y' | 'Y' | ',')
                if key.kind == KeyEventKind::Press && usable_size(terminal)? =>
            {
                settings = Some(ThemePicker::new(appearance.select(app.theme)));
            }
            KeyCode::Char('s' | 'S')
                if ready && key.kind == KeyEventKind::Press && usable_size(terminal)? =>
            {
                app.open_confirmation();
            }
            KeyCode::Char('r' | 'R') if ready => {
                app.notice = None;
                app.activity.invalidate();
                app.team.invalidate_roster();
                refresh(&mut app, &backend, &tx, true);
            }
            _ => {}
        }
    }
}

fn usable_size(terminal: &ratatui::DefaultTerminal) -> io::Result<bool> {
    let size = terminal.size()?;
    Ok(size.width >= ui::MIN_WIDTH && size.height >= ui::MIN_HEIGHT)
}

fn main() -> AppResult {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    let invalid_theme = || format!("Available themes are {}.", Theme::names());
    let theme_override = match first.as_deref().and_then(std::ffi::OsStr::to_str) {
        Some("-V" | "--version") => {
            println!("solidtime-tui {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("-h" | "--help") => {
            println!("solidtime-tui\n\nKeys: Tab switch pane, ↑/↓ select row, N new timer, S stop, R refresh, Q quit.\n? opens the dashboard menu. Use ←/→ to change sections and Enter to open.\nPage Up and Page Down (or Ctrl+U and Ctrl+D) scroll the dashboard when needed.\nIn Recent entries, ←/→ changes pages. / opens the description search.\nEnter shows entry details, E edits an entry, B logs past time, W shows your week.\nG opens Activity, T opens Team Activity, H opens History, A opens Account, P opens Projects.\nY or , opens Appearance settings. Tab switches modes, arrows browse, Enter applies.\nUse --theme NAME to try a theme for one session. Available themes are {}.\nAfter S, E sets the timer end time.\nRun solidtime-tui --login to configure a Solidtime account.\nSet SOLIDTIME_TUI_CLI to use a specific compatible CLI.", Theme::names());
            return Ok(());
        }
        Some("--login") => return Ok(Backend::locate()?.login()?),
        Some("--theme") => Some(
            args.next()
                .as_deref()
                .and_then(std::ffi::OsStr::to_str)
                .and_then(Theme::parse)
                .ok_or_else(invalid_theme)?,
        ),
        Some(argument) if argument.starts_with("--theme=") => {
            Some(Theme::parse(&argument[8..]).ok_or_else(invalid_theme)?)
        }
        _ => None,
    };
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("Solidtime TUI requires an interactive terminal.".into());
    }
    let backend = Backend::locate()?;
    let mut terminal = ratatui::try_init()?;
    let result = run(&mut terminal, backend, Appearance::load(), theme_override);
    ratatui::restore();
    result
}
