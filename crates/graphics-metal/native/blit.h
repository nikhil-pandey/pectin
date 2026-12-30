#pragma once

// Included by device.m after transfer.h and the PectinTfuJob declaration.
#include "sampling.h"

// Only the mip arrays are borrowed, for the duration of the call.
typedef struct {
    PectinMipStorage storage;
    size_t capacity, base_offset, pixel_bytes, images;
    PectinBlock block;
    bool volume;
} PectinMetalHostTexture;

typedef struct {
    PectinTransfer plan;
    PectinBox region;
} PectinMetalHostTransfer;

typedef struct {
    size_t x, y, bytes, rows, pixel_bytes;
} PectinMetalBlitRows;

typedef struct {
    size_t offset, length, pitch;
    bool valid;
} PectinMetalBlitMemory;

typedef struct {
    uint32_t handle, address;
    size_t offset, pitch;
} PectinMetalGpuMemory;

typedef struct {
    size_t offset, length;
} PectinMetalByteRange;

typedef struct {
    size_t offset, words;
    uint32_t parameters[4];
    PectinMetalByteRange next;
} PectinMetalFill;

typedef struct {
    size_t destination, destination_pitch, source, source_pitch, bytes, rows;
} PectinMetalCopyRows;

typedef struct {
    size_t destination, source;
    uint32_t parameters[8];
    size_t next_row, next_column;
} PectinMetalCopyChunk;

_Static_assert(sizeof(PectinMetalHostTexture) == 96 && _Alignof(PectinMetalHostTexture) == 8 &&
               offsetof(PectinMetalHostTexture, storage) == 0 && offsetof(PectinMetalHostTexture, capacity) == 56 &&
               offsetof(PectinMetalHostTexture, base_offset) == 64 && offsetof(PectinMetalHostTexture, pixel_bytes) == 72 &&
               offsetof(PectinMetalHostTexture, images) == 80 && offsetof(PectinMetalHostTexture, block) == 88 &&
               offsetof(PectinMetalHostTexture, volume) == 90, "Metal host texture");
_Static_assert(sizeof(PectinMetalHostTransfer) == 112 && _Alignof(PectinMetalHostTransfer) == 8 &&
               offsetof(PectinMetalHostTransfer, plan) == 0 && offsetof(PectinMetalHostTransfer, region) == 64,
               "Metal host transfer");
_Static_assert(sizeof(PectinMetalBlitRows) == 40 && _Alignof(PectinMetalBlitRows) == 8 &&
               offsetof(PectinMetalBlitRows, x) == 0 && offsetof(PectinMetalBlitRows, y) == 8 &&
               offsetof(PectinMetalBlitRows, bytes) == 16 && offsetof(PectinMetalBlitRows, rows) == 24 &&
               offsetof(PectinMetalBlitRows, pixel_bytes) == 32, "Metal blit rows");
_Static_assert(sizeof(PectinMetalBlitMemory) == 32 && _Alignof(PectinMetalBlitMemory) == 8 &&
               offsetof(PectinMetalBlitMemory, offset) == 0 && offsetof(PectinMetalBlitMemory, length) == 8 &&
               offsetof(PectinMetalBlitMemory, pitch) == 16 && offsetof(PectinMetalBlitMemory, valid) == 24,
               "Metal blit memory");
_Static_assert(sizeof(PectinMetalGpuMemory) == 24 && _Alignof(PectinMetalGpuMemory) == 8 &&
               offsetof(PectinMetalGpuMemory, handle) == 0 && offsetof(PectinMetalGpuMemory, address) == 4 &&
               offsetof(PectinMetalGpuMemory, offset) == 8 && offsetof(PectinMetalGpuMemory, pitch) == 16,
               "Metal GPU memory");
_Static_assert(sizeof(PectinTfuJob) == 48 && _Alignof(PectinTfuJob) == 4 &&
               offsetof(PectinTfuJob, icfg) == 0 && offsetof(PectinTfuJob, iia) == 4 &&
               offsetof(PectinTfuJob, iis) == 8 && offsetof(PectinTfuJob, ica) == 12 &&
               offsetof(PectinTfuJob, iua) == 16 && offsetof(PectinTfuJob, ioa) == 20 &&
               offsetof(PectinTfuJob, ios) == 24 && offsetof(PectinTfuJob, ioc) == 28 &&
               offsetof(PectinTfuJob, coef) == 32, "Metal TFU request");
_Static_assert(sizeof(PectinMetalByteRange) == 16 && _Alignof(PectinMetalByteRange) == 8 &&
               offsetof(PectinMetalByteRange, offset) == 0 && offsetof(PectinMetalByteRange, length) == 8,
               "Metal byte range");
_Static_assert(sizeof(PectinMetalFill) == 48 && _Alignof(PectinMetalFill) == 8 &&
               offsetof(PectinMetalFill, offset) == 0 && offsetof(PectinMetalFill, words) == 8 &&
               offsetof(PectinMetalFill, parameters) == 16 && offsetof(PectinMetalFill, next) == 32,
               "Metal fill dispatch");
_Static_assert(sizeof(PectinMetalCopyRows) == 48 && _Alignof(PectinMetalCopyRows) == 8 &&
               offsetof(PectinMetalCopyRows, destination) == 0 && offsetof(PectinMetalCopyRows, destination_pitch) == 8 &&
               offsetof(PectinMetalCopyRows, source) == 16 && offsetof(PectinMetalCopyRows, source_pitch) == 24 &&
               offsetof(PectinMetalCopyRows, bytes) == 32 && offsetof(PectinMetalCopyRows, rows) == 40,
               "Metal copy rows");
_Static_assert(sizeof(PectinMetalCopyChunk) == 64 && _Alignof(PectinMetalCopyChunk) == 8 &&
               offsetof(PectinMetalCopyChunk, destination) == 0 && offsetof(PectinMetalCopyChunk, source) == 8 &&
               offsetof(PectinMetalCopyChunk, parameters) == 16 && offsetof(PectinMetalCopyChunk, next_row) == 48 &&
               offsetof(PectinMetalCopyChunk, next_column) == 56, "Metal copy dispatch");

PectinMetalHostTransfer pectin_metal_host_transfer(PectinMetalHostTexture, size_t, size_t, PectinBox, PectinStrides);
PectinMetalBlitMemory pectin_metal_blit_memory(PectinMipStorage, size_t, PectinMetalBlitRows, PectinBlock);
PectinTfuJob pectin_metal_buffer_tfu(PectinMetalGpuMemory, PectinMetalGpuMemory, size_t);
PectinTfuJob pectin_metal_texture_tfu(PectinMetalGpuMemory, PectinMetalGpuMemory, size_t, size_t);
PectinTfuJob pectin_metal_scanout_tfu(uint32_t, uint32_t, size_t, size_t, uint32_t, uint32_t);
bool pectin_metal_buffer_range(PectinMetalByteRange, size_t);
PectinMetalFill pectin_metal_fill_chunk(PectinMetalByteRange, uint8_t);
PectinMetalCopyChunk pectin_metal_copy_chunk(PectinMetalCopyRows, size_t, size_t);
