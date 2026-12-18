//! Reschedule a local appointment as shown on a calendar timeline.
use crate::{
    model::{self, Check, Event},
    zone,
};
use chrono::{Datelike, Duration, NaiveDateTime};
use chrono_tz::Tz;
use uuid::Uuid;

/// Use the elapsed duration for anchored appointments. A time-zone change
/// during the event must not lengthen it or switch its source time zone.
/// A moved recurrence becomes an override with its original identity.
pub fn reschedule(event: &Event, wall: NaiveDateTime, display: Tz, late: bool) -> Check<Event> {
    if event.calendar_id.starts_with("remote-") {
        return Err("Connected calendars are read-only.");
    }
    if !(2..=9998).contains(&wall.year())
        || (event.all_day && wall.time() != chrono::NaiveTime::MIN)
        || event.recurrence.is_some()
        || event.is_cancelled
    {
        return Err(
            "Choose a local appointment or a single occurrence. All-day moves require a date without a time.",
        );
    }
    event.validate()?;
    let mut item = event.clone();
    if item.series_id == Some(item.id) {
        item.id = Uuid::new_v4();
    }
    if let (Some(first), Some(last), Some(name)) =
        (item.start_utc, item.end_utc, &item.time_zone_id)
    {
        let origin = zone(name).ok_or("Unknown appointment time zone.")?;
        let from = model::local_time(wall, display, late)?;
        let to = from
            .checked_add_signed(last - first)
            .ok_or("Choose an earlier time.")?;
        item.start_utc = Some(from);
        item.end_utc = Some(to);
        item.start = from.with_timezone(&origin).naive_local();
        item.end = to.with_timezone(&origin).naive_local();
    } else {
        let duration: Duration = item.end - item.start;
        item.start = wall;
        item.end = wall
            .checked_add_signed(duration)
            .ok_or("Choose an earlier time.")?;
    }
    item.validate()?;
    Ok(item)
}
/// Change only the end of a local timed appointment. A drag uses a wall
/// time in the display zone, which can be different from the source zone.
pub fn resize(event: &Event, wall: NaiveDateTime, display: Tz, late: bool) -> Check<Event> {
    if event.calendar_id.starts_with("remote-") {
        return Err("Connected calendars are read-only.");
    }
    if !(2..=9998).contains(&wall.year())
        || event.all_day
        || event.recurrence.is_some()
        || event.is_cancelled
    {
        return Err("Resize a timed appointment or a single occurrence.");
    }
    event.validate()?;
    let mut item = event.clone();
    if item.series_id == Some(item.id) {
        item.id = Uuid::new_v4();
    }
    if let Some(name) = &item.time_zone_id {
        let origin = zone(name).ok_or("Unknown appointment time zone.")?;
        let to = model::local_time(wall, display, late)?;
        item.end_utc = Some(to);
        item.end = to.with_timezone(&origin).naive_local();
    } else {
        item.end = wall;
    }
    item.validate()?;
    Ok(item)
}
