// Match the compile-time checks in crates/hevc-decoder/src/pace.rs.
#include "../../media/hevc/src/pace.h"
#include <stddef.h>

_Static_assert(PACE_LEVELS == 8 && PACE_ALL == 7 && PACE_WINDOW == 64, "pacing constants");
_Static_assert(sizeof(struct pace) == 1064, "pace size");
_Static_assert(_Alignof(struct pace) == 8, "pace alignment");
_Static_assert(offsetof(struct pace, seen[0].at) == 0, "picture timestamp");
_Static_assert(offsetof(struct pace, seen[0].level) == 8, "picture level");
_Static_assert(offsetof(struct pace, seen[1]) == 16, "picture stride");
_Static_assert(offsetof(struct pace, count) == 1024, "count");
_Static_assert(offsetof(struct pace, next) == 1028, "next");
_Static_assert(offsetof(struct pace, cost) == 1032, "cost");
_Static_assert(offsetof(struct pace, costs) == 1036, "costs");
_Static_assert(offsetof(struct pace, newest) == 1040, "newest");
_Static_assert(offsetof(struct pace, behind) == 1048, "behind");
_Static_assert(offsetof(struct pace, dropped) == 1056, "dropped");
