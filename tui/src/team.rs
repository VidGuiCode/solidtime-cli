use crate::backend::{Backend, BackendResult, Entry};
use serde::Deserialize;
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

const ROSTER_TTL: Duration = Duration::from_secs(300);
const PAGE_SIZE: usize = 100;

#[derive(Deserialize)]
struct Member {
    id: String,
    user_id: Option<String>,
    name: String,
    #[serde(default)]
    is_placeholder: bool,
    #[serde(default)]
    role: String,
}

#[derive(Deserialize)]
struct TeamEntry {
    member_id: Option<String>,
    user_id: Option<String>,
    #[serde(flatten)]
    entry: Entry,
}

pub struct TeamRow {
    pub name: String,
    pub entry: Entry,
}

pub struct TeamRoster {
    members: Vec<Member>,
    fetched_at: Instant,
}

pub struct TeamSnapshot {
    roster: Option<Arc<TeamRoster>>,
    result: BackendResult<Vec<TeamRow>>,
}

#[derive(Default)]
pub struct TeamActivity {
    pub result: Option<BackendResult<Vec<TeamRow>>>,
    pub loading: bool,
    last_attempt: Option<Instant>,
    roster: Option<Arc<TeamRoster>>,
    roster_generation: u64,
}

impl TeamActivity {
    pub fn due(&self, interval: Duration) -> bool {
        !self.loading && self.until_due(interval).is_zero()
    }

    pub fn until_due(&self, interval: Duration) -> Duration {
        self.last_attempt.map_or(Duration::ZERO, |time| {
            interval.saturating_sub(time.elapsed())
        })
    }

    pub fn begin(&mut self, now: Instant) -> (u64, Option<Arc<TeamRoster>>) {
        self.loading = true;
        self.last_attempt = Some(now);
        let roster = self
            .roster
            .as_ref()
            .filter(|roster| now.saturating_duration_since(roster.fetched_at) < ROSTER_TTL)
            .cloned();
        (self.roster_generation, roster)
    }

    pub fn apply(&mut self, generation: u64, snapshot: TeamSnapshot) {
        self.loading = false;
        if generation == self.roster_generation {
            self.roster = snapshot.roster;
            self.result = Some(snapshot.result);
        }
    }

    pub fn has_running(&self) -> bool {
        // Running entries sort ahead of completed entries.
        matches!(&self.result, Some(Ok(rows)) if rows.first().is_some_and(|row| row.entry.end.is_none()))
    }

    pub fn invalidate(&mut self) {
        self.last_attempt = None;
    }

    pub fn invalidate_roster(&mut self) {
        self.roster = None;
        self.roster_generation = self.roster_generation.wrapping_add(1);
        self.invalidate();
    }
}

impl Backend {
    pub fn team_activity(&self, cached: Option<Arc<TeamRoster>>) -> TeamSnapshot {
        let roster = cached.map_or_else(|| self.team_roster(), Ok);
        match roster {
            Ok(roster) => TeamSnapshot {
                result: self.team_rows(&roster.members),
                roster: Some(roster),
            },
            Err(error) => TeamSnapshot {
                roster: None,
                result: Err(error),
            },
        }
    }

    fn team_roster(&self) -> BackendResult<Arc<TeamRoster>> {
        let mut members: Vec<Member> =
            self.json(&["--no-interactive", "member", "list", "--json"])?;
        members.retain(|member| !member.is_placeholder && member.role != "placeholder");
        Ok(Arc::new(TeamRoster {
            members,
            fetched_at: Instant::now(),
        }))
    }

    fn team_rows(&self, members: &[Member]) -> BackendResult<Vec<TeamRow>> {
        if members.is_empty() {
            return Ok(Vec::new());
        }
        let by_member: HashMap<_, _> = members
            .iter()
            .enumerate()
            .map(|(index, member)| (member.id.as_str(), index))
            .collect();
        let by_user: HashMap<_, _> = members
            .iter()
            .enumerate()
            .filter_map(|(index, member)| Some((member.user_id.as_deref()?, index)))
            .collect();
        let mut latest = vec![None; members.len()];
        let mut record = |row: TeamEntry| {
            let index = row
                .member_id
                .as_deref()
                .and_then(|id| by_member.get(id))
                .or_else(|| row.user_id.as_deref().and_then(|id| by_user.get(id)));
            if let Some(&index) = index {
                let entry = row.entry;
                if latest[index]
                    .as_ref()
                    .is_none_or(|prev| entry_priority(&entry) > entry_priority(prev))
                {
                    latest[index] = Some(entry);
                }
            }
        };

        let limit = PAGE_SIZE.to_string();
        let recent: Vec<TeamEntry> = self.json(&[
            "--no-interactive",
            "te",
            "list",
            "--limit",
            &limit,
            "--json",
        ])?;
        let more_recent = recent.len() >= PAGE_SIZE;
        for row in recent.into_iter().filter(|row| row.entry.end.is_some()) {
            record(row);
        }

        let mut seen = HashSet::new();
        for offset in (0..).step_by(PAGE_SIZE) {
            let page: Vec<TeamEntry> = self.json(&[
                "--no-interactive",
                "te",
                "list",
                "--active",
                "--limit",
                &limit,
                "--offset",
                &offset.to_string(),
                "--json",
            ])?;
            let count = page.len();
            let before = seen.len();
            for row in page {
                if seen.insert(row.entry.id.clone()) && row.entry.end.is_none() {
                    record(row);
                }
            }
            if count < PAGE_SIZE {
                break;
            }
            if seen.len() == before {
                return Err("Solidtime returned the same page of team timers twice.".into());
            }
        }

        let mut rows = Vec::new();
        for (member, latest) in members.iter().zip(latest) {
            let entry = match latest {
                None if more_recent => self.latest_completion(&member.id)?,
                other => other,
            };
            if let Some(entry) = entry {
                rows.push(TeamRow {
                    name: member.name.clone(),
                    entry,
                });
            }
        }
        rows.sort_by_key(|row| Reverse(entry_priority(&row.entry)));
        Ok(rows)
    }

    fn latest_completion(&self, member: &str) -> BackendResult<Option<Entry>> {
        // A member normally has at most one running entry, which can precede their last booking.
        let entries: Vec<Entry> = self.json(&[
            "--no-interactive",
            "te",
            "list",
            "--member",
            member,
            "--limit",
            "2",
            "--json",
        ])?;
        Ok(entries
            .into_iter()
            .filter(|entry| entry.end.is_some())
            .max_by_key(|entry| entry.start))
    }
}

fn entry_priority(entry: &Entry) -> (bool, chrono::DateTime<chrono::Utc>) {
    (entry.end.is_none(), entry.start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roster_expires_and_in_flight_refresh_cannot_restore_an_invalidated_roster() {
        let now = Instant::now();
        let roster = Arc::new(TeamRoster {
            members: Vec::new(),
            fetched_at: now,
        });
        let snapshot = || TeamSnapshot {
            roster: Some(Arc::clone(&roster)),
            result: Ok(Vec::new()),
        };
        let mut team = TeamActivity::default();
        let (generation, cached) = team.begin(now);
        assert!(cached.is_none());
        team.apply(generation, snapshot());

        let (generation, cached) = team.begin(now + Duration::from_secs(30));
        assert!(cached.is_some_and(|cached| Arc::ptr_eq(&cached, &roster)));
        team.invalidate_roster();
        team.apply(generation, snapshot());
        let (generation, cached) = team.begin(now + Duration::from_secs(30));
        assert!(cached.is_none());

        team.apply(generation, snapshot());
        assert!(team.begin(now + ROSTER_TTL).1.is_none());
    }
}
