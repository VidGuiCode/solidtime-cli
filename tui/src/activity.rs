use crate::backend::{BackendResult, Entry};
use chrono::{DateTime, Datelike, Days, Local, NaiveDate, TimeZone, Utc};
use std::time::{Duration, Instant};

pub const WEEKS: usize = 13;
const DAYS: usize = WEEKS * 7;
const CACHE_INTERVAL: Duration = Duration::from_secs(300);

pub struct Activity {
    pub today: NaiveDate,
    days: [u64; DAYS],
}

impl Activity {
    pub fn new(today: NaiveDate) -> Self {
        Self {
            today,
            days: [0; DAYS],
        }
    }

    pub fn start(today: NaiveDate) -> NaiveDate {
        today
            - Days::new((WEEKS as u64 - 1) * 7 + u64::from(today.weekday().num_days_from_monday()))
    }

    pub fn bounds(&self) -> BackendResult<(DateTime<Utc>, DateTime<Utc>)> {
        let midnight = |date: NaiveDate| {
            Local
                .from_local_datetime(&date.and_time(chrono::NaiveTime::MIN))
                .earliest()
                .map(|time| time.with_timezone(&Utc))
                .ok_or_else(|| "Could not determine the start of a local day.".to_owned())
        };
        Ok((
            midnight(Self::start(self.today))?,
            midnight(self.today + Days::new(1))?,
        ))
    }

    fn index(&self, date: NaiveDate) -> Option<usize> {
        let offset = (date - Self::start(self.today)).num_days();
        (offset >= 0 && date <= self.today).then_some(offset as usize)
    }

    pub fn day(&self, date: NaiveDate) -> Option<u64> {
        self.index(date).map(|index| self.days[index])
    }

    pub fn add(&mut self, entry: &Entry) {
        if entry.end.is_none() {
            return;
        }
        let start = entry.start.with_timezone(&Local);
        if let Some(index) = self.index(start.date_naive()) {
            self.days[index] = self.days[index].saturating_add(entry.duration());
        }
    }
}

#[derive(Default)]
pub struct ActivityCache {
    pub loading: bool,
    pub data: Option<Box<Activity>>,
    pub error: Option<String>,
    last_attempt: Option<(NaiveDate, Instant)>,
}

impl ActivityCache {
    pub fn due(&self, today: NaiveDate) -> bool {
        !self.loading
            && self
                .last_attempt
                .is_none_or(|(date, time)| date != today || time.elapsed() >= CACHE_INTERVAL)
    }

    pub fn begin(&mut self, today: NaiveDate) {
        self.loading = true;
        self.last_attempt = Some((today, Instant::now()));
    }

    pub fn apply(&mut self, result: BackendResult<Box<Activity>>) {
        self.loading = false;
        match result {
            Ok(activity) => {
                self.data = Some(activity);
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub fn invalidate(&mut self) {
        self.last_attempt = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monday_starts_the_last_column_and_keeps_the_previous_six_days() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 23).unwrap();
        let graph = Activity::new(today);
        let first = NaiveDate::from_ymd_opt(2026, 8, 31).unwrap();
        assert_eq!(Activity::start(today), first);
        assert!(graph.day(first - Days::new(1)).is_none());
        assert!(graph.day(today - Days::new(6)).is_some());
        assert!(graph.day(today + Days::new(1)).is_none());
    }

    #[test]
    fn completed_entry_crossing_midnight_counts_toward_its_start_day() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 27).unwrap();
        let yesterday = today - Days::new(1);
        let start = Local
            .from_local_datetime(&yesterday.and_hms_opt(23, 30, 0).unwrap())
            .earliest()
            .unwrap()
            .with_timezone(&Utc);
        let end = start + chrono::TimeDelta::hours(2);
        let mut graph = Activity::new(today);
        for end in [Some(end), None] {
            let entry = serde_json::from_value(serde_json::json!({
                "id": "activity-fixture",
                "start": start,
                "end": end,
                "duration": 7200
            }))
            .unwrap();
            graph.add(&entry);
        }
        assert_eq!(graph.day(yesterday), Some(7200));
        assert_eq!(graph.day(today), Some(0));
    }
}
