use super::*;
use chrono::Timelike;

pub fn local_time(wall: NaiveDateTime, z: Tz, late: bool) -> Check<DateTime<Utc>> {
    match z.from_local_datetime(&wall) {
        LocalResult::Single(t) => Ok(t.to_utc()),
        LocalResult::Ambiguous(a, b) => Ok(if late { b } else { a }.to_utc()),
        LocalResult::None => {
            Err("This time is skipped when the clocks change. Choose another time.")
        }
    }
}

/// The underlying source event stays in its own time zone. Only the display
/// copy moves. Floating and all-day events never pass through UTC.
pub fn project(e: &Event, display: Tz) -> Event {
    let mut item = e.clone();
    if let (Some(a), Some(b)) = (e.start_utc, e.end_utc) {
        item.start = a.with_timezone(&display).naive_local();
        item.end = b.with_timezone(&display).naive_local();
    }
    item
}

// Incomplete weeks, skipped dates and the DST gap can only reduce this
// bound. While the range fits, even a zoned COUNT can jump to its first day.
fn candidates(seed: NaiveDate, last: NaiveDate, rule: &Rule) -> i64 {
    let days = (last - seed).num_days();
    let years = i64::from(last.year() - seed.year());
    let interval = i64::from(rule.interval.max(1));
    match rule.frequency {
        0 => days / interval + 1,
        1 => {
            ((days + i64::from(seed.weekday().num_days_from_monday())) / (7 * interval) + 1)
                * i64::from(rule.weekdays.count_ones().max(1))
        }
        2 => (years * 12 + i64::from(last.month()) - i64::from(seed.month())) / interval + 1,
        _ => years / interval + 1,
    }
}
fn expand(
    master: &Event,
    first: NaiveDate,
    last: NaiveDate,
    mut visit: impl FnMut(Event) -> Check<()>,
) -> Check<()> {
    let Some(rule) = &master.recurrence else {
        return Ok(());
    };
    let seed = master.start.date();
    if seed > last || rule.until.is_some_and(|u| u < first) {
        return Ok(());
    }
    let z = master
        .time_zone_id
        .as_deref()
        .map(|id| zone(id).ok_or("Unknown series time zone."))
        .transpose()?;
    let late = z.is_some_and(|zone| {
        zone.from_local_datetime(&master.start)
            .earliest()
            .map(|d| d.to_utc())
            != master.start_utc
    });
    let elapsed = match (master.start_utc, master.end_utc) {
        (Some(s), Some(e)) => e - s,
        _ => master.end - master.start,
    };
    // A skipped wall time must not consume COUNT. Only zoned, bounded series
    // need to examine history. For all other cases the engine can jump directly.
    let bounded = rule
        .count
        .is_some_and(|n| candidates(seed, last, rule) > i64::from(n))
        && z.is_some_and(|id| id != chrono_tz::UTC);
    let mut request = rule.request(seed, if bounded { seed } else { first }, last);
    if bounded {
        request.count = 0;
    }
    let mut ordinal = 0;
    let mut buffer = [0; 256];
    while request.first <= request.last {
        let n = request
            .expand(&mut buffer)
            .ok_or("Invalid recurring schedule.")?;
        for day in &buffer[..n] {
            request.first = day + 1;
            let date =
                NaiveDate::from_num_days_from_ce_opt(day + 1).ok_or("Invalid repeat date.")?;
            let wall = date.and_time(master.start.time());
            let utc = if let Some(zone) = z {
                let Ok(instant) = local_time(wall, zone, late) else {
                    continue;
                };
                Some(instant)
            } else {
                None
            };
            ordinal += 1;
            if bounded && ordinal > rule.count.unwrap_or_default() {
                return Ok(());
            }
            if date < first {
                continue;
            }
            let mut e = master.clone();
            e.recurrence = None;
            e.series_id = Some(master.id);
            e.original_start = Some(wall);
            e.start = wall;
            if let (Some(start), Some(zone)) = (utc, z) {
                let Some(end) = start.checked_add_signed(elapsed) else {
                    continue;
                };
                e.start_utc = Some(start);
                e.end_utc = Some(end);
                e.end = end.with_timezone(&zone).naive_local();
            } else {
                let Some(end) = wall.checked_add_signed(elapsed) else {
                    continue;
                };
                e.end = end;
            }
            if valid_date(e.end.date()) {
                visit(e)?;
            }
        }
        if n < buffer.len() {
            break;
        }
    }
    Ok(())
}

pub(crate) fn occurrence(master: &Event, original: NaiveDateTime) -> Check<Event> {
    if original.time() != master.start.time() || original < master.start {
        return Err("The exception doesn’t match the original schedule.");
    }
    let mut found = None;
    expand(master, original.date(), original.date(), |e| {
        found = Some(e);
        Ok(())
    })?;
    found.ok_or("That exception doesn’t occur in this series.")
}

pub(super) fn scheduled(master: &Event, original: NaiveDateTime) -> Check<bool> {
    if original.time() != master.start.time() || original < master.start {
        return Ok(false);
    }
    let mut found = false;
    expand(master, original.date(), original.date(), |e| {
        found = e.original_start == Some(original);
        Ok(())
    })?;
    Ok(found)
}

/// Returns source events for editing, sorted by their displayed starts.
/// The exclusive end day makes an overnight event ending at midnight appear once.
pub fn visible<'a>(
    events: impl IntoIterator<Item = &'a Event>,
    first: NaiveDate,
    days: u32,
    display: Tz,
    hidden: &HashSet<String>,
) -> Check<Vec<Event>> {
    if !(1..=1096).contains(&days) || !valid_date(first) {
        return Err("Choose a shorter date range.");
    }
    let from = first.and_time(NaiveTime::MIN);
    let through = from + Duration::days(days.into());
    let mut output = vec![];
    let mut exceptions = HashSet::new();
    let mut series = vec![];
    let mut add = |event: &Event| -> Check<()> {
        if event.is_cancelled {
            return Ok(());
        }
        let (a, b) = if let (Some(a), Some(b)) = (event.start_utc, event.end_utc) {
            if a.naive_utc() >= through + Duration::days(1)
                || b.naive_utc() <= from - Duration::days(1)
            {
                return Ok(());
            }
            (
                a.with_timezone(&display).naive_local(),
                b.with_timezone(&display).naive_local(),
            )
        } else {
            (event.start, event.end)
        };
        if Event::on_days(a, b, from, through) {
            if output.len() >= 100_000 {
                return Err("Too many events for this view. Hide a calendar first.");
            }
            output.push((a, event.clone()));
        }
        Ok(())
    };
    for e in events {
        if hidden.contains(&e.calendar_id) {
            continue;
        }
        if e.recurrence.is_some() {
            series.push(e);
            continue;
        }
        if let (Some(id), Some(original)) = (e.series_id, e.original_start) {
            exceptions.insert((id, original));
        }
        add(e)?;
    }
    for master in series {
        let duration = match (master.start_utc, master.end_utc) {
            (Some(s), Some(e)) => e - s,
            _ => master.end - master.start,
        };
        let from_date = (from - duration - Duration::days(2))
            .date()
            .max(NaiveDate::from_ymd_opt(1, 1, 1).unwrap());
        let to_date = (through + Duration::days(2))
            .date()
            .min(NaiveDate::from_ymd_opt(9999, 12, 31).unwrap());
        expand(master, from_date, to_date, |e| {
            if !exceptions.contains(&(master.id, e.start)) {
                add(&e)?;
            }
            Ok(())
        })?;
    }
    output.sort_by(|(a, x), (b, y)| {
        a.cmp(b)
            .then_with(|| x.title.cmp(&y.title))
            .then_with(|| x.id.cmp(&y.id))
    });
    Ok(output.into_iter().map(|(_, e)| e).collect())
}

#[derive(Clone, Debug)]
pub struct DaySlot {
    pub index: usize,
    pub start: f64,
    pub end: f64,
    pub column: i32,
    pub columns: i32,
}
/// Lay out the displayed, projected events. Indices refer to the input slice.
pub fn layout(events: &[Event], day: NaiveDate) -> Check<Vec<DaySlot>> {
    let start = day.and_time(NaiveTime::MIN);
    let end = start + Duration::days(1);
    let mins = |t: NaiveDateTime| {
        f64::from(t.num_seconds_from_midnight()) / 60.0 + f64::from(t.nanosecond()) / 60e9
    };
    let mut slots: Vec<_> = events
        .iter()
        .enumerate()
        .filter(|(_, e)| !e.all_day && Event::on_days(e.start, e.end, start, end))
        .map(|(index, e)| {
            (
                index,
                engine::layout::Slot {
                    start: if e.start < start { 0.0 } else { mins(e.start) },
                    end: if e.end >= end {
                        1440.0
                    } else if e.end <= e.start {
                        (mins(e.start) + 20.).min(1440.)
                    } else {
                        mins(e.end)
                    },
                    ..Default::default()
                },
            )
        })
        .collect();
    slots.sort_by(|a, b| {
        a.1.start
            .total_cmp(&b.1.start)
            .then_with(|| b.1.end.total_cmp(&a.1.end))
            .then_with(|| events[a.0].id.cmp(&events[b.0].id))
    });
    let (keys, mut times): (Vec<_>, Vec<_>) = slots.into_iter().unzip();
    if !engine::layout::assign(&mut times) {
        return Err("Couldn’t arrange appointments on this date.");
    }
    Ok(keys
        .into_iter()
        .zip(times)
        .map(|(index, s)| DaySlot {
            index,
            start: s.start,
            end: s.end,
            column: s.column,
            columns: s.columns,
        })
        .collect())
}
