#pragma once

// Included by renderer/compute.h with the resident programs and Mesa CSD fields.
typedef struct {
    uint32_t base, groups;
    uint16_t offset;
    uint8_t threads, single_segment;
    bool saxpy;
} PectinFixedDispatch;

typedef struct {
    PectinCsdJob job;
    uint32_t inputs;
} PectinFixedCompute;

_Static_assert(V3D_CSD_CFG012_WG_COUNT_SHIFT == 16 && V3D_CSD_CFG3_OVERLAP_WITH_PREV == (1u << 26) &&
               V3D_CSD_CFG3_MAX_SG_ID_SHIFT == 20 && V3D_CSD_CFG3_BATCHES_PER_SG_M1_SHIFT == 12 &&
               V3D_CSD_CFG3_WGS_PER_SG_SHIFT == 8 && V3D_CSD_CFG3_WG_SIZE_SHIFT == 0 &&
               V3D_CSD_CFG5_THREADING == 1 && V3D_CSD_CFG5_SINGLE_SEG == 2, "Fixed dispatch fields");
_Static_assert(sizeof(PectinFixedDispatch) == 16 && _Alignof(PectinFixedDispatch) == 4 &&
               offsetof(PectinFixedDispatch, base) == 0 && offsetof(PectinFixedDispatch, groups) == 4 &&
               offsetof(PectinFixedDispatch, offset) == 8 && offsetof(PectinFixedDispatch, threads) == 10 &&
               offsetof(PectinFixedDispatch, single_segment) == 11 && offsetof(PectinFixedDispatch, saxpy) == 12,
               "Fixed compute shader");
_Static_assert(sizeof(PectinFixedCompute) == 36 && _Alignof(PectinFixedCompute) == 4 &&
               offsetof(PectinFixedCompute, job) == 0 && offsetof(PectinFixedCompute, inputs) == 32 &&
               offsetof(PectinCsdJob, cfg) == 0 && offsetof(PectinCsdJob, cfg7) == 28, "Fixed compute job");

// Lend the same indirect mapping and generated table as the fixed draw path.
// Compute uses a private copy of the cursor for the synchronous submission.
PectinFixedCompute pectin_metal_fixed_compute(PectinFixedStream, PectinFixedBindings,
                                             PectinFixedRange, PectinFixedDispatch);
