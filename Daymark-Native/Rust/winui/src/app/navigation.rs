use super::*;
use chrono::{LocalResult, TimeZone};

/// Align the grid to a chosen first weekday. Values are Monday=0 through
/// Sunday=6, just like chrono's num_days_from_monday.
pub fn first_weekday(day: Date, offset: u8) -> Date {
    let skip = (day.weekday().num_days_from_monday() + 7 - u32::from(offset % 7)) % 7;
    day - Span::days(skip.into())
}
pub fn bounds(date: Date, mode: Mode, options: &Options) -> (Date, u32) {
    match mode {
        Mode::Week => (first_weekday(date, options.first_day), 7),
        Mode::WorkWeek => (demo::monday(date), 5),
        Mode::Multi => (date, u32::from(options.multi_days.clamp(2, 7))),
        Mode::Day => (date, 1),
        Mode::Month => (
            first_weekday(date.with_day(1).unwrap(), options.first_day),
            42,
        ),
        Mode::Year => {
            let first = Date::from_ymd_opt(date.year(), 1, 1).unwrap();
            (first, if first.leap_year() { 366 } else { 365 })
        }
        Mode::Agenda => (date, 14),
    }
}
pub(super) fn step(date: Date, mode: Mode, options: &Options, delta: i32) -> Option<Date> {
    let months = match mode {
        Mode::Year => 12,
        Mode::Month => 1,
        _ => 0,
    };
    if months != 0 {
        let amount = Months::new(months * delta.unsigned_abs());
        return if delta < 0 {
            date.checked_sub_months(amount)
        } else {
            date.checked_add_months(amount)
        };
    }
    let days = if mode == Mode::WorkWeek {
        7
    } else {
        bounds(date, mode, options).1
    };
    date.checked_add_signed(Span::days(i64::from(days) * i64::from(delta)))
}
pub fn secondary_time(
    day: Date,
    hour: u32,
    display: Tz,
    secondary: Tz,
    twenty_four: bool,
) -> (String, String) {
    let wall = day.and_hms_opt(hour, 0, 0).unwrap();
    let render = |instant: Instant<Tz>| {
        let other = instant.with_timezone(&secondary);
        let text = if twenty_four {
            other.format("%H:%M").to_string()
        } else if other.minute() == 0 {
            other.format("%-I %p").to_string()
        } else {
            other.format("%-I:%M %p").to_string()
        };
        (text, other.format("%a, %b %-d  %H:%M  %Z").to_string())
    };
    match display.from_local_datetime(&wall) {
        LocalResult::Single(at) => render(at),
        LocalResult::Ambiguous(a, b) => (
            "Twice".into(),
            format!("{} or {}", render(a).1, render(b).1),
        ),
        LocalResult::None => ("—".into(), "Skipped by the clock change".into()),
    }
}
impl Daymark {
    pub fn secondary(&self) -> Option<Tz> {
        daymark_calendar::zone(&self.options.second_zone).filter(|z| z != &self.display)
    }
    pub fn range(&self) -> (Date, u32) {
        bounds(self.date, self.mode, &self.options)
    }
    pub(super) fn apply_zones(&mut self) -> Check<()> {
        let display = if self.zone_input.trim().is_empty() {
            device_zone()
        } else {
            daymark_calendar::zone(self.zone_input.trim())
                .ok_or("Choose a city such as America/Chicago or Europe/Paris.")?
        };
        let secondary = if self.secondary_input.trim().is_empty() {
            None
        } else {
            Some(
                daymark_calendar::zone(self.secondary_input.trim())
                    .ok_or("Choose a second city or clear the second time zone.")?,
            )
        };
        if secondary == Some(display) {
            return Err("Choose a different city for the second time zone.");
        }
        let mut next = self.options.clone();
        next.zone = if self.zone_input.trim().is_empty() {
            String::new()
        } else {
            display.name().to_owned()
        };
        next.second_zone = secondary.map(|z| z.name().to_owned()).unwrap_or_default();
        self.profile.put("windows.json", &next)?;
        self.options = next;
        self.zone_input = self.options.zone.clone();
        self.secondary_input = self.options.second_zone.clone();
        self.display = display;
        self.now = Utc::now().with_timezone(&display);
        self.reload();
        self.info("Time zones updated.");
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use chrono_tz::{America::Chicago, Asia::Kolkata, Europe::London};
    #[test]
    fn sunday_month_grids_work_week_steps_and_leap_years() {
        let options = Options {
            first_day: 6,
            multi_days: 4,
            ..Default::default()
        };
        let day = "2028-02-29".parse::<Date>().unwrap();
        assert_eq!(
            bounds(day, Mode::Week, &options).0.to_string(),
            "2028-02-27"
        );
        assert_eq!(
            bounds(day, Mode::Month, &options).0.to_string(),
            "2028-01-30"
        );
        assert_eq!(
            bounds(day, Mode::WorkWeek, &options).0.to_string(),
            "2028-02-28"
        );
        assert_eq!(bounds(day, Mode::Year, &options).1, 366);
        assert_eq!(
            step(day, Mode::Year, &options, 1).unwrap().to_string(),
            "2029-02-28"
        );
        assert_eq!(
            step(day, Mode::Multi, &options, -1).unwrap().to_string(),
            "2028-02-25"
        );
        assert_eq!(
            step(day, Mode::WorkWeek, &options, 1).unwrap().to_string(),
            "2028-03-07"
        );
    }
    #[test]
    fn second_zone_handles_fractional_hours_and_gap_or_fold() {
        let spring = "2026-03-08".parse::<Date>().unwrap();
        let fall = "2026-11-01".parse::<Date>().unwrap();
        assert_eq!(secondary_time(spring, 2, Chicago, London, true).0, "—");
        assert_eq!(secondary_time(fall, 1, Chicago, London, true).0, "Twice");
        assert_eq!(secondary_time(spring, 9, Chicago, Kolkata, true).0, "19:30");
        assert_eq!(
            secondary_time(spring, 22, Chicago, Kolkata, false).0,
            "8:30 AM"
        );
        assert!(
            secondary_time(spring, 22, Chicago, Kolkata, false)
                .1
                .contains("Mar 9")
        );
    }
}
