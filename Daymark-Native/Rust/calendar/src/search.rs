//! Calendar search operates only on the caller's local and cached data.
use crate::model::{self, Check, Event};
use chrono::{Duration, NaiveDate as Date, NaiveTime};
use chrono_tz::Tz;
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Field {
    #[default]
    Everywhere,
    Title,
    Location,
    Notes,
}
impl Field {
    pub const ALL: [Self; 4] = [Self::Everywhere, Self::Title, Self::Location, Self::Notes];
    pub fn name(self) -> &'static str {
        match self {
            Self::Everywhere => "All text",
            Self::Title => "Title",
            Self::Location => "Location",
            Self::Notes => "Notes",
        }
    }
    pub fn matches(self, event: &Event, needle: &str) -> bool {
        let test = |s: &str| s.to_lowercase().contains(needle);
        match self {
            Self::Everywhere => test(&event.title) || test(&event.location) || test(&event.notes),
            Self::Title => test(&event.title),
            Self::Location => test(&event.location),
            Self::Notes => test(&event.notes),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub first: Date,
    pub days: u32,
}
impl Range {
    pub fn inclusive(first: &str, last: &str) -> Check<Self> {
        let read = |v: &str| v.trim().parse::<Date>().map_err(|_| "Choose both dates.");
        let first = read(first)?;
        let last = read(last)?;
        let days = (last - first).num_days() + 1;
        if !(1..=1096).contains(&days) {
            return Err("Choose 1 to 1,096 days, with the end on or after the start.");
        }
        Ok(Self {
            first,
            days: days as u32,
        })
    }
}
pub struct Query<'a> {
    pub text: &'a str,
    pub field: Field,
    pub calendar: Option<&'a str>,
    pub hidden: &'a HashSet<String>,
    pub display: Tz,
    pub anchor: Date,
    pub range: Option<Range>,
}
#[derive(Default)]
pub struct Matches {
    pub events: Vec<Event>,
    pub total: usize,
}
impl Query<'_> {
    pub fn nearby(anchor: Date) -> Range {
        Range {
            first: anchor - Duration::days(31),
            days: 397,
        }
    }
    pub fn find<'a>(&self, events: impl Iterator<Item = &'a Event>) -> Check<Matches> {
        let needle = self.text.trim().to_lowercase();
        if needle.is_empty() {
            return Ok(Matches::default());
        }
        let scope = self.range.unwrap_or_else(|| Self::nearby(self.anchor));
        let mut singles = vec![];
        let mut recurring = vec![];
        let clock = |e: &Event| {
            e.start_utc
                .map_or(e.start, |t| t.with_timezone(&self.display).naive_local())
        };
        let from = scope.first.and_time(NaiveTime::MIN);
        let until = from + Duration::days(i64::from(scope.days));
        for e in events {
            if self.calendar.is_some_and(|id| id != e.calendar_id)
                || self.hidden.contains(&e.calendar_id)
            {
                continue;
            }
            if e.series_id.is_some() || e.recurrence.is_some() {
                recurring.push(e);
                continue;
            }
            if e.is_cancelled || !self.field.matches(e, &needle) {
                continue;
            }
            let start = clock(e);
            if self.range.is_some()
                && !Event::on_days(
                    start,
                    e.end_utc
                        .map_or(e.end, |t| t.with_timezone(&self.display).naive_local()),
                    from,
                    until,
                )
            {
                continue;
            }
            singles.push((start, e));
        }
        // Keep references until the final page to avoid copying long notes
        // for every hit. Master and exception rows stay together until expanded.
        let occurrences = model::visible(
            recurring,
            scope.first,
            scope.days,
            self.display,
            self.hidden,
        )?;
        for e in &occurrences {
            if self.field.matches(e, &needle) {
                singles.push((clock(e), e));
            }
        }
        let day = self.anchor.and_time(NaiveTime::MIN);
        let total = singles.len();
        if total > 200 && self.range.is_none() {
            // Keep the nearest dates rather than burying current events
            // under years of old matches.
            singles.sort_unstable_by_key(|(t, e)| ((*t - day).num_seconds().unsigned_abs(), e.id));
            singles.truncate(200);
        }
        singles.sort_unstable_by(|(a, x), (b, y)| {
            a.cmp(b)
                .then_with(|| x.title.cmp(&y.title))
                .then_with(|| x.id.cmp(&y.id))
        });
        Ok(Matches {
            total,
            events: singles
                .into_iter()
                .take(200)
                .map(|(_, e)| e.clone())
                .collect(),
        })
    }
}
