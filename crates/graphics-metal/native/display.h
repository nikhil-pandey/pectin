#pragma once

// Included by graphics/metal/renderer/display.h after its native display records.
// IOKit writes only the requested words and completes before the callback returns.
typedef struct {
    uint32_t connection, index;
    bool (*query)(uint32_t, uint32_t, bool gpu, uint64_t (*)[6]);
    uint8_t *(*map)(uint32_t, uint32_t, bool back, uint64_t *size);
} PectinDisplaySource;

typedef struct {
    PectinDisplayMode mode;
    uint8_t *cpu;
    uint32_t handle, address;
    PectinDisplayChange change;
} PectinDisplayUpdate;

typedef struct {
    uint32_t x, y, width, height;
} PectinDisplayRect;

_Static_assert(sizeof(mach_port_t) == 4 && sizeof(PectinDisplayChange) == 4, "Display connection and change");
_Static_assert(sizeof(PectinDisplayMode) == 32 && _Alignof(PectinDisplayMode) == 8 &&
               offsetof(PectinDisplayMode, generation) == 0 && offsetof(PectinDisplayMode, width) == 8 &&
               offsetof(PectinDisplayMode, height) == 12 && offsetof(PectinDisplayMode, pitch) == 16 &&
               offsetof(PectinDisplayMode, size) == 20 && offsetof(PectinDisplayMode, white) == 24,
               "Display mode");
_Static_assert(sizeof(PectinDisplaySource) == 24 && _Alignof(PectinDisplaySource) == 8 &&
               offsetof(PectinDisplaySource, connection) == 0 && offsetof(PectinDisplaySource, index) == 4 &&
               offsetof(PectinDisplaySource, query) == 8 && offsetof(PectinDisplaySource, map) == 16,
               "Display callbacks");
_Static_assert(sizeof(PectinDisplayUpdate) == 56 && _Alignof(PectinDisplayUpdate) == 8 &&
               offsetof(PectinDisplayUpdate, mode) == 0 && offsetof(PectinDisplayUpdate, cpu) == 32 &&
               offsetof(PectinDisplayUpdate, handle) == 40 && offsetof(PectinDisplayUpdate, address) == 44 &&
               offsetof(PectinDisplayUpdate, change) == 48, "Display update");
_Static_assert(sizeof(PectinDisplayRect) == 16 && _Alignof(PectinDisplayRect) == 4 &&
               offsetof(PectinDisplayRect, x) == 0 && offsetof(PectinDisplayRect, y) == 4 &&
               offsetof(PectinDisplayRect, width) == 8 && offsetof(PectinDisplayRect, height) == 12,
               "Display rectangle");

bool pectin_metal_display_same(PectinDisplayMode, PectinDisplayMode);
uint8_t *pectin_metal_display_back(PectinDisplaySource, PectinDisplayMode, bool frontMapped, bool backMapped);
PectinDisplayUpdate pectin_metal_display_refresh(PectinDisplaySource, PectinDisplayMode, bool frontMapped);
PectinDisplayRect pectin_metal_display_fit(size_t w, size_t h, uint32_t width, uint32_t height);

static inline bool pectin_display_query(uint32_t connection, uint32_t index, bool gpu, uint64_t (*words)[6]) {
    const uint64_t which = index;
    const uint32_t method = gpu ? PECTIN_FRAMEBUFFER_VA : PECTIN_FRAMEBUFFER_INFO;
    const uint32_t expectedCount = gpu ? 3 : 6;
    uint32_t count = expectedCount;
    return IOConnectCallScalarMethod(connection, method, &which, 1, *words, &count) == KERN_SUCCESS &&
           count == expectedCount;
}

static inline uint8_t *pectin_display_map(uint32_t connection, uint32_t index, bool back, uint64_t *size) {
    mach_vm_address_t address = 0;
    mach_vm_size_t length = 0;
    if (IOConnectMapMemory64(connection, PECTIN_FB_PRIMARY + 2 * index + back,
                             mach_task_self(), &address, &length, kIOMapAnywhere) != KERN_SUCCESS) return NULL;
    *size = length;
    return (uint8_t *)(uintptr_t)address;
}

static inline PectinDisplaySource pectin_display_source(mach_port_t connection, unsigned index) {
    return (PectinDisplaySource){connection, index, pectin_display_query, pectin_display_map};
}

static inline bool pectin_same_mode(PectinDisplayMode a, PectinDisplayMode b) {
    return pectin_metal_display_same(a, b);
}

static inline void pectin_display_back(PectinDisplay *display, mach_port_t connection) {
    const PectinDisplaySource source = pectin_display_source(connection, display->index);
    uint8_t *back = pectin_metal_display_back(source, display->mode, display->cpu[0] != NULL, display->cpu[1] != NULL);
    if (back) display->cpu[1] = back;
}

static inline PectinDisplayChange pectin_refresh_display(PectinDisplay *display, mach_port_t connection) {
    const PectinDisplaySource source = pectin_display_source(connection, display->index);
    const PectinDisplayUpdate update = pectin_metal_display_refresh(source, display->mode, display->cpu[0] != NULL);
    if (update.change == PectinDisplayCurrent) {
        display->mode.white = update.mode.white;
    } else if (update.change == PectinDisplayReplaced) {
        display->cpu[0] = update.cpu;
        display->cpu[1] = NULL;
        display->mode = update.mode;
        display->flipState = 0;
        display->handle = update.handle;
        display->gpuVa = update.address;
    }
    return update.change;
}

// Metal and render-pass stores share the compositor's process-lifetime damage table.
// Enter without its lock. A negative take requests conversion of the whole surface.
#define RV_SD_MAX_RECTS 96
_Static_assert(sizeof(int[4]) == 16 && _Alignof(int[4]) == 4, "damage rectangle layout");
extern const struct mfrp_damage pectin_output_damage;
void rv_sd_break(uint32_t id);
void rv_sd_draw(uint32_t id, uint32_t width, uint32_t height, const float *xy, unsigned stride,
                const uint8_t *valid, unsigned long count, int strip, int x0, int y0, int x1, int y1);
int rv_sd_take(uint32_t id, uint32_t width, uint32_t height, uint32_t seed, int fresh,
               int rects[RV_SD_MAX_RECTS][4]);
