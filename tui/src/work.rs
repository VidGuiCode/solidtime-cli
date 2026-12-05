use crate::{
    app::display_text,
    backend::{BackendResult, Choice, Directory, Entry, Timer},
    extras::{AccountView, Action, ExtraRequest, ExtraView, History, Projects, StopAt},
};
use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use std::collections::HashMap;

pub const DATE_INPUT: &str = "%Y-%m-%d %H:%M:%S";

#[derive(Clone, Debug)]
pub enum Mode {
    Timer,
    Backfill,
    Edit(Entry),
}

#[derive(Clone)]
pub struct Draft {
    pub mode: Mode,
    pub description: String,
    pub project: Option<String>,
    pub task: Option<String>,
    pub tags: Vec<String>,
    pub billable: bool,
    pub local: bool,
    pub start: String,
    pub end: String,
}

impl Draft {
    fn new(mode: Mode, template: Option<&Entry>) -> Self {
        let now = Local::now();
        let interval = (
            (now - chrono::TimeDelta::minutes(30)).naive_local(),
            now.naive_local(),
        );
        let (start, end) = match &mode {
            Mode::Edit(entry) => (
                entry.start.with_timezone(&Local).naive_local(),
                entry
                    .end
                    .map_or(interval.1, |end| end.with_timezone(&Local).naive_local()),
            ),
            _ => interval,
        };
        Self {
            mode,
            description: template
                .and_then(|entry| entry.description.as_deref())
                .map(plain_text)
                .unwrap_or_default(),
            project: template.and_then(|entry| entry.project_id.clone()),
            task: template.and_then(|entry| entry.task_id.clone()),
            tags: template.map(|entry| entry.tags.clone()).unwrap_or_default(),
            billable: template.is_some_and(|entry| entry.billable),
            local: false,
            start: start.format(DATE_INPUT).to_string(),
            end: end.format(DATE_INPUT).to_string(),
        }
    }

    pub fn times(&self) -> BackendResult<Option<(DateTime<Utc>, DateTime<Utc>)>> {
        if matches!(self.mode, Mode::Timer) {
            return Ok(None);
        }
        let original = match &self.mode {
            Mode::Edit(entry) => (Some(entry.start), entry.end),
            _ => (None, None),
        };
        let start = parse_date("Start", &self.start, original.0)?;
        let end = parse_date("End", &self.end, original.1)?;
        if end <= start && !(original == (Some(start), Some(end)) && start == end) {
            return Err("End must be after start.".into());
        }
        Ok(Some((start, end)))
    }

    fn validate(&self) -> BackendResult<()> {
        if self.description.trim().is_empty()
            && !matches!(&self.mode, Mode::Edit(entry)
            if entry.description.as_deref().unwrap_or_default().trim().is_empty())
        {
            return Err("Enter a description.".into());
        }
        if matches!(&self.mode, Mode::Edit(entry) if !entry.tags.is_empty() && self.tags.is_empty())
        {
            return Err("The Solidtime CLI requires at least one tag when editing tags.".into());
        }
        self.times().map(|_| ())
    }

    pub fn success(&self) -> &'static str {
        match self.mode {
            Mode::Timer if self.local => "Local timer started",
            Mode::Timer => "Server timer started",
            Mode::Backfill => "Entry logged",
            Mode::Edit(_) => "Entry updated",
        }
    }
}

pub(crate) fn plain_text(text: &str) -> String {
    text.chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect()
}

pub(crate) fn parse_date(
    label: &str,
    input: &str,
    original: Option<DateTime<Utc>>,
) -> BackendResult<DateTime<Utc>> {
    let input = input.trim();
    if let Some(value) =
        original.filter(|value| value.with_timezone(&Local).format(DATE_INPUT).to_string() == input)
    {
        return Ok(value);
    }
    if let Ok(value) = DateTime::parse_from_rfc3339(input) {
        return Ok(value.with_timezone(&Utc));
    }
    let value = NaiveDateTime::parse_from_str(input, DATE_INPUT)
        .or_else(|_| NaiveDateTime::parse_from_str(input, "%Y-%m-%d %H:%M"))
        .map_err(|_| format!("{label}: use YYYY-MM-DD HH:MM or include an ISO 8601 offset."))?;
    Local
        .from_local_datetime(&value)
        .single()
        .map(|value| value.with_timezone(&Utc))
        .ok_or_else(|| {
            format!("{label}: this local time is ambiguous or unavailable. Use an ISO 8601 offset.")
        })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Field {
    Description,
    Project,
    Task,
    Tags,
    Billable,
    Source,
    Start,
    End,
    Submit,
}

impl Field {
    pub fn label(self) -> &'static str {
        match self {
            Self::Description => "Description",
            Self::Project => "Project",
            Self::Task => "Task",
            Self::Tags => "Tags",
            Self::Billable => "Billable",
            Self::Source => "Timer type",
            Self::Start => "Start",
            Self::End => "End",
            Self::Submit => "",
        }
    }
}

const TIMER_FIELDS: &[Field] = &[
    Field::Description,
    Field::Project,
    Field::Task,
    Field::Tags,
    Field::Billable,
    Field::Source,
    Field::Submit,
];
const ENTRY_FIELDS: &[Field] = &[
    Field::Description,
    Field::Project,
    Field::Task,
    Field::Tags,
    Field::Billable,
    Field::Start,
    Field::End,
    Field::Submit,
];

pub struct Picker {
    pub field: Field,
    pub query: String,
    pub selected: usize,
}

pub struct Form {
    pub draft: Draft,
    pub focused: usize,
    pub caret: usize,
    pub picker: Option<Picker>,
    pub error: Option<String>,
}

impl Form {
    fn new(mode: Mode, template: Option<&Entry>) -> Self {
        let draft = Draft::new(mode, template);
        let caret = draft.description.chars().count();
        Self {
            draft,
            focused: 0,
            caret,
            picker: None,
            error: None,
        }
    }

    pub fn fields(&self) -> &'static [Field] {
        if matches!(self.draft.mode, Mode::Timer) {
            TIMER_FIELDS
        } else {
            ENTRY_FIELDS
        }
    }

    pub fn title(&self) -> &'static str {
        match self.draft.mode {
            Mode::Timer => "New timer",
            Mode::Backfill => "Log past time",
            Mode::Edit(_) => "Edit entry",
        }
    }

    pub fn submit_label(&self) -> &'static str {
        match self.draft.mode {
            Mode::Timer => "Start timer",
            Mode::Backfill => "Log entry",
            Mode::Edit(_) => "Save changes",
        }
    }

    fn focus(&mut self, index: usize) {
        self.focused = index;
        self.caret = match self.fields()[index] {
            Field::Description => self.draft.description.chars().count(),
            Field::Start => self.draft.start.chars().count(),
            Field::End => self.draft.end.chars().count(),
            _ => 0,
        };
    }

    fn apply_choice(&mut self, field: Field, choice: Option<String>) {
        match field {
            Field::Project => {
                if self.draft.project != choice {
                    self.draft.task = None;
                    self.draft.project = choice;
                }
            }
            Field::Task => self.draft.task = choice,
            Field::Tags => {
                if let Some(id) = choice {
                    if let Some(index) = self.draft.tags.iter().position(|tag| *tag == id) {
                        self.draft.tags.remove(index);
                    } else {
                        self.draft.tags.push(id);
                    }
                }
            }
            _ => {}
        }
    }

    fn submit(&mut self) -> Option<Request> {
        match self.draft.validate() {
            Ok(()) => Some(Request::Save(Box::new(self.draft.clone()))),
            Err(message) => {
                self.error = Some(message);
                None
            }
        }
    }

    fn key(&mut self, key: KeyEvent, directory: Option<&Directory>) -> Option<Request> {
        if let Some(picker) = &mut self.picker {
            match key.code {
                KeyCode::Esc | KeyCode::Tab => self.picker = None,
                KeyCode::Up => picker.selected = picker.selected.saturating_sub(1),
                KeyCode::Down => {
                    let count = picker_rows(directory, &self.draft, picker).len();
                    picker.selected = (picker.selected + 1).min(count.saturating_sub(1));
                }
                KeyCode::Enter => {
                    let field = picker.field;
                    let rows = picker_rows(directory, &self.draft, picker);
                    if let Some((choice, _)) = rows.get(picker.selected) {
                        self.apply_choice(field, choice.clone());
                        if field != Field::Tags {
                            self.picker = None;
                        }
                        self.error = None;
                    }
                }
                KeyCode::Backspace => {
                    picker.query.pop();
                    picker.selected = 0;
                }
                KeyCode::Char(ch) if printable(ch, key.modifiers) => {
                    picker.query.push(ch);
                    picker.selected = 0;
                }
                _ => {}
            }
            return None;
        }

        if key.code == KeyCode::Char('s') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return self.submit();
        }
        let field = self.fields()[self.focused];
        let length = self.fields().len();
        match key.code {
            KeyCode::Tab | KeyCode::Down => self.focus((self.focused + 1) % length),
            KeyCode::BackTab | KeyCode::Up => self.focus((self.focused + length - 1) % length),
            KeyCode::Enter => match field {
                Field::Submit => return self.submit(),
                Field::Project | Field::Task | Field::Tags => {
                    if directory.is_none() {
                        self.error =
                            Some("Project, task and tag choices could not be loaded.".into());
                    } else {
                        self.picker = Some(Picker {
                            field,
                            query: String::new(),
                            selected: 0,
                        });
                        self.error = None;
                    }
                }
                Field::Source => self.draft.local = !self.draft.local,
                Field::Billable => self.draft.billable = !self.draft.billable,
                _ => self.focus((self.focused + 1) % length),
            },
            _ => {
                let text = match field {
                    Field::Description => &mut self.draft.description,
                    Field::Start => &mut self.draft.start,
                    Field::End => &mut self.draft.end,
                    Field::Source | Field::Billable => {
                        if matches!(
                            key.code,
                            KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right
                        ) {
                            if field == Field::Source {
                                self.draft.local = !self.draft.local;
                            } else {
                                self.draft.billable = !self.draft.billable;
                            }
                        }
                        return None;
                    }
                    _ => return None,
                };
                edit_text(text, &mut self.caret, key);
                self.error = None;
            }
        }
        None
    }
}

fn printable(ch: char, modifiers: KeyModifiers) -> bool {
    !ch.is_control() && !modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
}

pub(crate) fn edit_text(text: &mut String, caret: &mut usize, key: KeyEvent) {
    if key.code == KeyCode::Char('u') && key.modifiers.contains(KeyModifiers::CONTROL) {
        text.clear();
        *caret = 0;
        return;
    }
    let count = text.chars().count();
    let byte = |index| {
        text.char_indices()
            .nth(index)
            .map_or(text.len(), |(byte, _)| byte)
    };
    match key.code {
        KeyCode::Left => *caret = caret.saturating_sub(1),
        KeyCode::Right => *caret = (*caret + 1).min(count),
        KeyCode::Home => *caret = 0,
        KeyCode::End => *caret = count,
        KeyCode::Backspace if *caret > 0 => {
            text.replace_range(byte(*caret - 1)..byte(*caret), "");
            *caret -= 1;
        }
        KeyCode::Delete if *caret < count => {
            text.remove(byte(*caret));
        }
        KeyCode::Char(ch) if printable(ch, key.modifiers) => {
            text.insert(byte(*caret), ch);
            *caret += 1;
        }
        _ => {}
    }
}

pub fn picker_rows(
    directory: Option<&Directory>,
    draft: &Draft,
    picker: &Picker,
) -> Vec<(Option<String>, String)> {
    let Some(directory) = directory else {
        return Vec::new();
    };
    let choices = match picker.field {
        Field::Project => &directory.projects,
        Field::Task => &directory.tasks,
        Field::Tags => &directory.tags,
        _ => return Vec::new(),
    };
    let query = picker.query.to_lowercase();
    let mut rows: Vec<_> = choices
        .iter()
        .filter(|choice| match picker.field {
            Field::Project => !choice.is_archived || draft.project.as_ref() == Some(&choice.id),
            Field::Task => choice.project_id == draft.project,
            _ => true,
        })
        .filter(|choice| choice.name.to_lowercase().contains(&query))
        .map(|choice| (Some(choice.id.clone()), display_text(&choice.name)))
        .collect();
    if query.is_empty() && picker.field != Field::Tags {
        rows.insert(
            0,
            (None, format!("No {}", picker.field.label().to_lowercase())),
        );
    }
    rows
}

pub fn choice_name<'a>(choices: Option<&'a [Choice]>, id: Option<&str>) -> &'a str {
    match id {
        Some(id) => choices
            .and_then(|items| items.iter().find(|choice| choice.id == id))
            .map_or("Unknown", |choice| choice.name.as_str()),
        None => "None",
    }
}

pub fn tag_names(directory: Option<&Directory>, ids: &[String]) -> String {
    if ids.is_empty() {
        return "None".into();
    }
    ids.iter()
        .map(|id| choice_name(directory.map(|d| d.tags.as_slice()), Some(id)))
        .collect::<Vec<_>>()
        .join(", ")
}

pub struct Week {
    pub start: NaiveDate,
    pub days: [u64; 7],
    pub projects: HashMap<Option<String>, u64>,
}

impl Week {
    pub fn containing(date: NaiveDate) -> Self {
        Self::new(date - Days::new(date.weekday().num_days_from_monday().into()))
    }

    pub fn new(start: NaiveDate) -> Self {
        Self {
            start,
            days: [0; 7],
            projects: HashMap::new(),
        }
    }

    pub fn end(&self) -> NaiveDate {
        self.start + Days::new(7)
    }

    pub fn total(&self) -> u64 {
        self.days.iter().copied().fold(0, u64::saturating_add)
    }

    pub fn add(&mut self, entry: &Entry) {
        if entry.end.is_none() {
            return;
        }
        let date = entry.start.with_timezone(&Local).date_naive();
        let offset = (date - self.start).num_days();
        if let Some(day) = usize::try_from(offset)
            .ok()
            .and_then(|i| self.days.get_mut(i))
        {
            let seconds = entry.duration();
            *day = day.saturating_add(seconds);
            if seconds > 0 {
                let project = self.projects.entry(entry.project_id.clone()).or_default();
                *project = project.saturating_add(seconds);
            }
        }
    }
}

pub(crate) fn local_midnight(date: NaiveDate) -> BackendResult<DateTime<Utc>> {
    Local
        .from_local_datetime(&date.and_time(chrono::NaiveTime::MIN))
        .earliest()
        .map(|time| time.with_timezone(&Utc))
        .ok_or_else(|| "Could not determine the start of a local day.".to_owned())
}

pub enum View {
    Extra(Box<ExtraView>),
    Form(Box<Form>),
    Activity {
        selected: NaiveDate,
        graph: bool,
    },
    Team {
        scroll: usize,
    },
    Details {
        entry: Entry,
        scroll: u16,
    },
    Week {
        start: NaiveDate,
        data: Option<Week>,
        scroll: usize,
        error: Option<String>,
    },
}

pub enum Request {
    Directory,
    Save(Box<Draft>),
    Week(NaiveDate),
    Extra(Box<ExtraRequest>),
}

#[derive(Default)]
pub struct Work {
    pub view: Option<View>,
    history_return: Option<Box<ExtraView>>,
    command_return: Option<Box<ExtraView>>,
    report_return: Option<Box<ExtraView>>,
    pub directory: Option<Directory>,
    pub loading: bool,
    pub saving: bool,
    pub directory_error: Option<String>,
}

impl Work {
    pub fn open_form(&mut self, mode: Mode, template: Option<&Entry>) -> Option<Request> {
        self.view = Some(View::Form(Box::new(Form::new(mode, template))));
        self.ensure_directory()
    }

    pub fn open_details(&mut self, entry: Entry) -> Option<Request> {
        self.view = Some(View::Details { entry, scroll: 0 });
        self.ensure_directory()
    }

    pub fn open_week(&mut self) -> Request {
        let today = Local::now().date_naive();
        self.set_week(Week::containing(today).start)
    }

    pub fn open_history(&mut self) -> Request {
        self.open_filtered_history(crate::extras::Filters::default())
    }

    fn open_filtered_history(&mut self, filters: crate::extras::Filters) -> Request {
        let mut history = History {
            filters,
            ..History::default()
        };
        let request = history.restart();
        self.view = Some(View::Extra(Box::new(ExtraView::History(history))));
        Request::Extra(Box::new(request))
    }

    pub fn open_history_search(&mut self) {
        let mut history = History::default();
        history.begin_search();
        self.view = Some(View::Extra(Box::new(ExtraView::History(history))));
    }

    pub fn open_report(&mut self) -> Request {
        let mut report = crate::reports::Report::default();
        let request = report.refresh();
        self.view = Some(View::Extra(Box::new(ExtraView::Report(report))));
        Request::Extra(Box::new(request))
    }

    pub fn invalidate_saved_report(&mut self) {
        if let Some(ExtraView::Report(report)) = self.report_return.as_deref_mut() {
            report.invalidate();
        }
    }

    pub fn refresh_visible_report(&mut self) -> Option<Request> {
        if self.loading || self.saving {
            return None;
        }
        let ExtraView::Report(report) = self.extra_mut()? else {
            return None;
        };
        report
            .refresh_if_stale()
            .map(|request| Request::Extra(Box::new(request)))
    }

    fn close_extra(&mut self) -> Option<Request> {
        self.view = self.report_return.take().map(View::Extra);
        self.refresh_visible_report()
    }

    pub fn open_accounts(&mut self) -> Request {
        self.view = Some(View::Extra(Box::new(ExtraView::Account(
            AccountView::default(),
        ))));
        Request::Extra(Box::new(ExtraRequest::Accounts))
    }

    pub fn open_projects(&mut self) -> Request {
        self.view = Some(View::Extra(Box::new(ExtraView::Projects(
            Projects::default(),
        ))));
        Request::Extra(Box::new(ExtraRequest::Projects))
    }

    pub fn open_commands(&mut self) -> Request {
        self.view = Some(View::Extra(Box::new(ExtraView::Commands(
            crate::commands::Catalog::default(),
        ))));
        Request::Extra(Box::new(ExtraRequest::Catalog))
    }

    fn open_command_scope(&mut self, scope: crate::commands::Scope) -> Request {
        if let Some(View::Extra(previous)) = self.view.take() {
            self.command_return = Some(previous);
        }
        self.view = Some(View::Extra(Box::new(ExtraView::Commands(
            crate::commands::Catalog::scoped(scope),
        ))));
        Request::Extra(Box::new(ExtraRequest::Catalog))
    }

    fn close_command_scope(&mut self) -> Option<Request> {
        let changed =
            matches!(self.extra_mut(), Some(ExtraView::Commands(catalog)) if catalog.changed);
        self.view = self.command_return.take().map(View::Extra);
        if !changed {
            return None;
        }
        let request = match self.extra_mut()? {
            ExtraView::History(history) => history.restart(),
            ExtraView::Projects(projects) => match &projects.detail {
                Some(detail) => ExtraRequest::Project(detail.project.id.clone()),
                None => ExtraRequest::Projects,
            },
            ExtraView::Account(_) => ExtraRequest::Accounts,
            _ => return None,
        };
        Some(Request::Extra(Box::new(request)))
    }

    pub fn open_removal(&mut self, target: crate::extras::Removal) {
        self.view = Some(View::Extra(Box::new(ExtraView::Removal(target))));
    }

    pub fn open_stop_at(&mut self, timer: Timer) {
        self.view = Some(View::Extra(Box::new(ExtraView::StopAt(StopAt::new(timer)))));
    }

    pub fn resume_history(&mut self, reload: bool) -> Option<Request> {
        self.view = self.history_return.take().map(View::Extra);
        if reload {
            if let Some(ExtraView::History(history)) = self.extra_mut() {
                return Some(Request::Extra(Box::new(history.restart())));
            }
        }
        None
    }

    pub fn extra_mut(&mut self) -> Option<&mut ExtraView> {
        match self.view.as_mut() {
            Some(View::Extra(extra)) => Some(extra),
            _ => None,
        }
    }

    fn ensure_directory(&self) -> Option<Request> {
        self.directory.is_none().then_some(Request::Directory)
    }

    fn set_week(&mut self, start: NaiveDate) -> Request {
        self.view = Some(View::Week {
            start,
            data: None,
            scroll: 0,
            error: None,
        });
        Request::Week(start)
    }

    pub fn key(&mut self, key: KeyEvent) -> Option<Request> {
        if self.saving {
            return None;
        }
        if let Some(View::Extra(extra)) = self.view.as_mut() {
            if self.loading {
                if key.code == KeyCode::Esc {
                    if let ExtraView::Commands(catalog) = extra.as_mut() {
                        if let Some(form) = catalog.form.as_mut() {
                            if form.lookup.take().is_some() {
                                return None;
                            }
                        }
                    }
                    if matches!(extra.as_ref(), ExtraView::Commands(catalog) if catalog.scope.is_some())
                    {
                        return self.close_command_scope();
                    }
                    return self.close_extra();
                }
                return None;
            }
            return match extra.key(key) {
                Action::None => None,
                Action::Close => self.close_extra(),
                Action::Back if matches!(extra.as_ref(), ExtraView::Commands(_)) => {
                    self.close_command_scope()
                }
                Action::Back => self.resume_history(false),
                Action::Scope(scope) => Some(self.open_command_scope(scope)),
                Action::DrillDown(filters) => {
                    if let Some(View::Extra(report)) = self.view.take() {
                        self.report_return = Some(report);
                    }
                    Some(self.open_filtered_history(*filters))
                }
                Action::Remove(target) => {
                    if let Some(View::Extra(extra)) = self.view.take() {
                        self.history_return = Some(extra);
                    }
                    self.open_removal(target);
                    None
                }
                Action::Run(request) => Some(Request::Extra(Box::new(request))),
                Action::Entry(entry, edit) => {
                    if let Some(View::Extra(extra)) = self.view.take() {
                        self.history_return = Some(extra);
                    }
                    if edit {
                        self.open_form(Mode::Edit((*entry).clone()), Some(&entry))
                    } else {
                        self.open_details(*entry)
                    }
                }
            };
        }
        let in_picker = matches!(&self.view, Some(View::Form(form)) if form.picker.is_some());
        if key.code == KeyCode::Esc && !in_picker {
            return self.resume_history(false);
        }
        match self.view.as_mut()? {
            View::Extra(_) => None,
            View::Team { scroll } => {
                match key.code {
                    KeyCode::Up => *scroll = scroll.saturating_sub(1),
                    KeyCode::Down => *scroll = scroll.saturating_add(1),
                    KeyCode::PageUp => *scroll = scroll.saturating_sub(5),
                    KeyCode::PageDown => *scroll = scroll.saturating_add(5),
                    _ => {}
                }
                None
            }
            View::Activity { selected, graph } => {
                let today = Local::now().date_naive();
                let offset = match key.code {
                    KeyCode::Up => -1,
                    KeyCode::Down => 1,
                    KeyCode::Left => -7,
                    KeyCode::Right => 7,
                    KeyCode::Tab | KeyCode::BackTab => {
                        *graph = !*graph;
                        return None;
                    }
                    _ => return None,
                };
                let first = crate::activity::Activity::start(today);
                *selected = (*selected + chrono::TimeDelta::days(offset)).clamp(first, today);
                None
            }
            View::Form(form) => {
                if self.loading
                    && (key.code == KeyCode::Enter || key.modifiers.contains(KeyModifiers::CONTROL))
                {
                    return None;
                }
                form.key(key, self.directory.as_ref())
            }
            View::Details { entry, scroll } => {
                let entry = entry.clone();
                match key.code {
                    KeyCode::Char('r' | 'R') if !self.loading => {
                        self.open_form(Mode::Timer, Some(&entry))
                    }
                    KeyCode::Char('e' | 'E') if !self.loading => {
                        self.open_form(Mode::Edit(entry.clone()), Some(&entry))
                    }
                    KeyCode::Char('d' | 'D')
                        if !self.loading && key.kind == KeyEventKind::Press =>
                    {
                        self.open_removal(crate::extras::Removal::entry(&entry));
                        None
                    }
                    KeyCode::Up | KeyCode::PageUp => {
                        *scroll =
                            scroll.saturating_sub(if key.code == KeyCode::PageUp { 5 } else { 1 });
                        None
                    }
                    KeyCode::Down | KeyCode::PageDown => {
                        *scroll = scroll.saturating_add(if key.code == KeyCode::PageDown {
                            5
                        } else {
                            1
                        });
                        None
                    }
                    _ => None,
                }
            }
            View::Week {
                start,
                data,
                scroll,
                ..
            } => {
                match key.code {
                    KeyCode::Right | KeyCode::Left if !self.loading => {
                        let start = if key.code == KeyCode::Right {
                            *start + Days::new(7)
                        } else {
                            *start - Days::new(7)
                        };
                        return Some(self.set_week(start));
                    }
                    KeyCode::Up => *scroll = scroll.saturating_sub(1),
                    KeyCode::Down => {
                        let max = data
                            .as_ref()
                            .map_or(0, |week| 8 + week.projects.len().max(1));
                        *scroll = (*scroll + 1).min(max);
                    }
                    _ => {}
                }
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn week_counts_completed_entries_on_their_local_start_day() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 23).unwrap();
        let mut week = Week::new(day);
        let next_day = local_midnight(day + Days::new(1)).unwrap();
        let hour = chrono::TimeDelta::hours(1);
        let mut entry: Entry = serde_json::from_value(serde_json::json!({
            "id": "entry-a",
            "start": next_day - hour,
            "end": next_day + hour,
            "project_id": "project-a",
        }))
        .unwrap();

        week.add(&entry);
        entry.end = None;
        week.add(&entry);
        assert_eq!(week.days, [7200, 0, 0, 0, 0, 0, 0]);
        assert_eq!(week.projects[&Some("project-a".into())], 7200);
    }

    #[test]
    fn editing_keeps_the_original_instant_when_field_text_is_unchanged() {
        let instant = DateTime::parse_from_rfc3339("2026-10-25T01:30:00.123Z")
            .unwrap()
            .with_timezone(&Utc);
        let input = instant.with_timezone(&Local).format(DATE_INPUT).to_string();
        assert_eq!(parse_date("Start", &input, Some(instant)), Ok(instant));
        assert_eq!(
            parse_date("Start", "2026-10-25T02:30:00+01:00", None)
                .unwrap()
                .timestamp(),
            instant.timestamp()
        );
    }
}
