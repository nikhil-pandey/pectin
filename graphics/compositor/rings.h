/* Private draw stream and texture upload plans. */
#ifndef PECTIN_RINGS_H
#define PECTIN_RINGS_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

struct pectin_usage { uint32_t vertex, params, small, large; };
struct pectin_streams { bool vertex_compact, params_compact; uint32_t param_offset; };
struct pectin_reservation { uint32_t small, large, total; };

_Static_assert(sizeof(struct pectin_usage) == 16 && _Alignof(struct pectin_usage) == 4, "usage");
_Static_assert(offsetof(struct pectin_usage, vertex) == 0, "usage.vertex");
_Static_assert(offsetof(struct pectin_usage, params) == 4, "usage.params");
_Static_assert(offsetof(struct pectin_usage, small) == 8, "usage.small");
_Static_assert(offsetof(struct pectin_usage, large) == 12, "usage.large");
_Static_assert(sizeof(struct pectin_streams) == 8 && _Alignof(struct pectin_streams) == 4, "streams");
_Static_assert(offsetof(struct pectin_streams, vertex_compact) == 0, "streams.vertex_compact");
_Static_assert(offsetof(struct pectin_streams, params_compact) == 1, "streams.params_compact");
_Static_assert(offsetof(struct pectin_streams, param_offset) == 4, "streams.param_offset");
_Static_assert(sizeof(struct pectin_reservation) == 12 && _Alignof(struct pectin_reservation) == 4, "reservation");
_Static_assert(offsetof(struct pectin_reservation, small) == 0, "reservation.small");
_Static_assert(offsetof(struct pectin_reservation, large) == 4, "reservation.large");
_Static_assert(offsetof(struct pectin_reservation, total) == 8, "reservation.total");

#ifdef PECTIN_COMPOSITOR_COMPARISON
struct pectin_streams pectin_draw_streams(struct pectin_usage, uint32_t vertices, uint32_t params);
struct pectin_reservation pectin_reserve(struct pectin_reservation, uint32_t bytes, bool hit);
bool pectin_ring_fits(struct pectin_reservation);
bool pectin_rings_full(struct pectin_usage, struct pectin_reservation, uint32_t vertices, uint32_t params, uint32_t foreign);
#endif
#endif
