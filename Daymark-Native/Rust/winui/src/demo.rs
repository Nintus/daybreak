//! Deterministic data for the explicit sample profile. No network or login.
use chrono::{Datelike, Duration as Span, NaiveDate};
use daymark_calendar::model::{Calendar, Document, Event, Task};
use uuid::Uuid;

pub fn monday(day: NaiveDate) -> NaiveDate {
    day - Span::days(day.weekday().num_days_from_monday().into())
}
pub fn calendar(today: NaiveDate) -> Document {
    let names = [
        ("work", "Work", "Teal"),
        ("personal", "Personal", "Orange"),
        ("family", "Family", "Blue"),
    ];
    let mut doc = Document {
        calendars: names
            .into_iter()
            .map(|(id, name, color)| Calendar {
                id: id.into(),
                name: name.into(),
                color: color.into(),
            })
            .collect(),
        ..Document::default()
    };
    let first = monday(today);
    for (offset, hour, minutes, name, calendar, place) in [
        (0, 9, 60, "Team kickoff", "work", "Conference room A"),
        (0, 16, 60, "Gym", "personal", "Studio"),
        (1, 10, 90, "Focus time", "work", ""),
        (1, 15, 60, "Dentist", "personal", "Oak Street"),
        (2, 9, 45, "Standup", "work", "Microsoft Teams"),
        (2, 11, 60, "Design review", "personal", "Design studio"),
        (2, 13, 60, "Lunch with Sam", "family", "Owen’s Deli"),
        (2, 15, 90, "Project plan", "work", "Library"),
        (3, 9, 120, "Deep work", "work", ""),
        (3, 14, 60, "Client call", "family", ""),
        (4, 11, 60, "Weekly recap", "work", "Meeting room"),
        (5, 10, 90, "Brunch", "personal", "The garden"),
    ] {
        let start = (first + Span::days(offset))
            .and_hms_opt(hour, 0, 0)
            .unwrap();
        let mut event = Event::new(name, start, start + Span::minutes(minutes), calendar);
        event.location = place.into();
        doc.events.push(event);
    }
    doc.tasks = vec![Task {
        id: Uuid::new_v4(),
        title: "Review next week’s schedule".into(),
        due_date: Some(first + Span::days(4)),
        ..Default::default()
    }];
    doc.upgrade();
    doc
}
pub mod provider;
