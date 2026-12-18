use super::*;
use chrono::{NaiveDateTime, TimeZone};
use std::{cell::Cell, rc::Rc};
/// Use the original occurrence for identity even if its position in the
/// view changed during a refresh or while a menu was open.
#[derive(Clone, Copy)]
pub struct EventKey {
    id: Uuid,
    occurrence: Option<NaiveDateTime>,
    search: bool,
}
impl EventKey {
    pub fn new(e: &Event, search: bool) -> Self {
        Self {
            id: e.id,
            occurrence: e.original_start,
            search,
        }
    }
}
#[derive(Clone, Copy)]
pub enum EventAction {
    Open,
    Edit,
    Series,
    Move,
    Duplicate,
    Remove,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Handle {
    Move,
    End(NaiveDateTime),
    AllDay,
}
use daymark_calendar::movement::reschedule;

#[derive(Clone, Copy, PartialEq)]
pub struct Target {
    pub id: Uuid,
    pub original: NaiveDateTime,
    pub start: NaiveDateTime,
    pub handle: Handle,
}
#[derive(Clone, Copy)]
pub struct Gesture {
    pointer: u32,
    x: f64,
    y: f64,
    source: Target,
    last: Option<Target>,
}
#[derive(Clone, Default)]
pub struct Drag(Rc<Cell<Option<Gesture>>>);
impl Drag {
    pub fn begin(
        &self,
        info: PointerEventInfo,
        id: Uuid,
        original: NaiveDateTime,
        handle: Handle,
    ) -> bool {
        if !info.is_left_button_pressed || info.capture_succeeded != Some(true) {
            return false;
        }
        self.0.set(Some(Gesture {
            pointer: info.pointer_id,
            x: info.window_x,
            y: info.window_y,
            source: Target {
                id,
                original,
                start: original,
                handle,
            },
            last: None,
        }));
        true
    }
    pub fn stop(&self) {
        self.0.set(None)
    }
    pub fn change(&self, info: PointerEventInfo, geometry: Geometry, end: bool) -> Option<Message> {
        let mut g = self.0.get().filter(|g| g.pointer == info.pointer_id)?;
        let dx = info.window_x - g.x;
        let dy = info.window_y - g.y;
        let within = info.window_x >= geometry.left
            && info.window_x < geometry.right
            && (info.window_y >= geometry.top
                || g.source.handle == Handle::AllDay && info.window_y > 85.)
            && info.window_y < geometry.bottom;
        let target = if (dx.abs() > 4. || dy.abs() > 4.) && within {
            let column = |x: f64| ((x - geometry.left) / geometry.width).floor() as i64;
            let offset = column(info.window_x) - column(g.x);
            let minutes = (dy * 60. / geometry.hour / 15.).round() as i64 * 15;
            let local = g.source.original;
            let start = match g.source.handle {
                Handle::AllDay => local + Span::days(offset),
                Handle::End(end) => end + Span::minutes(minutes),
                Handle::Move => {
                    let date = local.date() + Span::days(offset);
                    let minute = (i64::from(local.time().num_seconds_from_midnight() / 60)
                        + minutes)
                        .clamp(0, 1439);
                    date.and_time(NaiveTime::MIN) + Span::minutes(minute)
                }
            };
            Some(Target { start, ..g.source })
        } else {
            None
        };
        if end {
            self.stop();
            if let Some(dest) = target {
                return Some(Message::DropAt(dest));
            }
            if within && dx.abs() <= 4. && dy.abs() <= 4. {
                return Some(Message::Pick(g.source));
            }
            return Some(Message::Preview(None));
        }
        if g.last == target {
            return None;
        }
        g.last = target;
        self.0.set(Some(g));
        Some(Message::Preview(target))
    }
}
#[derive(Clone, Copy)]
pub struct Geometry {
    pub left: f64,
    pub right: f64,
    pub width: f64,
    pub top: f64,
    pub bottom: f64,
    pub hour: f64,
}

impl Daymark {
    pub(super) fn event_action(&mut self, key: EventKey, action: EventAction) -> Check<()> {
        use EventAction::*;
        let source = if key.search {
            &self.results
        } else {
            &self.events
        };
        let item = source
            .iter()
            .find(|e| e.id == key.id && e.original_start == key.occurrence)
            .ok_or("The appointment changed. Select it again.")?
            .clone();
        if item.calendar_id.starts_with("remote-") && !matches!(action, Open) {
            return Err("Connected calendars are read-only.");
        }
        self.open_details(item);
        match action {
            Open => Ok(()),
            Edit | Series => self.local(Message::Edit(matches!(action, Series))),
            Move => self.movement(Message::Move),
            Duplicate => self.planning(planning::Request::Duplicate),
            Remove => {
                self.ask(Confirm::Delete(false));
                Ok(())
            }
        }
    }
    fn source_event(&self, target: Target) -> Check<Event> {
        let i = self
            .projected
            .iter()
            .position(|e| e.id == target.id && e.start == target.original)
            .ok_or("The appointment changed. Select it again.")?;
        Ok(self.events[i].clone())
    }
    fn move_one(&mut self, item: Event, wall: NaiveDateTime, late: bool) -> Check<()> {
        let existing = model::project(&item, self.display);
        if wall == existing.start
            && item
                .start_utc
                .is_none_or(|v| model::local_time(wall, self.display, late) == Ok(v))
        {
            return Ok(());
        }
        let moved = reschedule(&item, wall, self.display, late)?;
        let mut doc = (*self.library.doc).clone();
        doc.save_event(moved, false)?;
        self.library.save(doc)?;
        self.show_date(wall.date());
        self.check_reminders();
        let day = wall.format("%a, %b %-d");
        self.info(if item.all_day {
            format!("Moved to {day}. Ctrl+Z to undo.")
        } else {
            format!(
                "Moved to {day} at {}. Ctrl+Z to undo.",
                self.clock(wall.time())
            )
        });
        Ok(())
    }
    pub fn move_time(&self) -> Check<NaiveDateTime> {
        let day = self
            .move_date
            .trim()
            .parse::<Date>()
            .ok()
            .filter(|d| (2..=9998).contains(&d.year()))
            .ok_or("Enter a date such as 2026-12-16.")?;
        if self.current.as_ref().is_some_and(|e| e.all_day) {
            return Ok(day.and_time(NaiveTime::MIN));
        }
        Ok(day.and_time(daymark_calendar::quick::time(&self.move_clock)?))
    }
    pub(super) fn movement(&mut self, msg: Message) -> Check<()> {
        match msg {
            Message::Preview(to) => self.preview = to,
            Message::Pick(from) => {
                self.preview = None;
                self.open_details(self.source_event(from)?);
            }
            Message::DropAt(to) => {
                self.preview = None;
                let event = self.source_event(to)?;
                let ambiguous = self.display.from_local_datetime(&to.start).earliest()
                    != self.display.from_local_datetime(&to.start).latest()
                    && event.start_utc.is_some();
                if let Handle::End(previous) = to.handle {
                    if previous == to.start {
                        return Ok(());
                    }
                    if ambiguous {
                        self.current = Some(event);
                        self.local(Message::Edit(false))?;
                        self.info("The end time repeats. Choose the end and its occurrence in the event time zone.");
                        return Ok(());
                    }
                    let resized =
                        daymark_calendar::movement::resize(&event, to.start, self.display, false)?;
                    let mut doc = (*self.library.doc).clone();
                    doc.save_event(resized, false)?;
                    self.library.save(doc)?;
                    self.show_date(to.original.date());
                    self.check_reminders();
                    self.info(format!(
                        "Ends {} at {}. Ctrl+Z to undo.",
                        to.start.format("%a, %b %-d"),
                        self.clock(to.start.time())
                    ));
                } else if ambiguous {
                    self.current = Some(event);
                    self.show_move(to.start);
                    self.info("This time happens twice. Choose which time to use.");
                } else {
                    self.move_one(event, to.start, false)?;
                }
            }
            Message::Move => {
                let e = self.current.as_ref().ok_or("Choose a local event.")?;
                if e.calendar_id.starts_with("remote-") {
                    return Err("Choose a local event.");
                }
                let first = e.start_utc;
                let wall = model::project(e, self.display).start;
                self.show_move(wall);
                self.move_late =
                    first.is_some_and(|t| model::local_time(wall, self.display, false) != Ok(t));
            }
            Message::Offset(minutes) => {
                let wall = self.move_time()? + Span::minutes(minutes);
                self.show_move(wall);
            }
            Message::MoveDate(v) => self.move_date = v,
            Message::MoveClock(v) => self.move_clock = v,
            Message::MoveLate(v) => self.move_late = v,
            Message::ApplyMove => {
                let e = self.current.clone().ok_or("Choose an event first.")?;
                let wall = self.move_time()?;
                self.move_one(e, wall, self.move_late)?;
                if self.page == Page::Move {
                    self.navigate(Page::Details);
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }
    fn show_move(&mut self, wall: NaiveDateTime) {
        self.move_date = wall.date().to_string();
        self.move_clock = wall.time().format("%H:%M").to_string();
        self.move_late = false;
        self.navigate(Page::Move);
    }
}
