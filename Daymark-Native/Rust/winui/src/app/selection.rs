//! Empty timeline space is one pointer target per day. Motion does not
//! trigger a render until the selection reaches another quarter hour.
use super::*;
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval {
    pub day: Date,
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Copy)]
struct Press {
    id: u32,
    day: Date,
    y: f64,
    minute: u32,
    last: Option<Interval>,
}

#[derive(Clone, Default)]
pub struct SelectionDrag {
    active: Rc<Cell<Option<Press>>>,
    click: Rc<Cell<Option<(Date, u32)>>>,
}

impl SelectionDrag {
    pub fn begin(&self, point: PointerEventInfo, day: Date, hour: f64) -> bool {
        if !point.is_left_button_pressed
            || !point.y.is_finite()
            || point.capture_succeeded != Some(true)
        {
            return false;
        }
        let minute = ((point.y * 4. / hour).floor() as u32).min(95) * 15;
        self.active.set(Some(Press {
            id: point.pointer_id,
            day,
            y: point.y,
            minute,
            last: None,
        }));
        self.click.set(Some((day, minute)));
        true
    }

    pub fn stop(&self) {
        self.active.set(None);
    }

    pub fn double_click(&self, day: Date) -> Message {
        let Some((selected, start)) = self.click.take() else {
            return Message::RangePreview(None);
        };
        if selected != day {
            return Message::RangePreview(None);
        }
        self.stop();
        Message::New(day, start)
    }

    pub fn change(
        &self,
        point: PointerEventInfo,
        geometry: Geometry,
        release: bool,
    ) -> Option<Message> {
        let mut press = self.active.get().filter(|p| p.id == point.pointer_id)?;
        let inside = point.x >= 0.
            && point.x < geometry.width
            && point.y.is_finite()
            && point.window_y >= geometry.top
            && point.window_y <= geometry.bottom;
        let dragged = (point.y - press.y).abs() >= 5.;
        let time = if inside && dragged {
            let other = ((point.y * 4. / geometry.hour).round() as u32).min(96) * 15;
            let start = press.minute.min(other);
            let end = press.minute.max(other).max(start + 15).min(1440);
            Some(Interval {
                day: press.day,
                start,
                end,
            })
        } else {
            None
        };
        if release {
            self.stop();
            if let Some(range) = time {
                self.click.set(None);
                return Some(Message::DraftRange(range));
            }
            if inside && !dragged {
                return Some(Message::Select(press.day, false));
            }
            return Some(Message::RangePreview(None));
        }
        if press.last == time {
            return None;
        }
        press.last = time;
        self.active.set(Some(press));
        Some(Message::RangePreview(time))
    }
}

impl Daymark {
    pub(super) fn draft_range(&mut self, range: Interval) -> Check<()> {
        if !self.timeline_is_open() || range.end > 1440 || range.start >= range.end {
            return Err("Select a time on the open timeline.");
        }
        let (first, days) = self.range();
        if range.day < first || range.day >= first + Span::days(i64::from(days)) {
            return Err("The visible dates changed. Choose a time again.");
        }
        self.new_draft(range.day, range.start, i64::from(range.end - range.start));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn point(y: f64) -> PointerEventInfo {
        PointerEventInfo {
            x: 12.,
            y,
            window_y: 300.,
            is_left_button_pressed: true,
            pointer_id: 7,
            capture_succeeded: Some(true),
            ..Default::default()
        }
    }
    #[test]
    fn dragging_a_range_in_both_directions_respects_the_timeline_scale() {
        let day = "2026-12-31".parse::<Date>().unwrap();
        for hour in [44., 60., 80.] {
            let geom = Geometry {
                width: 112.,
                hour,
                left: 0.,
                right: 800.,
                top: 150.,
                bottom: 820.,
            };
            let drag = SelectionDrag::default();
            for (from, to, start, end) in [
                (8.76, 10., 525, 600),
                (10., 8.74, 525, 600),
                (23.80, 24., 1425, 1440),
            ] {
                assert!(drag.begin(point(from * hour), day, hour));
                let interval = Interval { day, start, end };
                assert!(
                    matches!(drag.change(point(to*hour),geom,false),Some(Message::RangePreview(Some(slot))) if slot==interval)
                );
                assert!(drag.change(point(to * hour), geom, false).is_none());
                assert!(
                    matches!(drag.change(point(to*hour),geom,true),Some(Message::DraftRange(slot)) if slot==interval)
                );
                assert!(drag.change(point(to * hour), geom, true).is_none());
            }
            assert!(drag.begin(point(9.92 * hour), day, hour));
            assert!(
                matches!(drag.change(point(9.92*hour),geom,true),Some(Message::Select(d,false)) if d==day)
            );
            assert!(matches!(drag.double_click(day),Message::New(d,585) if d==day));
            assert!(drag.begin(point(9. * hour), day, hour));
            let mut outside = point(10. * hour);
            outside.x = 160.;
            assert!(matches!(
                drag.change(outside, geom, true),
                Some(Message::RangePreview(None))
            ));
            let mut uncaptured = point(10. * hour);
            uncaptured.capture_succeeded = Some(false);
            assert!(!drag.begin(uncaptured, day, hour));
            assert!(drag.change(point(11. * hour), geom, true).is_none());
        }
    }
}
