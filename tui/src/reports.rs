use crate::{
    backend::{Backend, BackendResult},
    extras::{Action, ExtraRequest, Filters},
    work::edit_text,
};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use serde::Deserialize;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Group {
    #[default]
    Project,
    Task,
}

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Self::Project => "Project",
            Self::Task => "Task",
        }
    }
}

#[derive(Clone, Default)]
pub struct Criteria {
    pub from: String,
    pub through: String,
    pub group: Group,
}

impl Criteria {
    fn filters(&self) -> Filters {
        Filters {
            from: self.from.clone(),
            to: self.through.clone(),
            all_members: true,
            ..Filters::default()
        }
    }

    fn arguments(&self) -> BackendResult<Vec<String>> {
        let (from, until) = self.filters().date_range()?;
        Ok([("start", from), ("end", until)]
            .into_iter()
            .filter_map(|(flag, date)| date.map(|date| format!("--{flag}={}", date.to_rfc3339())))
            .collect())
    }
}

#[derive(Deserialize)]
pub struct Row {
    #[serde(rename = "project_id")]
    pub id: Option<String>,
    #[serde(rename = "project_name")]
    pub name: String,
    #[serde(default)]
    pub human_seconds: u64,
    #[serde(default)]
    pub agent_seconds: u64,
    #[serde(default)]
    pub other_seconds: u64,
    pub total_seconds: u64,
}

pub fn fetch(backend: &Backend, criteria: &Criteria) -> BackendResult<Vec<Row>> {
    let dates = criteria.arguments()?;
    let mut args = vec!["--no-interactive"];
    if criteria.group == Group::Project {
        #[derive(Deserialize)]
        struct ProjectReport {
            projects: Vec<Row>,
        }

        args.extend(["report", "--json"]);
        args.extend(dates.iter().map(String::as_str));
        return Ok(backend.json::<ProjectReport>(&args)?.projects);
    }

    #[derive(Deserialize)]
    struct AggregateRow {
        key: Option<String>,
        seconds: f64,
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Aggregate {
        Listed(Vec<AggregateRow>),
        Wrapped { data: Vec<AggregateRow> },
    }

    args.extend(["time-entry", "aggregate", "--group", "task", "--json"]);
    args.extend(dates.iter().map(String::as_str));
    let rows = match backend.json::<Aggregate>(&args)? {
        Aggregate::Listed(rows) | Aggregate::Wrapped { data: rows } => rows,
    };
    let names: std::collections::HashMap<_, _> = backend
        .choices("tasks")?
        .into_iter()
        .map(|task| (task.id, task.name))
        .collect();

    let mut result: Vec<_> = rows
        .into_iter()
        .map(|row| Row {
            name: row.key.as_ref().map_or_else(
                || "No task".into(),
                |id| names.get(id).cloned().unwrap_or_else(|| id.clone()),
            ),
            id: row.key,
            human_seconds: 0,
            agent_seconds: 0,
            other_seconds: 0,
            total_seconds: row.seconds.max(0.0) as u64,
        })
        .collect();
    result.sort_by(|a, b| {
        b.total_seconds
            .cmp(&a.total_seconds)
            .then(a.name.cmp(&b.name))
    });
    Ok(result)
}

pub struct Dates {
    pub from: String,
    pub through: String,
    pub end: bool,
    pub caret: usize,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Report {
    pub criteria: Criteria,
    pub rows: Vec<Row>,
    pub selection: usize,
    pub dates: Option<Dates>,
    pub error: Option<String>,
    stale: bool,
}

impl Report {
    pub fn invalidate(&mut self) {
        self.stale = true;
    }

    pub fn refresh_if_stale(&mut self) -> Option<ExtraRequest> {
        self.stale.then(|| self.refresh())
    }

    pub fn refresh(&mut self) -> ExtraRequest {
        self.stale = false;
        self.error = None;
        ExtraRequest::Report(self.criteria.clone())
    }

    pub fn apply(&mut self, result: BackendResult<Vec<Row>>) {
        match result {
            Ok(rows) => {
                self.selection = self
                    .rows
                    .get(self.selection)
                    .and_then(|selected| rows.iter().position(|row| row.id == selected.id))
                    .unwrap_or_else(|| self.selection.min(rows.len().saturating_sub(1)));
                self.rows = rows;
            }
            Err(error) => {
                self.rows.clear();
                self.selection = 0;
                self.error = Some(error);
            }
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> Action {
        if let Some(dates) = &mut self.dates {
            match key.code {
                KeyCode::Esc => self.dates = None,
                KeyCode::Tab | KeyCode::BackTab | KeyCode::Up | KeyCode::Down => {
                    dates.end = !dates.end;
                    dates.caret = if dates.end {
                        dates.through.chars().count()
                    } else {
                        dates.from.chars().count()
                    };
                }
                KeyCode::Enter if key.kind == KeyEventKind::Press => {
                    let criteria = Criteria {
                        from: dates.from.trim().to_owned(),
                        through: dates.through.trim().to_owned(),
                        group: self.criteria.group,
                    };
                    if let Err(error) = criteria.arguments() {
                        dates.error = Some(error);
                    } else {
                        self.criteria = criteria;
                        self.dates = None;
                        self.selection = 0;
                        self.rows.clear();
                        return Action::Run(self.refresh());
                    }
                }
                _ => {
                    let value = if dates.end {
                        &mut dates.through
                    } else {
                        &mut dates.from
                    };
                    edit_text(value, &mut dates.caret, key);
                    dates.error = None;
                }
            }
            return Action::None;
        }

        match key.code {
            KeyCode::Esc => return Action::Close,
            KeyCode::Char('r' | 'R') => return Action::Run(self.refresh()),
            KeyCode::Char('f' | 'F') => {
                self.dates = Some(Dates {
                    from: self.criteria.from.clone(),
                    through: self.criteria.through.clone(),
                    end: false,
                    caret: self.criteria.from.chars().count(),
                    error: None,
                });
            }
            KeyCode::Char('g' | 'G') if key.kind == KeyEventKind::Press => {
                self.criteria.group = match self.criteria.group {
                    Group::Project => Group::Task,
                    Group::Task => Group::Project,
                };
                self.selection = 0;
                self.rows.clear();
                return Action::Run(self.refresh());
            }
            KeyCode::Up | KeyCode::Char('k') => self.selection = self.selection.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => {
                self.selection = (self.selection + 1).min(self.rows.len().saturating_sub(1))
            }
            KeyCode::Enter if key.kind == KeyEventKind::Press => {
                if let Some(row) = self.rows.get(self.selection) {
                    let mut filters = self.criteria.filters();
                    filters.scope_label = Some(row.name.clone());
                    match self.criteria.group {
                        Group::Project => {
                            filters.project = row.id.clone().unwrap_or_default();
                            filters.without_project = row.id.is_none();
                        }
                        Group::Task => {
                            filters.task = row.id.clone().unwrap_or_default();
                            filters.without_task = row.id.is_none();
                        }
                    }
                    return Action::DrillDown(Box::new(filters));
                }
            }
            _ => {}
        }
        Action::None
    }
}
