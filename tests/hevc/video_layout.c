// Match the native layouts asserted in hevc-videotoolbox's two adapters.
#include "../../media/hevc/src/kept.h"
#include "../../media/hevc/src/sand.h"

#define LAYOUT(type, bytes) _Static_assert(sizeof(struct type) == bytes && _Alignof(struct type) == 8, #type)
#define FIELD(type, name, offset) _Static_assert(offsetof(struct type, name) == offset, #type "." #name)

_Static_assert(KEPT_SETS == 48 && KEPT_LIMIT == 48u << 20, "replay limits");
_Static_assert(KEPT_NONE == 0 && KEPT_TRAIL == 1 && KEPT_RADL == 2 && KEPT_RASL == 3 &&
               KEPT_CRA == 4 && KEPT_START == 5, "picture kinds");
_Static_assert(sizeof(atomic_uint) == 4 && _Alignof(atomic_uint) == 4, "atomic reference count");

LAYOUT(kept_sets, 880);
FIELD(kept_sets, refs, 0);
FIELD(kept_sets, count, 4);
FIELD(kept_sets, layers, 8);
FIELD(kept_sets, key, 12);
FIELD(kept_sets, nal, 112);
FIELD(kept_sets, size, 496);
FIELD(kept_sets, data, 880);

LAYOUT(kept, 120);
FIELD(kept, refs, 0);
FIELD(kept, next, 8);
FIELD(kept, number, 16);
FIELD(kept, kind, 24);
FIELD(kept, broken, 28);
FIELD(kept, reset, 29);
FIELD(kept, disposable, 30);
FIELD(kept, temporal, 32);
FIELD(kept, joins, 36);
FIELD(kept, length, 40);
FIELD(kept, sets, 48);
FIELD(kept, width, 56);
FIELD(kept, height, 60);
FIELD(kept, depth, 64);
FIELD(kept, full_range, 68);
FIELD(kept, left, 72);
FIELD(kept, top, 76);
FIELD(kept, given, 80);
FIELD(kept, done, 88);
FIELD(kept, status, 92);
FIELD(kept, image, 96);
FIELD(kept, later, 104);
FIELD(kept, size, 112);
FIELD(kept, data, 120);

LAYOUT(kept_list, 40);
FIELD(kept_list, first, 0);
FIELD(kept_list, last, 8);
FIELD(kept_list, cra, 16);
FIELD(kept_list, bytes, 24);
FIELD(kept_list, lost, 32);

LAYOUT(sand_picture, 48);
FIELD(sand_picture, base, 0);
FIELD(sand_picture, bytes, 8);
FIELD(sand_picture, pitch, 16);
FIELD(sand_picture, chroma, 20);
FIELD(sand_picture, depth, 24);
FIELD(sand_picture, x, 28);
FIELD(sand_picture, y, 32);
FIELD(sand_picture, width, 36);
FIELD(sand_picture, height, 40);

LAYOUT(sand_planes, 32);
FIELD(sand_planes, plane, 0);
FIELD(sand_planes, stride, 16);
