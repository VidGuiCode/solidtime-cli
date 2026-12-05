use crate::{
    backend::{Backend, BackendResult, Choice, Entry},
    extras::{Action, ExtraRequest},
    work::edit_text,
};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    Read,
    Write,
    Context,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Argument,
    Option,
    Flag,
    Global,
}

#[derive(Clone, Deserialize)]
pub struct Field {
    pub name: String,
    pub help: String,
    pub kind: Kind,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub multiple: bool,
    #[serde(default)]
    pub secret: bool,
}

impl Field {
    pub fn toggle(&self) -> bool {
        matches!(self.kind, Kind::Flag | Kind::Global)
    }

    fn values(&self, value: &str) -> Result<Vec<String>, String> {
        if value.is_empty() {
            return Ok(Vec::new());
        }
        if !self.multiple {
            return Ok(vec![value.to_owned()]);
        }
        if value.trim_start().starts_with('[') {
            return serde_json::from_str(value).map_err(|_| {
                format!(
                    "Enter comma-separated values or a JSON array for {}.",
                    self.name
                )
            });
        }
        Ok(value
            .split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_owned)
            .collect())
    }
}

#[derive(Clone, Deserialize)]
pub struct Spec {
    pub path: Vec<String>,
    pub description: String,
    pub fields: Vec<Field>,
    pub effect: Effect,
}

fn matching_choice<'a>(choices: &'a [Choice], value: &str) -> Option<&'a Choice> {
    if let Some(exact) = choices.iter().find(|choice| choice.id == value) {
        return Some(exact);
    }
    let name = value.to_lowercase();
    let mut matches = choices
        .iter()
        .filter(|choice| choice.name.to_lowercase() == name);
    let choice = matches.next()?;
    matches.next().is_none().then_some(choice)
}

#[derive(Clone)]
pub enum LookupTarget {
    Resource(&'static str),
    ProjectTasks(Vec<String>),
    Invitations(Option<String>),
    Assignments(String),
}

impl LookupTarget {
    pub fn title(&self) -> &'static str {
        match self {
            Self::Resource(name) => name,
            Self::ProjectTasks(_) => "tasks",
            Self::Invitations(_) => "invitations",
            Self::Assignments(_) => "project members",
        }
    }

    pub fn load(&self, backend: &Backend) -> BackendResult<Vec<Choice>> {
        #[derive(Deserialize)]
        struct Invitation {
            id: String,
            email: String,
        }
        #[derive(Deserialize)]
        struct Assignment {
            id: String,
            member_id: String,
        }
        let mut choices: Vec<Choice> = match self {
            Self::Resource(name) => return backend.choices(name),
            Self::ProjectTasks(projects) => {
                let available = backend.choices("projects")?;
                let ids = projects
                    .iter()
                    .map(|project| {
                        matching_choice(&available, project)
                            .map(|choice| choice.id.as_str())
                            .ok_or_else(|| {
                                format!("Choose an unambiguous project for {project:?}.")
                            })
                    })
                    .collect::<Result<std::collections::HashSet<_>, _>>()?;
                let mut tasks = backend.choices("tasks")?;
                tasks.retain(|task| {
                    task.project_id
                        .as_deref()
                        .is_some_and(|id| ids.contains(id))
                });
                return Ok(tasks);
            }
            Self::Invitations(organization) => {
                let scoped = organization.as_ref().map(|id| backend.for_organization(id));
                let rows: Vec<Invitation> = scoped.as_ref().unwrap_or(backend).json(&[
                    "--no-interactive",
                    "invitation",
                    "list",
                    "--json",
                ])?;
                rows.into_iter()
                    .map(|row| Choice {
                        id: row.id,
                        name: row.email,
                        project_id: None,
                        color: None,
                        is_archived: false,
                    })
                    .collect()
            }
            Self::Assignments(id) => {
                let rows: Vec<Assignment> = backend.json(&[
                    "--no-interactive",
                    "project-member",
                    "list",
                    "--project",
                    id,
                    "--json",
                ])?;
                let members = backend.choices("members")?;
                rows.into_iter()
                    .map(|row| {
                        let name = members
                            .iter()
                            .find(|member| member.id == row.member_id)
                            .map_or(row.member_id, |member| member.name.clone());
                        Choice {
                            id: row.id,
                            name,
                            project_id: Some(id.clone()),
                            color: None,
                            is_archived: false,
                        }
                    })
                    .collect()
            }
        };
        choices
            .sort_by_cached_key(|choice: &Choice| (choice.name.to_lowercase(), choice.id.clone()));
        Ok(choices)
    }
}

pub struct Lookup {
    pub target: LookupTarget,
    pub options: Vec<Choice>,
    pub query: String,
    pub caret: usize,
    pub selection: usize,
    pub multiple: bool,
    pub checked: std::collections::HashSet<String>,
    pub unresolved: Vec<String>,
    initial: Vec<String>,
    selection_changed: bool,
    pub error: Option<String>,
}

impl Lookup {
    pub fn filtered(&self) -> Vec<&Choice> {
        let query = self.query.to_lowercase();
        self.options
            .iter()
            .filter(|choice| {
                choice.name.to_lowercase().contains(&query) || choice.id.contains(&query)
            })
            .collect()
    }

    fn load(&mut self, choices: Vec<Choice>) {
        for value in std::mem::take(&mut self.initial) {
            if let Some(choice) = matching_choice(&choices, &value) {
                if self.multiple {
                    self.checked.insert(choice.id.clone());
                } else if let Some(index) = choices.iter().position(|item| item.id == choice.id) {
                    self.selection = index;
                }
            } else if self.multiple && !self.unresolved.contains(&value) {
                self.unresolved.push(value);
            }
        }
        self.options = choices;
    }

    fn key(&mut self, key: KeyEvent) -> Option<Vec<Choice>> {
        match key.code {
            KeyCode::Up => self.selection = self.selection.saturating_sub(1),
            KeyCode::Down => {
                self.selection = (self.selection + 1).min(self.filtered().len().saturating_sub(1))
            }
            KeyCode::Tab if self.multiple && key.kind == KeyEventKind::Press => {
                if let Some(id) = self
                    .filtered()
                    .get(self.selection)
                    .map(|choice| choice.id.clone())
                {
                    self.selection_changed = true;
                    if !self.checked.remove(&id) {
                        self.checked.insert(id);
                    }
                }
            }
            KeyCode::Enter if key.kind == KeyEventKind::Press => {
                if self.multiple
                    && (self.selection_changed
                        || !self.checked.is_empty()
                        || !self.unresolved.is_empty())
                {
                    return Some(
                        self.options
                            .iter()
                            .filter(|choice| self.checked.contains(&choice.id))
                            .cloned()
                            .collect(),
                    );
                }
                return self
                    .filtered()
                    .get(self.selection)
                    .map(|choice| vec![(*choice).clone()]);
            }
            _ => {
                let before = self.query.clone();
                edit_text(&mut self.query, &mut self.caret, key);
                if before != self.query {
                    self.selection = 0;
                }
            }
        }
        None
    }
}

pub struct Shortcut {
    pub path: &'static [&'static str],
    pub label: &'static str,
    pub preset: Vec<(&'static str, String)>,
    pub only: Option<&'static [&'static str]>,
    pub target: Option<String>,
}

impl Shortcut {
    pub fn new(path: &'static [&'static str], label: &'static str) -> Self {
        Self {
            path,
            label,
            preset: Vec::new(),
            only: None,
            target: None,
        }
    }

    pub fn with(mut self, name: &'static str, value: String) -> Self {
        self.preset.push((name, value));
        self
    }

    fn matches(&self, spec: &Spec) -> bool {
        spec.path
            .iter()
            .map(String::as_str)
            .eq(self.path.iter().copied())
    }
}

pub struct Scope {
    pub title: String,
    pub shortcuts: Vec<Shortcut>,
    pub entries: Vec<Entry>,
    pub direct: bool,
    pub project: Option<String>,
    pub organization: Option<String>,
}

impl Scope {
    pub fn batch(entries: Vec<Entry>, delete: bool) -> Self {
        let ids: Vec<_> = entries.iter().map(|entry| entry.id.as_str()).collect();
        let (path, title) = if delete {
            (
                &["time-entry", "bulk-delete"][..],
                "Delete selected entries",
            )
        } else {
            (&["time-entry", "bulk-update"][..], "Edit selected entries")
        };
        let shortcut = Shortcut::new(path, title).with("--ids", serde_json::json!(ids).to_string());
        Self {
            title: title.into(),
            shortcuts: vec![shortcut],
            entries,
            direct: true,
            project: None,
            organization: None,
        }
    }
}

pub struct Invocation {
    pub args: Vec<String>,
    pub effect: Effect,
    pub organization: Option<String>,
}

pub struct Form {
    pub spec: Spec,
    pub values: Vec<String>,
    pub focused: usize,
    pub caret: usize,
    pub confirming: bool,
    pub error: Option<String>,
    hidden: Vec<usize>,
    pub review_scroll: usize,
    pub labels: Vec<Option<String>>,
    pub lookup: Option<Lookup>,
    project: Option<String>,
    organization: Option<String>,
}

impl Form {
    fn new(mut spec: Spec, shortcut: Option<&Shortcut>, scope: Option<&Scope>) -> Self {
        let preset = shortcut
            .map(|item| item.preset.as_slice())
            .unwrap_or_default();
        if let Some(only) = shortcut.and_then(|item| item.only) {
            spec.fields.retain(|field| {
                only.contains(&field.name.as_str())
                    || preset.iter().any(|(name, _)| *name == field.name)
            });
        }
        let mut hidden = Vec::new();
        let values = spec
            .fields
            .iter()
            .enumerate()
            .map(|(index, field)| {
                if let Some((_, value)) = preset.iter().find(|(name, _)| *name == field.name) {
                    hidden.push(index);
                    value.clone()
                } else {
                    String::new()
                }
            })
            .collect();
        let focused = (0..spec.fields.len())
            .find(|index| !hidden.contains(index))
            .unwrap_or(0);
        Self {
            labels: vec![None; spec.fields.len()],
            lookup: None,
            project: scope.and_then(|scope| scope.project.clone()),
            organization: scope.and_then(|scope| scope.organization.clone()),
            spec,
            values,
            focused,
            caret: 0,
            confirming: false,
            error: None,
            hidden,
            review_scroll: 0,
        }
    }

    pub fn visible_fields(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.spec.fields.len()).filter(|index| !self.hidden.contains(index))
    }

    pub fn lookup_target(&self) -> Option<LookupTarget> {
        if !self.visible_fields().any(|i| i == self.focused) {
            return None;
        }
        let field = &self.spec.fields[self.focused];
        let resource = match field.name.as_str() {
            "--project" | "--projects" => "projects",
            "--task" | "--tasks" => "tasks",
            "--member" => "members",
            "--client" | "--clients" => "clients",
            "--tags" => "tags",
            "id" | "id|name" | "name-or-id" => match self.spec.path.first()?.as_str() {
                "project" => "projects",
                "task" => "tasks",
                "member" => "members",
                "client" => "clients",
                "tag" => "tags",
                "invitation" => return Some(LookupTarget::Invitations(self.organization.clone())),
                "project-member" => return self.project.clone().map(LookupTarget::Assignments),
                _ => return None,
            },
            _ => return None,
        };
        Some(LookupTarget::Resource(resource))
    }

    fn open_lookup(&mut self) -> Action {
        let Some(target) = self.lookup_target() else {
            return Action::None;
        };
        let initial = match self.spec.fields[self.focused].values(&self.values[self.focused]) {
            Ok(values) => values,
            Err(error) => {
                self.error = Some(error);
                return Action::None;
            }
        };
        let target = if matches!(target, LookupTarget::Resource("tasks"))
            && matches!(
                self.spec.fields[self.focused].name.as_str(),
                "--task" | "--tasks"
            ) {
            let mut projects = Vec::new();
            for (field, value) in self.spec.fields.iter().zip(&self.values) {
                if matches!(field.name.as_str(), "--project" | "--projects") {
                    match field.values(value) {
                        Ok(values) => projects.extend(values),
                        Err(error) => {
                            self.error = Some(error);
                            return Action::None;
                        }
                    }
                }
            }
            if projects.is_empty() {
                target
            } else {
                LookupTarget::ProjectTasks(projects)
            }
        } else {
            target
        };
        self.lookup = Some(Lookup {
            target: target.clone(),
            options: Vec::new(),
            query: String::new(),
            caret: 0,
            selection: 0,
            multiple: self.spec.fields[self.focused].multiple,
            checked: Default::default(),
            unresolved: Vec::new(),
            initial,
            selection_changed: false,
            error: None,
        });
        Action::Run(ExtraRequest::Lookup(target))
    }

    fn apply_choice(&mut self, choices: Vec<Choice>, unresolved: Vec<String>) {
        let ids: Vec<_> = choices
            .iter()
            .map(|choice| choice.id.as_str())
            .chain(unresolved.iter().map(String::as_str))
            .collect();
        let names: Vec<_> = choices
            .iter()
            .map(|choice| choice.name.as_str())
            .chain(unresolved.iter().map(String::as_str))
            .collect();
        let multiple = self.spec.fields[self.focused].multiple;
        self.values[self.focused] = if ids.is_empty() {
            String::new()
        } else if multiple {
            serde_json::json!(ids).to_string()
        } else {
            ids[0].to_owned()
        };
        self.labels[self.focused] = (!names.is_empty()).then(|| names.join(", "));
        self.caret = self.values[self.focused].chars().count();
    }

    fn invocation(&self) -> Result<Invocation, String> {
        let mut args = vec!["--no-interactive".to_owned()];
        let mut options = Vec::new();
        let mut positional = Vec::new();
        let mut effect = self.spec.effect;
        if self
            .spec
            .path
            .last()
            .is_some_and(|name| name == "bulk-update")
            && self.visible_fields().all(|i| {
                self.values[i].is_empty()
                    || matches!(
                        self.spec.fields[i].name.as_str(),
                        "--dry-run" | "--json" | "--compact"
                    )
            })
        {
            return Err("Enter a change before continuing.".into());
        }
        if self.spec.path.last().is_some_and(|name| name == "update")
            && self.spec.path.first().is_some_and(|name| name == "task")
            && self
                .visible_fields()
                .map(|i| self.spec.fields[i].name.as_str())
                .eq(["--project"])
            && self.values[self.focused].is_empty()
        {
            return Err("Choose a destination project.".into());
        }
        for (field, value) in self.spec.fields.iter().zip(&self.values) {
            if field.required && value.trim().is_empty() {
                return Err(format!("Enter {}.", field.name));
            }
            if value.is_empty() {
                continue;
            }
            match field.kind {
                Kind::Global => {
                    args.push(field.name.clone());
                    if field.name == "--dry-run" {
                        effect = Effect::Read;
                    }
                }
                Kind::Flag => options.push(field.name.clone()),
                Kind::Option | Kind::Argument => {
                    let parts = field.values(value)?;
                    if parts.is_empty() {
                        return Err(format!("Enter at least one value for {}.", field.name));
                    }
                    match field.kind {
                        Kind::Argument => positional.extend(parts),
                        _ => options.extend(
                            parts
                                .into_iter()
                                .map(|part| format!("{}={part}", field.name)),
                        ),
                    }
                }
            }
        }
        args.extend(self.spec.path.iter().cloned());
        args.extend(options);
        if !positional.is_empty() {
            args.push("--".into());
            args.extend(positional);
        }
        Ok(Invocation {
            args,
            effect,
            organization: self.organization.clone(),
        })
    }

    fn submit(&mut self) -> Action {
        match self.invocation() {
            Ok(command) if command.effect == Effect::Read || self.confirming => {
                self.confirming = false;
                self.error = None;
                for (field, value) in self.spec.fields.iter().zip(&mut self.values) {
                    if field.secret {
                        value.clear();
                    }
                }
                Action::Run(ExtraRequest::Execute(command))
            }
            Ok(_) => {
                self.confirming = true;
                self.error = None;
                Action::None
            }
            Err(error) => {
                self.error = Some(error);
                Action::None
            }
        }
    }

    fn key(&mut self, key: KeyEvent) -> Action {
        if let Some(lookup) = &mut self.lookup {
            if key.code == KeyCode::Esc {
                self.lookup = None;
            } else if let Some(choices) = lookup.key(key) {
                let unresolved = std::mem::take(&mut lookup.unresolved);
                self.apply_choice(choices, unresolved);
                self.lookup = None;
            }
            return Action::None;
        }
        if key.code == KeyCode::F(2) && !self.confirming {
            return self.open_lookup();
        }
        if self.confirming {
            return match key.code {
                KeyCode::Esc => {
                    self.confirming = false;
                    self.review_scroll = 0;
                    Action::None
                }
                KeyCode::Enter if key.kind == KeyEventKind::Press => self.submit(),
                KeyCode::Up | KeyCode::Down => {
                    self.review_scroll = if key.code == KeyCode::Up {
                        self.review_scroll.saturating_sub(1)
                    } else {
                        self.review_scroll.saturating_add(1)
                    };
                    Action::None
                }
                _ => Action::None,
            };
        }

        let visible = self.visible_fields().collect::<Vec<_>>();
        let position = visible
            .iter()
            .position(|index| *index == self.focused)
            .unwrap_or(0);
        let count = visible.len();
        if key.kind == KeyEventKind::Press
            && (key.code == KeyCode::Enter
                || key.code == KeyCode::Char('s') && key.modifiers.contains(KeyModifiers::CONTROL))
        {
            return self.submit();
        }
        match key.code {
            KeyCode::Tab | KeyCode::Down if count > 0 => {
                self.focused = visible[(position + 1) % count]
            }
            KeyCode::BackTab | KeyCode::Up if count > 0 => {
                self.focused = visible[(position + count - 1) % count]
            }
            _ => {
                if !visible.is_empty() {
                    let field = &self.spec.fields[self.focused];
                    let value = &mut self.values[self.focused];
                    if field.toggle() {
                        if key.code == KeyCode::Char(' ') && key.kind == KeyEventKind::Press {
                            if value.is_empty() {
                                value.push('1');
                                let opposite = field
                                    .name
                                    .strip_prefix("--no-")
                                    .map(|name| format!("--{name}"))
                                    .or_else(|| {
                                        field
                                            .name
                                            .strip_prefix("--")
                                            .map(|name| format!("--no-{name}"))
                                    });
                                if let Some(index) = self.spec.fields.iter().position(|field| {
                                    opposite.as_deref() == Some(field.name.as_str())
                                }) {
                                    self.values[index].clear();
                                }
                            } else {
                                value.clear();
                            }
                        }
                    } else {
                        if self.labels[self.focused].is_some()
                            && (matches!(key.code, KeyCode::Backspace | KeyCode::Delete)
                                || matches!(key.code, KeyCode::Char(_))
                                    && !key
                                        .modifiers
                                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT))
                        {
                            self.labels[self.focused] = None;
                            value.clear();
                            self.caret = 0;
                        }
                        edit_text(value, &mut self.caret, key);
                    }
                    self.error = None;
                }
                return Action::None;
            }
        }
        self.caret = self.values[self.focused].chars().count();
        Action::None
    }
}

pub struct Outcome {
    pub text: String,
    pub failed: bool,
    pub scroll: u16,
    pub column: u16,
}

#[derive(Default)]
pub struct Catalog {
    specs: Vec<Spec>,
    pub scope: Option<Scope>,
    pub changed: bool,
    pub query: String,
    pub caret: usize,
    pub selection: usize,
    pub form: Option<Form>,
    pub outcome: Option<Outcome>,
    pub error: Option<String>,
}

impl Catalog {
    pub fn scoped(scope: Scope) -> Self {
        Self {
            scope: Some(scope),
            ..Self::default()
        }
    }

    pub fn shortcut(&self, spec: &Spec) -> Option<&Shortcut> {
        self.scope
            .as_ref()?
            .shortcuts
            .iter()
            .find(|shortcut| shortcut.matches(spec))
    }
    pub fn filtered(&self) -> Vec<&Spec> {
        let query = self.query.to_lowercase();
        let mut matches = self
            .specs
            .iter()
            .filter(|spec| {
                let name = spec.path.join(" ");
                let shortcut = self.shortcut(spec);
                if self.scope.is_some() && shortcut.is_none() {
                    return false;
                }
                let label = shortcut.map_or("", |item| item.label).to_lowercase();
                let text = format!("{name} {label} {}", spec.description.to_lowercase());
                query.split_whitespace().all(|word| text.contains(word))
            })
            .collect::<Vec<_>>();
        matches.sort_by_key(|spec| spec.path.join(" ") != query.trim());
        matches
    }

    pub fn load(&mut self, result: BackendResult<Vec<Spec>>) {
        match result {
            Ok(mut specs) => {
                specs.sort_by(|a, b| a.path.cmp(&b.path));
                self.specs = specs;
                if self.scope.as_ref().is_some_and(|scope| scope.direct) {
                    if let Some(spec) = self.filtered().first() {
                        let mut form =
                            Form::new((*spec).clone(), self.shortcut(spec), self.scope.as_ref());
                        form.confirming = form
                            .spec
                            .path
                            .last()
                            .is_some_and(|name| name == "bulk-delete");
                        self.form = Some(form);
                    } else {
                        self.error = Some("This action is unavailable in the current CLI.".into());
                    }
                }
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub fn apply_lookup(&mut self, result: BackendResult<Vec<Choice>>) {
        if let Some(lookup) = self.form.as_mut().and_then(|form| form.lookup.as_mut()) {
            match result {
                Ok(choices) => lookup.load(choices),
                Err(error) => lookup.error = Some(error),
            }
        }
    }

    pub fn finish(&mut self, result: BackendResult<String>) {
        let failed = result.is_err();
        self.outcome = Some(Outcome {
            text: result.unwrap_or_else(|error| error),
            failed,
            scroll: 0,
            column: 0,
        });
    }

    pub fn key(&mut self, key: KeyEvent) -> Action {
        if let Some(outcome) = &mut self.outcome {
            match key.code {
                KeyCode::Esc => self.outcome = None,
                KeyCode::Up => outcome.scroll = outcome.scroll.saturating_sub(1),
                KeyCode::Down => outcome.scroll = outcome.scroll.saturating_add(1),
                KeyCode::PageUp => outcome.scroll = outcome.scroll.saturating_sub(10),
                KeyCode::PageDown => outcome.scroll = outcome.scroll.saturating_add(10),
                KeyCode::Home => {
                    outcome.scroll = 0;
                    outcome.column = 0;
                }
                KeyCode::Left => outcome.column = outcome.column.saturating_sub(4),
                KeyCode::Right => outcome.column = outcome.column.saturating_add(4),
                _ => {}
            }
            return Action::None;
        }
        if let Some(form) = &mut self.form {
            if key.code == KeyCode::Esc && !form.confirming && form.lookup.is_none() {
                if self.scope.as_ref().is_some_and(|scope| scope.direct) {
                    return Action::Back;
                }
                self.form = None;
                return Action::None;
            }
            return form.key(key);
        }
        match key.code {
            KeyCode::Esc => {
                return if self.scope.is_some() {
                    Action::Back
                } else {
                    Action::Close
                }
            }
            KeyCode::Up => self.selection = self.selection.saturating_sub(1),
            KeyCode::Down => {
                self.selection = (self.selection + 1).min(self.filtered().len().saturating_sub(1))
            }
            KeyCode::Enter if key.kind == KeyEventKind::Press => {
                if let Some(spec) = self.filtered().get(self.selection) {
                    self.form = Some(Form::new(
                        (*spec).clone(),
                        self.shortcut(spec),
                        self.scope.as_ref(),
                    ));
                }
            }
            _ => {
                let before = self.query.clone();
                edit_text(&mut self.query, &mut self.caret, key);
                if self.query != before {
                    self.selection = 0;
                }
            }
        }
        Action::None
    }
}
