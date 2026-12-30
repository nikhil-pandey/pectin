#pragma once
/* The Metal encoder lends two fully initialized stage tables and retained
 * shader names. The diagnostic function reads a single static word. */
#include "mfcs.h"
#include <stdbool.h>

struct pectin_window_draw {
   uint32_t mirrors, draws;
   bool window_server, sampler_valid, needs_shader, dynamic_shader, different_target;
};

struct pectin_window_plan {
   uint32_t mask;
   bool wait_for_shader, settle, end_pass;
};

struct pectin_window_sharing {
   bool window_server, view, parent, settle, cleared, active, shared;
};

_Static_assert(MFCS_MAX_TEXTURES == 16 && MFCS_MAX_BUFFERS == 31 && MFCS_MAX_SAMPLERS == 16 &&
               MFCS_TEX_2D == 0 && MFCS_ADDR_CLAMP_EDGE == 0 && MFCS_ADDR_CLAMP_ZERO == 4 &&
               MFCS_SWIZZLE_IDENTITY == 0x05040302u && RV_AIR_PASS_DRAWS == 256,
               "WindowServer stage and pass limits");
_Static_assert(sizeof(struct mfrp_stage_bindings) == 4752 && _Alignof(struct mfrp_stage_bindings) == 8 &&
               offsetof(struct mfrp_stage_bindings, buffers) == 0 &&
               offsetof(struct mfrp_stage_bindings, textures) == 1488 &&
               offsetof(struct mfrp_stage_bindings, samplers) == 4432, "WindowServer stage");
_Static_assert(sizeof(struct pectin_window_draw) == 16 && _Alignof(struct pectin_window_draw) == 4 &&
               offsetof(struct pectin_window_draw, mirrors) == 0 && offsetof(struct pectin_window_draw, draws) == 4 &&
               offsetof(struct pectin_window_draw, window_server) == 8 &&
               offsetof(struct pectin_window_draw, sampler_valid) == 9 &&
               offsetof(struct pectin_window_draw, needs_shader) == 10 &&
               offsetof(struct pectin_window_draw, dynamic_shader) == 11 &&
               offsetof(struct pectin_window_draw, different_target) == 12, "WindowServer AIR draw");
_Static_assert(sizeof(struct pectin_window_plan) == 8 && _Alignof(struct pectin_window_plan) == 4 &&
               offsetof(struct pectin_window_plan, mask) == 0 && offsetof(struct pectin_window_plan, wait_for_shader) == 4 &&
               offsetof(struct pectin_window_plan, settle) == 5 && offsetof(struct pectin_window_plan, end_pass) == 6,
               "WindowServer AIR plan");
_Static_assert(sizeof(struct pectin_window_sharing) == 7 && _Alignof(struct pectin_window_sharing) == 1 &&
               offsetof(struct pectin_window_sharing, window_server) == 0 &&
               offsetof(struct pectin_window_sharing, view) == 1 && offsetof(struct pectin_window_sharing, parent) == 2 &&
               offsetof(struct pectin_window_sharing, settle) == 3 && offsetof(struct pectin_window_sharing, cleared) == 4 &&
               offsetof(struct pectin_window_sharing, active) == 5 && offsetof(struct pectin_window_sharing, shared) == 6,
               "WindowServer AIR sharing");

struct pectin_window_plan pectin_window_draw(struct pectin_window_draw draw, const struct mfcs_texture *target,
   const struct mfrp_stage_bindings *vertex, const struct mfrp_stage_bindings *fragment,
   const char *vertex_name, const char *fragment_name, int (*off)(const char *));
bool pectin_window_share(struct pectin_window_sharing sharing, const struct mfcs_texture *target,
   const struct mfrp_stage_bindings *vertex, const struct mfrp_stage_bindings *fragment, int (*off)(const char *));
/* Enter without the compositor lock. Keep any shared surface live through
 * the call and the GPU buffers alive until the submission completes. */
void pectin_window_submit(const struct mfcs_texture *target, const struct mfrp_stage_bindings *vertex,
   const struct mfrp_stage_bindings *fragment, const void *share, bool writes);
