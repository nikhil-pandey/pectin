#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    void *device;
    bool window_server, proceed;
} PectinDeviceAdmission;
_Static_assert(sizeof(PectinDeviceAdmission) == 16 && _Alignof(PectinDeviceAdmission) == 8 &&
               offsetof(PectinDeviceAdmission, device) == 0 && offsetof(PectinDeviceAdmission, window_server) == 8 &&
               offsetof(PectinDeviceAdmission, proceed) == 9, "Metal device admission");
const char *pectin_metal_hdr_videos(void);
PectinDeviceAdmission pectin_metal_device_start(uint32_t port, const char *bundle, const char *desktop,
                                                const char *apps, const char *application);

typedef struct {
    uint32_t feature_profile, read_write_textures, argument_buffers, argument_samplers;
    uint32_t linear_alignment, surface_alignment, constant_alignment, texture_buffer_width;
    uint32_t viewports, threads_per_axis;
    bool depth24_stencil8, raster_order_groups, programmable_samples, barycentric_coordinates;
    bool bc_compression, counter_sampling, float_filtering, float_msaa;
    bool query_texture_lod, nonuniform_groups, render_function_pointers, pull_interpolation;
    bool function_pointers, dynamic_libraries, raytracing, primitive_motion_blur;
    bool unified_memory, low_power, headless, removable;
    bool legacy_feature_sets, priority_band, dynamic_stride, indirect_command_buffers;
    bool surface_buffers, srgb_writes, bgr10a2, display_p3;
    bool framebuffer_read, texture_swizzle, compute_stage_input;
} PectinMetalProfile;

_Static_assert(sizeof(PectinMetalProfile) == 72 && _Alignof(PectinMetalProfile) == 4 &&
               offsetof(PectinMetalProfile, feature_profile) == 0 && offsetof(PectinMetalProfile, read_write_textures) == 4 &&
               offsetof(PectinMetalProfile, argument_buffers) == 8 && offsetof(PectinMetalProfile, argument_samplers) == 12 &&
               offsetof(PectinMetalProfile, linear_alignment) == 16 && offsetof(PectinMetalProfile, surface_alignment) == 20 &&
               offsetof(PectinMetalProfile, constant_alignment) == 24 && offsetof(PectinMetalProfile, texture_buffer_width) == 28 &&
               offsetof(PectinMetalProfile, viewports) == 32 && offsetof(PectinMetalProfile, threads_per_axis) == 36 &&
               offsetof(PectinMetalProfile, depth24_stencil8) == 40 && offsetof(PectinMetalProfile, raster_order_groups) == 41 &&
               offsetof(PectinMetalProfile, programmable_samples) == 42 && offsetof(PectinMetalProfile, barycentric_coordinates) == 43 &&
               offsetof(PectinMetalProfile, bc_compression) == 44 && offsetof(PectinMetalProfile, counter_sampling) == 45 &&
               offsetof(PectinMetalProfile, float_filtering) == 46 && offsetof(PectinMetalProfile, float_msaa) == 47 &&
               offsetof(PectinMetalProfile, query_texture_lod) == 48 && offsetof(PectinMetalProfile, nonuniform_groups) == 49 &&
               offsetof(PectinMetalProfile, render_function_pointers) == 50 && offsetof(PectinMetalProfile, pull_interpolation) == 51 &&
               offsetof(PectinMetalProfile, function_pointers) == 52 && offsetof(PectinMetalProfile, dynamic_libraries) == 53 &&
               offsetof(PectinMetalProfile, raytracing) == 54 && offsetof(PectinMetalProfile, primitive_motion_blur) == 55 &&
               offsetof(PectinMetalProfile, unified_memory) == 56 && offsetof(PectinMetalProfile, low_power) == 57 &&
               offsetof(PectinMetalProfile, headless) == 58 && offsetof(PectinMetalProfile, removable) == 59 &&
               offsetof(PectinMetalProfile, legacy_feature_sets) == 60 && offsetof(PectinMetalProfile, priority_band) == 61 &&
               offsetof(PectinMetalProfile, dynamic_stride) == 62 && offsetof(PectinMetalProfile, indirect_command_buffers) == 63 &&
               offsetof(PectinMetalProfile, surface_buffers) == 64 && offsetof(PectinMetalProfile, srgb_writes) == 65 &&
               offsetof(PectinMetalProfile, bgr10a2) == 66 && offsetof(PectinMetalProfile, display_p3) == 67 &&
               offsetof(PectinMetalProfile, framebuffer_read) == 68 && offsetof(PectinMetalProfile, texture_swizzle) == 69 &&
               offsetof(PectinMetalProfile, compute_stage_input) == 70,
               "Metal device profile");

extern const PectinMetalProfile pectin_metal_profile;

// The plug-in owns the returned string literals. Use the original selector's
// return address for library checks and only query the program if requested.
typedef struct {
    const char *program, *library, *symbol, *alternative;
    bool supported;
} PectinMetalFamily;

typedef struct {
    size_t max_buffer;
    uint64_t shared;
} PectinMetalMemory;

typedef struct {
    float positions[4][2];
    bool supported;
} PectinMetalSamples;

typedef enum : uint8_t {
    PectinViewsEmpty, PectinViewsSingle, PectinViewsMultiple, PectinViewsOffsets,
} PectinMetalViews;

_Static_assert(sizeof(PectinMetalViews) == 1, "Metal view count");
_Static_assert(sizeof(PectinMetalFamily) == 40 && _Alignof(PectinMetalFamily) == 8 &&
               offsetof(PectinMetalFamily, program) == 0 && offsetof(PectinMetalFamily, library) == 8 &&
               offsetof(PectinMetalFamily, symbol) == 16 && offsetof(PectinMetalFamily, alternative) == 24 &&
               offsetof(PectinMetalFamily, supported) == 32, "Metal family query");
_Static_assert(sizeof(PectinMetalMemory) == 16 && _Alignof(PectinMetalMemory) == 8 &&
               offsetof(PectinMetalMemory, max_buffer) == 0 && offsetof(PectinMetalMemory, shared) == 8,
               "Metal memory limits");
_Static_assert(sizeof(PectinMetalSamples) == 36 && _Alignof(PectinMetalSamples) == 4 &&
               offsetof(PectinMetalSamples, positions) == 0 && offsetof(PectinMetalSamples, supported) == 32,
               "Metal sample positions");

PectinMetalFamily pectin_metal_family(intptr_t id);
PectinMetalMemory pectin_metal_memory(uint64_t bytes);
PectinMetalSamples pectin_metal_samples(size_t count);
PectinMetalViews pectin_metal_views(size_t count, bool offsets);
