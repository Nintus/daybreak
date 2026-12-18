use chrono::{DateTime, Datelike, Duration, NaiveDate as Date, NaiveDateTime as Stamp, Utc};
use chrono_tz::{
    America::{Chicago, New_York},
    Asia::Tokyo,
    Europe::London,
    UTC,
};
use daymark_calendar::{ical, model::*, movement::reschedule, quick, reminders::plan, zone};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

fn day(date: &str) -> Date {
    date.parse().unwrap()
}
fn stamp(value: &str) -> Stamp {
    value.parse().unwrap()
}
fn utc(value: &str) -> DateTime<Utc> {
    value.parse().unwrap()
}
fn event(date: &str, time: &str) -> Event {
    let start = stamp(&format!("{date}T{time}:00"));
    Event::new(
        "Daily plan",
        start,
        start + Duration::minutes(45),
        "personal",
    )
}
fn range(doc: &Document, date: &str, days: u32) -> Vec<Event> {
    visible(&doc.events, day(date), days, Chicago, &HashSet::new()).unwrap()
}
fn doc(event: Event) -> Document {
    let mut d = Document::default();
    d.save_event(event, false).unwrap();
    d
}

#[test]
fn windows_and_iana_ids_project_without_mutating_the_source() {
    assert_eq!(zone("Central Standard Time"), Some(Chicago));
    assert_eq!(zone("America/New_York"), Some(New_York));
    assert_eq!(zone("US/Imaginary"), None);
    let mut e = event("2026-12-16", "22:00");
    e.anchor(Some(Chicago), false, false).unwrap();
    let projected = project(&e, Tokyo);
    assert_eq!(projected.start, stamp("2026-12-17T13:00:00"));
    assert_eq!(e.start, stamp("2026-12-16T22:00:00"));
    assert_eq!(
        visible([&e], day("2026-12-16"), 1, Tokyo, &HashSet::new()).unwrap(),
        []
    );
    let hidden = HashSet::from(["personal".into()]);
    assert_eq!(
        visible([&e], day("2026-12-17"), 1, Tokyo, &hidden).unwrap(),
        []
    );
    e.anchor(None, false, false).unwrap();
    assert_eq!(project(&e, Tokyo), e);
}

#[test]
fn spring_gap_skips_a_day_without_consuming_count() {
    let mut e = event("2026-03-07", "02:30");
    e.recurrence = Some(Rule {
        count: Some(3),
        ..Rule::new(0)
    });
    e.anchor(Some(Chicago), false, false).unwrap();
    let d = doc(e);
    let events = range(&d, "2026-03-07", 6);
    assert_eq!(
        events.iter().map(|e| e.start.day()).collect::<Vec<_>>(),
        [7, 9, 10]
    );
    assert_eq!(range(&d, "2026-03-10", 20), [events[2].clone()]);
    assert!(local_time(stamp("2026-03-08T02:30:00"), Chicago, false).is_err());
}

#[test]
fn fallback_keeps_both_possible_instants_and_elapsed_duration() {
    let wall = stamp("2026-11-01T01:30:00");
    let early = local_time(wall, Chicago, false).unwrap();
    let late = local_time(wall, Chicago, true).unwrap();
    assert_eq!(late - early, Duration::hours(1));
    let mut e = event("2026-11-01", "01:30");
    e.end = stamp("2026-11-01T01:15:00");
    e.anchor(Some(Chicago), false, true).unwrap();
    let moved = reschedule(&e, stamp("2026-11-02T09:00:00"), London, false).unwrap();
    assert_eq!(
        moved.end_utc.unwrap() - moved.start_utc.unwrap(),
        Duration::minutes(45)
    );
    assert_eq!(moved.time_zone_id.as_deref(), Some("America/Chicago"));
    assert_eq!(project(&moved, London).start, stamp("2026-11-02T09:00:00"));
    assert_eq!(layout(&[e], day("2026-11-01")).unwrap().len(), 1);
}

#[test]
fn month_ends_ordinal_weekdays_and_leap_years() {
    let mut month = event("2026-01-31", "08:00");
    month.recurrence = Some(Rule {
        count: Some(3),
        ..Rule::new(2)
    });
    let d = doc(month);
    assert_eq!(
        range(&d, "2026-01-01", 200)
            .iter()
            .map(|e| e.start.month())
            .collect::<Vec<_>>(),
        [1, 3, 5]
    );
    let mut last = event("2026-01-30", "15:00");
    last.recurrence = Some(Rule {
        monthly_pattern: 2,
        count: Some(3),
        ..Rule::new(2)
    });
    let d = doc(last);
    assert_eq!(
        range(&d, "2026-01-01", 100)
            .iter()
            .map(|e| e.start.day())
            .collect::<Vec<_>>(),
        [30, 27, 27]
    );
    let mut leap = event("2024-02-29", "08:00");
    leap.recurrence = Some(Rule {
        count: Some(2),
        ..Rule::new(3)
    });
    let d = doc(leap);
    assert_eq!(range(&d, "2028-02-01", 40)[0].start.day(), 29);
    assert!(range(&d, "2032-02-01", 40).is_empty());
}

#[test]
fn exception_replaces_one_slot_without_losing_identity_or_undo_information() {
    let mut master = event("2026-04-01", "09:00");
    master.recurrence = Some(Rule {
        count: Some(4),
        ..Rule::new(0)
    });
    let mut d = doc(master.clone());
    let mut instances = range(&d, "2026-04-01", 10);
    let moved = reschedule(&instances[0], stamp("2026-04-19T09:15:00"), Chicago, false).unwrap();
    let moved_id = moved.id;
    assert_ne!(master.id, moved.id);
    d.save_event(moved.clone(), false).unwrap();
    instances[2].is_cancelled = true;
    d.save_event(instances[2].clone(), false).unwrap();
    d.validate().unwrap();
    assert_eq!(range(&d, "2026-04-01", 12).len(), 2);
    assert_eq!(range(&d, "2026-04-19", 1), [moved]);
    let mut remade = instances[0].clone();
    remade.title = "Edit again".into();
    d.save_event(remade, false).unwrap();
    assert_eq!(range(&d, "2026-04-01", 1)[0].id, moved_id);
    master.start += Duration::minutes(15);
    let backup = d.clone();
    assert!(d.save_event(master.clone(), false).is_err());
    assert_eq!(d, backup);
    d.save_event(master, true).unwrap();
    assert_eq!(d.events.len(), 1);
    assert_eq!(range(&d, "2026-04-01", 12).len(), 4);
}

#[test]
fn long_series_can_cross_a_buffer_and_respects_inclusive_end() {
    let mut seed = event("2023-01-01", "09:00");
    seed.recurrence = Some(Rule {
        until: Some(day("2026-12-16")),
        ..Rule::new(0)
    });
    let d = doc(seed);
    assert_eq!(range(&d, "2026-01-01", 365).len(), 350);
    assert!(range(&d, "2026-12-17", 3).is_empty());
}

#[test]
fn layout_clips_midnight_and_gives_short_overlaps_separate_columns() {
    let mut first = event("2026-12-16", "23:45");
    let second = event("2026-12-17", "00:05");
    let third = event("2026-12-17", "01:00");
    let slots = layout(&[first.clone(), second, third], day("2026-12-17")).unwrap();
    assert_eq!(
        (slots[0].start, slots[0].end, slots[0].columns),
        (0., 30., 2)
    );
    assert_ne!(slots[0].column, slots[1].column);
    assert_eq!(slots[2].columns, 1);
    first.end = stamp("2026-12-17T00:00:00");
    assert!(range(&doc(first), "2026-12-17", 7).is_empty());
}

#[test]
fn task_links_survive_backups_and_unlink_only_when_block_is_deleted() {
    let mut block = event("2026-12-16", "12:00");
    block.reminder_minutes = Some(15);
    let id = block.id;
    let mut d = doc(block);
    assert_eq!(d.version, 4);
    let task = Task {
        id: Uuid::new_v4(),
        title: "Focus".into(),
        scheduled_event_id: Some(id),
        ..Task::default()
    };
    d.tasks.push(task.clone());
    d.upgrade();
    assert_eq!(d.version, 5);
    assert_eq!(Document::from_backup(&d.backup().unwrap()).unwrap(), d);
    d.tasks.push(Task {
        id: Uuid::new_v4(),
        ..task
    });
    assert!(d.validate().is_err());
    d.tasks.pop();
    d.delete_event(id);
    assert_eq!(d.tasks[0].scheduled_event_id, None);
    d.validate().unwrap();
}

#[test]
fn legacy_null_calendars_upgrade_and_invalid_backups_do_not_load() {
    let bytes=br#"{"Version":1,"Calendars":null,"Events":[{"Title":"Legacy","Id":"482ebaae-fbcc-4ad9-bb06-8a3f7fe1bbec","Start":"2026-12-16T10:00:00","End":"2026-12-16T11:00:00"}]}"#;
    let d = Document::from_backup(bytes).unwrap();
    assert_eq!(d.version, 3);
    assert_eq!(d.events[0].calendar_id, "personal");
    assert_eq!(d.calendars[0].id, "personal");
    for bytes in [
        r#"{"Version":7,"Events":[]}"#,
        r#"{"Version":1,"Calendars":[],"Events":[]}"#,
        r#"{"Version":3,"Calendars":[],"Events":[]}"#,
        r#"{"Version":3,"Events":null}"#,
        "{}",
        "[]",
        "",
    ] {
        assert!(Document::from_backup(bytes.as_bytes()).is_err());
    }
}

#[test]
fn reminders_handle_all_day_nine_am_snooze_dismissal_and_expiry() {
    let mut e = event("2026-12-16", "00:00");
    e.end = e.start + Duration::days(1);
    e.all_day = true;
    e.reminder_minutes = Some(15);
    let d = doc(e);
    let time = utc("2026-12-16T14:45:00Z");
    let mut states = HashMap::new();
    let before = plan(&d, time - Duration::minutes(1), Chicago, &states).unwrap();
    assert!(before.alerts.is_empty());
    assert_eq!(before.next, Some(time));
    let due = plan(&d, time, Chicago, &states).unwrap();
    let key = due.alerts[0].0.clone();
    states.insert(key.clone(), time.timestamp() + 300);
    let snoozed = plan(&d, time, Chicago, &states).unwrap();
    assert!(snoozed.alerts.is_empty());
    assert_eq!(snoozed.next, Some(time + Duration::minutes(5)));
    assert_eq!(
        plan(&d, time + Duration::minutes(6), Chicago, &states)
            .unwrap()
            .alerts
            .len(),
        1
    );
    states.insert(key, -1);
    assert!(
        plan(&d, time + Duration::minutes(6), Chicago, &states)
            .unwrap()
            .alerts
            .is_empty()
    );
    assert!(
        plan(&d, time + Duration::hours(13), Chicago, &HashMap::new())
            .unwrap()
            .alerts
            .is_empty()
    );
}

#[test]
fn reminder_overrides_disable_one_occurrence_and_respect_end() {
    let mut seed = event("2026-12-16", "09:00");
    seed.reminder_minutes = Some(0);
    seed.recurrence = Some(Rule::new(0));
    let mut d = doc(seed);
    let mut first = range(&d, "2026-12-16", 1).pop().unwrap();
    first.reminder_minutes = None;
    d.save_event(first, false).unwrap();
    let now = utc("2026-12-16T15:00:00Z");
    let count = |time| {
        plan(&d, time, Chicago, &HashMap::new())
            .unwrap()
            .alerts
            .len()
    };
    assert_eq!(count(now), 0);
    assert_eq!(count(now + Duration::days(1)), 1);
    assert_eq!(count(now + Duration::days(1) + Duration::minutes(45)), 0);
    assert!(
        plan(&Document::default(), now, Chicago, &HashMap::new())
            .unwrap()
            .next
            .is_none()
    );
}

#[test]
fn quick_add_has_explicit_reviewable_times_dates_and_reminders() {
    let today = day("2026-12-14");
    let parse = |s| quick::parse(s, today, 60, "personal");
    let lunch = parse("Lunch tomorrow at noon for 45m").unwrap();
    assert_eq!(lunch.start, stamp("2026-12-15T12:00:00"));
    assert_eq!(lunch.end - lunch.start, Duration::minutes(45));
    let weekly = parse("Focus next Monday at 9am every week remind 15m before").unwrap();
    assert_eq!(weekly.title, "Focus");
    assert_eq!(weekly.start, stamp("2026-12-21T09:00:00"));
    assert_eq!(weekly.recurrence.unwrap().frequency, 1);
    assert_eq!(weekly.reminder_minutes, Some(15));
    assert!(parse("Trip 2027-01-01").unwrap().all_day);
    let overnight = parse("Drive today at 11pm to 1am").unwrap();
    assert_eq!(overnight.end - overnight.start, Duration::hours(2));
    assert!(parse("Dinner tomorrow at 25:15").is_err());
    assert!(parse("Review 2026-02-30").is_err());
}

#[test]
fn ical_keeps_utf8_folds_escapes_utc_and_exclusive_end_and_rejects_partial_data() {
    let mut e = event("2026-12-16", "10:00");
    e.title = "☀ Meeting, refreshments; tea".repeat(5);
    e.notes = "line 1\nline 2\\path".into();
    e.anchor(Some(Chicago), false, false).unwrap();
    let d = doc(e.clone());
    let text = ical::export(&d, day("2026-12-16"), 1, UTC).unwrap();
    assert!(text.lines().all(|s| s.len() <= 75));
    assert!(text.contains("DTSTART:20261216T160000Z"));
    let mut other = Document::default();
    assert_eq!(ical::import(&mut other, text.as_bytes(), "personal"), Ok(1));
    assert_eq!(other.events[0].notes, e.notes);
    assert_eq!(other.events[0].title, e.title);
    let before = other.clone();
    assert!(ical::import(&mut other, text.as_bytes(), "personal").is_err());
    assert_eq!(other, before);
    let bad = "BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VEVENT\nUID:good\nDTSTART;VALUE=DATE:20261216\nEND:VEVENT\nBEGIN:VEVENT\nUID:missing-start\nEND:VEVENT\nEND:VCALENDAR";
    assert!(ical::import(&mut other, bad.as_bytes(), "personal").is_err());
    assert_eq!(other, before);
}
fn ics(body: &str) -> String {
    format!("BEGIN:VCALENDAR\nVERSION:2.0\n{body}\nEND:VCALENDAR")
}
#[test]
fn ical_joins_moved_cancelled_and_excluded_occurrences_in_any_order() {
    let raw = ics(
        "BEGIN:VEVENT\nUID:weekly\nRECURRENCE-ID:20261111T150000Z\nDTSTART;TZID=America/Chicago:20261112T110000\nEND:VEVENT\n\
BEGIN:VEVENT\nUID:weekly\nSUMMARY:Design\nDTSTART;TZID=America/Chicago:20261104T090000\nDURATION:PT45M\nRRULE:FREQ=WEEKLY;COUNT=5;BYDAY=WE\nEXDATE;TZID=America/Chicago:20261111T090000,20261118T090000\nEND:VEVENT\n\
BEGIN:VEVENT\nUID:weekly\nRECURRENCE-ID;TZID=America/Chicago:20261125T090000\nSTATUS:CANCELLED\nEND:VEVENT",
    );
    let mut d = Document::default();
    assert_eq!(ical::import(&mut d, raw.as_bytes(), "personal"), Ok(1));
    assert_eq!(d.events.len(), 4);
    let visible = range(&d, "2026-11-01", 40);
    assert_eq!(visible.len(), 3);
    assert_eq!(visible[1].title, "Design");
    assert_eq!(visible[1].start, stamp("2026-11-12T11:00:00"));
    assert_eq!(visible[1].end, stamp("2026-11-12T11:45:00"));
    assert_eq!(
        visible[1].original_start,
        Some(stamp("2026-11-11T09:00:00"))
    );
    assert_eq!(visible[2].start.date(), day("2026-12-02"));
    d.events[0].title = "Changed locally".into();
    let before = d.clone();
    assert_eq!(ical::append(&mut d, raw.as_bytes(), "personal"), Ok(0));
    assert_eq!(before, d);
    assert_eq!(Document::from_backup(&d.backup().unwrap()).unwrap(), d);
}
#[test]
fn ical_utc_until_is_inclusive_in_the_source_zone() {
    for (stamp, count) in [("20261106T135959Z", 2), ("20261106T140000Z", 3)] {
        let data = ics(&format!(
            "BEGIN:VEVENT\nUID:until\nDTSTART;TZID=America/New_York:20261104T090000\nDURATION:PT1H\nRRULE:FREQ=DAILY;UNTIL={stamp}\nEND:VEVENT"
        ));
        let mut d = Document::default();
        ical::import(&mut d, data.as_bytes(), "personal").unwrap();
        assert_eq!(range(&d, "2026-11-01", 12).len(), count);
    }
}
#[test]
fn ical_calendar_durations_and_last_weekday() {
    let data = ics(
        "BEGIN:VEVENT\nUID:week\nDTSTART;VALUE=DATE:20261104\nDURATION:P1W\nEND:VEVENT\n\
BEGIN:VEVENT\nUID:last\nDTSTART:20261125T090000\nDURATION:PT1H20M\nRRULE:FREQ=MONTHLY;BYDAY=WE;BYSETPOS=-1;COUNT=2\nEND:VEVENT",
    );
    let mut d = Document::default();
    assert_eq!(ical::import(&mut d, data.as_bytes(), "personal"), Ok(2));
    assert_eq!(d.events[0].end, stamp("2026-11-11T00:00:00"));
    let december = range(&d, "2026-12-01", 31);
    assert_eq!(december[0].start, stamp("2026-12-30T09:00:00"));
    assert_eq!(december[0].end, stamp("2026-12-30T10:20:00"));
}
#[test]
fn ical_invalid_exceptions_and_durations_never_partially_import() {
    let mut d = doc(event("2026-01-01", "09:00"));
    let before = d.clone();
    for field in [
        "DURATION:PT0M",
        "DURATION:PT35M\nDTEND:20261104T120000",
        "DURATION:P2W1D",
        "DURATION:PT1M1H",
        "DURATION:P9999999999999999999999D",
        "DURATION:PT30M\nRRULE:FREQ=MONTHLY;BYMONTHDAY=-1",
        "DURATION:PT1H\nRRULE:FREQ=WEEKLY;COUNT=2\nEXDATE:20261105T090000",
        "DURATION:PT1H\nRRULE:FREQ=WEEKLY;COUNT=2;UNTIL=20261201T100000",
        "DURATION:PT1H\nRRULE:FREQ=WEEKLY;INTERVAL=2;WKST=SU",
        "DURATION:PT1H\nRECURRENCE-ID;RANGE=THISANDFUTURE:20261104T090000",
    ] {
        let data = ics(&format!(
            "BEGIN:VEVENT\nUID:ok\nDTSTART;VALUE=DATE:20260101\nEND:VEVENT\nBEGIN:VEVENT\nUID:bad\nDTSTART:20261104T090000\n{field}\nEND:VEVENT"
        ));
        assert!(
            ical::import(&mut d, data.as_bytes(), "personal").is_err(),
            "{field}"
        );
        assert_eq!(d, before);
    }
}
#[test]
fn text_fields_calendar_and_date_filters_include_only_visible_matches() {
    use daymark_calendar::search::*;
    let mut item = event("2026-12-15", "23:45");
    item.location = "Office".into();
    item.notes = "North door".into();
    let mut d = doc(item);
    let mut series = event("2026-12-14", "10:00");
    series.recurrence = Some(Rule {
        count: Some(5),
        ..Rule::new(0)
    });
    series.location = "Back office".into();
    d.save_event(series, false).unwrap();
    let mut skip = range(&d, "2026-12-16", 1).pop().unwrap();
    skip.is_cancelled = true;
    d.save_event(skip, false).unwrap();
    let none = HashSet::new();
    let mut query = Query {
        text: "OFFICE",
        field: Field::Location,
        calendar: None,
        hidden: &none,
        display: Chicago,
        anchor: day("2026-12-16"),
        range: Some(Range::inclusive("2026-12-16", "2026-12-16").unwrap()),
    };
    assert_eq!(query.find(d.events.iter()).unwrap().total, 1);
    query.range = None;
    assert_eq!(query.find(d.events.iter()).unwrap().total, 5);
    query.field = Field::Title;
    assert_eq!(query.find(d.events.iter()).unwrap().total, 0);
    query.field = Field::Notes;
    query.text = "door";
    assert_eq!(query.find(d.events.iter()).unwrap().total, 1);
    query.calendar = Some("other");
    assert_eq!(query.find(d.events.iter()).unwrap().total, 0);
    let hidden = HashSet::from(["personal".into()]);
    query.calendar = None;
    query.hidden = &hidden;
    assert!(query.find(d.events.iter()).unwrap().events.is_empty());
    assert!(Range::inclusive("2026-12-31", "2026-01-01").is_err());
    assert!(Range::inclusive("2026-01-01", "2030-01-01").is_err());
}
#[test]
fn popular_searches_keep_nearby_dates_and_report_all_matches() {
    use daymark_calendar::search::*;
    let base = day("2025-01-01");
    let events = (0..720)
        .map(|i| event(&(base + Duration::days(i)).to_string(), "09:00"))
        .collect::<Vec<_>>();
    let hidden = HashSet::new();
    let anchor = day("2026-12-12");
    let q = Query {
        text: "plan",
        field: Field::Everywhere,
        calendar: None,
        hidden: &hidden,
        display: Chicago,
        anchor,
        range: None,
    };
    let result = q.find(events.iter()).unwrap();
    assert_eq!(result.total, 720);
    assert_eq!(result.events.len(), 200);
    assert!(result.events.iter().any(|e| e.start.date() == anchor));
}
#[test]
fn export_selected_calendar_preserves_exceptions_and_ignores_others() {
    let mut item = event("2026-12-16", "12:00");
    item.recurrence = Some(Rule {
        count: Some(4),
        ..Rule::new(0)
    });
    let mut d = doc(item);
    d.calendars.push(Calendar {
        id: "work".into(),
        name: "Work".into(),
        color: "Teal".into(),
    });
    let mut other = event("2026-12-16", "11:00");
    other.title = "Omit this".into();
    other.calendar_id = "work".into();
    d.save_event(other, false).unwrap();
    let mut skip = range(&d, "2026-12-17", 1).remove(0);
    skip.is_cancelled = true;
    d.save_event(skip, false).unwrap();
    let text = ical::export_selected(&d, day("2026-12-16"), 3, UTC, Some("personal")).unwrap();
    assert_eq!(text.matches("BEGIN:VEVENT").count(), 2);
    assert!(!text.contains("Omit this"));
    assert!(!text.contains("20261217T120000"));
    assert!(ical::export_selected(&d, day("2026-12-16"), 1097, UTC, Some("work")).is_err());
}
#[test]
fn connected_alerts_are_optional_stable_and_separate_from_calendar_backups() {
    use daymark_calendar::reminders::plan_with_downloads;
    let mut e = event("2026-12-16", "10:00");
    e.calendar_id = "remote-connect".into();
    e.reminder_minutes = Some(10);
    e.anchor(Some(Chicago), false, false).unwrap();
    let d = Document::default();
    let now = utc("2026-12-16T15:50:00Z");
    assert!(
        plan(&d, now, UTC, &HashMap::new())
            .unwrap()
            .alerts
            .is_empty()
    );
    let run = |e: &Event, now, state: &HashMap<String, i64>| {
        plan_with_downloads(&d, std::iter::once(e), now, UTC, state).unwrap()
    };
    let key = run(&e, now, &HashMap::new()).alerts[0].0.clone();
    let mut saved = HashMap::from([(key.clone(), -1)]);
    e.title = "Renamed via refresh".into();
    assert!(run(&e, now, &saved).alerts.is_empty());
    saved.insert(key.clone(), now.timestamp() + 300);
    let later = now + Duration::minutes(5);
    assert_eq!(run(&e, now, &saved).next, Some(later));
    assert_eq!(run(&e, later, &saved).alerts[0].0, key);
    saved.insert(key.clone(), -1);
    e.start += Duration::minutes(30);
    e.end += Duration::minutes(30);
    e.anchor(Some(Chicago), false, false).unwrap();
    let later = now + Duration::minutes(30);
    assert_eq!(run(&e, now, &saved).next, Some(later));
    assert_ne!(run(&e, later, &saved).alerts[0].0, key);
    assert!(
        !String::from_utf8(d.backup().unwrap())
            .unwrap()
            .contains("remote-")
    );
}

#[test]
fn availability_task_lists_and_estimates_use_a_versioned_backup() {
    let mut e = event("2026-12-16", "10:00");
    e.show_as_free = true;
    let mut d = doc(e);
    d.tasks.push(Task {
        id: Uuid::new_v4(),
        title: "Work on slides".into(),
        list: "Presentation".into(),
        estimate_minutes: Some(25),
        ..Default::default()
    });
    let copy = Document::from_backup(&d.backup().unwrap()).unwrap();
    assert_eq!(copy.version, 6);
    assert_eq!(copy.tasks, d.tasks);
    assert!(copy.events[0].show_as_free);
    let text = ical::export(&d, day("2026-12-16"), 1, Chicago).unwrap();
    assert!(text.contains("TRANSP:TRANSPARENT"));
    let mut restored = Document::default();
    ical::import(&mut restored, text.as_bytes(), "personal").unwrap();
    assert!(restored.events[0].show_as_free);
    d.tasks[0].estimate_minutes = Some(0);
    assert!(d.backup().is_err());
    d.tasks[0].estimate_minutes = None;
    d.tasks[0].list = "bad\nlist".into();
    assert!(d.backup().is_err());
}
#[test]
fn moving_all_day_events_preserves_midnight_across_a_clock_change() {
    let mut e = event("2026-03-03", "00:00");
    e.all_day = true;
    e.end = e.start + Duration::days(3);
    let moved = reschedule(&e, stamp("2026-03-07T00:00:00"), Chicago, false).unwrap();
    assert_eq!(moved.end, stamp("2026-03-10T00:00:00"));
    assert!(moved.end_utc.is_none());
    assert!(reschedule(&e, stamp("2026-03-07T01:00:00"), Chicago, false).is_err());
    e.calendar_id = "remote-sample".into();
    assert!(reschedule(&e, stamp("2026-03-07T00:00:00"), Chicago, false).is_err());
}

#[test]
fn resizing_one_occurrence_obeys_display_zone_dst_and_local_only_limits() {
    use daymark_calendar::movement::resize;
    let mut e = event("2026-11-01", "00:30");
    e.anchor(Some(Chicago), false, false).unwrap();
    let at = stamp("2026-11-01T01:15:00");
    let first = resize(&e, at, Chicago, false).unwrap();
    let late = resize(&e, at, Chicago, true).unwrap();
    assert_eq!(
        late.end_utc.unwrap() - first.end_utc.unwrap(),
        Duration::hours(1)
    );
    assert_eq!(late.start_utc, e.start_utc);
    let utc_end = resize(&e, stamp("2026-11-01T08:30:00"), UTC, false).unwrap();
    assert_eq!(utc_end.end, stamp("2026-11-01T02:30:00"));
    assert!(resize(&e, e.start, Chicago, false).is_err());
    e.recurrence = Some(Rule::new(0));
    let original = e.id;
    let mut d = doc(e);
    let items = range(&d, "2026-11-02", 2);
    let updated = resize(&items[0], stamp("2026-11-02T02:30:00"), Chicago, false).unwrap();
    assert_ne!(updated.id, original);
    assert_eq!(updated.series_id, Some(original));
    d.save_event(updated, false).unwrap();
    let changed = range(&d, "2026-11-02", 2);
    assert_eq!(changed.len(), 2);
    assert_eq!(changed[0].end, stamp("2026-11-02T02:30:00"));
    assert_eq!(items[1], changed[1]);
    let mut read_only = items[0].clone();
    read_only.calendar_id = "remote-sample".into();
    assert!(resize(&read_only, stamp("2026-11-02T02:30:00"), Chicago, false).is_err());
}
