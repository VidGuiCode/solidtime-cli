use crate::{
    backend::{Backend, BackendResult, Choice, Entry, Source, Timer},
    extras::{Filters, HistoryPage, TaskEdit},
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;
use std::env;

#[derive(Clone, Default, Deserialize)]
pub struct ActiveContext {
    pub account: Option<Account>,
    pub organization: Option<String>,
}

#[derive(Clone, Deserialize)]
pub struct Account {
    pub name: String,
    #[serde(rename = "defaultOrganization")]
    pub default_organization: Option<String>,
}

#[derive(Clone, Deserialize)]
pub struct Organization {
    pub id: String,
    pub name: String,
    pub active: bool,
}

pub struct Accounts {
    pub current: ActiveContext,
    pub accounts: BackendResult<Vec<Account>>,
    pub organizations: BackendResult<Vec<Organization>>,
    pub switch_blocked: bool,
}

#[derive(Clone, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
    #[serde(default)]
    pub spent_time: u64,
    pub estimated_time: Option<u64>,
    #[serde(default)]
    pub is_archived: bool,
}

#[derive(Clone, Deserialize)]
pub struct Task {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub spent_time: u64,
    pub estimated_time: Option<u64>,
    #[serde(default)]
    pub is_done: bool,
}

pub struct ProjectDetails {
    pub project: Project,
    pub tasks: Vec<Task>,
}

pub enum ContextSelection {
    Account(Account),
    Organization(Organization),
}

impl Backend {
    pub fn active_context(&self) -> BackendResult<ActiveContext> {
        #[derive(Deserialize)]
        struct Response {
            context: ActiveContext,
        }
        let info: Response = self.json(&["--no-interactive", "where", "--json"])?;
        Ok(info.context)
    }

    pub fn accounts(&self) -> Accounts {
        let current = self.active_context().unwrap_or_default();
        let switch_blocked = [
            "SOLIDTIME_BASE_URL",
            "SOLIDTIME_API_TOKEN",
            "SOLIDTIME_ORGANIZATION",
            "SOLIDTIME_MEMBER_ID",
        ]
        .iter()
        .any(|name| env::var_os(name).is_some_and(|value| !value.is_empty()));
        let accounts = if current.account.is_none() {
            // With no saved profiles the CLI prints a human-readable hint instead of JSON.
            self.json(&["--no-interactive", "account", "list", "--json"])
                .or_else(|_| Ok(Vec::new()))
        } else {
            self.json(&["--no-interactive", "account", "list", "--json"])
        };
        Accounts {
            current,
            accounts,
            organizations: self.json(&["--no-interactive", "org", "list", "--json"]),
            switch_blocked,
        }
    }

    pub fn switch_context(&self, selection: ContextSelection) -> BackendResult<()> {
        if [
            "SOLIDTIME_BASE_URL",
            "SOLIDTIME_API_TOKEN",
            "SOLIDTIME_ORGANIZATION",
            "SOLIDTIME_MEMBER_ID",
        ]
        .iter()
        .any(|name| env::var_os(name).is_some_and(|value| !value.is_empty()))
        {
            return Err("Solidtime environment variables control this session.".into());
        }
        let switch = |group, id: &str| {
            self.json::<Value>(&["--no-interactive", group, "use", "--json", "--", id])
                .map(|_| ())
        };

        match selection {
            ContextSelection::Organization(org) => switch("org", &org.id),
            ContextSelection::Account(account) => {
                let previous = self.active_context()?;
                switch("account", &account.name)?;
                if let Some(org) = &account.default_organization {
                    // The CLI's account switch restores the default org but keeps the
                    // saved member ID. Selecting the org refreshes that membership.
                    if let Err(error) = switch("org", org) {
                        let restore = previous.account.as_ref().map(|profile| {
                            switch("account", &profile.name)?;
                            if let Some(org) = previous.organization.as_deref() {
                                switch("org", org)?;
                            }
                            Ok::<_, String>(())
                        });
                        return Err(match restore {
                            Some(Ok(())) => format!("Could not switch account. Restored the previous context. {error}"),
                            Some(Err(restore)) => format!("Account changed, but its organization could not be selected. Reopen Account and choose an organization. {error} · {restore}"),
                            None => format!("Account changed. Open Account and choose an organization. {error}"),
                        });
                    }
                }
                Ok(())
            }
        }
    }

    pub fn history(&self, filters: &Filters, mut offset: usize) -> BackendResult<HistoryPage> {
        const PAGE: usize = 50;
        let needle = filters.search.trim().to_lowercase();
        let mut args: Vec<String> = ["--no-interactive", "te", "list", "--json"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        if !filters.all_members {
            args.push("--mine".into());
        }
        for (flag, value) in [
            ("project", filters.project.trim()),
            ("tasks", filters.task.trim()),
            ("tags", filters.tag.trim()),
        ] {
            if !value.is_empty() {
                args.push(format!("--{flag}={value}"));
            }
        }

        if !filters.client.trim().is_empty() {
            let clients: Vec<Choice> = self.json(&["--no-interactive", "discover", "clients"])?;
            let value = filters.client.trim();
            let matches: Vec<_> = clients
                .iter()
                .filter(|client| client.id == value || client.name.eq_ignore_ascii_case(value))
                .collect();
            match matches.as_slice() {
                [client] => args.push(format!("--clients={}", client.id)),
                [] => return Err("Client not found. Enter its exact name or ID.".into()),
                _ => return Err("Several clients match. Enter the client ID.".into()),
            }
        }

        let (from, until) = filters.date_range()?;
        for (flag, date) in [("start", from), ("end", until)] {
            if let Some(date) = date {
                args.push(format!("--{flag}={}", date.to_rfc3339()));
            }
        }
        if let Some(billable) = filters.billable {
            args.push(
                if billable {
                    "--billable"
                } else {
                    "--no-billable"
                }
                .into(),
            );
        }
        args.push(format!("--limit={PAGE}"));
        args.push(String::new());

        let mut entries = Vec::new();
        // Bound work per page request even if a text search has no matches.
        let page_budget = if needle.is_empty() && !filters.without_project && !filters.without_task
        {
            1
        } else {
            4
        };
        let mut first_ids = std::collections::HashSet::new();
        for _ in 0..page_budget {
            *args.last_mut().unwrap() = format!("--offset={offset}");
            let command: Vec<_> = args.iter().map(String::as_str).collect();
            let page: Vec<Entry> = self.json(&command)?;
            let count = page.len();
            if let Some(first) = page.first() {
                if !first_ids.insert(first.id.clone()) {
                    return Err("Solidtime returned the same history page twice.".into());
                }
            }
            entries.extend(page.into_iter().filter(|entry| {
                entry.end.is_some()
                    && (!filters.without_project || entry.project_id.is_none())
                    && (!filters.without_task || entry.task_id.is_none())
                    && (needle.is_empty()
                        || entry
                            .description
                            .as_deref()
                            .unwrap_or_default()
                            .to_lowercase()
                            .contains(&needle))
            }));
            offset += count;
            if count < PAGE {
                return Ok(HistoryPage {
                    entries,
                    next: None,
                });
            }
            if entries.len() >= 20 {
                break;
            }
        }
        Ok(HistoryPage {
            entries,
            next: Some(offset),
        })
    }

    pub fn stop_at(&self, timer: &Timer, end: DateTime<Utc>) -> BackendResult<()> {
        if end <= timer.start || end > Utc::now() {
            return Err("End time must be after the start and at or before now.".into());
        }
        let (group, action) = match timer.key.source {
            Source::Local => ("track", "stop"),
            Source::Server => {
                // Treat a timer that was already booked elsewhere as read-only.
                let current = self.server_timers()?;
                if !current
                    .iter()
                    .any(|running| running.key == timer.key && running.start == timer.start)
                {
                    return Err("This server timer is no longer running.".into());
                }
                ("te", "update")
            }
        };
        let end_arg = format!("--end={}", end.to_rfc3339());
        let result: Entry = self.json(&[
            "--no-interactive",
            group,
            action,
            "--json",
            &end_arg,
            "--",
            &timer.key.id,
        ])?;
        if result.end.is_none() {
            return Err("Solidtime did not return a completed entry.".into());
        }
        Ok(())
    }

    pub fn projects(&self) -> BackendResult<Vec<Project>> {
        let mut projects: Vec<Project> =
            self.json(&["--no-interactive", "project", "list", "--json"])?;
        projects.sort_by_cached_key(|project| (project.is_archived, project.name.to_lowercase()));
        Ok(projects)
    }

    pub fn project_details(&self, id: &str) -> BackendResult<ProjectDetails> {
        let project = self.json(&["--no-interactive", "project", "show", "--json", "--", id])?;
        let mut tasks = self.project_tasks(id)?;
        tasks.sort_by_cached_key(|task| (task.is_done, task.name.to_lowercase()));
        Ok(ProjectDetails { project, tasks })
    }

    fn project_tasks(&self, project: &str) -> BackendResult<Vec<Task>> {
        self.json(&[
            "--no-interactive",
            "task",
            "list",
            "--done",
            "--json",
            &format!("--project={project}"),
        ])
    }

    pub fn save_task(&self, project: &str, edit: &TaskEdit) -> BackendResult<Task> {
        let name = edit.name.trim();
        let estimate = edit.estimate.trim();

        let Some(original) = &edit.original else {
            let name_arg = format!("--name={name}");
            let project_arg = format!("--project={project}");
            let estimate_arg = format!("--estimate={estimate}");
            let mut args = vec![
                "--no-interactive",
                "task",
                "create",
                "--json",
                &name_arg,
                &project_arg,
            ];
            if !estimate.is_empty() {
                args.push(&estimate_arg);
            }
            return self.json(&args);
        };

        let rename = crate::work::plain_text(&original.name) != edit.name;
        let old_estimate = original.estimated_time.map(|value| value.to_string());
        let change_estimate = !estimate.is_empty() && old_estimate.as_deref() != Some(estimate);
        let change_status = edit.done != original.is_done;
        if !rename && !change_estimate && !change_status {
            return Err("No task changes to save.".into());
        }

        // The update API requires a name even for status and estimate changes.
        // Use the latest name so a status change does not restore a stale name.
        let current = self
            .project_tasks(project)?
            .into_iter()
            .find(|task| task.id == original.id)
            .ok_or_else(|| {
                "This task is no longer available in the project. Press R to refresh.".to_owned()
            })?;
        if (rename && current.name != original.name && current.name != name)
            || (change_estimate && current.estimated_time != original.estimated_time)
        {
            return Err(
                "This task changed since you opened it. Reopen the task before editing.".into(),
            );
        }
        let apply_rename = rename && current.name != name;
        let apply_status = change_status && current.is_done != edit.done;
        if !apply_rename && !change_estimate && !apply_status {
            return Ok(current);
        }
        let name_arg = format!("--name={}", if apply_rename { name } else { &current.name });
        let estimate_arg = format!("--estimate={estimate}");
        let mut args = vec!["--no-interactive", "task", "update", "--json", &name_arg];
        if change_estimate {
            args.push(&estimate_arg);
        }
        if apply_status {
            args.push(if edit.done { "--done" } else { "--no-done" });
        }
        args.extend(["--", &original.id]);
        self.json(&args)
    }
}
