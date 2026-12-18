use chrono::{Datelike, Duration, LocalResult, NaiveDate, NaiveTime, TimeZone};
use chrono_tz::Tz;
use daymark_calendar::{
    model::{Check, Event, Rule},
    zone,
};

#[derive(Default, Clone, PartialEq, Eq)]
pub struct Draft {
    pub event: Event,
    pub start_day: String,
    pub end_day: String,
    pub start_at: String,
    pub end_at: String,
    pub zone: String,
    pub late_start: bool,
    pub late_end: bool,
    pub interval: String,
    pub count: String,
    pub until: String,
    pub reminder: String,
    span: Option<Duration>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Title,
    Location,
    Notes,
    StartDay,
    EndDay,
    StartAt,
    EndAt,
    Calendar,
    AllDay,
    Zone,
    LateStart,
    LateEnd,
    Repeat,
    Interval,
    Weekdays,
    Pattern,
    Count,
    Until,
    Reminder,
    Free,
}

fn day(s: &str) -> Check<NaiveDate> {
    s.trim()
        .parse::<NaiveDate>()
        .ok()
        .filter(|d| (2..=9998).contains(&d.year()))
        .ok_or("Enter a date in YYYY-MM-DD format.")
}
use daymark_calendar::quick::time as clock;
fn maybe_num(s: &str) -> Check<Option<i32>> {
    if s.trim().is_empty() {
        Ok(None)
    } else {
        s.trim()
            .parse::<i32>()
            .map(Some)
            .map_err(|_| "Use a whole number.")
    }
}
pub(crate) fn ambiguous(date: &str, time: &str, zone_name: &str) -> bool {
    if let (Ok(d), Ok(t), Some(z)) = (day(date), clock(time), zone(zone_name)) {
        return matches!(
            z.from_local_datetime(&d.and_time(t)),
            LocalResult::Ambiguous(..)
        );
    }
    false
}
fn format_time(t: NaiveTime) -> String {
    if t.format("%S%.f").to_string() == "00" {
        t.format("%H:%M").to_string()
    } else {
        t.to_string()
    }
}
impl Draft {
    pub fn from(event: Event) -> Self {
        let rule = event.recurrence.as_ref();
        let z = event.time_zone_id.as_deref().and_then(zone);
        let late = |wall, utc| {
            z.and_then(|z| z.from_local_datetime(&wall).earliest())
                .is_some_and(|a| Some(a.to_utc()) != utc)
        };
        let span = event.end - event.start;
        Self {
            span: (span > Duration::zero() && !event.all_day).then_some(span),
            start_day: event.start.date().to_string(),
            end_day: (event.end.date() - Duration::days(event.all_day as i64)).to_string(),
            start_at: format_time(event.start.time()),
            end_at: format_time(event.end.time()),
            zone: event.time_zone_id.clone().unwrap_or_default(),
            late_start: late(event.start, event.start_utc),
            late_end: late(event.end, event.end_utc),
            interval: rule.map_or(1, |r| r.interval).to_string(),
            count: rule
                .and_then(|r| r.count)
                .map(|n| n.to_string())
                .unwrap_or_default(),
            until: rule
                .and_then(|r| r.until)
                .map(|d| d.to_string())
                .unwrap_or_default(),
            reminder: event
                .reminder_minutes
                .map(|n| n.to_string())
                .unwrap_or_default(),
            event,
        }
    }
    pub fn new(date: NaiveDate, minute: u32, duration: i64, z: Tz, id: &str) -> Self {
        let from = date.and_time(NaiveTime::MIN) + Duration::minutes(i64::from(minute));
        let mut draft = Self::from(Event::new("", from, from + Duration::minutes(duration), id));
        draft.zone = z.name().into();
        draft
    }
    fn adjust_end(&mut self) {
        if !self.event.all_day
            && let (Some(span), Ok(date), Ok(time)) =
                (self.span, day(&self.start_day), clock(&self.start_at))
            && let Some(end) = date.and_time(time).checked_add_signed(span)
        {
            self.end_day = end.date().to_string();
            self.end_at = format_time(end.time());
        }
    }
    fn remember_span(&mut self) {
        if self.event.all_day {
            return;
        }
        if let (Ok(start), Ok(end), Ok(from), Ok(to)) = (
            day(&self.start_day),
            day(&self.end_day),
            clock(&self.start_at),
            clock(&self.end_at),
        ) {
            let span = end.and_time(to) - start.and_time(from);
            self.span = (span > Duration::zero()).then_some(span);
        }
    }
    pub fn set(&mut self, field: Field, value: String) {
        let enabled = value == "true";
        match field {
            Field::Title => self.event.title = value,
            Field::Free => self.event.show_as_free = enabled,
            Field::Location => self.event.location = value,
            Field::Notes => self.event.notes = value,
            Field::StartDay => {
                if self.event.all_day
                    && let (Ok(old), Ok(last), Ok(new)) =
                        (day(&self.start_day), day(&self.end_day), day(&value))
                {
                    self.end_day = (new + (last - old)).to_string();
                }
                self.start_day = value;
                self.adjust_end();
            }
            Field::EndDay => {
                self.end_day = value;
                self.remember_span();
            }
            Field::StartAt => {
                self.start_at = value;
                self.adjust_end();
            }
            Field::EndAt => {
                self.end_at = value;
                self.remember_span();
            }
            Field::Zone => self.zone = value,
            Field::LateStart => self.late_start = enabled,
            Field::LateEnd => self.late_end = enabled,
            Field::AllDay => {
                if self.event.all_day != enabled {
                    if enabled
                        && clock(&self.end_at) == Ok(NaiveTime::MIN)
                        && let (Ok(first), Ok(last)) = (day(&self.start_day), day(&self.end_day))
                        && last > first
                    {
                        self.end_day = (last - Duration::days(1)).to_string();
                    }
                    self.event.all_day = enabled;
                    if !enabled {
                        if self.start_at == self.end_at && self.span.is_none() {
                            self.start_at = "09:00".into();
                            self.end_at = "10:00".into();
                        } else if clock(&self.end_at) == Ok(NaiveTime::MIN)
                            && let Ok(last) = day(&self.end_day)
                        {
                            self.end_day = (last + Duration::days(1)).to_string();
                        }
                        self.remember_span();
                    }
                }
            }
            Field::Calendar => self.event.calendar_id = value,
            Field::Interval => self.interval = value,
            Field::Count => self.count = value,
            Field::Until => self.until = value,
            Field::Weekdays => {
                if let (Some(r), Ok(mask)) = (&mut self.event.recurrence, value.parse::<i32>()) {
                    r.weekdays = mask;
                }
            }
            Field::Pattern => {
                if let (Some(r), Ok(pattern)) = (&mut self.event.recurrence, value.parse::<i32>()) {
                    r.monthly_pattern = pattern;
                }
            }
            Field::Reminder => self.reminder = value,
            Field::Repeat => {
                let choice = value.parse::<i32>().unwrap_or_default() - 1;
                if self.event.recurrence.as_ref().map_or(-1, |r| r.frequency) != choice {
                    self.event.recurrence = (choice >= 0).then(|| Rule::new(choice));
                }
            }
        }
    }
    pub fn build(&self) -> Check<Event> {
        let mut item = self.event.clone();
        let (start, end) = (day(&self.start_day)?, day(&self.end_day)?);
        let z = if self.zone.trim().is_empty() || item.all_day {
            None
        } else {
            Some(zone(self.zone.trim()).ok_or("Enter an IANA time zone such as America/Chicago, or leave it blank for floating time.")?)
        };
        if item.all_day {
            item.start = start.and_time(NaiveTime::MIN);
            item.end = (end + Duration::days(1)).and_time(NaiveTime::MIN);
        } else {
            item.start = start.and_time(clock(&self.start_at)?);
            item.end = end.and_time(clock(&self.end_at)?);
        }
        item.title = item.title.trim().to_string();
        item.reminder_minutes = maybe_num(&self.reminder)?;
        if let Some(r) = &mut item.recurrence {
            r.interval = maybe_num(&self.interval)?.ok_or("Enter a repeat interval.")?;
            r.count = maybe_num(&self.count)?;
            r.until = if self.until.trim().is_empty() {
                None
            } else {
                Some(day(&self.until)?)
            };
        }
        item.anchor(z, self.late_start, self.late_end)?;
        Ok(item)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn draft() -> Draft {
        let mut draft = Draft::new(
            day("2026-12-16").unwrap(),
            11 * 60,
            45,
            chrono_tz::America::Chicago,
            "personal",
        );
        draft.set(Field::Title, "Review".into());
        draft
    }
    #[test]
    fn moving_start_maintains_the_interval_during_typing() {
        let mut d = draft();
        for raw in ["1", "11:", "11:3", "11:30p", "11:30pm"] {
            d.set(Field::StartAt, raw.into());
        }
        assert_eq!(d.end_day, "2026-12-17");
        assert_eq!(d.end_at, "00:15");
        d.set(Field::StartDay, "2026-12-31".into());
        assert_eq!(d.end_day, "2027-01-01");
        d.set(Field::EndAt, "00:45".into());
        d.set(Field::StartAt, "1pm".into());
        assert_eq!(d.end_day, "2026-12-31");
        assert_eq!(d.end_at, "14:15");
        assert_eq!(
            d.build().unwrap().end - d.build().unwrap().start,
            Duration::minutes(75)
        );
    }
    #[test]
    fn all_day_uses_inclusive_dates_in_editor_only() {
        let mut d = draft();
        d.set(Field::AllDay, "true".into());
        d.set(Field::EndDay, "2026-12-18".into());
        d.set(Field::StartDay, "2027-01-30".into());
        assert_eq!(d.end_day, "2027-02-01");
        let e = d.build().unwrap();
        assert_eq!(e.end.date(), day("2027-02-02").unwrap());
        let mut d = Draft::from(e);
        d.set(Field::AllDay, "false".into());
        assert!(d.build().is_ok());
    }
}
