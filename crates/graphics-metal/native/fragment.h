#pragma once

#include <stdbool.h>
#include <stdint.h>

// FragmentShaderConfig without tail padding. Keep these codes in the order
// consumed by the native rasterizer and the draw and fragment modules.
enum { FRAGMENT_CONFIG_SIZE = 49 };
enum { RV_BF_NONE, RV_BF_VCM, RV_BF_SDFU, RV_BF_CDG, RV_BF_DRK, RV_BF_ADC, RV_BF_PLUSD };

/* What a QuartzCore texture stage reads ("_I<name>"). */
enum {
    RV_IN_NONE = 0,
    RV_IN_SRC,    /* the texture as it is */
    RV_IN_XRG,    /* (.rgb, 1) */
    RV_IN_SAR,    /* .grab: A R G B bytes in a BGRA8 texture */
    RV_IN_SXR,    /* (.gra, 1): X R G B bytes in a BGRA8 texture */
    RV_IN_ARA,    /* .abgr: A B G R bytes in an RGBA8 texture */
    RV_IN_ARX,    /* (.abg, 1): X B G R bytes in an RGBA8 texture */
    RV_IN_RED,    /* .rrrr */
    RV_IN_GRN,    /* .gggg */
    RV_IN_BLU,    /* .bbbb */
    RV_IN_ALP,    /* .aaaa */
    RV_IN_INV,    /* 1 - texture */
    RV_IN_AAA1,   /* (.aaa, 1) */
    RV_IN_RRR1,   /* (.rrr, 1) */
    RV_IN_RRRG,   /* .rrrg */
    RV_IN_DFR,    /* sdf_rgba_image: (A.x r + A.y, A.z g + A.w, A.z b + A.w, 1) */
    RV_IN_DFA,    /* sdf_a_image: (A.x a + A.y, g, b, 1) */
    RV_IN_LAST_TEXTURED = RV_IN_DFA,
    RV_IN_BLK,    /* (0, 0, 0, 1) */
    RV_IN_WHT,    /* (1, 1, 1, 1) */
    RV_IN_ZERO,   /* (0, 0, 0, 0) */
    RV_IN_SQR,    /* coverage of a square */
    RV_IN_CIR,    /* coverage of a circle */
    RV_IN_RRG,    /* rr_gaussian_image: shadow of a rounded rectangle */
    RV_IN_REF,    /* rect_field_image: max(|x|, |y|) - 1 */
    RV_IN_RSD,    /* rect_sdf_image: (distance, normal.xy, 1) */
    RV_IN_DST,    /* the current destination pixel */
};

_Static_assert(sizeof(__fp16) == 2 && _Alignof(__fp16) == 2 &&
               sizeof(float) == 4 && _Alignof(float) == 4, "Fragment component layout");

bool pectin_metal_source_over(uint32_t src, uint32_t dst, uint32_t op,
                              uint32_t src_alpha, uint32_t dst_alpha, uint32_t op_alpha);
uint32_t pectin_metal_add_channels(uint32_t src, uint32_t dst);
// Lend complete aligned inputs and a separate writable output until return.
// Extended blending reads the existing destination, including masked channels.
void pectin_metal_transform_rgba(const float columns[20], const float src[4], float out[4]);
void pectin_metal_add_extended(__fp16 dst[4], const float src[4], uint32_t mask);
