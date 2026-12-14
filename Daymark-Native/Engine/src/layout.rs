//! Assign columns in caller-sorted order. Coordinates are minutes on a
//! 24-hour wall clock. A repeated hour can end before its displayed start.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

const MAX_SLOTS: usize = 100_000;
const DAY: f64 = 1440.0;
const MINIMUM: f64 = 20.0;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Slot {
    pub start: f64,
    pub end: f64,
    pub column: i32,
    pub columns: i32,
}

/// Keep the smallest available column in each connected group. An active
/// heap by display end and a free heap by column avoid a quadratic scan when
/// thousands of calendars overlap. An invalid day is left unchanged.
pub fn assign(slots: &mut [Slot]) -> bool {
    if slots.len() > MAX_SLOTS
        || slots.iter().any(|s| {
            !(0.0..DAY).contains(&s.start) || !(0.0..=DAY).contains(&s.end) || s.end == 0.0
        })
        || slots.windows(2).any(|pair| pair[1].start < pair[0].start)
    {
        return false;
    }
    // Positive, finite display ends sort in the same order as their bit patterns.
    let mut active = BinaryHeap::<Reverse<(u64, i32)>>::new();
    let mut free = BinaryHeap::<Reverse<i32>>::new();
    let mut group_start = 0;
    let mut columns = 0;
    for index in 0..slots.len() {
        let start = slots[index].start;
        while let Some(&Reverse((end, column))) = active.peek() {
            if f64::from_bits(end) > start {
                break;
            }
            active.pop();
            free.push(Reverse(column));
        }
        if active.is_empty() {
            for slot in &mut slots[group_start..index] {
                slot.columns = columns;
            }
            group_start = index;
            free.clear();
            columns = 0;
        }
        let column = if let Some(Reverse(column)) = free.pop() {
            column
        } else {
            columns += 1;
            columns - 1
        };
        let end = slots[index].end.max(start + MINIMUM).min(DAY);
        slots[index].column = column;
        active.push(Reverse((end.to_bits(), column)));
    }
    for slot in &mut slots[group_start..] {
        slot.columns = columns;
    }
    true
}

/// Return the number of slots assigned or -1 on invalid input.
///
/// # Safety
/// The caller must provide an aligned, writable array of `length` initialized
/// slots, exclusively borrowed until this call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn daymark_layout_v1(slots: *mut Slot, length: i32) -> i32 {
    if slots.is_null() || !slots.is_aligned() || !(1..=MAX_SLOTS as i32).contains(&length) {
        return -1;
    }
    // SAFETY: the caller owns this bounded buffer and retains it for the call.
    let slots = unsafe { std::slice::from_raw_parts_mut(slots, length as usize) };
    if assign(slots) { length } else { -1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(start: f64, end: f64) -> Slot {
        Slot {
            start,
            end,
            ..Slot::default()
        }
    }

    #[test]
    fn first_free_column_and_minimum_display_time() {
        let mut items = [
            slot(0.0, 60.0),
            slot(5.0, 15.0),
            slot(10.0, 75.0),
            slot(25.0, 30.0),
            slot(60.0, 90.0),
            slot(90.0, 45.0),
            slot(109.5, 120.0),
            slot(1439.0, 1440.0),
        ];
        assert!(assign(&mut items));
        assert_eq!(items.map(|s| s.column), [0, 1, 2, 1, 0, 0, 1, 0]);
        assert_eq!(items.map(|s| s.columns), [3, 3, 3, 3, 3, 2, 2, 1]);
        assert_eq!(items[1].end, 15.0);
    }

    #[test]
    fn invalid_or_unsorted_input_is_rejected_before_writing() {
        for bad in [
            slot(-1.0, 5.0),
            slot(1440.0, 1440.0),
            slot(1.0, 0.0),
            slot(1.0, 1440.1),
            slot(2.0, f64::INFINITY),
            slot(f64::NAN, 15.0),
            slot(0.0, 10.0),
        ] {
            let mut data = [slot(1.0, 10.0), bad];
            assert!(!assign(&mut data));
            assert_eq!(data[0], slot(1.0, 10.0));
        }
    }

    #[test]
    fn ffi_is_bounded_to_the_supplied_day() {
        let mut items = [slot(2.0, 3.0); 3];
        // SAFETY: invalid lengths and null are rejected before a borrow.
        unsafe {
            assert_eq!(daymark_layout_v1(std::ptr::null_mut(), 1), -1);
            assert_eq!(daymark_layout_v1(items.as_mut_ptr(), 0), -1);
            assert_eq!(daymark_layout_v1(items.as_mut_ptr(), 100_001), -1);
            assert_eq!(daymark_layout_v1(items.as_mut_ptr(), 2), 2);
        }
        assert_eq!(items.map(|s| s.columns), [2, 2, 0]);
    }

    #[test]
    fn dense_day_fits_the_document_limit() {
        let mut items = vec![slot(9.0, 25.0); MAX_SLOTS];
        assert!(assign(&mut items));
        for (index, item) in items.iter().enumerate() {
            assert_eq!(item.column as usize, index);
            assert_eq!(item.columns as usize, MAX_SLOTS);
        }
    }
}
