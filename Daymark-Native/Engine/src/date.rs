//! Gregorian dates use the same epoch as DateOnly. Day zero is Monday, 0001-01-01.

pub const MAX_DAY: i32 = 3_652_058;
const MONTH_STARTS: [i32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];

// Months are zero-based from January of year 1.
pub fn month_start(month: i32) -> i32 {
    let years = month / 12;
    let index = month % 12;
    let prior_days = years * 365 + years / 4 - years / 100 + years / 400;
    let year = years + 1;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    prior_days + MONTH_STARTS[index as usize] + i32::from(leap && index > 1)
}

pub fn month_of(day: i32) -> i32 {
    // One Gregorian cycle contains exactly 400 years. Correct the estimate for
    // the position of leap days within the cycle, then locate the month.
    let mut january = ((i64::from(day) * 400 / 146_097) as i32) * 12;
    if month_start(january) > day {
        january -= 12;
    } else if month_start(january + 12) <= day {
        january += 12;
    }
    let mut month = january + ((day - month_start(january)) / 31);
    if month_start(month + 1) <= day {
        month += 1;
    }
    month
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_months_and_century_boundaries_round_trip() {
        assert_eq!(month_start(0), 0);
        assert_eq!(month_start(9999 * 12), MAX_DAY + 1);
        for month in 0..9999 * 12 {
            let start = month_start(month);
            let next = month_start(month + 1);
            assert!((28..=31).contains(&(next - start)));
            assert_eq!(month_of(start), month);
            assert_eq!(month_of(next - 1), month);
        }
    }
}
