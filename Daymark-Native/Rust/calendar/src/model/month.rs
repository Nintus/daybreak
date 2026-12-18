//! Bounded material for a six-week grid. The full schedule is still available
//! from `visible` on the selected date, even for crowded or long-running events.
use super::*;

pub const MONTH_ROWS: usize = 6;
pub const MONTH_CELLS: usize = MONTH_ROWS * 7;
pub const MONTH_TITLES: usize = 6;
pub const MONTH_COLORS: usize = 4;

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct MonthDay {
    pub count: usize,
    /// Indices into the projected slice. All-day entries come first.
    pub titles: Vec<usize>,
    /// Representative event indices, one per distinct calendar, in stable order.
    pub calendars: Vec<usize>,
}

/// The visible slice is already in display-start order. Clip half-open
/// intervals once, then fill the bounded previews in two stable passes.
/// An instant at midnight belongs to its start date, as does a clock fold.
pub fn month_days(events: &[Event], first: NaiveDate) -> [MonthDay; MONTH_CELLS] {
    let mut rows: [MonthDay; MONTH_CELLS] = std::array::from_fn(|_| MonthDay::default());
    let offset = |date: NaiveDate| (date - first).num_days();
    for all_day in [true, false] {
        for (i, event) in events
            .iter()
            .enumerate()
            .filter(|(_, e)| e.all_day == all_day && !e.is_cancelled)
        {
            let start = offset(event.start.date());
            let end = offset(event.end.date()) + i64::from(event.end.time() != NaiveTime::MIN);
            let from = start.clamp(0, MONTH_CELLS as i64) as usize;
            let until = end.max(start + 1).clamp(0, MONTH_CELLS as i64) as usize;
            for cell in &mut rows[from..until] {
                cell.count += 1;
                if cell.titles.len() < MONTH_TITLES {
                    cell.titles.push(i);
                }
                if cell.calendars.len() < MONTH_COLORS
                    && !cell
                        .calendars
                        .iter()
                        .any(|&j| events[j].calendar_id == event.calendar_id)
                {
                    cell.calendars.push(i);
                }
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn covers_midnight_folds_cancelled_and_clipped_events() {
        let first = NaiveDate::from_ymd_opt(2027, 1, 25).unwrap();
        let base = first.and_time(NaiveTime::MIN);
        let mut events = vec![];
        for (a, b) in [
            (-100, 0),
            (-49, 50),
            (0, 0),
            (6, 5),
            (17, 24),
            (23, 25),
            (24, 24),
            (24, 48),
            (41 * 24, 43 * 24),
            (42 * 24, 44 * 24),
        ] {
            events.push(Event::new(
                "test",
                base + Duration::hours(a),
                base + Duration::hours(b),
                "local",
            ));
        }
        let mut cancelled = events[1].clone();
        cancelled.is_cancelled = true;
        events.push(cancelled);
        for (i, day) in month_days(&events, first).iter().enumerate() {
            let from = base + Duration::days(i as i64);
            let until = from + Duration::days(1);
            let expected = events
                .iter()
                .filter(|e| !e.is_cancelled && Event::on_days(e.start, e.end, from, until))
                .count();
            assert_eq!(day.count, expected);
            assert_eq!(day.titles.len(), expected.min(MONTH_TITLES));
            assert_eq!(day.calendars.len(), usize::from(expected > 0));
        }
    }
    #[test]
    fn busy_month_preserves_total_and_calendar_stripes_and_bounds_preview() {
        let first = NaiveDate::from_ymd_opt(2028, 2, 1).unwrap();
        let base = first.and_time(NaiveTime::MIN);
        let mut events: Vec<_> = (0..1000)
            .map(|i| {
                Event::new(
                    "test",
                    base,
                    base + Duration::days(42),
                    &format!("source-{}", i / 5),
                )
            })
            .collect();
        events[7].all_day = true;
        for day in month_days(&events, first) {
            assert_eq!(day.count, 1000);
            assert_eq!(day.titles, [7, 0, 1, 2, 3, 4]);
            assert_eq!(day.calendars, [7, 0, 10, 15]);
        }
    }
}
