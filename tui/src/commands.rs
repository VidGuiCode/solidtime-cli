use crate::{
    backend::BackendResult,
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
}

#[derive(Clone, Deserialize)]
pub struct Spec {
    pub path: Vec<String>,
    pub description: String,
    pub fields: Vec<Field>,
    pub effect: Effect,
}

pub struct Invocation {
    pub args: Vec<String>,
    pub effect: Effect,
}

pub struct Form {
    pub spec: Spec,
    pub values: Vec<String>,
    pub focused: usize,
    pub caret: usize,
    pub confirming: bool,
    pub error: Option<String>,
}

impl Form {
    fn new(spec: Spec) -> Self {
        let values = vec![String::new(); spec.fields.len()];
        Self {
            spec,
            values,
            focused: 0,
            caret: 0,
            confirming: false,
            error: None,
        }
    }

    fn invocation(&self) -> Result<Invocation, String> {
        let mut args = vec!["--no-interactive".to_owned()];
        let mut options = Vec::new();
        let mut positional = Vec::new();
        let mut effect = self.spec.effect;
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
                    let parts = if !field.multiple {
                        vec![value.clone()]
                    } else if value.trim_start().starts_with('[') {
                        serde_json::from_str::<Vec<String>>(value).map_err(|_| {
                            format!(
                                "Enter comma-separated values or a JSON array for {}.",
                                field.name
                            )
                        })?
                    } else {
                        value
                            .split(',')
                            .map(str::trim)
                            .filter(|item| !item.is_empty())
                            .map(str::to_owned)
                            .collect()
                    };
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
        Ok(Invocation { args, effect })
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
        if self.confirming {
            return match key.code {
                KeyCode::Esc => {
                    self.confirming = false;
                    Action::None
                }
                KeyCode::Enter if key.kind == KeyEventKind::Press => self.submit(),
                _ => Action::None,
            };
        }

        let count = self.values.len();
        if key.kind == KeyEventKind::Press
            && (key.code == KeyCode::Enter
                || key.code == KeyCode::Char('s') && key.modifiers.contains(KeyModifiers::CONTROL))
        {
            return self.submit();
        }
        match key.code {
            KeyCode::Tab | KeyCode::Down if count > 0 => self.focused = (self.focused + 1) % count,
            KeyCode::BackTab | KeyCode::Up if count > 0 => {
                self.focused = (self.focused + count - 1) % count
            }
            _ => {
                if let Some(field) = self.spec.fields.get(self.focused) {
                    let value = &mut self.values[self.focused];
                    if field.toggle() {
                        if key.code == KeyCode::Char(' ') && key.kind == KeyEventKind::Press {
                            if value.is_empty() {
                                value.push('1');
                            } else {
                                value.clear();
                            }
                        }
                    } else {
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
    pub query: String,
    pub caret: usize,
    pub selection: usize,
    pub form: Option<Form>,
    pub outcome: Option<Outcome>,
    pub error: Option<String>,
}

impl Catalog {
    pub fn filtered(&self) -> Vec<&Spec> {
        let query = self.query.to_lowercase();
        let mut matches = self
            .specs
            .iter()
            .filter(|spec| {
                let name = spec.path.join(" ");
                let text = format!("{name} {}", spec.description.to_lowercase());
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
            }
            Err(error) => self.error = Some(error),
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
            if key.code == KeyCode::Esc && !form.confirming {
                self.form = None;
                return Action::None;
            }
            return form.key(key);
        }
        match key.code {
            KeyCode::Esc => return Action::Close,
            KeyCode::Up => self.selection = self.selection.saturating_sub(1),
            KeyCode::Down => {
                self.selection = (self.selection + 1).min(self.filtered().len().saturating_sub(1))
            }
            KeyCode::Enter if key.kind == KeyEventKind::Press => {
                if let Some(spec) = self.filtered().get(self.selection) {
                    self.form = Some(Form::new((*spec).clone()));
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
