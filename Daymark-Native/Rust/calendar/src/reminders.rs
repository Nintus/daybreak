//! Alerts are scheduled on this PC only. The caller explicitly selects
//! any downloaded calendars to include, independently of sidebar visibility.
use crate::model::{self, Check, Document, Event};
use chrono::{DateTime, Duration, Utc};
use chrono_tz::Tz;
use std::collections::{HashMap, HashSet};

pub struct Plan {
    pub alerts: Vec<(String, Event)>,
    pub next: Option<DateTime<Utc>>,
}
/// 9 AM on the device for an all-day event. Zoned appointments use their
/// exact instant. An occurrence keeps its own snooze and dismissal.
fn deadline(event: &Event, zone: Tz) -> Option<(DateTime<Utc>, DateTime<Utc>, String)> {
    let lead = Duration::minutes(event.reminder_minutes?.into());
    let end = event
        .end_utc
        .or_else(|| model::local_time(event.end, zone, true).ok())?;
    let scheduled = if event.all_day {
        let clock = event.start + Duration::hours(9) - lead;
        model::local_time(clock, zone, false).ok()?
    } else {
        event
            .start_utc
            .or_else(|| model::local_time(event.start, zone, false).ok())?
            - lead
    };
    let key = format!(
        "{}-{}-{}",
        event.series_id.unwrap_or(event.id),
        event
            .original_start
            .map(|s| s.and_utc().timestamp())
            .unwrap_or_default(),
        scheduled.timestamp()
    );
    Some((scheduled, end, key))
}

pub fn plan(
    doc: &Document,
    now: DateTime<Utc>,
    device: Tz,
    states: &HashMap<String, i64>,
) -> Check<Plan> {
    plan_with_downloads(doc, std::iter::empty(), now, device, states)
}
/// Provider events are already expanded and have a stable, account-scoped ID.
/// Share timing, dismissal and expiry with local events, without copying the
/// connected cache into a local document or its backups.
pub fn plan_with_downloads<'a>(
    doc: &'a Document,
    downloads: impl Iterator<Item = &'a Event>,
    now: DateTime<Utc>,
    device: Tz,
    states: &HashMap<String, i64>,
) -> Check<Plan> {
    let enabled = doc
        .events
        .iter()
        .filter(|e| e.reminder_minutes.is_some())
        .map(|e| e.series_id.unwrap_or(e.id))
        .collect::<HashSet<_>>();
    // Include all exceptions, even those that turn off alerts for one day.
    let mut relevant = doc
        .events
        .iter()
        .filter(|e| enabled.contains(&e.series_id.unwrap_or(e.id)))
        .chain(downloads.filter(|e| {
            e.reminder_minutes.is_some() && !e.is_cancelled && e.calendar_id.starts_with("remote-")
        }))
        .peekable();
    if relevant.peek().is_none() {
        return Ok(Plan {
            alerts: vec![],
            next: None,
        });
    }
    let first = now.with_timezone(&device).date_naive() - Duration::days(2);
    let mut due = vec![];
    let mut next = now + Duration::days(1);
    let catch_up = Duration::hours(12);
    for e in model::visible(relevant, first, 12, device, &HashSet::new())? {
        let Some((scheduled, end, key)) = deadline(&e, device) else {
            continue;
        };
        if end <= now {
            continue;
        }
        let trigger = match states.get(&key) {
            Some(-1) => continue,
            Some(stamp) => DateTime::from_timestamp(*stamp, 0).unwrap_or(scheduled),
            None => scheduled,
        };
        if trigger >= end || trigger < now - catch_up {
            continue;
        }
        if trigger > now {
            next = next.min(trigger);
            continue;
        }
        next = next.min(end).min(trigger + catch_up + Duration::seconds(1));
        due.push((trigger, key, e));
    }
    due.sort_unstable_by_key(|(at, _, e)| (*at, e.start, e.id));
    Ok(Plan {
        alerts: due.into_iter().map(|(_, key, e)| (key, e)).collect(),
        next: Some(next),
    })
}
