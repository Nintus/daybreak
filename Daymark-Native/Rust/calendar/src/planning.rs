//! Local availability derived from a selected set of calendars. Every result
//! is a candidate for review, never a reservation or a remote operation.
use crate::model::{self, Check, Event};
use chrono::{
    DateTime, Datelike, Duration, NaiveDate as Date, NaiveDateTime as Time, NaiveTime, TimeZone,
    Utc,
};
use chrono_tz::Tz;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub start: Time,
    pub end: Time,
}

#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub first: Date,
    pub days: u32,
    pub start_minute: u16,
    pub end_minute: u16,
    pub length: u16,
    pub weekends: bool,
    pub all_day_busy: bool,
    pub display: Tz,
}

fn period(e: &Event, z: Tz) -> Check<(DateTime<Utc>, DateTime<Utc>)> {
    if let (Some(a), Some(b)) = (e.start_utc, e.end_utc) {
        return Ok((a, b));
    }
    // Cover both folds for a floating appointment in an ambiguous hour.
    let start = model::local_time(e.start, z, false)?;
    let end = model::local_time(e.end, z, true)?;
    Ok((start, end))
}

impl Window {
    fn validate(&self) -> Check<()> {
        if !(2..=9998).contains(&self.first.year()) || !(1..=31).contains(&self.days) {
            return Err("Choose a date range up to 31 days.");
        }
        if self.end_minute > 1440 || self.start_minute >= self.end_minute {
            return Err("Choose an end time after the start of your working day.");
        }
        if self.length < 5 || self.length > self.end_minute - self.start_minute {
            return Err("Choose a duration of at least 5 minutes that fits your working day.");
        }
        Ok(())
    }
    /// The provider range is exclusive at the end. Check the actual working
    /// hours in UTC so a missing day cannot be mistaken for an empty one.
    pub fn covered_by(&self, start: DateTime<Utc>, end: DateTime<Utc>) -> bool {
        if self.validate().is_err() {
            return false;
        }
        let midnight = self.first.and_time(NaiveTime::MIN);
        let first = midnight + Duration::minutes(self.start_minute.into());
        let last = midnight
            + Duration::days(i64::from(self.days) - 1)
            + Duration::minutes(self.end_minute.into());
        model::local_time(first, self.display, false).is_ok_and(|a| a >= start)
            && model::local_time(last, self.display, true).is_ok_and(|b| b <= end)
    }
    /// Calendar exceptions are resolved before filtering on free/busy, so a
    /// single transparent override correctly frees an otherwise busy interval.
    pub fn find<'a>(
        &self,
        events: impl Iterator<Item = &'a Event>,
        excluded: &HashSet<String>,
        now: DateTime<Utc>,
    ) -> Check<Vec<Slot>> {
        self.validate()?;
        let events = model::visible(events, self.first, self.days, self.display, excluded)?;
        let mut busy=events.iter().filter(|e|!e.show_as_free&&!e.is_marker()&&(!e.all_day||self.all_day_busy))
            .map(|e|period(e,self.display)).collect::<Check<Vec<_>>>()
            .map_err(|_|"Check floating appointments around the clock change before relying on availability.")?;
        busy.sort_unstable();
        let mut slots = vec![];
        let span = Duration::minutes(self.length.into());
        let mut index = 0;
        for i in 0..self.days {
            let day = self.first + Duration::days(i.into());
            if !self.weekends && day.weekday().num_days_from_monday() >= 5 {
                continue;
            }
            let midnight = day.and_time(NaiveTime::MIN);
            let first = self.start_minute.div_ceil(15) * 15;
            for minute in (first..=self.end_minute - self.length).step_by(15) {
                let start = midnight + Duration::minutes(minute.into());
                let end = start + span;
                // An unambiguous clock label and the exact requested elapsed
                // time must agree, even on a clock-change weekend.
                let Some(a) = self
                    .display
                    .from_local_datetime(&start)
                    .single()
                    .map(|t| t.to_utc())
                else {
                    continue;
                };
                let Some(b) = self
                    .display
                    .from_local_datetime(&end)
                    .single()
                    .map(|t| t.to_utc())
                else {
                    continue;
                };
                if a < now || b - a != span {
                    continue;
                }
                while index < busy.len() && busy[index].1 <= a {
                    index += 1;
                }
                if index == busy.len() || busy[index].0 >= b {
                    slots.push(Slot { start, end })
                }
            }
        }
        Ok(slots)
    }
}

/// Check one appointment against other visible occurrences. Editing an
/// occurrence skips just its original instance. Editing a master checks its
/// first proposed date against other appointments, not its old schedule.
pub fn conflicts<'a>(
    candidate: &Event,
    events: impl Iterator<Item = &'a Event>,
    display: Tz,
    excluded: &HashSet<String>,
) -> Check<Vec<Event>> {
    if candidate.show_as_free {
        return Ok(Vec::new());
    }
    let projected = model::project(candidate, display);
    let days = (projected.end.date() - projected.start.date())
        .num_days()
        .max(0)
        + 1;
    let all = model::visible(
        events,
        projected.start.date(),
        u32::try_from(days).map_err(|_| "Choose a shorter date range.")?,
        display,
        excluded,
    )?;
    let (start, end) = period(candidate, display)?;
    let mut conflicts = Vec::new();
    for e in all {
        if e.show_as_free || e.is_marker() {
            continue;
        }
        if let Some(master) = candidate.series_id {
            if e.series_id == Some(master) && candidate.original_start == e.original_start {
                continue;
            }
        } else if e.id == candidate.id || e.series_id == Some(candidate.id) {
            continue;
        }
        let (a, b) = period(&e, display)?;
        if start < b && a < end {
            conflicts.push(e)
        }
    }
    Ok(conflicts)
}
