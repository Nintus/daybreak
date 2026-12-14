#include "daymark_engine.h"
#include <assert.h>

_Static_assert(sizeof(DaymarkRequestV1) == 32, "Unexpected recurrence layout");
_Static_assert(sizeof(DaymarkSlotV1) == 24, "Unexpected slot layout");

int main(void) {
    DaymarkRequestV1 request = {2, 2, 42, 1, 2, 42, 0, 4};
    int32_t days[3] = {-1, -1, -1};
    assert(daymark_candidates_v1(request, days, 2) == 2);
    assert(days[0] == 2 && days[1] == 4 && days[2] == -1);
    request.first = days[1] + 1;
    assert(daymark_candidates_v1(request, days, 3) == 2);
    assert(days[0] == 14 && days[1] == 16 && days[2] == -1);
    DaymarkSlotV1 slots[] = {{0, 5, 0, 0}, {15, 35, 0, 0}, {35, 40, 0, 0}};
    assert(daymark_layout_v1(slots, 3) == 3);
    assert(slots[0].column == 0 && slots[0].columns == 2 && slots[0].end == 5);
    assert(slots[1].column == 1 && slots[1].columns == 2);
    assert(slots[2].column == 0 && slots[2].columns == 1);
    return 0;
}
