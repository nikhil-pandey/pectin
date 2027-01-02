/* mfws_glue.inc - V3D back end hook for the stand-in's WindowServer
 * compositor. #included into graphics/metal/device.m right before
 * @implementation PectinV3DRenderCommandEncoder, so it sees the stand-in's
 * types (RvRaster, RvVert, PectinV3DTexture), gDev and helpers.
 *
 * rv_gpu_try() takes a draw _rvDraw has fully decoded (vertices in window
 * pixels, fragment kind / QuartzCore stage, textures, blend, clip) and queues it
 * on the V3D through mfws (graphics/compositor/mfws.c). Anything it cannot
 * reproduce exactly goes back to the CPU rasteriser, after pending GPU work has
 * landed, so draw order is kept. The CPU implementation (rv_raster_tri,
 * rv_qc_input, rv_blend) is the spec; tests/graphics/test_mfws.c checks the
 * GPU against a float port of it on the Pi.
 *
 * Off switch: PECTIN_WS_GPU=0. Several failed or timed-out GPU jobs in a row
 * pause the GPU path (mfws.c go_dead).
 *
 * Statistics: every few seconds of drawing, /private/tmp/mfws.log gets the
 * GPU/CPU split (draws and pixels) and the CPU fallback reasons by pixels. */
#include "mfws.h"
#include "../../crates/graphics-metal/native/window.h"
#include "../../crates/graphics-metal/native/surface.h"
#include "../../crates/graphics-metal/native/copy.h"

static PectinWindowRaster rv_window_raster(const RvRaster *r) {
    return (PectinWindowRaster) {
        .fragment = r->fs, .operation = r->qcOp, .input = { r->qcIn0, r->qcIn1 },
        .texture = r->texFn, .blend = r->blendFn,
        .state = { r->sRGB, r->dRGB, r->opRGB, r->sA, r->dA, r->opA },
        .blending = r->blendOn, .plus_darker = r->plusD, .unbounded = r->unbounded,
    };
}

/* Six colour opcodes as one word, 5 bits each; 0 if there are none or mfws cannot run one of them */
static uint32_t rv_cprog_pack(const uint8_t op[6]) {
    const uint32_t program = pectin_ws_color_program(op);
    if (program != UINT32_MAX) return program;
    static int sLogs = 0;
    if (sLogs < 8) {
        ++sLogs;
        char m[160];
        snprintf(m, sizeof(m), "colour program %u %u %u %u %u %u has a step that is not done here: image drawn without it",
                 op[0], op[1], op[2], op[3], op[4], op[5]);
        pectin_public_log(m);
    }
    return 0;
}

void mfws_log(const char *fmt, ...);

/* Describe a stand-in texture for mfws; 0 if the GPU cannot use it as is.
 * For source textures (!isDst), buffer-backed BOs bind zero-copy via bo_offset
 * and CPU-only textures pass cpu != NULL for staging upload in mfws.c. */
static int rv_gpu_describe(struct mfws_surface *s, PectinV3DTexture *t, int isDst, uint32_t *why) {
    memset(s, 0, sizeof(*s));
    if (!t || !t->_contents) { if (why) *why = 1u; return 0; }
    const PectinSurfaceImage image = {
        .pixel = t->_pixelFormat, .width = t->_width, .height = t->_height,
        .pitch = t->_pitch, .length = t->_bytesLen,
        .chroma_width = t->_rvCw, .chroma_height = t->_rvCh,
        .second_pitch = t->_alphaPitch, .second_length = t->_alphaLen,
        .second = t->_alphaContents != NULL, .ordered = t->_rvYccOrder != 0,
        .target = isDst, .parent = t->_parentBuf != NULL,
    };
    const PectinSurfaceLayout layout = pectin_metal_surface_layout(image);
    if (layout.why) { if (why) *why = layout.why; return 0; }
    if (layout.matrix) mfws_ycc_matrix(s->ycc, t->_rvYccRaw, t->_rvYccKr, t->_rvYccKb, t->_rvYccFull);
    if (layout.chroma) { s->c_width = (uint32_t)t->_rvCw; s->c_height = (uint32_t)t->_rvCh; }
    s->width = (uint32_t)t->_width;
    s->height = (uint32_t)t->_height;
    s->pitch = (uint32_t)t->_pitch;
    s->bpp = layout.bpp;
    s->fmt = layout.format;
    s->surface_id = rv_ws_surface_id(t);

    /* Import can publish a new BO on both the root and its view. Only
     * inspect the handle and IOSurface mapping after the address query. */
    PectinSurfaceStorage storage = {0};
    if (layout.query == PectinSurfaceBuffer) {
        PectinV3DBuffer *parent = t->_parentBuf;
        storage.handle = parent->_boHandle;
        storage.address = parent->_gpuVa;
        storage.offset = t->_parentBufOff;
        storage.length = parent->_length;
    } else if (layout.query == PectinSurfaceTexture) {
        storage.address = pectin_tex_ensure_gpu_va(t);
        if (storage.address && t->_boHandle) {
            storage.handle = t->_boHandle;
            if (t->_iosurface) {
                storage.base = (uintptr_t)IOSurfaceGetBaseAddress(t->_iosurface);
                storage.length = IOSurfaceGetAllocSize(t->_iosurface);
            }
            storage.first = (uintptr_t)t->_contents;
            if (layout.second) {
                storage.second = (uintptr_t)t->_alphaContents;
            } else if (!storage.base || storage.first <= storage.base) {
                PectinV3DTexture *root = rv_tex_root(t);
                storage.offset = t->_rvViewBaseOff;
                storage.allocation = root->_allocationBytes;
                storage.root_length = root->_bytesLen;
            }
        }
    }

    const PectinSurfaceBinding binding = pectin_metal_surface_bind(layout, storage);
    if (binding.kind == PectinSurfaceReject) {
        if (why && binding.why) *why = binding.why;
        return 0;
    }
    s->len = binding.length;
    if (layout.second) s->alpha_pitch = (uint32_t)t->_alphaPitch;
    if (binding.kind == PectinSurfaceStage) {
        s->cpu = t->_contents;
        if (layout.second) s->alpha_cpu = t->_alphaContents;
    } else {
        s->handle = storage.handle;
        s->va = storage.address;
        s->bo_offset = binding.offset;
        s->alpha_off = binding.second_offset;
        if (binding.kind == PectinSurfaceTexture) {
            s->gpu_clean = (uint8_t)rv_tex_is_gpu_clean(t);
            s->gen = rv_tex_gen(t);
            s->no_post_sync = (isDst && gIsWindowServer) ? 1 : 0;
        }
    }
    return 1;
}

/* The GPU runs this draw after the AIR passes queued before it. Memory that the CPU reads (staging)
 * or syncs first must be finished. An IOSurface can be imported under a second handle. */
static int rv_gpu_surface(struct mfws_surface *s, PectinV3DTexture *t, int isDst, uint32_t *why) {
    const int ok = rv_gpu_describe(s, t, isDst, why);
    if (t && !(ok && s->handle && s->gpu_clean)) {
        mfrp_wait_surface(t->_boHandle, rv_ws_surface_id(t));
    }
    return ok;
}

/* Point a described texture at the mip levels that rv_tex_filter chose. */
static void rv_gpu_levels(struct mfws_surface *s, PectinV3DTexture *t, const RvTex *rt) {
    if (!t) return;
    const PectinSurfaceLevels levels = pectin_metal_surface_levels(rv_mip_storage(t), s->bo_offset,
                                                                   (NSUInteger)rt->level, rt->nextLevel);
    if (!levels.valid) return;
    s->bo_offset = levels.offset;
    s->width = levels.width;
    s->height = levels.height;
    s->pitch = levels.pitch;
    if (!(levels.mix > 0.0f)) return;
    s->next_offset = levels.next_offset;
    s->next_width = levels.next_width;
    s->next_height = levels.next_height;
    s->next_pitch = levels.next_pitch;
    s->next_mix = levels.mix;
}

/* ---- statistics ---- */
enum {
    RVG_OK = 0, RVG_OFF, RVG_CPUONLY_BLENDFN, RVG_CPUONLY_TEXFN, RVG_CPUONLY_DST, RVG_PLUSD, RVG_FS, RVG_QCOP,
    RVG_QCIN, RVG_WMASK0, RVG_PRIM, RVG_BLEND, RVG_DST_FMT, RVG_DST_OTHER, RVG_TEX_FMT, RVG_TEX_OTHER,
    RVG_DECLINED, RVG_NREASONS
};
static const char *const kRvgName[RVG_NREASONS] = {
    "gpu", "gpu-off", "cpu-only:blend-fn", "cpu-only:tex-fn", "cpu-only:dst-read", "plus-darker", "fs-kind",
    "qc-op", "qc-input", "wmask0", "prim", "blend-state", "dst-format", "dst-other", "tex-format", "tex-other",
    "mfws-declined"
};
static uint64_t gRvgDraws[RVG_NREASONS], gRvgPx[RVG_NREASONS];
static uint64_t gRvgDetailPx[RVG_NREASONS][8];   /* by detail value (format / kind), top 8 slots */
static uint32_t gRvgDetailKey[RVG_NREASONS][8];
static uint64_t gRvgLastLog = 0, gRvgTotalDraws = 0;

static void rv_gpu_note(int reason, uint32_t detail, uint64_t px) {
    gRvgDraws[reason]++;
    gRvgPx[reason] += px;
    for (int i = 0; i < 8; ++i) {
        if (gRvgDetailPx[reason][i] == 0u || gRvgDetailKey[reason][i] == detail) {
            gRvgDetailKey[reason][i] = detail;
            gRvgDetailPx[reason][i] += px ? px : 1u;
            break;
        }
    }
    ++gRvgTotalDraws;
    uint64_t now = mach_absolute_time();
    if (gRvgLastLog == 0u) gRvgLastLog = now;
    /* ~5 s at the Pi's 54 MHz timebase */
    if (now - gRvgLastLog < 270000000ull) return;
    gRvgLastLog = now;
    uint64_t allPx = 0, allDr = 0;
    for (int r = 0; r < RVG_NREASONS; ++r) { allPx += gRvgPx[r]; allDr += gRvgDraws[r]; }
    if (!allPx) allPx = 1;
    mfws_log("ws: %llu draws, GPU %llu draws %.1f%% of %llu px; %s", (unsigned long long)allDr,
             (unsigned long long)gRvgDraws[RVG_OK], 100.0 * (double)gRvgPx[RVG_OK] / (double)allPx,
             (unsigned long long)allPx, mfws_stats());
    for (int r = 1; r < RVG_NREASONS; ++r) {
        if (!gRvgDraws[r]) continue;
        char det[160]; int o = 0; det[0] = 0;
        for (int i = 0; i < 8 && gRvgDetailPx[r][i] && o < (int)sizeof(det) - 24; ++i)
            o += snprintf(det + o, sizeof(det) - (size_t)o, " %x:%llu", gRvgDetailKey[r][i],
                          (unsigned long long)gRvgDetailPx[r][i]);
        mfws_log("  cpu %-18s %6llu draws %5.1f%% px  [detail:px%s]", kRvgName[r], (unsigned long long)gRvgDraws[r],
                 100.0 * (double)gRvgPx[r] / (double)allPx, det);
    }
    memset(gRvgDraws, 0, sizeof(gRvgDraws));
    memset(gRvgPx, 0, sizeof(gRvgPx));
    memset(gRvgDetailPx, 0, sizeof(gRvgDetailPx));
}

/* Pixels a draw can touch: vertex bounding box within clip and target. */
static uint64_t rv_gpu_area(const RvRaster *R, const RvVert *verts, const uint8_t *vok, NSUInteger cnt) {
    _Static_assert(sizeof(RvVert) == 40 && _Alignof(RvVert) == 4 &&
                   offsetof(RvVert, x) == 0 && offsetof(RvVert, y) == 4, "WindowServer coordinates");
    return pectin_metal_window_area(verts, vok, cnt, R->clipX0, R->clipY0, R->clipX1, R->clipY1);
}

/* The signed encoder codes and the corresponding mfws values in window.rs
 * come from separate enums. Check both sides when either header changes. */
_Static_assert(RV_FS_SKIP == 0 && RV_FS_COLOR == 1 && RV_FS_TEX == 2 && RV_FS_TEX_ALPHA == 3 &&
               RV_FS_TEX_MASK == 4 && RV_FS_SHADOW_ALPHA == 5 && RV_FS_GENERIC == 6 && RV_FS_QC == 7 &&
               RV_FS_GLASS == 8 && RV_FS_VBLUR == 9 && RV_FS_BLUR == 10 && RV_FS_GLASS_TEX == 11,
               "WindowServer RV_FS codes");
_Static_assert(RV_OP_IMG == 1 && RV_OP_MUA == 2 && RV_OP_M1A == 3 && RV_OP_VCM == 4 && RV_OP_PNC == 5 &&
               RV_OP_BDS == 6 && RV_OP_BVC == 7 && RV_OP_LRP == 8 && RV_OP_ADD == 9,
               "WindowServer RV_OP codes");
_Static_assert(RV_TF_NONE == 0 && RV_TF_LUMC == 1 && RV_TF_CM3 == 2 && RV_TF_SDRN == 3 && RV_TF_MIX == 4 &&
               RV_TF_DKF == 5 && RV_TF_GAIN == 6 && RV_TF_RIM == 7 && RV_TF_CMA == 8 && RV_TF_SPL == 9 &&
               RV_TF_S1A == 10 && RV_TF_CM3NB == 11 && RV_TF_DFF == 12 && RV_TF_CM4 == 13,
               "WindowServer RV_TF codes");
_Static_assert(RV_BF_NONE == 0 && RV_BF_VCM == 1 && RV_BF_SDFU == 2 && RV_BF_CDG == 3 && RV_BF_DRK == 4 &&
               RV_BF_ADC == 5 && RV_BF_PLUSD == 6,
               "WindowServer RV_BF codes");
_Static_assert(RV_IN_NONE == 0 && RV_IN_SRC == 1 && RV_IN_XRG == 2 && RV_IN_SAR == 3 && RV_IN_SXR == 4 &&
               RV_IN_ARA == 5 && RV_IN_ARX == 6 && RV_IN_RED == 7 && RV_IN_GRN == 8 && RV_IN_BLU == 9 &&
               RV_IN_ALP == 10 && RV_IN_INV == 11 && RV_IN_AAA1 == 12 && RV_IN_RRR1 == 13 && RV_IN_RRRG == 14 &&
               RV_IN_DFR == 15 && RV_IN_DFA == 16 && RV_IN_BLK == 17 && RV_IN_WHT == 18 && RV_IN_ZERO == 19 &&
               RV_IN_SQR == 20 && RV_IN_CIR == 21 && RV_IN_RRG == 22 && RV_IN_REF == 23 && RV_IN_RSD == 24 &&
               RV_IN_DST == 25,
               "WindowServer RV_IN codes");
_Static_assert(MFWS_OP_COLOR == 0 && MFWS_OP_IMG == 1 && MFWS_OP_MUA == 2 && MFWS_OP_M1A == 3 &&
               MFWS_OP_SHADOW == 4 && MFWS_OP_PNC == 5 && MFWS_OP_BDS == 6 && MFWS_OP_GLASS == 7 &&
               MFWS_OP_BVC == 8 && MFWS_OP_VCM == 9 && MFWS_OP_LRP == 10 && MFWS_OP_ADD == 11 &&
               MFWS_OP_SPL == 12 && MFWS_OP_S1A == 13 && MFWS_OP_BLUR == 14 && MFWS_OP_VBLUR == 15 &&
               MFWS_OP_SDF_OUT == 16 && MFWS_OP_SDF_RIM == 17 && MFWS_OP_SDF_DKF == 18 &&
               MFWS_OP_COPY_CLAMP == 19 && MFWS_OP_GLASS_TEX == 20,
               "WindowServer MFWS_OP codes");
_Static_assert(MFWS_IN_TEX == 0 && MFWS_IN_XRG == 1 && MFWS_IN_AAAA == 2 && MFWS_IN_RRRR == 3 &&
               MFWS_IN_RRRG == 4 && MFWS_IN_BLK == 5 && MFWS_IN_WHT == 6 && MFWS_IN_ZERO == 7 && MFWS_IN_CIR == 8 &&
               MFWS_IN_SQR == 9 && MFWS_IN_DST == 10 && MFWS_IN_RRG == 11 && MFWS_IN_RSD == 12 &&
               MFWS_IN_GGGG == 13 && MFWS_IN_BBBB == 14 && MFWS_IN_INV == 15 && MFWS_IN_AAA1 == 16 &&
               MFWS_IN_RRR1 == 17 && MFWS_IN_REF == 18 && MFWS_IN_DFR == 19 && MFWS_IN_DFA == 20 &&
               MFWS_IN_SXR == 21 && MFWS_IN_SAR == 22 && MFWS_IN_ARA == 23 && MFWS_IN_ARX == 24,
               "WindowServer MFWS_IN codes");
_Static_assert(MFWS_TF_NONE == 0 && MFWS_TF_LUMC == 1 && MFWS_TF_CM3 == 2 && MFWS_TF_SDRN == 3 &&
               MFWS_TF_MIX == 4 && MFWS_TF_GAIN == 5 && MFWS_TF_CMA == 6 && MFWS_TF_CM3NB == 7 &&
               MFWS_TF_CM4 == 8,
               "WindowServer MFWS_TF codes");
_Static_assert(MFWS_BLEND_NONE == 0 && MFWS_BLEND_SOVER == 1 && MFWS_BLEND_STATE == 2 &&
               MFWS_BLEND_PLUS_DARKER == 3 && MFWS_BLEND_VCM == 4 && MFWS_BLEND_CDG == 5 && MFWS_BLEND_SDFU == 6 &&
               MFWS_BLEND_DRK == 7 && MFWS_BLEND_ADC == 8,
               "WindowServer MFWS_BLEND codes");
_Static_assert(MFWS_FMT_BGRA8 == 0 && MFWS_FMT_RGBA8 == 1 && MFWS_FMT_R8 == 2 && MFWS_FMT_RG8 == 3 &&
               MFWS_FMT_XR10 == 4 && MFWS_FMT_RGBA16F == 5 && MFWS_FMT_RGBA16F_RAW == 6 && MFWS_FMT_RGBA32F == 7 &&
               MFWS_FMT_XR10_2P == 8 && MFWS_FMT_XR10_1P == 9 && MFWS_FMT_RGBA16U == 10 && MFWS_FMT_BGR10A2 == 11 &&
               MFWS_FMT_YCC422 == 12 && MFWS_FMT_YCC422_YF == 13 && MFWS_FMT_YCC_2P == 14 && MFWS_FMT_X420 == 15 &&
               MFWS_FMT_RG16U == 16,
               "WindowServer MFWS_FMT codes");
_Static_assert(RVG_OK == 0 && RVG_OFF == 1 && RVG_CPUONLY_BLENDFN == 2 && RVG_CPUONLY_TEXFN == 3 &&
               RVG_CPUONLY_DST == 4 && RVG_PLUSD == 5 && RVG_FS == 6 && RVG_QCOP == 7 && RVG_QCIN == 8 &&
               RVG_WMASK0 == 9 && RVG_PRIM == 10 && RVG_BLEND == 11 &&
               RVG_DST_FMT == 12 && RVG_DST_OTHER == 13 && RVG_TEX_FMT == 14 && RVG_TEX_OTHER == 15,
               "WindowServer RVG codes");

/* RvRaster starts zeroed. Only the selected uniform blocks are copied to
 * mfws_draw. Texture and parameter storage stays with the encoder. */
static PectinWindowPlan rv_gpu_plan(const RvRaster *r, NSUInteger primitive, struct mfws_draw *d) {
    PectinWindowRaster raster = rv_window_raster(r);
    PectinWindowBindings bindings = {
        .size = { r->t0.w, r->t0.h }, .table_size = { r->satW, r->satH }, .taps = r->blurTaps,
        .gain = r->tfArg[0], .has = { r->hasT0, r->hasT1 }, .program = { r->cprog[0], r->cprog[1] },
        .alpha_only = r->t0.alphaOnly, .table = r->sat != NULL, .uniform_weight = r->blurUniformW,
        .gain_valid = r->tfArgOk, .sdf = r->sdfPath, .float_out = r->floatOut, .hdr = r->hdr, .mask = r->wmask,
    };
    memcpy(bindings.weights, r->blurW, sizeof(bindings.weights));
    const PectinWindowPlan p = pectin_metal_window_plan(raster, bindings, primitive);
    if (p.reason) return p;

    d->op = p.operation;
    d->in[0] = p.input[0];
    d->in[1] = p.input[1];
    d->texfn = p.texture;
    d->blend = p.blend;
    d->unbounded = p.unbounded;
    d->write_mask = p.mask;

    if (p.operation == MFWS_OP_GLASS) {
        d->glass[0] = r->glassHx; d->glass[1] = r->glassHy; d->glass[2] = r->glassR;
        d->glass_ok = r->glassOk;
    } else if (p.operation == MFWS_OP_GLASS_TEX) {
        memcpy(d->glass_cm, r->glassCm, sizeof(d->glass_cm));
        d->glass_op = r->glassOp;
        d->glass_mlc = r->glassMlc;
        d->glass_cm_ok = r->glassCmOk;
    } else if (p.operation == MFWS_OP_VBLUR) {
        memcpy(d->vb, r->vb, sizeof(d->vb));
        d->vb_edr = r->vbEdr;
    } else if (p.operation == MFWS_OP_BLUR) {
        d->blur_taps = r->blurTaps;
        d->blur_div_a = r->blurDivA;
        d->blur_sym = r->blurSym;
        d->blur_edr = r->blurEdr;
        memcpy(d->blur_off, r->blurOff, sizeof(d->blur_off));
        memcpy(d->blur_w, p.weights, sizeof(d->blur_w));
    } else if (r->fs == RV_FS_QC && p.texture != MFWS_TF_CMA) {
        memcpy(d->st, r->stArg, sizeof(d->st));
        if (r->sdfPath) {
            memcpy(d->hk, r->hk, sizeof(d->hk));
            d->sdf_k = r->sdfK;
        } else if (p.texture != MFWS_TF_NONE) {
            memcpy(d->tf, r->tfArg, sizeof(d->tf));
            if (p.texture == MFWS_TF_CM4) memcpy(d->hk, r->hk, 20 * sizeof(float));
            if (p.texture == MFWS_TF_GAIN) d->tf[0] = p.gain;
        }
        if (p.operation == MFWS_OP_BVC || p.operation == MFWS_OP_VCM) {
            memcpy(d->vcm, r->vcm, sizeof(d->vcm));
            d->vcm_p[0] = r->vcmP0; d->vcm_p[1] = r->vcmP1;
            d->vcm_ok = r->vcmValid;
        }
    }
    if (p.blend == MFWS_BLEND_VCM) {
        memcpy(d->bvcm, r->bvcm, sizeof(d->bvcm));
        d->bvcm_p[0] = r->bvcmP0; d->bvcm_p[1] = r->bvcmP1;
        d->bvcm_ok = r->bvcmValid;
    } else if (p.blend == MFWS_BLEND_STATE) {
        memcpy(d->blend_state, raster.state, sizeof(d->blend_state));
    }
    return p;
}

static BOOL rv_gpu_try(PectinV3DTexture *dstTex, const RvRaster *R, const RvVert *verts, const uint8_t *vok,
                       NSUInteger cnt, NSUInteger pt, PectinV3DTexture *tex0, PectinV3DTexture *tex1) {
    int reason = RVG_OK;
    uint32_t detail = 0;
    struct mfws_draw d;
    memset(&d, 0, sizeof(d));
    int texUse[2] = { 0, 0 };

    if (!mfws_enabled() || !gDev.conn) { reason = RVG_OFF; goto cpu; }
    const PectinWindowPlan plan = rv_gpu_plan(R, pt, &d);
    if (plan.reason) { reason = plan.reason; detail = plan.detail; goto cpu; }
    texUse[0] = plan.used[0];
    texUse[1] = plan.used[1];

    /* target */
    const PectinSurfaceAdmission target = pectin_metal_surface_admit(
        dstTex ? dstTex->_pixelFormat : 0, true, dstTex != NULL, R->dstAlpha != NULL, false);
    if (target.reason) { reason = target.reason; detail = target.detail; goto cpu; }
    {
        uint32_t why = 0;
        if (!rv_gpu_surface(&d.dst, dstTex, 1, &why)) {
            reason = RVG_DST_OTHER; detail = (why << 12) | (uint32_t)dstTex->_pixelFormat; goto cpu;
        }
    }

    /* textures */
    if (d.op == MFWS_OP_VBLUR) {
        uint32_t sw = (uint32_t)R->satW + 1u, sh = (uint32_t)R->satH + 1u;
        uint32_t pitch = sw * 16u;
        d.tex[0].width = sw;
        d.tex[0].height = sh;
        d.tex[0].pitch = pitch;
        d.tex[0].len = pitch * sh;
        d.tex[0].bpp = 16u;
        d.tex[0].fmt = MFWS_FMT_RGBA32F;
        d.tex[0].normalized = R->t0.normalized > 0;
        d.tex[0].linear = 0;
        d.tex[0].cpu = R->sat;
    }
    for (int s = 0; s < 2; ++s) {
        if (!texUse[s]) continue;
        PectinV3DTexture *t = s ? tex1 : tex0;
        const RvTex *rt = s ? &R->t1 : &R->t0;
        const PectinSurfaceAdmission source = pectin_metal_surface_admit(
            t ? t->_pixelFormat : 0, false, t != NULL, rt->alpha != NULL,
            t && (t == dstTex || t->_contents == dstTex->_contents));
        if (source.reason) { reason = source.reason; detail = source.detail; goto cpu; }
        uint32_t why = 0;
        if (!rv_gpu_surface(&d.tex[s], t, 0, &why)) {
            reason = RVG_TEX_OTHER; detail = (why << 12) | (uint32_t)t->_pixelFormat; goto cpu;
        }
        if (plan.raw_half[s] && d.tex[s].fmt == MFWS_FMT_RGBA16F)
            d.tex[s].fmt = MFWS_FMT_RGBA16F_RAW;
        d.tex[s].normalized = rt->normalized > 0;
        d.tex[s].linear = rt->linear != 0;
        if ((rt->level || rt->nextLevel > 0.0f) && d.tex[s].handle) rv_gpu_levels(&d.tex[s], t, rt);
        if (R->cprog[s]) {
            d.tex[s].cprog = R->cprog[s];
            d.tex[s].cparams = R->cparams[s];
            d.tex[s].cclamp = (uint8_t)R->cclamp;
        }
    }

    d.clip_x0 = R->clipX0; d.clip_y0 = R->clipY0; d.clip_x1 = R->clipX1; d.clip_y1 = R->clipY1;
    d.verts = (const struct mfws_vertex *)verts;
    d.vok = vok;
    d.count = (uint32_t)cnt;
    d.strip = (pt == 4u);
    /* stagedamage: recorded before and after the draw is queued, so a conversion on another thread
     * cannot fall between the two */
    const uint32_t dmgSid = gIsWindowServer && rv_tex_root(dstTex)->_iosurface ? IOSurfaceGetID(rv_tex_root(dstTex)->_iosurface) : 0u;
    if (dmgSid)
        rv_sd_draw(dmgSid, d.dst.width, d.dst.height, &verts[0].x, sizeof(*verts) / sizeof(float), vok, cnt, d.strip,
                   R->clipX0, R->clipY0, R->clipX1, R->clipY1);
    if (mfws_draw((uint32_t)gDev.conn, &d)) {
        if (dmgSid)
            rv_sd_draw(dmgSid, d.dst.width, d.dst.height, &verts[0].x, sizeof(*verts) / sizeof(float), vok, cnt, d.strip,
                       R->clipX0, R->clipY0, R->clipX1, R->clipY1);
        ++gRvStatDraws;
        rv_cs_mark(dstTex->_contents, 0);
        rv_tex_mark_gpu_drew(dstTex, gIsWindowServer ? 1 : 0);
        if (dstTex->_rvHeap) mfws_wrote(d.dst.handle, dstTex->_contentGen);
        rv_gpu_note(RVG_OK, 0, rv_gpu_area(R, verts, vok, cnt));
        return YES;
    }
    reason = RVG_DECLINED;
cpu:
    rv_gpu_note(reason, detail, rv_gpu_area(R, verts, vok, cnt));
    mfws_flush();   /* the CPU is about to write: pending GPU work lands first */
    return NO;
}

_Static_assert(sizeof(RvVert) == sizeof(struct mfws_vertex), "RvVert layout changed");

__attribute__((unused))
static BOOL rv_gpu_clear(PectinV3DTexture *dstTex, float r, float g, float b, float a) {
    if (!mfws_enabled() || !gDev.conn || !dstTex || dstTex->_ioLockOpts == 1u) return NO;
    struct mfws_surface dst;
    if (!rv_gpu_surface(&dst, dstTex, 1, NULL)) return NO;
    float rgba[4] = { r, g, b, a };
    if (mfws_clear((uint32_t)gDev.conn, &dst, rgba)) {
        rv_tex_mark_gpu_wrote(dstTex, gIsWindowServer ? 1 : 0);
        if (dstTex->_rvHeap) mfws_wrote(dst.handle, dstTex->_contentGen);
        return YES;
    }
    return NO;
}

/* A shader pass on a whole private texture starts with the compositor's unsubmitted clear, which then
 * needs no job of its own. */
static BOOL rv_gpu_take_clear(PectinV3DTexture *t) {
    struct mfws_surface dst;
    return mfws_enabled() && !t->_viewOf && !t->_parentBuf && !t->_iosurface &&
           rv_gpu_surface(&dst, t, 1, NULL) && mfws_take_clear(&dst);
}

_Static_assert(RV_SD_MAX_RECTS == 96 && MFWS_FMT_RGBA16F_RAW == 6 && MFWS_BLEND_NONE == 0,
               "WindowServer display copy constants");
_Static_assert(sizeof(struct mfws_vertex) == 40 && _Alignof(struct mfws_vertex) == 4 &&
               offsetof(struct mfws_vertex, x) == 0 && offsetof(struct mfws_vertex, y) == 4 &&
               offsetof(struct mfws_vertex, u0) == 8 && offsetof(struct mfws_vertex, v0) == 12 &&
               offsetof(struct mfws_vertex, u1) == 16 && offsetof(struct mfws_vertex, v1) == 20 &&
               offsetof(struct mfws_vertex, r) == 24 && offsetof(struct mfws_vertex, g) == 28 &&
               offsetof(struct mfws_vertex, b) == 32 && offsetof(struct mfws_vertex, a) == 36,
               "WindowServer copy vertices");

static void rv_gpu_copy_apply(struct mfws_draw *d, PectinV3DTexture *dst, int operation, PectinCopyPlan plan,
                              const struct mfws_vertex *vertices, float colors[MFWS_CPROG_FLOATS]) {
    d->tex[0].fmt = plan.format;
    if (plan.colors) mfws_display_colors(&d->tex[0], dst->_hdrWhite, dst->_tint, colors);
    d->op = operation;
    d->in[0] = MFWS_IN_TEX;
    d->blend = plan.blend;
    d->write_mask = 15;
    memcpy(d->copy_rc, plan.clamp, sizeof(d->copy_rc));
    d->copy_edge = plan.edge;
    d->clip_x0 = plan.clip[0]; d->clip_y0 = plan.clip[1];
    d->clip_x1 = plan.clip[2]; d->clip_y1 = plan.clip[3];
    d->verts = vertices;
    d->count = plan.count;
}

static int rv_gpu_copy_quad_ex(PectinV3DTexture *src, PectinV3DTexture *dst,
                               int dx, int dy, int w, int h,
                               float u0, float v0, float u1, float v1,
                               const float copy_rc[4], int copy_edge, int blend) {
    if (!mfws_enabled() || !gDev.conn || !src || !dst || src == dst ||
        src->_contents == dst->_contents || dst->_ioLockOpts == 1u) return 0;
    if (w <= 0 || h <= 0) return 1;
    struct mfws_draw d;
    memset(&d, 0, sizeof(d));
    if (!rv_gpu_surface(&d.dst, dst, 1, NULL)) return 0;
    if (!rv_gpu_surface(&d.tex[0], src, 0, NULL)) return 0;
    const PectinCopySurfaces surfaces = { d.tex[0].fmt, d.dst.fmt, dst->_tint != NULL };
    PectinCopyQuad quad = { .area = { dx, dy, w, h }, .uv = { u0, v0, u1, v1 },
                            .edge = copy_edge, .blend = blend };
    memcpy(quad.clamp, copy_rc, sizeof(quad.clamp));
    struct mfws_vertex verts[6];
    float colors[MFWS_CPROG_FLOATS];
    const PectinCopyPlan plan = pectin_metal_copy_quad(surfaces, quad, verts);
    rv_gpu_copy_apply(&d, dst, MFWS_OP_COPY_CLAMP, plan, verts, colors);
    if (mfws_draw((uint32_t)gDev.conn, &d)) {
        rv_tex_mark_gpu_wrote(dst, gIsWindowServer ? 1 : 0);
        return 1;
    }
    return 0;
}

/* seq: NULL to add the copy to the open job, or as in mfws_draw_alone, whose result it then returns */
static int rv_gpu_copy_same_place(PectinV3DTexture *src, PectinV3DTexture *dst, int rects[][4], int n, uint64_t *seq) {
    if (!mfws_enabled() || !gDev.conn || !src || !dst || src->_contents == dst->_contents ||
        src->_width != dst->_width || src->_height != dst->_height) return 0;
    struct mfws_draw d;
    memset(&d, 0, sizeof(d));
    if (!rv_gpu_surface(&d.dst, dst, 1, NULL)) return 0;
    if (!rv_gpu_surface(&d.tex[0], src, 0, NULL)) return 0;
    const PectinCopySurfaces surfaces = { d.tex[0].fmt, d.dst.fmt, dst->_tint != NULL };
    struct mfws_vertex v[6 * RV_SD_MAX_RECTS];
    float colors[MFWS_CPROG_FLOATS];
    const PectinCopyPlan plan = pectin_metal_copy_rects(surfaces, src->_width, src->_height, rects, n, v);
    rv_gpu_copy_apply(&d, dst, MFWS_OP_COPY_CLAMP, plan, v, colors);
    return seq ? mfws_draw_alone((uint32_t)gDev.conn, &d, seq) : mfws_draw((uint32_t)gDev.conn, &d);
}

/* stagedamage: copy 'n' rectangles {x0, y0, x1, y1} of 'src' to the same place in 'dst' (equal sizes) with
 * the full-surface copy's shader, one texel per pixel. The rest of 'dst' is kept. */
static int rv_gpu_copy_rects(PectinV3DTexture *src, PectinV3DTexture *dst, int rects[][4], int n) {
    if (n > 0 && n <= RV_SD_MAX_RECTS) {
        const int done = rv_gpu_copy_same_place(src, dst, rects, n, NULL);
        if (done) rv_tex_mark_gpu_wrote(dst, gIsWindowServer ? 1 : 0);
        return done;
    }
    return n <= 0 && mfws_enabled() && gDev.conn && src && dst;
}

/* The whole surface, as a job of its own from another thread than the one that draws the desktop (mfws_draw_alone).
 * What the driver knows about its textures is that thread's, so 'dst' has to be a wrapper that only the caller uses. */
static int rv_gpu_copy_alone(PectinV3DTexture *src, PectinV3DTexture *dst, uint64_t *seq) {
    int all[1][4] = { { 0, 0, (int)dst->_width, (int)dst->_height } };
    return rv_gpu_copy_same_place(src, dst, all, 1, seq);
}

/* onepass: 'dst' is the BGRA copy of the display surface 'src' */
static void rv_gpu_onepass_pair(PectinV3DTexture *src, PectinV3DTexture *dst) {
    struct mfws_surface s, t;
    if (rv_gpu_surface(&s, src, 1, NULL) && rv_gpu_surface(&t, dst, 1, NULL)) mfws_onepass_pair(&s, &t);
}
/* Convert in the open job. rects, n as from rv_sd_take (n < 0: everything). 0: not done. */
static int rv_gpu_onepass(PectinV3DTexture *src, PectinV3DTexture *dst, int rects[][4], int n) {
    struct mfws_surface s;
    if (!rv_gpu_surface(&s, src, 1, NULL)) return 0;
    int all[1][4] = { { 0, 0, (int)src->_width, (int)src->_height } };
    if (!mfws_onepass(&s, dst->_boHandle, n < 0 ? all : rects, n < 0 ? 1 : n)) return 0;
    rv_tex_mark_gpu_wrote(dst, gIsWindowServer ? 1 : 0);
    return 1;
}

/* Copy the tiles around the changed rectangles as a job of its own, without a shader. 0: not done. */
static int rv_gpu_copy_tiles(PectinV3DTexture *src, PectinV3DTexture *dst, int rects[][4], int n) {
    struct mfws_surface s, t;
    if (!mfws_enabled() || !rv_gpu_surface(&s, src, 1, NULL) || !rv_gpu_surface(&t, dst, 1, NULL) ||
        !mfws_copy_tiles(&s, &t, rects, n)) return 0;
    rv_tex_mark_gpu_wrote(dst, gIsWindowServer ? 1 : 0);
    return 1;
}

static int rv_gpu_copy_quad(PectinV3DTexture *src, PectinV3DTexture *dst,
                            int dx, int dy, int w, int h,
                            float u0, float v0, float u1, float v1,
                            const float copy_rc[4], int copy_edge) {
    return rv_gpu_copy_quad_ex(src, dst, dx, dy, w, h, u0, v0, u1, v1, copy_rc, copy_edge, MFWS_BLEND_NONE);
}

__attribute__((unused))
static BOOL rv_gpu_blit_tex(PectinV3DTexture *src, NSUInteger sx, NSUInteger sy, NSUInteger w, NSUInteger h,
                            PectinV3DTexture *dst, NSUInteger dx, NSUInteger dy) {
    if (!mfws_enabled() || !gDev.conn || !src || !dst || src == dst ||
        src->_contents == dst->_contents || dst->_ioLockOpts == 1u) return NO;
    const PectinCopyBlitPlan plan = pectin_metal_copy_blit((PectinCopyBlit){
        .source_size = { src->_width, src->_height }, .target_size = { dst->_width, dst->_height },
        .source_origin = { sx, sy }, .target_origin = { dx, dy }, .extent = { w, h },
        .source_pixel = src->_pixelFormat, .target_pixel = dst->_pixelFormat,
    });
    if (plan.action != PectinCopyDraw) return plan.action == PectinCopyEmpty;
    const PectinCopyQuad *q = &plan.quad;
    return rv_gpu_copy_quad_ex(src, dst, q->area[0], q->area[1], q->area[2], q->area[3],
                               q->uv[0], q->uv[1], q->uv[2], q->uv[3], q->clamp, q->edge, q->blend) ? YES : NO;
}

_Static_assert(MFWS_OP_COPY_CLAMP == 19 && MFWS_OP_CS_CAP_DS == 21 && MFWS_OP_CS_BLUR == 22 &&
               MFWS_OP_HDR_BACKDROP_QUARTER == 23 && MFWS_BLEND_SOVER == 1,
               "WindowServer compute operations");
_Static_assert(sizeof(((struct mfws_draw *)0)->blur_off) == 64 && sizeof(((struct mfws_draw *)0)->blur_w) == 32,
               "WindowServer blur tap storage");

static int rv_gpu_kernel(PectinKernel kernel, PectinV3DTexture *src, PectinV3DTexture *dst,
                         const uint8_t *u, NSUInteger ul, const uint8_t *u9, NSUInteger ul9,
                         MTLSize grid, MTLSize group) {
    if (!mfws_enabled() || !gDev.conn || !src || !dst || !src->_contents || !dst->_contents ||
        src->_contents == dst->_contents) return 0;
    const PectinKernelTextures textures = {
        .source_size = { src->_width, src->_height }, .target_size = { dst->_width, dst->_height },
        .source_pixel = src->_pixelFormat, .target_pixel = dst->_pixelFormat,
        .grid = { grid.width, grid.height, grid.depth }, .group = { group.width, group.height, group.depth },
        .locked = kernel.kind != PectinKernelCapture && dst->_ioLockOpts == 1u,
        .tint = kernel.kind == PectinKernelCapture && dst->_tint != NULL,
    };
    struct mfws_vertex vertices[6];
    const PectinKernelPlan plan = pectin_metal_kernel_plan(kernel, textures, u, ul, u9, ul9, vertices);
    if (!plan.operation) return 0;
    /* Ordinary capture also enters the quad copy's availability check, even for empty copies. */
    if (plan.operation == MFWS_OP_COPY_CLAMP && (!mfws_enabled() || !gDev.conn || src == dst ||
        src->_contents == dst->_contents || dst->_ioLockOpts == 1u)) return 0;
    if (plan.empty) return 1;
    if (plan.operation == MFWS_OP_HDR_BACKDROP_QUARTER && rv_cs_dirty(dst->_contents) && plan.needs_clean)
        return 0;

    struct mfws_draw d;
    memset(&d, 0, sizeof(d));
    if (plan.operation == MFWS_OP_CS_BLUR) {
        /* Preserve the complete tap arrays including inactive lanes before binding can wait. */
        memcpy(d.blur_off, u, sizeof(d.blur_off));
        memcpy(d.blur_w, u + 64, sizeof(d.blur_w));
        d.blur_taps = plan.mode;
        d.blur_div_a = plan.divide_alpha;
        d.blur_edr = plan.exposure;
    } else if (plan.operation == MFWS_OP_CS_CAP_DS) {
        memcpy(d.blur_off, plan.offsets, sizeof(plan.offsets));
        memcpy(d.blur_w, plan.weights, sizeof(plan.weights));
    }
    if (!rv_gpu_surface(&d.dst, dst, 1, NULL) || !rv_gpu_surface(&d.tex[0], src, 0, NULL)) return 0;
    float colors[MFWS_CPROG_FLOATS];
    rv_gpu_copy_apply(&d, dst, plan.operation, plan.draw, vertices, colors);
    if (!mfws_draw((uint32_t)gDev.conn, &d)) return 0;
    rv_tex_mark_gpu_wrote(dst, gIsWindowServer ? 1 : 0);
    return 1;
}
