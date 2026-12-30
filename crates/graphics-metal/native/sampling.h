#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

struct RvTex;
struct RvVert;

// The retained texture lends both initialized, immutable mip tables.
// Pixel addresses are copied unchanged or offset into the same storage.
typedef struct {
    const uint8_t *base;
    size_t pitch, width, height, levels;
    const size_t (*offsets)[15], (*pitches)[15];
} PectinMipStorage;

typedef struct {
    size_t offset, pitch, width, height;
} PectinMipLevel;

typedef struct {
    uint32_t offset, width, height, pitch, next_offset, next_width, next_height, next_pitch;
    float mix;
    bool valid;
} PectinSurfaceLevels;

typedef struct {
    int32_t normalized, linear;
    uint8_t min_linear, mag_linear, mip;
    bool valid;
    float min_lod, max_lod;
} PectinTextureFilter;

typedef struct {
    PectinMipStorage storage;
    size_t bytes, pixel, bpp;
    const uint8_t *alpha;
    size_t alpha_pitch, alpha_len;
    PectinTextureFilter filter;
} PectinTextureSource;

typedef struct {
    bool bind[2], required[2], filtered, alpha_only, linear;
} PectinWindowSampling;

typedef struct {
    bool has[2], missing;
} PectinWindowSamples;

_Static_assert(sizeof(PectinMipStorage) == 56 && _Alignof(PectinMipStorage) == 8 &&
               offsetof(PectinMipStorage, base) == 0 && offsetof(PectinMipStorage, pitch) == 8 &&
               offsetof(PectinMipStorage, width) == 16 && offsetof(PectinMipStorage, height) == 24 &&
               offsetof(PectinMipStorage, levels) == 32 && offsetof(PectinMipStorage, offsets) == 40 &&
               offsetof(PectinMipStorage, pitches) == 48, "Metal mip storage");
_Static_assert(sizeof(PectinMipLevel) == 32 && _Alignof(PectinMipLevel) == 8 &&
               offsetof(PectinMipLevel, offset) == 0 && offsetof(PectinMipLevel, pitch) == 8 &&
               offsetof(PectinMipLevel, width) == 16 && offsetof(PectinMipLevel, height) == 24,
               "Metal mip level");
_Static_assert(sizeof(PectinSurfaceLevels) == 40 && _Alignof(PectinSurfaceLevels) == 4 &&
               offsetof(PectinSurfaceLevels, offset) == 0 && offsetof(PectinSurfaceLevels, width) == 4 &&
               offsetof(PectinSurfaceLevels, height) == 8 && offsetof(PectinSurfaceLevels, pitch) == 12 &&
               offsetof(PectinSurfaceLevels, next_offset) == 16 && offsetof(PectinSurfaceLevels, next_width) == 20 &&
               offsetof(PectinSurfaceLevels, next_height) == 24 && offsetof(PectinSurfaceLevels, next_pitch) == 28 &&
               offsetof(PectinSurfaceLevels, mix) == 32 && offsetof(PectinSurfaceLevels, valid) == 36,
               "WindowServer mip levels");
_Static_assert(sizeof(PectinTextureFilter) == 20 && _Alignof(PectinTextureFilter) == 4 &&
               offsetof(PectinTextureFilter, normalized) == 0 && offsetof(PectinTextureFilter, linear) == 4 &&
               offsetof(PectinTextureFilter, min_linear) == 8 && offsetof(PectinTextureFilter, mag_linear) == 9 &&
               offsetof(PectinTextureFilter, mip) == 10 && offsetof(PectinTextureFilter, valid) == 11 &&
               offsetof(PectinTextureFilter, min_lod) == 12 && offsetof(PectinTextureFilter, max_lod) == 16,
               "Metal texture filter");
_Static_assert(sizeof(PectinTextureSource) == 128 && _Alignof(PectinTextureSource) == 8 &&
               offsetof(PectinTextureSource, storage) == 0 && offsetof(PectinTextureSource, bytes) == 56 &&
               offsetof(PectinTextureSource, pixel) == 64 && offsetof(PectinTextureSource, bpp) == 72 &&
               offsetof(PectinTextureSource, alpha) == 80 && offsetof(PectinTextureSource, alpha_pitch) == 88 &&
               offsetof(PectinTextureSource, alpha_len) == 96 && offsetof(PectinTextureSource, filter) == 104,
               "WindowServer texture source");
_Static_assert(sizeof(PectinWindowSampling) == 7 && _Alignof(PectinWindowSampling) == 1 &&
               offsetof(PectinWindowSampling, bind) == 0 && offsetof(PectinWindowSampling, required) == 2 &&
               offsetof(PectinWindowSampling, filtered) == 4 && offsetof(PectinWindowSampling, alpha_only) == 5 &&
               offsetof(PectinWindowSampling, linear) == 6, "WindowServer sampling plan");
_Static_assert(sizeof(PectinWindowSamples) == 3 && _Alignof(PectinWindowSamples) == 1 &&
               offsetof(PectinWindowSamples, has) == 0 && offsetof(PectinWindowSamples, missing) == 2,
               "WindowServer sampled textures");

// For nonzero levels the attachment supplies its own mip layout, which
// can differ from that of a decoded texture chosen during mapping.
typedef struct {
    PectinMipStorage storage;
    size_t level, index;
} PectinAttachmentSlice;

_Static_assert(sizeof(PectinAttachmentSlice) == 72 && _Alignof(PectinAttachmentSlice) == 8 &&
               offsetof(PectinAttachmentSlice, storage) == 0 && offsetof(PectinAttachmentSlice, level) == 56 &&
               offsetof(PectinAttachmentSlice, index) == 64, "Metal attachment slice");

// The native mapper sets handle, va and the view offset in a zeroed
// compiler record. Root coherence observations follow surface lookup.
struct mfcs_texture;
typedef struct {
    PectinMipStorage storage;
    size_t parent_offset, pixel, depth, images, alpha_pitch;
    const uint8_t *alpha;
    uint64_t generation;
    uint32_t root_handle, swizzle, surface_id;
    uint8_t kind;
    bool parent, imported, root_owned, root_buffer, root_imported, clean, window_server, compute, mirrored;
    bool shader, shader_allocated;
    size_t shader_format;
    const PectinAttachmentSlice *attachment;
} PectinTextureView;

_Static_assert(sizeof(PectinTextureView) == 152 && _Alignof(PectinTextureView) == 8 &&
               offsetof(PectinTextureView, storage) == 0 && offsetof(PectinTextureView, parent_offset) == 56 &&
               offsetof(PectinTextureView, pixel) == 64 && offsetof(PectinTextureView, depth) == 72 &&
               offsetof(PectinTextureView, images) == 80 && offsetof(PectinTextureView, alpha_pitch) == 88 &&
               offsetof(PectinTextureView, alpha) == 96 && offsetof(PectinTextureView, generation) == 104 &&
               offsetof(PectinTextureView, root_handle) == 112 && offsetof(PectinTextureView, swizzle) == 116 &&
               offsetof(PectinTextureView, surface_id) == 120 && offsetof(PectinTextureView, kind) == 124 &&
               offsetof(PectinTextureView, parent) == 125 && offsetof(PectinTextureView, imported) == 126 &&
               offsetof(PectinTextureView, root_owned) == 127 && offsetof(PectinTextureView, root_buffer) == 128 &&
               offsetof(PectinTextureView, root_imported) == 129 && offsetof(PectinTextureView, clean) == 130 &&
               offsetof(PectinTextureView, window_server) == 131 && offsetof(PectinTextureView, compute) == 132 &&
               offsetof(PectinTextureView, mirrored) == 133 && offsetof(PectinTextureView, shader) == 134 &&
               offsetof(PectinTextureView, shader_allocated) == 135 && offsetof(PectinTextureView, shader_format) == 136 &&
               offsetof(PectinTextureView, attachment) == 144,
               "Metal texture view");

typedef struct {
    size_t pitch, height, capacity, depth, images;
    uint8_t kind, block_height;
    bool contents, imported, parent, backed, connected, allocated;
} PectinMirrorSource;
typedef struct {
    size_t bytes;
    bool host, allocate;
} PectinMirrorPlan;
typedef struct {
    uint32_t handle, va;
    uint64_t generation;
} PectinTextureMirror;

_Static_assert(sizeof(PectinMirrorSource) == 48 && _Alignof(PectinMirrorSource) == 8 &&
               offsetof(PectinMirrorSource, pitch) == 0 && offsetof(PectinMirrorSource, height) == 8 &&
               offsetof(PectinMirrorSource, capacity) == 16 && offsetof(PectinMirrorSource, depth) == 24 &&
               offsetof(PectinMirrorSource, images) == 32 && offsetof(PectinMirrorSource, kind) == 40 &&
               offsetof(PectinMirrorSource, block_height) == 41 && offsetof(PectinMirrorSource, contents) == 42 &&
               offsetof(PectinMirrorSource, imported) == 43 && offsetof(PectinMirrorSource, parent) == 44 &&
               offsetof(PectinMirrorSource, backed) == 45 && offsetof(PectinMirrorSource, connected) == 46 &&
               offsetof(PectinMirrorSource, allocated) == 47, "Metal mirror source");
_Static_assert(sizeof(PectinMirrorPlan) == 16 && _Alignof(PectinMirrorPlan) == 8 &&
               offsetof(PectinMirrorPlan, bytes) == 0 && offsetof(PectinMirrorPlan, host) == 8 &&
               offsetof(PectinMirrorPlan, allocate) == 9, "Metal mirror plan");
_Static_assert(sizeof(PectinTextureMirror) == 16 && _Alignof(PectinTextureMirror) == 8 &&
               offsetof(PectinTextureMirror, handle) == 0 && offsetof(PectinTextureMirror, va) == 4 &&
               offsetof(PectinTextureMirror, generation) == 8, "Metal texture mirror");

// Probe host eligibility before flushing. For uploads, zero bytes rejects the request.
PectinMirrorPlan pectin_metal_mirror_plan(const PectinMirrorSource *, bool upload);
// Lend the exclusive initialized slot and a separate generation for read-only
// sampling. A NULL generation publishes the uploaded mapping alone.
bool pectin_metal_bind_mirror(struct mfcs_texture *, PectinTextureMirror, const uint64_t *current);
// Snapshot the root layout before reserving a generation for the color store.
bool pectin_metal_color_chain(size_t levels, uint8_t kind, bool parent, bool imported, uint32_t handle);
// False means a missing x420 plane for compute or an invalid attachment mip.
bool pectin_metal_bind_texture(const PectinTextureView *, struct mfcs_texture *);
// Failed lookup leaves the level unchanged.
bool pectin_metal_level(PectinMipStorage, size_t, PectinMipLevel *);
PectinSurfaceLevels pectin_metal_surface_levels(PectinMipStorage, uint32_t, size_t, float);

// Pass the returned sampling plan unchanged. Lend each selected source or
// NULL and two separate, exclusive zeroed outputs. Both draw arrays contain
// count live slots. A nonzero validity byte promises initialized XY and both
// UV pairs. Input storage stays immutable and disjoint from both outputs
// for the call. The encoder holds the pixel mappings through the draw.
PectinWindowSamples pectin_metal_window_sample(PectinWindowSampling,
                                               const PectinTextureSource *, const PectinTextureSource *,
                                               struct RvTex *, struct RvTex *, float maximum,
                                               const struct RvVert *, const uint8_t *, size_t count, size_t primitive);
