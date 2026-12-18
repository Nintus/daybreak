//! A small, explicit grammar. The editor always presents a review before saving.
use crate::model::{Check, Event, Rule};
use chrono::{Datelike, Duration, NaiveDate, NaiveTime};

fn read_day(s: &str, today: NaiveDate) -> Option<NaiveDate> {
    match s {
        "today" => Some(today),
        "tomorrow" => today.succ_opt(),
        _ => {
            if let Ok(day) = s.parse::<NaiveDate>() {
                return (2..=9998).contains(&day.year()).then_some(day);
            }
            let i = [
                "monday",
                "tuesday",
                "wednesday",
                "thursday",
                "friday",
                "saturday",
                "sunday",
            ]
            .iter()
            .position(|d| *d == s || d.get(..3) == Some(s))?;
            let offset =
                (i as i64 - i64::from(today.weekday().num_days_from_monday())).rem_euclid(7);
            Some(today + Duration::days(if offset == 0 { 7 } else { offset }))
        }
    }
}
fn duration(value: &str) -> Check<i64> {
    let n = if let Some(h) = value.strip_suffix('h') {
        h.parse::<i64>().ok().and_then(|v| v.checked_mul(60))
    } else {
        value.strip_suffix('m').unwrap_or(value).parse().ok()
    };
    n.filter(|m| (1..=10080).contains(m))
        .ok_or("Use a duration such as 45m or 2h.")
}
pub fn time(value: &str) -> Check<NaiveTime> {
    let mut value = value.trim().to_ascii_lowercase().replace(' ', "");
    match value.as_str() {
        "noon" => return Ok(NaiveTime::from_hms_opt(12, 0, 0).unwrap()),
        "midnight" => return Ok(NaiveTime::MIN),
        _ => {}
    }
    if (value.ends_with("am") || value.ends_with("pm")) && !value.contains(':') {
        value.insert_str(value.len() - 2, ":00");
    }
    ["%H:%M:%S%.f", "%H:%M", "%I:%M%p"]
        .iter()
        .find_map(|f| NaiveTime::parse_from_str(&value, f).ok())
        .ok_or("Use a time such as 3pm, noon or 14:30.")
}
fn read_clock<'a>(
    args: &mut std::iter::Peekable<impl Iterator<Item = &'a str>>,
) -> Check<NaiveTime> {
    let raw = args.next().ok_or("Enter a time after at or to.")?;
    if let Some(meridiem) = args.next_if(|s| matches!(*s, "am" | "pm")) {
        time(&format!("{raw}{meridiem}"))
    } else {
        time(raw)
    }
}
pub fn parse(input: &str, today: NaiveDate, default_minutes: i64, id: &str) -> Check<Event> {
    let invalid = "Try “Lunch tomorrow at noon for 45m” or “Review Friday at 9am every week”.";
    if input.len() > 1500 || input.contains(['\r', '\n']) || !(1..=1440).contains(&default_minutes)
    {
        return Err(invalid);
    }
    let original: Vec<_> = input.split_whitespace().collect();
    let words: Vec<_> = original.iter().map(|s| s.to_ascii_lowercase()).collect();
    let (index, date) = words
        .iter()
        .enumerate()
        .skip(1)
        .rev()
        .find_map(|(i, w)| Some((i, read_day(w, today)?)))
        .ok_or(invalid)?;
    let qualifier = index > 1
        && words[index - 1] == "next"
        && ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]
            .iter()
            .any(|day| words[index].starts_with(day));
    let title = original[..index - usize::from(qualifier)].join(" ");
    let mut args = words[index + 1..].iter().map(String::as_str).peekable();
    let mut from = date.and_time(NaiveTime::MIN);
    let mut to = from + Duration::days(1);
    let mut all_day = true;
    let mut recurrence = None;
    let mut reminder = None;
    let mut length_set = false;
    let mut explicit_day = false;
    while let Some(token) = args.next() {
        match token {
            "at" if all_day && !explicit_day => {
                from = date.and_time(read_clock(&mut args)?);
                to = from + Duration::minutes(default_minutes);
                all_day = false;
            }
            "for" if !all_day && !length_set => {
                length_set = true;
                let minutes = duration(args.next().ok_or(invalid)?)?;
                if minutes > 1440 {
                    return Err("Use a duration of up to 24 hours.");
                }
                to = from + Duration::minutes(minutes);
            }
            "to" if !all_day && !length_set => {
                length_set = true;
                to = date.and_time(read_clock(&mut args)?);
                if to < from {
                    to += Duration::days(1)
                }
            }
            "all" if all_day && !explicit_day && args.next() == Some("day") => {
                explicit_day = true;
            }
            "every" if recurrence.is_none() => {
                recurrence = Some(match args.next() {
                    Some("day") => Rule::new(0),
                    Some("weekday") => Rule {
                        weekdays: 62,
                        ..Rule::new(1)
                    },
                    Some("week") => Rule::new(1),
                    Some("month") => Rule::new(2),
                    Some("year") => Rule::new(3),
                    _ => return Err(invalid),
                })
            }
            "remind" if reminder.is_none() => {
                let raw = args.next().ok_or(invalid)?;
                reminder = Some(if raw == "at" && args.next() == Some("start") {
                    0
                } else if args.next() == Some("before") {
                    duration(raw)? as i32
                } else {
                    return Err(invalid);
                });
            }
            _ => return Err(invalid),
        }
    }
    let mut event = Event::new(&title, from, to, id);
    event.all_day = all_day;
    event.recurrence = recurrence;
    event.reminder_minutes = reminder;
    event.validate()?;
    Ok(event)
}
