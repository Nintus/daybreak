use super::*;
use chrono::TimeZone;
use chrono_tz::Tz;

// WinUI calendar controls work in the PC's local zone. A calendar date
// remains a date even when the user is viewing a different zone. Noon
// avoids midnight offset changes on the vast majority of civil dates.
fn to_windows(date: Date, zone: Tz) -> Option<DateTime> {
    let noon = date.and_hms_opt(12, 0, 0)?;
    let value = zone.from_local_datetime(&noon).earliest()?;
    Some(DateTime::from_unix_secs(value.timestamp()))
}
fn from_windows(value: DateTime, zone: Tz) -> Option<Date> {
    Some(
        chrono::DateTime::from_timestamp(value.unix_secs(), 0)?
            .with_timezone(&zone)
            .date_naive(),
    )
}
pub(super) fn picker(
    ctx: Ctx<'_>,
    title: &str,
    value: &str,
    zone: Tz,
    change: impl Fn(String) -> Msg + 'static,
) -> Border {
    let date = value.parse::<Date>().ok();
    let bounds = (
        1900..=2100,
        Date::from_ymd_opt(1900, 1, 1).unwrap(),
        Date::from_ymd_opt(2100, 12, 31).unwrap(),
    );
    if date.is_some_and(|d| !bounds.0.contains(&d.year()) || to_windows(d, zone).is_none()) {
        return Border::new().content(field(ctx, title, value, change));
    }
    let mut picker = CalendarDatePicker::new()
        .header(title)
        .automation_name(title)
        .placeholder_text("Choose a date")
        .is_today_highlighted(true)
        .horizontal_alignment(H::Stretch)
        .min_width(0.);
    if let (Some(first), Some(last)) = (to_windows(bounds.1, zone), to_windows(bounds.2, zone)) {
        picker = picker.min_date(first).max_date(last);
    }
    Border::new().content(
        picker
            .date(date.and_then(|d| to_windows(d, zone)))
            .on_date_changed(ctx.callback(move |v: Option<DateTime>| {
                change(
                    v.and_then(|d| from_windows(d, zone))
                        .map(|day| day.to_string())
                        .unwrap_or_default(),
                )
            })),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn civil_dates_survive_windows_conversion_at_dst_and_the_date_line() {
        for z in [
            chrono_tz::America::Chicago,
            chrono_tz::Pacific::Kiritimati,
            chrono_tz::Asia::Kolkata,
            chrono_tz::Pacific::Honolulu,
        ] {
            for raw in ["1900-01-01", "2026-03-08", "2026-11-01", "2100-12-31"] {
                let day = raw.parse::<Date>().unwrap();
                assert_eq!(from_windows(to_windows(day, z).unwrap(), z), Some(day));
            }
        }
    }
}
