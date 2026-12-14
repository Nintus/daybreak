#ifndef DAYMARK_ENGINE_H
#define DAYMARK_ENGINE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Both functions run synchronously. Buffers must be initialized, writable,
 * naturally aligned and exclusively owned for the call. Nothing is retained.
 * -1 means invalid input. Use the platform C ABI and default structure packing.
 */
typedef struct {
    int32_t seed;       /* Day 0 = Gregorian 0001-01-01. Maximum = 3652058. */
    int32_t first;      /* Inclusive. */
    int32_t last;       /* Inclusive, already clipped to the series end date. */
    int32_t frequency;  /* 0 daily, 1 weekly, 2 monthly, 3 yearly. */
    int32_t interval;   /* 1..999 */
    int32_t weekdays;   /* Weekly mask, bit 0 = Sunday. 0 uses seed weekday. */
    int32_t pattern;    /* 0 date, 1 ordinal weekday, 2 last weekday. */
    int32_t count;      /* 0 unlimited, otherwise 1..10000 from the seed. */
} DaymarkRequestV1;

/* Returns 0..capacity ascending dates. A full page can be resumed with
 * first = final day + 1 while first <= last. Keep seed and count unchanged.
 * The host must handle clock gaps before consuming a zoned occurrence count.
 */
int32_t daymark_candidates_v1(DaymarkRequestV1 request, int32_t *dates,
                              int32_t capacity /* 1..4096 */);

typedef struct {
    double start;     /* 0 <= start < 1440 wall-clock minutes */
    double end;       /* 0 < end <= 1440, may be earlier across a clock fold */
    int32_t column;   /* Output, zero-based. */
    int32_t columns;  /* Output, width of this overlap group. */
} DaymarkSlotV1;

/* One day sorted by start, then descending end, then stable event ID.
 * Returns length. A 20-minute minimum affects layout only. */
int32_t daymark_layout_v1(DaymarkSlotV1 *slots, int32_t length /* 1..100000 */);

#ifdef __cplusplus
}
#endif

#endif
