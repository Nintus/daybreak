//! Data shared between the calendar views and platform-specific storage.
use crate::{engine, zone};
use chrono::{
    DateTime, Datelike, Duration, LocalResult, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc,
};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub type Check<T> = Result<T, &'static str>;
pub const BACKUP_LIMIT: usize = 20_000_000;
pub const COLORS: [&str; 5] = ["Blue", "Teal", "Violet", "Orange", "Rose"];
mod month;
mod range;
pub use month::{MONTH_CELLS, MONTH_TITLES, MonthDay, month_days};
pub(crate) use range::occurrence;
pub use range::{DaySlot, layout, local_time, project, visible};
fn one() -> i32 {
    1
}
fn personal() -> String {
    "personal".into()
}
fn blue() -> String {
    "Blue".into()
}
fn personal_list() -> Vec<Calendar> {
    vec![Calendar::default()]
}
fn valid_string(text: &str, limit: usize) -> bool {
    !text.contains('\0') && text.encode_utf16().count() <= limit
}
fn valid_date(date: NaiveDate) -> bool {
    (1..=9999).contains(&date.year())
}
fn valid_name(text: &str, limit: usize) -> bool {
    !text.trim().is_empty() && valid_string(text, limit)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Calendar {
    pub id: String,
    pub name: String,
    #[serde(default = "blue")]
    pub color: String,
}
impl Default for Calendar {
    fn default() -> Self {
        Self {
            id: personal(),
            name: "My calendar".into(),
            color: "Teal".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase")]
pub struct Task {
    pub id: Uuid,
    pub title: String,
    pub due_date: Option<NaiveDate>,
    #[serde(default)]
    pub is_completed: bool,
    #[serde(default)]
    pub is_important: bool,
    #[serde(default)]
    pub notes: String,
    pub scheduled_event_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub list: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimate_minutes: Option<u16>,
}

/// Numeric values mirror the native backup and shared engine contract.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Rule {
    pub frequency: i32,
    #[serde(default = "one")]
    pub interval: i32,
    #[serde(default)]
    pub weekdays: i32,
    #[serde(default)]
    pub monthly_pattern: i32,
    pub count: Option<i32>,
    pub until: Option<NaiveDate>,
}

impl Rule {
    pub fn new(frequency: i32) -> Self {
        Self {
            frequency,
            interval: 1,
            weekdays: 0,
            monthly_pattern: 0,
            count: None,
            until: None,
        }
    }
    fn validate(&self, seed: NaiveDate) -> Check<()> {
        if self.until.is_some_and(|day| day < seed || !valid_date(day))
            || self
                .count
                .is_some_and(|n| !(1..=10_000).contains(&n) || self.until.is_some())
        {
            return Err(
                "Choose either a repeat end date on or after the start, or 1–10,000 occurrences.",
            );
        }
        let request = self.request(seed, seed, seed);
        if request.expand(&mut [0]) != Some(1) {
            return Err("Check the repeat interval, start weekday and monthly pattern.");
        }
        Ok(())
    }
    fn request(&self, seed: NaiveDate, first: NaiveDate, last: NaiveDate) -> engine::Request {
        let day = |date: NaiveDate| date.num_days_from_ce() - 1;
        engine::Request {
            seed: day(seed),
            first: day(first),
            last: day(self.until.map_or(last, |u| u.min(last))),
            frequency: self.frequency,
            interval: self.interval,
            weekdays: self.weekdays,
            pattern: self.monthly_pattern,
            count: self.count.unwrap_or(0),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase")]
pub struct Event {
    pub id: Uuid,
    pub title: String,
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    #[serde(default)]
    pub all_day: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub show_as_free: bool,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub notes: String,
    pub time_zone_id: Option<String>,
    pub start_utc: Option<DateTime<Utc>>,
    pub end_utc: Option<DateTime<Utc>>,
    #[serde(default = "personal")]
    pub calendar_id: String,
    pub recurrence: Option<Rule>,
    pub series_id: Option<Uuid>,
    pub original_start: Option<NaiveDateTime>,
    #[serde(default)]
    pub is_cancelled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reminder_minutes: Option<i32>,
}

impl Event {
    pub fn new(title: &str, start: NaiveDateTime, end: NaiveDateTime, calendar_id: &str) -> Self {
        Self {
            id: Uuid::new_v4(),
            title: title.into(),
            start,
            end,
            calendar_id: calendar_id.into(),
            ..Self::default()
        }
    }
    pub fn anchor(&mut self, time_zone: Option<Tz>, late_start: bool, late_end: bool) -> Check<()> {
        if let Some(z) = time_zone.filter(|_| !self.all_day) {
            let first = local_time(self.start, z, late_start)?;
            let last = local_time(self.end, z, late_end)?;
            self.start_utc = Some(first);
            self.end_utc = Some(last);
            self.time_zone_id = Some(z.name().into());
        } else {
            self.start_utc = None;
            self.end_utc = None;
            self.time_zone_id = None;
        }
        self.validate()
    }
    /// A provider can supply a timestamp marker at an instant, including
    /// midnight. Preserve its true time and never count it as busy time.
    pub fn is_marker(&self) -> bool {
        !self.all_day
            && self.start_utc.is_some()
            && self.start_utc == self.end_utc
            && self.calendar_id.starts_with("remote-")
    }
    /// Intersection with a half-open range of whole days. Keep the start day
    /// if the wall clock repeats or the event is an instant at midnight.
    pub fn on_days(
        start: NaiveDateTime,
        end: NaiveDateTime,
        from: NaiveDateTime,
        through: NaiveDateTime,
    ) -> bool {
        start < through && (start >= from || end > from)
    }
    pub fn validate(&self) -> Check<()> {
        if self.id.is_nil() || !valid_name(&self.title, 300) {
            return Err("Give the event a title of up to 300 characters.");
        }
        if !valid_name(&self.calendar_id, 200)
            || !valid_string(&self.location, 1000)
            || !valid_string(&self.notes, 10_000)
        {
            return Err(
                "Check the calendar, location and notes. Locations allow 1,000 characters and notes allow 10,000.",
            );
        }
        if !valid_date(self.start.date())
            || !valid_date(self.end.date())
            || self.original_start.is_some_and(|d| !valid_date(d.date()))
        {
            return Err("Choose a date between years 1 and 9999.");
        }
        if self.series_id.is_some() != self.original_start.is_some()
            || self
                .series_id
                .is_some_and(|id| id.is_nil() || self.recurrence.is_some())
            || (self.is_cancelled && self.series_id.is_none())
        {
            return Err("Invalid recurring occurrence.");
        }
        if self
            .reminder_minutes
            .is_some_and(|n| !(0..=10_080).contains(&n))
        {
            return Err("Reminders can be up to one week early.");
        }
        if let Some(rule) = &self.recurrence {
            rule.validate(self.start.date())?;
        }
        match (&self.time_zone_id, self.start_utc, self.end_utc) {
            (None, None, None) if self.end > self.start => {}
            (Some(name), Some(first), Some(last))
                if !self.all_day
                    && (last > first || self.is_marker())
                    && zone(name).is_some()
                    && valid_date(first.date_naive())
                    && valid_date(last.date_naive()) => {}
            _ => return Err("Check the time zone and choose an end after the start."),
        }
        if self.all_day
            && (self.start.time() != NaiveTime::MIN || self.end.time() != NaiveTime::MIN)
        {
            return Err("All-day events use midnight boundaries.");
        }
        Ok(())
    }
    pub fn same_schedule(&self, other: &Self) -> bool {
        self.start == other.start
            && self.end == other.end
            && self.all_day == other.all_day
            && self.time_zone_id == other.time_zone_id
            && self.start_utc == other.start_utc
            && self.end_utc == other.end_utc
            && self.recurrence == other.recurrence
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", try_from = "Backup")]
pub struct Document {
    pub version: i32,
    pub events: Vec<Event>,
    pub calendars: Vec<Calendar>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<Task>,
}
// WPF versions 1 and 2 wrote Calendars as either missing or null.
// Distinguish that representation from an explicit, invalid empty list.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Backup {
    version: i32,
    events: Vec<Event>,
    calendars: Option<Vec<Calendar>>,
    tasks: Option<Vec<Task>>,
}
impl TryFrom<Backup> for Document {
    type Error = &'static str;
    fn try_from(value: Backup) -> Check<Self> {
        if value.version < 3 && value.calendars.is_some() {
            return Err("Named calendars require version 3 or newer.");
        }
        Ok(Self {
            version: value.version,
            events: value.events,
            calendars: value.calendars.unwrap_or_else(personal_list),
            tasks: value.tasks.unwrap_or_default(),
        })
    }
}
impl Default for Document {
    fn default() -> Self {
        Self {
            version: 3,
            events: vec![],
            calendars: personal_list(),
            tasks: vec![],
        }
    }
}
impl Document {
    pub fn upgrade(&mut self) {
        self.version = self.schema();
    }
    fn schema(&self) -> i32 {
        if self
            .tasks
            .iter()
            .any(|t| !t.list.is_empty() || t.estimate_minutes.is_some())
            || self.events.iter().any(|e| e.show_as_free)
        {
            6
        } else if !self.tasks.is_empty() {
            5
        } else if self.events.iter().any(|e| e.reminder_minutes.is_some()) {
            4
        } else {
            3
        }
    }
    pub fn from_backup(data: &[u8]) -> Check<Self> {
        if data.len() > BACKUP_LIMIT {
            return Err("Choose a Daymark calendar under 20 MB.");
        }
        let data = data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(data);
        let mut doc: Self =
            serde_json::from_slice(data).map_err(|_| "Choose a UTF-8 Daymark calendar backup.")?;
        if doc.version < 3
            && doc.events.iter().any(|e| {
                (doc.version == 1 && e.time_zone_id.is_some())
                    || e.recurrence.is_some()
                    || e.series_id.is_some()
                    || e.calendar_id != "personal"
            })
        {
            return Err("This backup’s version does not match its data.");
        }
        doc.validate()?;
        let version = doc.version;
        doc.upgrade();
        if version < 6 && doc.version == 6 {
            return Err("Lists, estimates and availability need Daymark backup version 6.");
        }

        Ok(doc)
    }
    pub fn backup(&self) -> Check<Vec<u8>> {
        self.validate()?;
        // The host normally calls upgrade when committing. Other clients can
        // export a changed document directly without downgrading its schema.
        let mut normalized;
        let doc = if self.version == self.schema() {
            self
        } else {
            normalized = self.clone();
            normalized.upgrade();
            &normalized
        };
        let bytes = serde_json::to_vec(doc).map_err(|_| "Couldn’t prepare the calendar backup.")?;
        if bytes.len() > BACKUP_LIMIT {
            return Err("The local calendar exceeds the 20 MB limit.");
        }
        Ok(bytes)
    }
    pub fn validate(&self) -> Check<()> {
        if !(1..=6).contains(&self.version)
            || self.events.len() > 100_000
            || self.tasks.len() > 10_000
            || !(1..=100).contains(&self.calendars.len())
        {
            return Err("Unsupported Daymark version or calendar size.");
        }
        let mut ids = HashSet::new();
        for cal in &self.calendars {
            if !valid_name(&cal.id, 200)
                || cal.id.starts_with("remote-")
                || !ids.insert(&cal.id)
                || !valid_name(&cal.name, 80)
                || !COLORS.contains(&cal.color.as_str())
            {
                return Err("Each local calendar needs a unique ID, name and color.");
            }
        }
        let mut events = HashMap::new();
        for e in &self.events {
            e.validate()?;
            if !ids.contains(&e.calendar_id) || events.insert(e.id, e).is_some() {
                return Err("Duplicate event or unknown local calendar.");
            }
        }
        let mut changed = HashSet::new();
        for e in &self.events {
            if let Some(series) = e.series_id {
                let original = e.original_start.unwrap();
                let master = events.get(&series).ok_or("Missing recurring series.")?;
                if master.calendar_id != e.calendar_id
                    || !changed.insert((series, original))
                    || !range::scheduled(master, original)?
                {
                    return Err("Invalid or duplicate recurring exception.");
                }
            }
        }
        let mut tasks = HashSet::new();
        let mut blocks = HashSet::new();
        for task in &self.tasks {
            if task.id.is_nil()
                || !tasks.insert(task.id)
                || !valid_name(&task.title, 300)
                || !valid_string(&task.notes, 10_000)
                || task
                    .due_date
                    .is_some_and(|d| !(2..=9998).contains(&d.year()))
            {
                return Err("Check the task’s title, due date and notes.");
            }
            if task
                .estimate_minutes
                .is_some_and(|m| !(5..=1440).contains(&m))
                || task.list.trim() != task.list
                || !valid_string(&task.list, 64)
                || task.list.chars().any(char::is_control)
            {
                return Err(
                    "Choose a list name of up to 64 characters and an estimate between 5 minutes and 24 hours.",
                );
            }
            if let Some(id) = task.scheduled_event_id
                && (!blocks.insert(id)
                    || !events.get(&id).is_some_and(|e| {
                        !e.all_day && e.series_id.is_none() && e.recurrence.is_none()
                    }))
            {
                return Err("A task’s time block must be a separate, timed appointment.");
            }
        }
        Ok(())
    }
    pub fn save_event(&mut self, mut event: Event, reset: bool) -> Check<()> {
        event.validate()?;
        if let Some(series) = event.series_id {
            if let Some(saved) = self
                .events
                .iter()
                .find(|e| e.series_id == Some(series) && e.original_start == event.original_start)
            {
                event.id = saved.id;
            } else if event.id == series {
                event.id = Uuid::new_v4();
            }
        }
        if self.events.iter().any(|e| e.series_id == Some(event.id)) {
            let master = self
                .events
                .iter()
                .find(|e| e.id == event.id)
                .ok_or("Missing series.")?;
            if !event.same_schedule(master) && !reset {
                return Err("Confirm resetting individual changes to reschedule this series.");
            }
        }
        self.events
            .retain(|e| e.id != event.id && !(reset && e.series_id == Some(event.id)));
        for e in &mut self.events {
            if e.series_id == Some(event.id) {
                e.calendar_id.clone_from(&event.calendar_id);
            }
        }
        self.events.push(event);
        self.upgrade();
        Ok(())
    }
    pub fn delete_event(&mut self, id: Uuid) {
        self.events
            .retain(|e| e.id != id && e.series_id != Some(id));
        for t in &mut self.tasks {
            if t.scheduled_event_id == Some(id) {
                t.scheduled_event_id = None;
            }
        }
        self.upgrade();
    }
}
