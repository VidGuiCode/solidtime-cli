use crate::{
    backend::{Backend, BackendResult, Entry, Timer},
    commands::{Scope, Shortcut},
    extra_backend::{Accounts, ContextSelection, Organization, Project, ProjectDetails, Task},
    work::{edit_text, parse_date, DATE_INPUT},
};
use chrono::{DateTime, Local, NaiveDate, NaiveTime, TimeZone, Utc};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

type DateRange = (Option<DateTime<Utc>>, Option<DateTime<Utc>>);

#[derive(Clone, Default)]
pub struct Filters {
    pub search: String,
    pub from: String,
    pub to: String,
    pub project: String,
    pub task: String,
    pub client: String,
    pub tag: String,
    pub billable: Option<bool>,
    pub all_members: bool,
    pub without_project: bool,
    pub without_task: bool,
    pub scope_label: Option<String>,
}

impl Filters {
    pub fn date_range(&self) -> BackendResult<DateRange> {
        fn date(label: &str, value: &str, next_day: bool) -> BackendResult<Option<DateTime<Utc>>> {
            if value.trim().is_empty() {
                return Ok(None);
            }
            let mut day = NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d")
                .map_err(|_| format!("{label}: use YYYY-MM-DD."))?;
            if next_day {
                day = day
                    .succ_opt()
                    .ok_or_else(|| "End date is too far in the future.".to_owned())?;
            }
            let time = day.and_hms_opt(0, 0, 0).unwrap();
            Local
                .from_local_datetime(&time)
                .earliest()
                .map(|time| Some(time.with_timezone(&Utc)))
                .ok_or_else(|| format!("{label}: local midnight is unavailable."))
        }

        let from = date("From", &self.from, false)?;
        let until = date("Through", &self.to, true)?;
        if let (Some(from), Some(until)) = (from, until) {
            if until <= from {
                return Err("Through must be on or after From.".into());
            }
        }
        Ok((from, until))
    }

    pub fn value(&self, field: usize) -> &str {
        match field {
            0 => &self.from,
            1 => &self.to,
            2 => &self.project,
            3 => &self.task,
            4 => &self.client,
            5 => &self.tag,
            _ => match self.billable {
                Some(true) => "Billable",
                Some(false) => "Non-billable",
                None => "Any",
            },
        }
    }

    fn text_mut(&mut self, field: usize) -> Option<&mut String> {
        match field {
            0 => Some(&mut self.from),
            1 => Some(&mut self.to),
            2 => Some(&mut self.project),
            3 => Some(&mut self.task),
            4 => Some(&mut self.client),
            5 => Some(&mut self.tag),
            _ => None,
        }
    }
}

pub const FILTER_FIELDS: [&str; 7] = [
    "From", "Through", "Project", "Task", "Client", "Tag", "Billing",
];

pub struct FilterForm {
    pub draft: Filters,
    pub field: usize,
    pub caret: usize,
    pub error: Option<String>,
}

pub struct HistoryPage {
    pub entries: Vec<Entry>,
    pub next: Option<usize>,
}

#[derive(Default)]
pub struct History {
    pub filters: Filters,
    pub entries: Vec<Entry>,
    pub selection: usize,
    pub marked: std::collections::HashSet<String>,
    pub next: Option<usize>,
    pub search: Option<(String, usize)>,
    pub form: Option<FilterForm>,
    pub error: Option<String>,
}

impl History {
    pub fn begin_search(&mut self) {
        self.search = Some((
            self.filters.search.clone(),
            self.filters.search.chars().count(),
        ));
    }

    pub fn restart(&mut self) -> ExtraRequest {
        self.entries.clear();
        self.marked.clear();
        self.selection = 0;
        self.next = None;
        self.fetch(0)
    }

    fn fetch(&mut self, offset: usize) -> ExtraRequest {
        self.error = None;
        ExtraRequest::History(Box::new(self.filters.clone()), offset)
    }

    pub fn apply(&mut self, result: BackendResult<HistoryPage>) {
        match result {
            Ok(page) => {
                if page.next.is_some()
                    && page.next == self.next
                    && page
                        .entries
                        .iter()
                        .all(|entry| self.entries.iter().any(|old| old.id == entry.id))
                {
                    self.error = Some("Could not advance the history page.".into());
                    self.next = None;
                    return;
                }
                self.next = page.next;
                let known: std::collections::HashSet<_> =
                    self.entries.iter().map(|entry| entry.id.clone()).collect();
                self.entries.extend(
                    page.entries
                        .into_iter()
                        .filter(|entry| !known.contains(&entry.id)),
                );
            }
            Err(message) => self.error = Some(message),
        }
    }

    fn key(&mut self, key: KeyEvent) -> Action {
        if let Some((text, caret)) = self.search.as_mut() {
            match key.code {
                KeyCode::Enter => {
                    self.filters.search = text.trim().to_owned();
                    self.search = None;
                    return Action::Run(self.restart());
                }
                KeyCode::Esc => self.search = None,
                _ => edit_text(text, caret, key),
            }
            return Action::None;
        }
        if let Some(form) = self.form.as_mut() {
            if key.code == KeyCode::Esc {
                self.form = None;
                return Action::None;
            }
            if key.code == KeyCode::Enter || save_key(key) {
                match form.draft.date_range() {
                    Ok(_) => {
                        if form.draft.project != self.filters.project
                            || form.draft.task != self.filters.task
                        {
                            form.draft.scope_label = None;
                        }
                        if !form.draft.project.is_empty() {
                            form.draft.without_project = false;
                        }
                        if !form.draft.task.is_empty() {
                            form.draft.without_task = false;
                        }
                        self.filters = form.draft.clone();
                        self.form = None;
                        return Action::Run(self.restart());
                    }
                    Err(message) => form.error = Some(message),
                }
                return Action::None;
            }
            let total = FILTER_FIELDS.len();
            match key.code {
                KeyCode::Tab | KeyCode::Down => {
                    form.field = (form.field + 1) % total;
                    form.caret = form.draft.value(form.field).chars().count();
                }
                KeyCode::BackTab | KeyCode::Up => {
                    form.field = (form.field + total - 1) % total;
                    form.caret = form.draft.value(form.field).chars().count();
                }
                KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right if form.field == total - 1 => {
                    form.draft.billable = match form.draft.billable {
                        None => Some(true),
                        Some(true) => Some(false),
                        Some(false) => None,
                    };
                }
                _ => {
                    if let Some(text) = form.draft.text_mut(form.field) {
                        edit_text(text, &mut form.caret, key);
                    }
                }
            }
            return Action::None;
        }

        match key.code {
            KeyCode::Char('/') => self.begin_search(),
            KeyCode::Char('f' | 'F') => {
                self.form = Some(FilterForm {
                    draft: self.filters.clone(),
                    field: 0,
                    caret: self.filters.from.chars().count(),
                    error: None,
                })
            }
            KeyCode::Char('x' | 'X') => {
                self.filters = Filters::default();
                return Action::Run(self.restart());
            }
            KeyCode::Char('l' | 'L') => {
                if let Some(offset) = self.next {
                    return Action::Run(self.fetch(offset));
                }
            }
            KeyCode::Char('r' | 'R') => return Action::Run(self.restart()),
            KeyCode::Char(' ') if key.kind == KeyEventKind::Press => {
                if let Some(entry) = self.entries.get(self.selection) {
                    if !self.marked.remove(&entry.id) {
                        self.marked.insert(entry.id.clone());
                    }
                }
            }
            KeyCode::Char('b' | 'B' | 'd' | 'D')
                if key.kind == KeyEventKind::Press && !self.marked.is_empty() =>
            {
                let selected = self
                    .entries
                    .iter()
                    .filter(|entry| self.marked.contains(&entry.id))
                    .cloned()
                    .collect();
                return Action::Scope(crate::commands::Scope::batch(
                    selected,
                    matches!(key.code, KeyCode::Char('d' | 'D')),
                ));
            }
            KeyCode::Char('d' | 'D') if key.kind == KeyEventKind::Press => {
                if let Some(entry) = self.entries.get(self.selection) {
                    return Action::Remove(Removal::entry(entry));
                }
            }
            KeyCode::Enter | KeyCode::Char('e' | 'E') => {
                if let Some(entry) = self.entries.get(self.selection) {
                    return Action::Entry(Box::new(entry.clone()), key.code != KeyCode::Enter);
                }
            }
            KeyCode::Esc => return Action::Close,
            _ => navigate(&mut self.selection, self.entries.len(), key.code),
        }
        Action::None
    }
}

fn navigate(index: &mut usize, len: usize, key: KeyCode) {
    let max = len.saturating_sub(1);
    *index = match key {
        KeyCode::Down | KeyCode::Char('j') => (*index + 1).min(max),
        KeyCode::Up | KeyCode::Char('k') => index.saturating_sub(1),
        KeyCode::PageDown => (*index + 10).min(max),
        KeyCode::PageUp => index.saturating_sub(10),
        KeyCode::Home => 0,
        KeyCode::End => max,
        _ => *index,
    };
}

#[derive(Default)]
pub struct AccountView {
    pub data: Option<Accounts>,
    pub organization: bool,
    pub selection: usize,
}

impl AccountView {
    pub fn managed_organization(&self) -> Option<&Organization> {
        let orgs = self.data.as_ref()?.organizations.as_ref().ok()?;
        if self.organization {
            orgs.get(self.selection).filter(|org| org.active)
        } else {
            orgs.iter().find(|org| org.active)
        }
    }

    fn key(&mut self, key: KeyEvent) -> Action {
        if key.code == KeyCode::Esc {
            return Action::Close;
        }
        let Some(data) = &self.data else {
            return Action::None;
        };
        let count = if self.organization {
            data.organizations.as_ref().map_or(0, Vec::len)
        } else {
            data.accounts.as_ref().map_or(0, Vec::len)
        };
        match key.code {
            KeyCode::Tab | KeyCode::BackTab => {
                self.organization = !self.organization;
                self.selection = 0;
            }
            KeyCode::Char('m' | 'M') if key.kind == KeyEventKind::Press => {
                if let Some(active) = self.managed_organization() {
                    return Action::Scope(Scope {
                        title: format!("Manage {}", active.name),
                        shortcuts: vec![
                            Shortcut::new(&["organization", "show"], "Organization settings"),
                            Shortcut::new(
                                &["organization", "update"],
                                "Edit organization settings",
                            ),
                            Shortcut::new(&["invitation", "list"], "List invitations"),
                            Shortcut::new(&["invitation", "create"], "Send invitation"),
                            Shortcut::new(&["invitation", "resend"], "Resend invitation"),
                            Shortcut::new(&["invitation", "delete"], "Revoke invitation"),
                        ],
                        entries: Vec::new(),
                        direct: false,
                        project: None,
                        organization: Some(active.id.clone()),
                    });
                }
            }
            KeyCode::Enter if !data.switch_blocked => {
                let target = if self.organization {
                    data.organizations
                        .as_ref()
                        .ok()
                        .and_then(|items| items.get(self.selection))
                        .filter(|org| !org.active)
                        .cloned()
                        .map(ContextSelection::Organization)
                } else {
                    data.accounts
                        .as_ref()
                        .ok()
                        .and_then(|items| items.get(self.selection))
                        .filter(|item| {
                            data.current
                                .account
                                .as_ref()
                                .is_none_or(|active| active.name != item.name)
                        })
                        .cloned()
                        .map(ContextSelection::Account)
                };
                if let Some(target) = target {
                    return Action::Run(ExtraRequest::Switch(target));
                }
            }
            _ => navigate(&mut self.selection, count, key.code),
        }
        Action::None
    }
}

pub struct StopAt {
    pub timer: Timer,
    pub text: String,
    pub caret: usize,
    pub error: Option<String>,
    day: NaiveDate,
}

impl StopAt {
    pub fn new(timer: Timer) -> Self {
        let now = Local::now();
        let text = now.format(DATE_INPUT).to_string();
        let caret = text.chars().count();
        Self {
            timer,
            text,
            caret,
            error: None,
            day: now.date_naive(),
        }
    }

    fn key(&mut self, key: KeyEvent) -> Action {
        if key.code == KeyCode::Esc {
            return Action::Close;
        }
        if key.code == KeyCode::Enter || save_key(key) {
            let text = self.text.trim();
            let expanded = NaiveTime::parse_from_str(text, "%H:%M")
                .or_else(|_| NaiveTime::parse_from_str(text, "%H:%M:%S"))
                .ok()
                .map(|time| self.day.and_time(time).format(DATE_INPUT).to_string());
            match parse_date("End", expanded.as_deref().unwrap_or(text), None) {
                Ok(end) if end > self.timer.start && end <= Utc::now() => {
                    return Action::Run(ExtraRequest::Stop(self.timer.clone(), end));
                }
                Ok(_) => {
                    self.error =
                        Some("End time must be after the start and at or before now.".into())
                }
                Err(message) => self.error = Some(message),
            }
        } else {
            edit_text(&mut self.text, &mut self.caret, key);
            self.error = None;
        }
        Action::None
    }
}

#[derive(Clone)]
pub struct TaskEdit {
    pub original: Option<Task>,
    pub name: String,
    pub estimate: String,
    pub done: bool,
    pub field: usize,
    pub caret: usize,
}

impl TaskEdit {
    fn new(original: Option<Task>) -> Self {
        let name = original
            .as_ref()
            .map_or(String::new(), |task| crate::work::plain_text(&task.name));
        let caret = name.chars().count();
        let estimate = original
            .as_ref()
            .and_then(|task| task.estimated_time)
            .map_or(String::new(), |seconds| seconds.to_string());
        let done = original.as_ref().is_some_and(|task| task.is_done);
        Self {
            original,
            name,
            estimate,
            done,
            field: 0,
            caret,
        }
    }
}

#[derive(Default)]
pub struct Projects {
    pub list: Vec<Project>,
    pub project_selection: usize,
    pub detail: Option<ProjectDetails>,
    pub task_selection: usize,
    pub form: Option<TaskEdit>,
    pub status_confirmation: Option<Task>,
    pub error: Option<String>,
}

impl Projects {
    fn management(&self) -> Scope {
        let project = self
            .detail
            .as_ref()
            .map(|detail| &detail.project)
            .or_else(|| self.list.get(self.project_selection));
        let task = self
            .detail
            .as_ref()
            .and_then(|detail| detail.tasks.get(self.task_selection));
        let mut shortcuts = vec![Shortcut::new(&["project", "create"], "Create project")];
        if let Some(project) = project {
            shortcuts.extend([
                Shortcut::new(&["project", "update"], "Edit project")
                    .with("id", project.id.clone()),
                Shortcut::new(&["project-member", "list"], "List project members")
                    .with("--project", project.id.clone()),
                Shortcut::new(&["project-member", "add"], "Add project member")
                    .with("--project", project.id.clone()),
                Shortcut::new(&["project-member", "update"], "Edit project member"),
                Shortcut::new(&["project-member", "remove"], "Remove project member"),
            ]);
            if self.detail.is_none() {
                shortcuts.push(
                    Shortcut::new(&["project", "delete"], "Delete project")
                        .with("id", project.id.clone()),
                );
            }
        }
        if let Some(task) = task {
            let mut move_task = Shortcut::new(&["task", "update"], "Move selected task")
                .with("id", task.id.clone());
            move_task.only = Some(&["--project"]);
            move_task.target = Some(format!("Task · {}", task.name));
            shortcuts.push(move_task);
        }
        Scope {
            title: project.map_or_else(
                || "Manage projects".into(),
                |project| format!("Manage {}", project.name),
            ),
            shortcuts,
            entries: Vec::new(),
            direct: false,
            project: project.map(|project| project.id.clone()),
            organization: None,
        }
    }

    fn key(&mut self, key: KeyEvent) -> Action {
        if let Some(task) = &self.status_confirmation {
            match key.code {
                KeyCode::Esc => {
                    self.status_confirmation = None;
                    self.error = None;
                }
                KeyCode::Enter if key.kind == KeyEventKind::Press => {
                    if let Some(detail) = &self.detail {
                        let mut edit = TaskEdit::new(Some(task.clone()));
                        edit.done = !task.is_done;
                        self.error = None;
                        return Action::Run(ExtraRequest::SaveTask(
                            detail.project.id.clone(),
                            Box::new(edit),
                        ));
                    }
                }
                _ => {}
            }
            return Action::None;
        }

        if let Some(form) = &mut self.form {
            match key.code {
                KeyCode::Esc => {
                    self.form = None;
                    self.error = None;
                }
                KeyCode::Tab | KeyCode::BackTab | KeyCode::Up | KeyCode::Down => {
                    form.field = 1 - form.field;
                    form.caret = if form.field == 0 {
                        &form.name
                    } else {
                        &form.estimate
                    }
                    .chars()
                    .count();
                }
                _ if save_key(key) || key.code == KeyCode::Enter => {
                    if form.name.trim().is_empty() {
                        self.error = Some("Enter a task name.".into());
                    } else if form.estimate.trim().is_empty()
                        && form
                            .original
                            .as_ref()
                            .is_some_and(|task| task.estimated_time.is_some())
                    {
                        self.error = Some("Enter 0 to reset the estimate.".into());
                    } else if let Some(detail) = &self.detail {
                        self.error = None;
                        return Action::Run(ExtraRequest::SaveTask(
                            detail.project.id.clone(),
                            Box::new(form.clone()),
                        ));
                    }
                }
                _ => {
                    let text = if form.field == 0 {
                        &mut form.name
                    } else {
                        &mut form.estimate
                    };
                    edit_text(text, &mut form.caret, key);
                    self.error = None;
                }
            }
            return Action::None;
        }

        if matches!(key.code, KeyCode::Char('m' | 'M')) && key.kind == KeyEventKind::Press {
            return Action::Scope(self.management());
        }

        if let Some(detail) = self.detail.as_ref() {
            let selected = detail.tasks.get(self.task_selection);
            match key.code {
                KeyCode::Esc => {
                    self.detail = None;
                    self.error = None;
                }
                KeyCode::Char('n' | 'N') if !detail.project.is_archived => {
                    self.form = Some(TaskEdit::new(None))
                }
                KeyCode::Char('e' | 'E') if !detail.project.is_archived => {
                    if let Some(task) = selected {
                        self.form = Some(TaskEdit::new(Some(task.clone())));
                    }
                }
                KeyCode::Char(' ')
                    if !detail.project.is_archived && key.kind == KeyEventKind::Press =>
                {
                    if let Some(task) = selected {
                        self.status_confirmation = Some(task.clone());
                        self.error = None;
                    }
                }
                KeyCode::Char('r' | 'R') => {
                    self.error = None;
                    return Action::Run(ExtraRequest::Project(detail.project.id.clone()));
                }
                _ => navigate(&mut self.task_selection, detail.tasks.len(), key.code),
            }
            return Action::None;
        }

        match key.code {
            KeyCode::Enter => {
                if let Some(project) = self.list.get(self.project_selection) {
                    self.error = None;
                    return Action::Run(ExtraRequest::Project(project.id.clone()));
                }
            }
            KeyCode::Char('r' | 'R') => return Action::Run(ExtraRequest::Projects),
            KeyCode::Esc => return Action::Close,
            _ => navigate(&mut self.project_selection, self.list.len(), key.code),
        }
        Action::None
    }

    pub fn apply_task(&mut self, result: BackendResult<Task>) {
        match result {
            Ok(task) => {
                self.form = None;
                self.status_confirmation = None;
                self.error = None;
                if let Some(detail) = self.detail.as_mut() {
                    let id = task.id.clone();
                    if let Some(previous) = detail.tasks.iter_mut().find(|item| item.id == id) {
                        *previous = task;
                    } else {
                        detail.tasks.push(task);
                    }
                    detail
                        .tasks
                        .sort_by_cached_key(|task| (task.is_done, task.name.to_lowercase()));
                    self.task_selection = detail
                        .tasks
                        .iter()
                        .position(|task| task.id == id)
                        .unwrap_or(0);
                }
            }
            Err(message) => self.error = Some(message),
        }
    }
}

fn save_key(key: KeyEvent) -> bool {
    key.code == KeyCode::Char('s') && key.modifiers.contains(KeyModifiers::CONTROL)
}

#[derive(Clone)]
pub struct Removal {
    pub id: String,
    pub description: String,
    pub local_timer: bool,
    pub error: Option<String>,
}

impl Removal {
    pub fn entry(entry: &Entry) -> Self {
        Self {
            id: entry.id.clone(),
            description: entry.description.clone().unwrap_or_default(),
            local_timer: false,
            error: None,
        }
    }

    pub fn timer(timer: &Timer) -> Self {
        Self {
            id: timer.key.id.clone(),
            description: timer.description.clone(),
            local_timer: true,
            error: None,
        }
    }

    pub fn title(&self) -> &'static str {
        if self.local_timer {
            "Discard local timer?"
        } else {
            "Delete time entry?"
        }
    }

    pub fn success(&self) -> &'static str {
        if self.local_timer {
            "Local timer discarded"
        } else {
            "Time entry deleted"
        }
    }

    pub fn command(&self) -> (&'static str, &'static str) {
        if self.local_timer {
            ("track", "cancel")
        } else {
            ("te", "delete")
        }
    }

    fn key(&self, key: KeyEvent) -> Action {
        match key.code {
            KeyCode::Esc => Action::Back,
            KeyCode::Enter if key.kind == KeyEventKind::Press => {
                Action::Run(ExtraRequest::Remove(self.clone()))
            }
            _ => Action::None,
        }
    }
}

pub enum ExtraView {
    History(History),
    Account(AccountView),
    Projects(Projects),
    StopAt(StopAt),
    Removal(Removal),
    Commands(crate::commands::Catalog),
    Report(crate::reports::Report),
}

impl ExtraView {
    pub fn key(&mut self, key: KeyEvent) -> Action {
        match self {
            Self::History(v) => v.key(key),
            Self::Account(v) => v.key(key),
            Self::Projects(v) => v.key(key),
            Self::StopAt(v) => v.key(key),
            Self::Removal(v) => v.key(key),
            Self::Commands(v) => v.key(key),
            Self::Report(v) => v.key(key),
        }
    }
}

pub enum Action {
    None,
    Close,
    Back,
    Scope(crate::commands::Scope),
    DrillDown(Box<Filters>),
    Remove(Removal),
    Run(ExtraRequest),
    Entry(Box<Entry>, bool),
}

pub enum ExtraRequest {
    History(Box<Filters>, usize),
    Accounts,
    Switch(ContextSelection),
    Projects,
    Project(String),
    SaveTask(String, Box<TaskEdit>),
    Stop(Timer, DateTime<Utc>),
    Remove(Removal),
    Catalog,
    Report(crate::reports::Criteria),
    Lookup(crate::commands::LookupTarget),
    Execute(crate::commands::Invocation),
}

impl ExtraRequest {
    pub fn writes(&self) -> bool {
        if let Self::Execute(command) = self {
            return command.effect != crate::commands::Effect::Read;
        }
        matches!(
            self,
            Self::Switch(_) | Self::SaveTask(_, _) | Self::Stop(_, _) | Self::Remove(_)
        )
    }

    pub fn run(self, backend: &Backend) -> ExtraUpdate {
        match self {
            Self::History(criteria, offset) => {
                ExtraUpdate::History(backend.history(&criteria, offset))
            }
            Self::Accounts => ExtraUpdate::Accounts(backend.accounts()),
            Self::Switch(target) => ExtraUpdate::Switched(backend.switch_context(target)),
            Self::Projects => ExtraUpdate::Projects(backend.projects()),
            Self::Project(id) => ExtraUpdate::Project(backend.project_details(&id)),
            Self::SaveTask(id, task) => ExtraUpdate::Task(backend.save_task(&id, &task)),
            Self::Catalog => ExtraUpdate::Catalog(backend.command_catalog()),
            Self::Report(criteria) => {
                ExtraUpdate::Report(crate::reports::fetch(backend, &criteria))
            }
            Self::Lookup(target) => ExtraUpdate::Lookup(target.load(backend)),
            Self::Execute(command) => {
                let scoped = command
                    .organization
                    .as_ref()
                    .map(|id| backend.for_organization(id));
                ExtraUpdate::Executed(
                    command.effect,
                    scoped
                        .as_ref()
                        .unwrap_or(backend)
                        .execute_command(&command.args),
                )
            }
            Self::Remove(target) => {
                let (group, command) = target.command();
                let result = backend
                    .json::<serde_json::Value>(&[
                        "--no-interactive",
                        group,
                        command,
                        "--json",
                        "--",
                        &target.id,
                    ])
                    .map(|_| ());
                ExtraUpdate::Removed(target, result)
            }
            Self::Stop(timer, end) => {
                let result = backend.stop_at(&timer, end);
                ExtraUpdate::Stopped(timer, result)
            }
        }
    }
}

pub enum ExtraUpdate {
    History(BackendResult<HistoryPage>),
    Accounts(Accounts),
    Switched(BackendResult<()>),
    Projects(BackendResult<Vec<Project>>),
    Project(BackendResult<ProjectDetails>),
    Task(BackendResult<Task>),
    Stopped(Timer, BackendResult<()>),
    Removed(Removal, BackendResult<()>),
    Catalog(BackendResult<Vec<crate::commands::Spec>>),
    Report(BackendResult<Vec<crate::reports::Row>>),
    Lookup(BackendResult<Vec<crate::backend::Choice>>),
    Executed(crate::commands::Effect, BackendResult<String>),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{Source, TimerKey};
    use chrono::TimeDelta;

    #[test]
    fn task_status_requires_a_separate_confirmation() {
        use crate::extra_backend::Project;

        let mut view = Projects {
            detail: Some(ProjectDetails {
                project: Project {
                    id: "project".into(),
                    name: "Demo project".into(),
                    color: None,
                    is_archived: false,
                    spent_time: 0,
                    estimated_time: None,
                },
                tasks: vec![Task {
                    id: "task".into(),
                    name: "Demo task".into(),
                    spent_time: 60,
                    estimated_time: Some(120),
                    is_done: false,
                }],
            }),
            ..Projects::default()
        };
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        assert!(matches!(view.key(key(KeyCode::Char(' '))), Action::None));
        assert!(matches!(view.key(key(KeyCode::Char(' '))), Action::None));
        assert!(!view.detail.as_ref().unwrap().tasks[0].is_done);
        assert!(matches!(view.key(key(KeyCode::Esc)), Action::None));
        assert!(view.status_confirmation.is_none());

        assert!(matches!(view.key(key(KeyCode::Char(' '))), Action::None));
        assert!(
            matches!(view.key(key(KeyCode::Enter)), Action::Run(ExtraRequest::SaveTask(project, task))
            if project == "project" && task.done && task.original.as_ref().unwrap().id == "task")
        );
    }

    #[test]
    fn history_marks_survive_loading_more_and_clear_on_reload() {
        let entry = |id: &str| -> Entry {
            serde_json::from_value(serde_json::json!({
                "id": id,
                "start": "2026-01-01T08:00:00Z",
                "end": "2026-01-01T09:00:00Z",
            }))
            .unwrap()
        };
        let mut history = History::default();
        history.apply(Ok(HistoryPage {
            entries: vec![entry("a")],
            next: Some(50),
        }));
        history.key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
        assert!(history.marked.contains("a"));
        history.apply(Ok(HistoryPage {
            entries: vec![entry("b")],
            next: None,
        }));
        assert!(history.marked.contains("a"));
        assert!(!history.marked.contains("b"));
        history.restart();
        assert!(history.marked.is_empty());
    }

    #[test]
    fn history_date_range_includes_the_through_day() {
        let filters = Filters {
            from: "2026-11-25".into(),
            to: "2026-11-25".into(),
            ..Filters::default()
        };
        let (Some(from), Some(until)) = filters.date_range().unwrap() else {
            panic!("Expected both boundaries");
        };
        assert_eq!(
            from.with_timezone(&Local).format("%F %T").to_string(),
            "2026-11-25 00:00:00"
        );
        assert_eq!(
            until.with_timezone(&Local).format("%F %T").to_string(),
            "2026-11-26 00:00:00"
        );
        assert!(Filters {
            to: "2026-11-24".into(),
            ..filters
        }
        .date_range()
        .is_err());
    }

    #[test]
    fn custom_stop_rejects_an_invalid_interval_before_requesting_a_write() {
        let now = Utc::now();
        let timer = Timer {
            key: TimerKey {
                source: Source::Local,
                id: "demo".into(),
            },
            description: "Demo".into(),
            project_id: None,
            start: now - TimeDelta::hours(2),
            stale: false,
            label: None,
        };
        let mut form = StopAt::new(timer);
        form.text = (now - TimeDelta::hours(3)).to_rfc3339();
        let key = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        assert!(matches!(form.key(key), Action::None));
        assert!(form.error.is_some());
        let target = now - TimeDelta::hours(1);
        form.text = target.to_rfc3339();
        assert!(matches!(form.key(key), Action::Run(ExtraRequest::Stop(_, end)) if end == target));
    }
}
