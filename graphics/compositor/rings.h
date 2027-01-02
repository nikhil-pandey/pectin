/* Private draw stream and texture upload plans. */
#ifndef PECTIN_RINGS_H
#define PECTIN_RINGS_H
#include <stddef.h>
#include <stdint.h>

struct pectin_usage { uint32_t vertex, params, small, large; };
struct pectin_reservation { uint32_t small, large, total; };

_Static_assert(sizeof(struct pectin_usage) == 16 && _Alignof(struct pectin_usage) == 4, "usage");
_Static_assert(offsetof(struct pectin_usage, vertex) == 0, "usage.vertex");
_Static_assert(offsetof(struct pectin_usage, params) == 4, "usage.params");
_Static_assert(offsetof(struct pectin_usage, small) == 8, "usage.small");
_Static_assert(offsetof(struct pectin_usage, large) == 12, "usage.large");
_Static_assert(sizeof(struct pectin_reservation) == 12 && _Alignof(struct pectin_reservation) == 4, "reservation");
_Static_assert(offsetof(struct pectin_reservation, small) == 0, "reservation.small");
_Static_assert(offsetof(struct pectin_reservation, large) == 4, "reservation.large");
_Static_assert(offsetof(struct pectin_reservation, total) == 8, "reservation.total");
#endif
