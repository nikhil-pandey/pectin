/* Scanout damage. device.m supplies os_unfair_lock, test_damage.c a pthread mutex. */
#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define RV_SD_MAX_RECTS 96

/* Rust owns every transition. Native storage is zero-initialized and borrowed only under gRvSdLock. */
typedef struct {
    uint32_t id, width, height, seed;
    bool valid;
    uint64_t last_use;
    uint32_t rows[34];
} PectinDamageSurface;

typedef struct {
    PectinDamageSurface surfaces[12];
    uint64_t sequence;
} PectinDamage;

_Static_assert(sizeof(PectinDamageSurface) == 168 && _Alignof(PectinDamageSurface) == 8 &&
               offsetof(PectinDamageSurface, id) == 0 && offsetof(PectinDamageSurface, width) == 4 &&
               offsetof(PectinDamageSurface, height) == 8 && offsetof(PectinDamageSurface, seed) == 12 &&
               offsetof(PectinDamageSurface, valid) == 16 && offsetof(PectinDamageSurface, last_use) == 24 &&
               offsetof(PectinDamageSurface, rows) == 32, "damage record layout");
_Static_assert(sizeof(PectinDamage) == 2024 && _Alignof(PectinDamage) == 8 &&
               offsetof(PectinDamage, surfaces) == 0 && offsetof(PectinDamage, sequence) == 2016,
               "damage table layout");
_Static_assert(sizeof(int[4]) == 16 && _Alignof(int[4]) == 4, "damage rectangle layout");

bool pectin_damage_trackable(uint32_t id, uint32_t width, uint32_t height);
void pectin_damage_break(PectinDamage *, uint32_t id);
#ifdef PECTIN_RUST_COMPOSITOR_DAMAGE /* Standalone damage fixture. */
void pectin_damage_region(PectinDamage *, uint32_t id, uint32_t width, uint32_t height,
                          uint32_t x0, uint32_t y0, uint32_t x1, uint32_t y1);
#endif
void pectin_damage_draw(PectinDamage *, uint32_t id, uint32_t width, uint32_t height, const float *xy,
                        uint32_t stride, const uint8_t *valid, size_t count, bool strip,
                        int x0, int y0, int x1, int y1);
int pectin_damage_take(PectinDamage *, uint32_t id, uint32_t width, uint32_t height,
                       uint32_t seed, bool fresh, int rects[RV_SD_MAX_RECTS][4]);

static PectinDamage gRvSd;
static os_unfair_lock gRvSdLock = OS_UNFAIR_LOCK_INIT;

static void rv_sd_break(uint32_t id) {
    os_unfair_lock_lock(&gRvSdLock);
    pectin_damage_break(&gRvSd, id);
    os_unfair_lock_unlock(&gRvSdLock);
}

#ifdef PECTIN_RUST_COMPOSITOR_DAMAGE
static void rv_sd_region(uint32_t id, uint32_t width, uint32_t height,
                         uint32_t x0, uint32_t y0, uint32_t x1, uint32_t y1) {
    os_unfair_lock_lock(&gRvSdLock);
    pectin_damage_region(&gRvSd, id, width, height, x0, y0, x1, y1);
    os_unfair_lock_unlock(&gRvSdLock);
}
#endif

static void rv_sd_draw(uint32_t id, uint32_t width, uint32_t height, const float *xy, unsigned stride,
                       const uint8_t *valid, unsigned long count, int strip, int x0, int y0, int x1, int y1) {
    os_unfair_lock_lock(&gRvSdLock);
    pectin_damage_draw(&gRvSd, id, width, height, xy, stride, valid, count, strip, x0, y0, x1, y1);
    os_unfair_lock_unlock(&gRvSdLock);
}

static int rv_sd_take(uint32_t id, uint32_t width, uint32_t height, uint32_t seed, int fresh, int rects[][4]) {
    if (!pectin_damage_trackable(id, width, height)) return -1;
    os_unfair_lock_lock(&gRvSdLock);
    int count = pectin_damage_take(&gRvSd, id, width, height, seed, fresh, rects);
    os_unfair_lock_unlock(&gRvSdLock);
    return count;
}
