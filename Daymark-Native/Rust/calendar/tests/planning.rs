use chrono::{DateTime, Duration, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::{America::Chicago, UTC};
use daymark_calendar::{
    model::{Event, Rule, visible},
    planning::{Window, conflicts},
};
use std::collections::HashSet;
use uuid::Uuid;

fn day() -> NaiveDate {
    "2026-12-16".parse().unwrap()
}
fn window() -> Window {
    Window {
        first: day(),
        days: 1,
        start_minute: 540,
        end_minute: 720,
        length: 45,
        weekends: false,
        all_day_busy: true,
        display: Chicago,
    }
}
fn meeting(minute: i64, length: i64) -> Event {
    let at = day().and_time(NaiveTime::MIN) + Duration::minutes(minute);
    Event::new("Project", at, at + Duration::minutes(length), "work")
}
fn before() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 15, 0, 0, 0).unwrap()
}

#[test]
fn merges_overlaps_ignores_free_items_and_allows_touching_boundaries() {
    let w = window();
    let mut free = meeting(540, 30);
    free.show_as_free = true;
    let busy = [meeting(585, 30), meeting(600, 30), meeting(600, 15), free];
    let slots = w.find(busy.iter(), &HashSet::new(), before()).unwrap();
    assert_eq!(
        slots
            .iter()
            .map(|s| s.start.format("%H:%M").to_string())
            .collect::<Vec<_>>(),
        ["09:00", "10:30", "10:45", "11:00", "11:15"]
    );
    assert_eq!(
        w.find(busy.iter(), &HashSet::from(["work".into()]), before())
            .unwrap()
            .len(),
        10
    );
    let now = Chicago
        .with_ymd_and_hms(2026, 12, 16, 10, 34, 0)
        .unwrap()
        .to_utc();
    assert_eq!(w.find(busy.iter(), &HashSet::new(), now).unwrap().len(), 3);
    let mut day_off = meeting(0, 1440);
    day_off.all_day = true;
    assert!(
        w.find([&day_off].into_iter(), &HashSet::new(), before())
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        Window {
            all_day_busy: false,
            ..w
        }
        .find([&day_off].into_iter(), &HashSet::new(), before())
        .unwrap()
        .len(),
        10
    );
}
#[test]
fn recurring_overrides_cancellations_and_other_time_zones_are_respected() {
    let mut master = meeting(540, 120);
    master.recurrence = Some(Rule::new(0));
    let mut change = visible([&master], day(), 1, Chicago, &HashSet::new())
        .unwrap()
        .remove(0);
    change.id = Uuid::new_v4();
    change.show_as_free = true;
    let mut online = meeting(15 * 60, 60);
    online.anchor(Some(UTC), false, false).unwrap();
    online.calendar_id = "remote-google".into();
    let hits = |evs: Vec<&Event>| {
        window()
            .find(evs.into_iter(), &HashSet::new(), before())
            .unwrap()
    };
    assert_eq!(hits(vec![&master]).len(), 2);
    assert_eq!(hits(vec![&master, &change]).len(), 10);
    change.is_cancelled = true;
    assert_eq!(hits(vec![&master, &change, &online]).len(), 6);
    assert_eq!(
        hits(vec![&master, &change, &online])[0].start.time(),
        NaiveTime::from_hms_opt(10, 0, 0).unwrap()
    );
}
#[test]
fn ambiguous_and_invalid_hours_are_never_offered() {
    for first in ["2026-03-08", "2026-11-01"] {
        let w = Window {
            first: first.parse().unwrap(),
            weekends: true,
            start_minute: 0,
            end_minute: 240,
            length: 30,
            ..window()
        };
        let slots = w
            .find(
                std::iter::empty(),
                &HashSet::new(),
                DateTime::<Utc>::MIN_UTC,
            )
            .unwrap();
        assert!(!slots.is_empty());
        for slot in slots {
            let start = Chicago.from_local_datetime(&slot.start).single().unwrap();
            let end = Chicago.from_local_datetime(&slot.end).single().unwrap();
            assert_eq!(end - start, Duration::minutes(30));
        }
        let weekdays = Window {
            weekends: false,
            ..w
        };
        assert!(
            weekdays
                .find(
                    std::iter::empty(),
                    &HashSet::new(),
                    DateTime::<Utc>::MIN_UTC
                )
                .unwrap()
                .is_empty()
        );
    }
    let invalid = Window {
        end_minute: 100,
        ..window()
    };
    assert!(
        invalid
            .find(std::iter::empty(), &HashSet::new(), before())
            .is_err()
    );
}
#[test]
fn coverage_uses_the_entire_working_range_in_utc() {
    let w = window();
    let first = Utc.with_ymd_and_hms(2026, 12, 16, 15, 0, 0).unwrap();
    let last = first + Duration::hours(3);
    assert!(w.covered_by(first, last));
    assert!(!w.covered_by(first + Duration::minutes(1), last));
    assert!(!w.covered_by(first, last - Duration::minutes(1)));
}
#[test]
fn conflicts_skip_only_the_correct_occurrence_and_accept_back_to_back_events() {
    let mut series = meeting(540, 30);
    series.recurrence = Some(Rule::new(0));
    let next = meeting(570, 60);
    let mut edited = visible([&series], day(), 1, Chicago, &HashSet::new())
        .unwrap()
        .remove(0);
    edited.id = Uuid::new_v4();
    let count = |e: &Event| {
        conflicts(e, [&series, &next].into_iter(), Chicago, &HashSet::new())
            .unwrap()
            .len()
    };
    assert_eq!(count(&edited), 0);
    edited.start += Duration::minutes(15);
    edited.end += Duration::minutes(15);
    assert_eq!(count(&edited), 1);
    edited.start += Duration::days(1);
    edited.end += Duration::days(1);
    assert_eq!(count(&edited), 1);
    edited.show_as_free = true;
    assert_eq!(count(&edited), 0);
    assert_eq!(count(&series), 0);
}
