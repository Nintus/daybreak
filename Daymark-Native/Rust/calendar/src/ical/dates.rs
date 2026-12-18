use super::*;
use chrono::{DateTime, TimeZone};

#[derive(Clone, Copy)]
pub(super) struct Stamp {
    pub wall: NaiveDateTime,
    pub zone: Option<Tz>,
    pub all_day: bool,
}
impl Stamp {
    pub fn parse(key: &str, value: &str) -> Check<Self> {
        let mut zone = None;
        let mut date_only = None;
        for parameter in key.split(';').skip(1) {
            let (name, val) = parameter.split_once('=').ok_or(BAD)?;
            match name.to_ascii_uppercase().as_str() {
                "TZID" if zone.is_none() => {
                    zone = Some(
                        crate::zone(val.trim_matches('"')).ok_or("Unknown iCalendar time zone.")?,
                    )
                }
                "VALUE" if date_only.is_none() => {
                    date_only = Some(match val {
                        "DATE" => true,
                        "DATE-TIME" => false,
                        _ => return Err(COMPLEX),
                    })
                }
                _ => return Err(COMPLEX),
            }
        }
        if !value.is_ascii() {
            return Err(BAD);
        }
        if date_only.unwrap_or(value.len() == 8) {
            if zone.is_some() || value.len() != 8 {
                return Err(COMPLEX);
            }
            let day = NaiveDate::parse_from_str(value, "%Y%m%d").map_err(|_| BAD)?;
            return Ok(Self {
                wall: day.and_time(NaiveTime::MIN),
                zone: None,
                all_day: true,
            });
        }
        let wall = if let Some(utc) = value.strip_suffix('Z') {
            if zone.is_some() {
                return Err(COMPLEX);
            }
            zone = Some(chrono_tz::UTC);
            utc
        } else {
            value
        };
        if wall.len() != 15 {
            return Err(BAD);
        }
        let wall = NaiveDateTime::parse_from_str(wall, "%Y%m%dT%H%M%S").map_err(|_| BAD)?;
        let stamp = Self {
            wall,
            zone,
            all_day: false,
        };
        stamp.instant()?;
        Ok(stamp)
    }
    pub fn instant(self) -> Check<Option<DateTime<Utc>>> {
        self.zone
            .map(|z| {
                z.from_local_datetime(&self.wall)
                    .single()
                    .map(|s| s.to_utc())
                    .ok_or(
                        "An iCalendar time falls in a missing or repeated hour. Export it in UTC.",
                    )
            })
            .transpose()
    }
    pub fn align(self, series: Self) -> Check<NaiveDateTime> {
        if self.all_day != series.all_day {
            return Err(COMPLEX);
        }
        match (self.instant()?, series.zone) {
            (Some(instant), Some(z)) => Ok(instant.with_timezone(&z).naive_local()),
            (None, None) => Ok(self.wall),
            _ => Err(COMPLEX),
        }
    }
    pub fn after(self, duration: Duration) -> Check<Self> {
        let wall = if let (Some(z), Some(start)) = (self.zone, self.instant()?) {
            start
                .checked_add_signed(duration)
                .ok_or(BAD)?
                .with_timezone(&z)
                .naive_local()
        } else {
            self.wall.checked_add_signed(duration).ok_or(BAD)?
        };
        let result = Self { wall, ..self };
        result.instant()?;
        Ok(result)
    }
}
/// Parse an RFC 5545 duration. Calendar days and weeks in a time zone are
/// nominal units whose elapsed length may vary between recurrences.
pub(super) fn duration(raw: &str, start: Stamp) -> Check<Duration> {
    let value = raw
        .strip_prefix('+')
        .unwrap_or(raw)
        .strip_prefix('P')
        .ok_or(BAD)?;
    let mut clock = false;
    let mut rank = 0;
    let mut seconds = 0i64;
    let mut digits = None;
    for ch in value.chars() {
        if let Some(digit) = ch.to_digit(10) {
            let n: i64 = digits.unwrap_or(0);
            digits = Some(
                n.checked_mul(10)
                    .and_then(|n| n.checked_add(i64::from(digit)))
                    .ok_or(BAD)?,
            );
            continue;
        }
        if ch == 'T' && digits.is_none() && !clock && !start.all_day && rank < 2 {
            clock = true;
            continue;
        }
        let amount = digits.take().ok_or(BAD)?;
        let (position, multiplier) = match (clock, ch) {
            (false, 'W') if rank == 0 && start.zone.is_none() => (5, 604800),
            (false, 'D') if start.zone.is_none() => (1, 86400),
            (true, 'H') => (2, 3600),
            (true, 'M') => (3, 60),
            (true, 'S') => (4, 1),
            _ => return Err(COMPLEX),
        };
        if position <= rank {
            return Err(BAD);
        }
        rank = position;
        seconds = amount
            .checked_mul(multiplier)
            .and_then(|n| seconds.checked_add(n))
            .ok_or(BAD)?;
    }
    if digits.is_some() || seconds < 1 || value.ends_with('T') {
        return Err(BAD);
    }
    Duration::try_seconds(seconds).ok_or(BAD)
}

pub(super) fn rule(value: &str, start: Stamp) -> Check<Rule> {
    let mut r = Rule::new(-1);
    let mut seen = HashMap::new();
    let normalized = value.to_ascii_uppercase();
    for chunk in normalized.split(';') {
        let (key, s) = chunk.split_once('=').ok_or(BAD)?;
        if seen.insert(key, s).is_some() {
            return Err(COMPLEX);
        }
        match key {
            "FREQ" => {
                r.frequency = match s {
                    "DAILY" => 0,
                    "WEEKLY" => 1,
                    "MONTHLY" => 2,
                    "YEARLY" => 3,
                    _ => return Err(COMPLEX),
                }
            }
            "INTERVAL" => r.interval = s.parse().map_err(|_| BAD)?,
            "COUNT" => r.count = Some(s.parse().map_err(|_| BAD)?),
            "UNTIL" => {
                let final_clock = Stamp::parse("UNTIL", s)?.align(start)?;
                let last = if final_clock.time() < start.wall.time() {
                    final_clock.date().pred_opt().ok_or(BAD)?
                } else {
                    final_clock.date()
                };
                r.until = Some(last);
            }
            "WKST" | "BYDAY" | "BYSETPOS" | "BYMONTHDAY" | "BYMONTH" => {}
            _ => return Err(COMPLEX),
        }
    }
    let get = |key: &str| seen.get(key).copied();
    let days = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"];
    if let Some(anchor) = get("WKST")
        && (!days.contains(&anchor) || (anchor != "MO" && r.frequency == 1 && r.interval > 1))
    {
        return Err(COMPLEX);
    }
    if let Some(n) = get("BYMONTH")
        && (r.frequency != 3 || n.parse() != Ok(start.wall.month()))
    {
        return Err(COMPLEX);
    }
    if let Some(n) = get("BYMONTHDAY")
        && (!matches!(r.frequency, 2 | 3)
            || n.parse() != Ok(start.wall.day())
            || get("BYDAY").is_some())
    {
        return Err(COMPLEX);
    }
    if let Some(pos) = get("BYSETPOS")
        && (r.frequency != 2 || get("BYDAY").is_none() || pos.is_empty())
    {
        return Err(COMPLEX);
    }
    if let Some(list) = get("BYDAY") {
        for wd in list.split(',') {
            let i = days.iter().position(|t| wd.ends_with(t)).ok_or(COMPLEX)?;
            let n = &wd[..wd.len() - 2];
            if r.frequency == 1 && n.is_empty() {
                r.weekdays |= 1 << i;
            } else if r.frequency == 2
                && !list.contains(',')
                && start.wall.weekday().num_days_from_sunday() == i as u32
            {
                if !n.is_empty() && get("BYSETPOS").is_some() {
                    return Err(COMPLEX);
                }
                let nth: i32 = get("BYSETPOS").unwrap_or(n).parse().map_err(|_| COMPLEX)?;
                r.monthly_pattern = if nth == -1 {
                    2
                } else if nth == 1 + (start.wall.day0() / 7) as i32 {
                    1
                } else {
                    return Err(COMPLEX);
                };
            } else {
                return Err(COMPLEX);
            }
        }
    }
    Ok(r)
}
