use super::*;

const BASE: Request = Request {
    seed: 0,
    first: 0,
    last: MAX_DAY,
    frequency: DAILY,
    interval: 1,
    weekdays: 0,
    pattern: DAY_OF_MONTH,
    count: 0,
};

#[test]
fn invalid_requests_do_not_write() {
    let mut page = [-1; 3];
    for request in [
        Request { seed: -1, ..BASE },
        Request {
            first: 3,
            last: 2,
            ..BASE
        },
        Request {
            last: MAX_DAY + 1,
            ..BASE
        },
        Request {
            interval: 0,
            ..BASE
        },
        Request {
            frequency: 4,
            ..BASE
        },
        Request {
            frequency: WEEKLY,
            weekdays: 1,
            ..BASE
        },
        Request {
            frequency: MONTHLY,
            pattern: LAST_WEEKDAY,
            ..BASE
        },
        Request {
            count: 10_001,
            ..BASE
        },
    ] {
        assert_eq!(request.expand(&mut page), None);
    }
    assert_eq!(page, [-1; 3]);
    assert_eq!(BASE.expand(&mut []), None);
}

#[test]
fn ffi_respects_the_buffer_boundary() {
    let mut page = [-1; 4];
    // SAFETY: negative capacity and null are rejected before constructing a slice.
    unsafe {
        assert_eq!(daymark_candidates_v1(BASE, std::ptr::null_mut(), 1), -1);
        assert_eq!(daymark_candidates_v1(BASE, page.as_mut_ptr(), -1), -1);
        assert_eq!(daymark_candidates_v1(BASE, page.as_mut_ptr(), 3), 3);
    }
    assert_eq!(page, [0, 1, 2, -1]);
}

#[test]
fn counted_partial_weeks_resume_without_resetting() {
    let mut request = Request {
        frequency: WEEKLY,
        seed: 2,
        weekdays: 0b0101010, // Monday, Wednesday, Friday
        interval: 2,
        count: 5,
        ..BASE
    };
    let mut page = [0; 2];
    assert_eq!(request.expand(&mut page), Some(2));
    assert_eq!(page, [2, 4]);
    request.first = 5;
    assert_eq!(request.expand(&mut page), Some(2));
    assert_eq!(page, [14, 16]);
    request.first = 17;
    assert_eq!(request.expand(&mut page), Some(1));
    assert_eq!(page[0], 18);
    request.first = 19;
    assert_eq!(request.expand(&mut page), Some(0));
}

#[test]
fn short_months_and_non_leap_centuries_are_skipped() {
    let request = Request {
        frequency: MONTHLY,
        seed: 30,
        count: 3,
        ..BASE
    };
    let mut page = [0; 3];
    assert_eq!(request.expand(&mut page), Some(3));
    assert_eq!(page, [30, 89, 150]);
    let leap_day = |year| month_start((year - 1) * 12 + 1) + 28;
    let request = Request {
        frequency: YEARLY,
        seed: leap_day(2096),
        count: 2,
        ..BASE
    };
    assert_eq!(request.expand(&mut page), Some(2));
    assert_eq!(page[..2], [leap_day(2096), leap_day(2104)]);
}

#[test]
fn final_representable_day_is_inclusive() {
    for frequency in [DAILY, WEEKLY, MONTHLY, YEARLY] {
        let request = Request {
            seed: MAX_DAY,
            frequency,
            interval: 999,
            ..BASE
        };
        let mut page = [-1; 2];
        assert_eq!(request.expand(&mut page), Some(1));
        assert_eq!(page, [MAX_DAY, -1]);
    }
}
