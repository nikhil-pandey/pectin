#pragma once
#include "context.h"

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

#include "../../../crates/graphics-metal/native/display.h"
