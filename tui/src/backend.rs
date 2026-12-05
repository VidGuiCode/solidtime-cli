use crate::activity::Activity;
use crate::extra_backend::ActiveContext;
use crate::work::{local_midnight, plain_text, Draft, Mode, Week};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    env,
    ffi::OsString,
    path::PathBuf,
    process::{Command, Stdio},
};

pub type BackendResult<T> = Result<T, String>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Source {
    Server,
    Local,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TimerKey {
    pub source: Source,
    pub id: String,
}

#[derive(Clone, Debug)]
pub struct Timer {
    pub key: TimerKey,
    pub description: String,
    pub project_id: Option<String>,
    pub start: DateTime<Utc>,
    pub stale: bool,
    pub label: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Entry {
    pub id: String,
    #[serde(default)]
    pub description: Option<String>,
    pub project_id: Option<String>,
    pub task_id: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub billable: bool,
    pub start: DateTime<Utc>,
    pub end: Option<DateTime<Utc>>,
    duration: Option<u64>,
}

impl Entry {
    pub fn duration(&self) -> u64 {
        self.duration.unwrap_or_else(|| {
            self.end
                .map(|end| (end - self.start).num_seconds().max(0) as u64)
                .unwrap_or_default()
        })
    }
}

#[derive(Deserialize)]
struct LocalTrack {
    id: String,
    description: Option<String>,
    project_id: Option<String>,
    start: DateTime<Utc>,
    #[serde(default)]
    stale: bool,
    label: Option<String>,
}

#[derive(Clone, Deserialize)]
pub struct Choice {
    pub id: String,
    pub name: String,
    pub project_id: Option<String>,
    pub color: Option<String>,
    #[serde(default)]
    pub is_archived: bool,
}

#[derive(Default)]
pub struct Directory {
    pub projects: Vec<Choice>,
    pub tasks: Vec<Choice>,
    pub tags: Vec<Choice>,
}

pub struct Snapshot {
    pub server: BackendResult<Vec<Timer>>,
    pub local: BackendResult<Vec<Timer>>,
    pub recent: BackendResult<RecentPage>,
    pub projects: Option<BackendResult<HashMap<String, Choice>>>,
    pub context: Option<ActiveContext>,
}

#[derive(Clone, Copy)]
pub struct RecentCursor {
    until: DateTime<Utc>,
    offset: usize,
}

impl RecentCursor {
    pub fn newest() -> Self {
        Self {
            until: Utc::now(),
            offset: 0,
        }
    }
}

pub struct RecentPage {
    pub cursor: RecentCursor,
    pub next: Option<RecentCursor>,
    pub entries: Vec<Entry>,
}

#[derive(Clone)]
pub struct Backend {
    program: OsString,
    entry_point: Option<PathBuf>,
    organization: Option<String>,
}

impl Backend {
    pub fn locate() -> BackendResult<Self> {
        if let Some(program) = env::var_os("SOLIDTIME_TUI_CLI") {
            return Self::validate(Self {
                program,
                entry_point: None,
                organization: None,
            });
        }

        let exe = env::current_exe().map_err(|error| error.to_string())?;
        // Unix installs use a symlink. Windows archives run directly, and
        // canonicalizing there produces a verbatim path for the Node CLI.
        #[cfg(not(windows))]
        let exe = exe.canonicalize().map_err(|error| error.to_string())?;
        let bundled = exe
            .ancestors()
            .skip(1)
            .take(3)
            .map(|dir| dir.join(".backend/dist/cli.js"))
            .find(|path| path.is_file());
        Self::validate(match bundled {
            Some(path) => Self {
                program: "node".into(),
                entry_point: Some(path),
                organization: None,
            },
            None => Self {
                program: "solidtime".into(),
                entry_point: None,
                organization: None,
            },
        })
    }

    fn validate(backend: Self) -> BackendResult<Self> {
        let output = backend.run(&["--help"])?;
        if !output.status.success() {
            let error = String::from_utf8_lossy(&output.stderr);
            return Err(format!(
                "Solidtime CLI failed to show help ({}): {}",
                output.status,
                error.trim()
            ));
        }
        let help = String::from_utf8_lossy(&output.stdout);
        if help
            .lines()
            .any(|line| line.trim_start().starts_with("time-entry"))
            && help
                .lines()
                .any(|line| line.trim_start().starts_with("track "))
        {
            Ok(backend)
        } else {
            Err("Incompatible Solidtime CLI. See tui/README.md for running from a checkout, or set SOLIDTIME_TUI_CLI.".into())
        }
    }

    pub(crate) fn for_organization(&self, organization: &str) -> Self {
        Self {
            organization: Some(organization.to_owned()),
            ..self.clone()
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut process = Command::new(&self.program);
        process.args(&self.entry_point).args(args);
        if let Some(organization) = &self.organization {
            process.env("SOLIDTIME_ORGANIZATION", organization);
        }
        process
    }

    pub fn login(&self) -> BackendResult<()> {
        let status = self
            .command(&["login"])
            .status()
            .map_err(|error| format!("Could not start the CLI: {error}"))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("Solidtime login failed ({status})."))
        }
    }

    fn run(&self, args: &[&str]) -> BackendResult<std::process::Output> {
        self.command(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("Could not start the CLI: {error}"))
    }

    pub(crate) fn json<T: DeserializeOwned>(&self, args: &[&str]) -> BackendResult<T> {
        let output = self.run(args)?;
        if output.status.success() {
            return serde_json::from_slice(&output.stdout)
                .map_err(|error| format!("Unexpected CLI response: {error}"));
        }

        let message = [&output.stderr, &output.stdout]
            .into_iter()
            .find(|stream| !stream.is_empty())
            .map(|stream| {
                let raw = String::from_utf8_lossy(stream);
                serde_json::from_str::<Value>(&raw)
                    .ok()
                    .and_then(|value| {
                        value
                            .get("message")
                            .or_else(|| value.get("error"))
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                    .unwrap_or_else(|| raw.into_owned())
            })
            .unwrap_or_else(|| format!("CLI exited with {}", output.status));
        Err(message.split_whitespace().collect::<Vec<_>>().join(" "))
    }

    pub(crate) fn command_catalog(&self) -> BackendResult<Vec<crate::commands::Spec>> {
        self.json(&["dashboard", "--action-schema"])
    }

    pub(crate) fn execute_command(&self, args: &[String]) -> BackendResult<String> {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = self.run(&args)?;
        let clean = |bytes: &[u8]| {
            String::from_utf8_lossy(bytes)
                .chars()
                .filter(|ch| *ch == '\n' || *ch == '\t' || !ch.is_control())
                .collect::<String>()
        };
        let stdout = clean(&output.stdout);
        let stderr = clean(&output.stderr);
        let mut text = [stdout.trim_end(), stderr.trim_end()]
            .into_iter()
            .filter(|stream| !stream.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        for token in args.iter().filter_map(|arg| arg.strip_prefix("--token=")) {
            if !token.is_empty() {
                text = text.replace(token, "[hidden]");
            }
        }
        if output.status.success() {
            Ok(text)
        } else if text.is_empty() {
            Err(format!("CLI exited with {}", output.status))
        } else {
            Err(text)
        }
    }

    pub fn snapshot(&self, load_projects: bool, recent: RecentCursor) -> Snapshot {
        // A single CLI subprocess at a time keeps peak memory low on each refresh.
        let local = self.local_timers();
        let server = self.server_timers();
        let recent = self.recent_entries(recent);
        let projects = load_projects.then(|| {
            let projects: Vec<Choice> =
                self.json(&["--no-interactive", "project", "list", "--json"])?;
            Ok(projects.into_iter().map(|p| (p.id.clone(), p)).collect())
        });
        Snapshot {
            server,
            local,
            recent,
            projects,
            context: load_projects.then(|| self.active_context().ok()).flatten(),
        }
    }

    pub(crate) fn server_timers(&self) -> BackendResult<Vec<Timer>> {
        let entries: Vec<Entry> = self.json(&[
            "--no-interactive",
            "te",
            "list",
            "--mine",
            "--active",
            "--json",
        ])?;
        Ok(entries
            .into_iter()
            .filter(|entry| entry.end.is_none())
            .map(|entry| Timer {
                key: TimerKey {
                    source: Source::Server,
                    id: entry.id,
                },
                description: entry.description.unwrap_or_default(),
                project_id: entry.project_id,
                start: entry.start,
                stale: false,
                label: None,
            })
            .collect())
    }

    fn local_timers(&self) -> BackendResult<Vec<Timer>> {
        let tracks: Vec<LocalTrack> =
            self.json(&["--no-interactive", "track", "list", "--json"])?;
        Ok(tracks
            .into_iter()
            .map(|track| Timer {
                key: TimerKey {
                    source: Source::Local,
                    id: track.id,
                },
                description: track.description.unwrap_or_default(),
                project_id: track.project_id,
                start: track.start,
                stale: track.stale,
                label: track.label,
            })
            .collect())
    }

    pub fn recent_entries(&self, cursor: RecentCursor) -> BackendResult<RecentPage> {
        const COMPLETED_PER_PAGE: usize = 20;
        const FETCH_SIZE: usize = 30;
        let until = cursor
            .until
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let limit = FETCH_SIZE.to_string();
        let mut offset = cursor.offset;
        let mut entries = Vec::with_capacity(COMPLETED_PER_PAGE);
        let mut first_ids = std::collections::HashSet::new();
        let next = 'read: loop {
            let page: Vec<Entry> = self.json(&[
                "--no-interactive",
                "te",
                "list",
                "--mine",
                "--limit",
                &limit,
                "--offset",
                &offset.to_string(),
                "--end",
                &until,
                "--json",
            ])?;
            let count = page.len();
            if let Some(first) = page.first() {
                if !first_ids.insert(first.id.clone()) {
                    return Err("Solidtime returned the same entries twice.".into());
                }
            }
            for (index, entry) in page.into_iter().enumerate() {
                if entry.end.is_none() {
                    continue;
                }
                if entries.len() == COMPLETED_PER_PAGE {
                    break 'read Some(RecentCursor {
                        offset: offset + index,
                        ..cursor
                    });
                }
                entries.push(entry);
            }
            if count < FETCH_SIZE {
                break None;
            }
            offset += count;
        };
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.start));
        Ok(RecentPage {
            cursor,
            next,
            entries,
        })
    }

    pub(crate) fn choices(&self, group: &str) -> BackendResult<Vec<Choice>> {
        let mut choices: Vec<Choice> = self.json(&["--no-interactive", "discover", group])?;
        choices.sort_by_cached_key(|choice| (choice.name.to_lowercase(), choice.id.clone()));
        Ok(choices)
    }

    pub fn directory(&self) -> BackendResult<Directory> {
        Ok(Directory {
            projects: self.choices("projects")?,
            tasks: self.choices("tasks")?,
            tags: self.choices("tags")?,
        })
    }

    pub fn week(&self, start: NaiveDate) -> BackendResult<Week> {
        let mut week = Week::new(start);
        let (from, to) = (local_midnight(start)?, local_midnight(week.end())?);
        self.visit_personal_entries(from, to, 100, |entry| week.add(entry))?;
        Ok(week)
    }

    pub fn activity(&self, today: NaiveDate) -> BackendResult<Box<Activity>> {
        let mut activity = Box::new(Activity::new(today));
        let (from, to) = activity.bounds()?;
        self.visit_personal_entries(from, to, 500, |entry| activity.add(entry))?;
        Ok(activity)
    }

    fn visit_personal_entries(
        &self,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        mut page_size: usize,
        mut visit: impl FnMut(&Entry),
    ) -> BackendResult<()> {
        const COMPATIBLE_PAGE_SIZE: usize = 100;
        let from = from.to_rfc3339();
        let to = to.to_rfc3339();
        let mut seen = std::collections::HashSet::new();
        let mut offset = 0;
        loop {
            let result = self.json(&[
                "--no-interactive",
                "te",
                "list",
                "--mine",
                "--json",
                "--start",
                &from,
                "--end",
                &to,
                "--limit",
                &page_size.to_string(),
                "--offset",
                &offset.to_string(),
            ]);
            let page: Vec<Entry> = match result {
                Err(_) if offset == 0 && page_size > COMPATIBLE_PAGE_SIZE => {
                    page_size = COMPATIBLE_PAGE_SIZE;
                    continue;
                }
                result => result?,
            };
            let count = page.len();
            let before = seen.len();
            for entry in page {
                if seen.insert(entry.id.clone()) {
                    visit(&entry);
                }
            }
            if count > 0 && seen.len() == before {
                return Err("Solidtime returned the same page twice.".into());
            }
            if count < page_size {
                // A server with a lower limit may return a short first page.
                if offset == 0 && count >= COMPATIBLE_PAGE_SIZE {
                    page_size = COMPATIBLE_PAGE_SIZE;
                } else {
                    return Ok(());
                }
            }
            offset += count;
        }
    }

    pub fn save(&self, draft: Draft) -> BackendResult<()> {
        let original = match &draft.mode {
            Mode::Edit(entry) => Some(entry),
            _ => None,
        };
        let (group, command) = match draft.mode {
            Mode::Timer if draft.local => ("track", "start"),
            Mode::Timer => ("te", "start"),
            Mode::Backfill => ("te", "create"),
            Mode::Edit(_) => ("te", "update"),
        };
        let mut args: Vec<String> = ["--no-interactive", group, command, "--json"]
            .into_iter()
            .map(str::to_owned)
            .collect();

        if original.is_none_or(|entry| {
            plain_text(entry.description.as_deref().unwrap_or_default()) != draft.description
        }) {
            args.push(format!("--description={}", draft.description.trim()));
        }

        for (flag, chosen, before) in [
            (
                "project",
                &draft.project,
                original.and_then(|entry| entry.project_id.as_ref()),
            ),
            (
                "task",
                &draft.task,
                original.and_then(|entry| entry.task_id.as_ref()),
            ),
        ] {
            if chosen.as_ref() != before {
                if let Some(id) = chosen {
                    args.push(format!("--{flag}={id}"));
                } else {
                    args.push(format!("--no-{flag}"));
                }
            }
        }

        if original.is_some_and(|entry| entry.billable != draft.billable)
            || original.is_none() && draft.billable
        {
            args.push(
                if draft.billable {
                    "--billable"
                } else {
                    "--no-billable"
                }
                .into(),
            );
        }
        if let Some((start, end)) = draft.times()? {
            if original.is_none_or(|entry| entry.start != start) {
                args.push(format!("--start={}", start.to_rfc3339()));
            }
            if original.is_none_or(|entry| entry.end != Some(end)) {
                args.push(format!("--end={}", end.to_rfc3339()));
            }
        }

        if !draft.tags.is_empty()
            && original.is_none_or(|entry| {
                entry.tags.len() != draft.tags.len()
                    || draft.tags.iter().any(|id| !entry.tags.contains(id))
            })
        {
            args.push("--tags".into());
            args.extend(draft.tags.iter().cloned());
        }
        if let Some(entry) = original {
            if args.len() == 4 {
                return Err("No changes to save.".into());
            }
            args.extend(["--".into(), entry.id.clone()]);
        }

        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let result: Value = self.json(&args)?;
        if result.get("id").and_then(Value::as_str).is_none() {
            return Err("Solidtime did not return an ID.".into());
        }
        Ok(())
    }

    pub fn stop(&self, timer: &Timer) -> BackendResult<()> {
        let group = match timer.key.source {
            Source::Server => "te",
            Source::Local => "track",
        };
        let mut args = vec!["--no-interactive", group, "stop", "--json"];
        if timer.stale && timer.key.source == Source::Local {
            args.push("--force");
        }
        args.extend(["--", &timer.key.id]);
        let result: Entry = self.json(&args)?;
        if result.end.is_none() {
            return Err("Solidtime did not return a completed entry.".into());
        }
        Ok(())
    }
}
