//! Calendar computations shared by native clients. Callers apply time-zone
//! rules, moved occurrences and cancellations before laying out a day.

mod date;
pub mod layout;

use date::{MAX_DAY, month_of, month_start};

const DAILY: i32 = 0;
const WEEKLY: i32 = 1;
const MONTHLY: i32 = 2;
const YEARLY: i32 = 3;
const DAY_OF_MONTH: i32 = 0;
const ORDINAL_WEEKDAY: i32 = 1;
const LAST_WEEKDAY: i32 = 2;

/// Inclusive day-number bounds. Zero count means unlimited. Weekday bits start
/// at Sunday. A zero mask means the seed's weekday. Monday anchors each week.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Request {
    pub seed: i32,
    pub first: i32,
    pub last: i32,
    pub frequency: i32,
    pub interval: i32,
    pub weekdays: i32,
    pub pattern: i32,
    pub count: i32,
}

fn weekday_bit(day: i32) -> i32 {
    1 << ((day + 1) % 7)
}

impl Request {
    fn valid(&self) -> bool {
        (0..=MAX_DAY).contains(&self.seed)
            && (0..=MAX_DAY).contains(&self.first)
            && (self.first..=MAX_DAY).contains(&self.last)
            && (DAILY..=YEARLY).contains(&self.frequency)
            && (1..=999).contains(&self.interval)
            && (0..=127).contains(&self.weekdays)
            && (self.weekdays == 0
                || (self.frequency == WEEKLY && self.weekdays & weekday_bit(self.seed) != 0))
            && (DAY_OF_MONTH..=LAST_WEEKDAY).contains(&self.pattern)
            && (self.pattern == DAY_OF_MONTH || self.frequency == MONTHLY)
            && (self.pattern != LAST_WEEKDAY
                || self.seed + 7 >= month_start(month_of(self.seed) + 1))
            && (0..=10_000).contains(&self.count)
    }

    /// Write a page of dates in ascending order. A full page may be resumed by
    /// advancing first to one day after its final date, keeping the original seed.
    pub fn expand(&self, output: &mut [i32]) -> Option<usize> {
        if !self.valid() || output.is_empty() {
            return None;
        }
        if self.last < self.seed {
            return Some(0);
        }
        let size = match self.frequency {
            DAILY => self.daily(output),
            WEEKLY => self.weekly(output),
            _ => self.monthly(output),
        };
        Some(size)
    }

    fn daily(&self, output: &mut [i32]) -> usize {
        let skip = (self.first - self.seed).max(0);
        let index = (skip + self.interval - 1) / self.interval;
        let mut day = self.seed + index * self.interval;
        let mut written = 0;
        for slot in output {
            if day > self.last || (self.count > 0 && index + written >= self.count) {
                break;
            }
            *slot = day;
            written += 1;
            day += self.interval;
        }
        written as usize
    }

    fn weekly(&self, output: &mut [i32]) -> usize {
        let mask = if self.weekdays == 0 {
            weekday_bit(self.seed)
        } else {
            self.weekdays
        };
        let monday = self.seed - self.seed % 7;
        let period = self.interval * 7;
        let cycle = (self.first - monday).max(0) / period;
        let mut week = monday + cycle * period;
        let mut consumed = cycle * mask.count_ones() as i32;
        // The first week can begin partway through the weekday selection.
        if cycle > 0 {
            for day in monday..self.seed {
                if mask & weekday_bit(day) != 0 {
                    consumed -= 1;
                }
            }
        }
        let mut written = 0;
        while week <= self.last {
            for day in week.max(self.seed)..=(week + 6).min(self.last) {
                if mask & weekday_bit(day) == 0 {
                    continue;
                }
                if self.count > 0 && consumed >= self.count {
                    return written;
                }
                consumed += 1;
                if day >= self.first {
                    output[written] = day;
                    written += 1;
                    if written == output.len() {
                        return written;
                    }
                }
            }
            week += period;
        }
        written
    }

    fn monthly(&self, output: &mut [i32]) -> usize {
        let seed_month = month_of(self.seed);
        let seed_offset = self.seed - month_start(seed_month);
        let stride = if self.frequency == YEARLY {
            self.interval * 12
        } else {
            self.interval
        };
        let mut month = seed_month;
        // With COUNT, short months and absent fifth weekdays must not consume a slot.
        if self.count == 0 {
            month += (month_of(self.first) - seed_month).max(0) / stride * stride;
        }
        let mut written = 0;
        let mut consumed = 0;
        let last_month = month_of(self.last);
        while month <= last_month {
            let start = month_start(month);
            let next = month_start(month + 1);
            let day = match self.pattern {
                ORDINAL_WEEKDAY => start + (self.seed - start).rem_euclid(7) + seed_offset / 7 * 7,
                LAST_WEEKDAY => next - 1 - (next - 1 - self.seed).rem_euclid(7),
                _ => start + seed_offset,
            };
            month += stride;
            if day >= next {
                continue;
            }
            if day > self.last || (self.count > 0 && consumed >= self.count) {
                break;
            }
            consumed += 1;
            if day >= self.first {
                output[written] = day;
                written += 1;
                if written == output.len() {
                    break;
                }
            }
        }
        written
    }
}

/// Return the number of dates written, or -1 for invalid inputs.
///
/// # Safety
/// The caller must supply an aligned, writable buffer of `capacity` initialized
/// i32 elements, exclusively borrowed for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn daymark_candidates_v1(
    request: Request,
    output: *mut i32,
    capacity: i32,
) -> i32 {
    if output.is_null() || !output.is_aligned() || !(1..=4096).contains(&capacity) {
        return -1;
    }
    // SAFETY: the caller owns this bounded buffer and the borrow ends on return.
    let page = unsafe { std::slice::from_raw_parts_mut(output, capacity as usize) };
    request.expand(page).map_or(-1, |size| size as i32)
}

#[cfg(test)]
mod tests;
