#pragma once
#include "../../../graphics/metal/renderer/context.h"

typedef struct {
    uint64_t generation;
    uint32_t width, height, pitch, size;
    uint32_t white;  // nits of the desktop's white in HDR10, 0 in SDR
} PectinDisplayMode;

typedef struct {
    unsigned index;  // 0 or 1
    PectinDisplayMode mode;
    uint8_t *cpu[2];
    uint32_t handle, gpuVa;
    int flipState;  // 0 before negotiation, 1 while flipping, -1 for a single buffer
    double nextCheck;
} PectinDisplay;

typedef enum { PectinDisplayRetry, PectinDisplayCurrent, PectinDisplayReplaced } PectinDisplayChange;

typedef struct {
    uint32_t x, y, width, height;
} PectinDisplayRect;

_Static_assert(sizeof(mach_port_t) == 4 && sizeof(PectinDisplayChange) == 4, "Display connection and change");
_Static_assert(sizeof(PectinDisplayMode) == 32 && _Alignof(PectinDisplayMode) == 8 &&
               offsetof(PectinDisplayMode, generation) == 0 && offsetof(PectinDisplayMode, width) == 8 &&
               offsetof(PectinDisplayMode, height) == 12 && offsetof(PectinDisplayMode, pitch) == 16 &&
               offsetof(PectinDisplayMode, size) == 20 && offsetof(PectinDisplayMode, white) == 24,
               "Display mode");
_Static_assert(sizeof(PectinDisplay) == 80 && _Alignof(PectinDisplay) == 8 &&
               offsetof(PectinDisplay, index) == 0 && offsetof(PectinDisplay, mode) == 8 &&
               offsetof(PectinDisplay, cpu) == 40 && offsetof(PectinDisplay, handle) == 56 &&
               offsetof(PectinDisplay, gpuVa) == 60 && offsetof(PectinDisplay, flipState) == 64 &&
               offsetof(PectinDisplay, nextCheck) == 72, "Display record");
_Static_assert(PectinDisplayRetry == 0 && PectinDisplayCurrent == 1 && PectinDisplayReplaced == 2,
               "Display change");
_Static_assert(PECTIN_FRAMEBUFFER_INFO == 9 && PECTIN_FRAMEBUFFER_VA == 10 &&
               PECTIN_FB_PRIMARY == 0xfb00 && PECTIN_FB_BACK == PECTIN_FB_PRIMARY + 1 &&
               PECTIN_FB_SECOND == PECTIN_FB_PRIMARY + 2 && PECTIN_FB_SECOND_BACK == PECTIN_FB_PRIMARY + 3,
               "Display memory types");
_Static_assert(sizeof(mach_vm_address_t) == 8 && sizeof(mach_vm_size_t) == 8 &&
               sizeof(kern_return_t) == 4 && kIOMapAnywhere == 1, "Display mapping ABI");
_Static_assert(_Generic(&IOConnectCallScalarMethod,
               kern_return_t (*)(mach_port_t, uint32_t, const uint64_t *, uint32_t, uint64_t *, uint32_t *): 1,
               default: 0), "Framebuffer query ABI");
_Static_assert(_Generic(&IOConnectMapMemory64,
               kern_return_t (*)(mach_port_t, uint32_t, mach_port_t, mach_vm_address_t *, mach_vm_size_t *, uint32_t): 1,
               default: 0), "Framebuffer map ABI");
_Static_assert(sizeof(PectinDisplayRect) == 16 && _Alignof(PectinDisplayRect) == 4 &&
               offsetof(PectinDisplayRect, x) == 0 && offsetof(PectinDisplayRect, y) == 4 &&
               offsetof(PectinDisplayRect, width) == 8 && offsetof(PectinDisplayRect, height) == 12,
               "Display rectangle");

bool pectin_same_mode(PectinDisplayMode, PectinDisplayMode);
void pectin_display_back(PectinDisplay *, mach_port_t connection);
PectinDisplayChange pectin_refresh_display(PectinDisplay *, mach_port_t connection);
PectinDisplayRect pectin_metal_display_fit(size_t w, size_t h, uint32_t width, uint32_t height);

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
