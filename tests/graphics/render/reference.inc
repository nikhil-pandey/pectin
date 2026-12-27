/* Original mfcs.c at 6867c23. Pipeline and draw bodies below are narrowed
 * to a single attachment, attribute or primitive, without BO and NIR access. */
/* MTLVertexFormat -> attribute type and component count (0 = unsupported) */
static unsigned
rp_vertex_format(uint8_t f, uint8_t *type)
{
   switch (f) {
   case 28: *type = MF_ATTR_FLOAT; return 1;
   case 29: *type = MF_ATTR_FLOAT; return 2;
   case 30: *type = MF_ATTR_FLOAT; return 3;
   case 31: *type = MF_ATTR_FLOAT; return 4;
   case 53: *type = MF_ATTR_HALF; return 1;
   case 25: *type = MF_ATTR_HALF; return 2;
   case 26: *type = MF_ATTR_HALF; return 3;
   case 27: *type = MF_ATTR_HALF; return 4;
   case 45: *type = MF_ATTR_UBYTE; return 1;
   case 1:  *type = MF_ATTR_UBYTE; return 2;
   case 2:  *type = MF_ATTR_UBYTE; return 3;
   case 3:  *type = MF_ATTR_UBYTE; return 4;
   case 46: *type = MF_ATTR_BYTE; return 1;
   case 4:  *type = MF_ATTR_BYTE; return 2;
   case 5:  *type = MF_ATTR_BYTE; return 3;
   case 6:  *type = MF_ATTR_BYTE; return 4;
   case 47: *type = MF_ATTR_UBYTE_NORM; return 1;
   case 7:  *type = MF_ATTR_UBYTE_NORM; return 2;
   case 8:  *type = MF_ATTR_UBYTE_NORM; return 3;
   case 9:  *type = MF_ATTR_UBYTE_NORM; return 4;
   case 48: *type = MF_ATTR_BYTE_NORM; return 1;
   case 10: *type = MF_ATTR_BYTE_NORM; return 2;
   case 11: *type = MF_ATTR_BYTE_NORM; return 3;
   case 12: *type = MF_ATTR_BYTE_NORM; return 4;
   case 49: *type = MF_ATTR_USHORT; return 1;
   case 13: *type = MF_ATTR_USHORT; return 2;
   case 14: *type = MF_ATTR_USHORT; return 3;
   case 15: *type = MF_ATTR_USHORT; return 4;
   case 50: *type = MF_ATTR_SHORT; return 1;
   case 16: *type = MF_ATTR_SHORT; return 2;
   case 17: *type = MF_ATTR_SHORT; return 3;
   case 18: *type = MF_ATTR_SHORT; return 4;
   case 51: *type = MF_ATTR_USHORT_NORM; return 1;
   case 19: *type = MF_ATTR_USHORT_NORM; return 2;
   case 20: *type = MF_ATTR_USHORT_NORM; return 3;
   case 21: *type = MF_ATTR_USHORT_NORM; return 4;
   case 52: *type = MF_ATTR_SHORT_NORM; return 1;
   case 22: *type = MF_ATTR_SHORT_NORM; return 2;
   case 23: *type = MF_ATTR_SHORT_NORM; return 3;
   case 24: *type = MF_ATTR_SHORT_NORM; return 4;
   case 40: *type = MF_ATTR_INT2101010_NORM; return 4;
   case 41: *type = MF_ATTR_UINT2101010_NORM; return 4;
   case 36: *type = MF_ATTR_UINT; return 1;
   case 37: *type = MF_ATTR_UINT; return 2;
   case 38: *type = MF_ATTR_UINT; return 3;
   case 39: *type = MF_ATTR_UINT; return 4;
   case 32: *type = MF_ATTR_INT; return 1;
   case 33: *type = MF_ATTR_INT; return 2;
   case 34: *type = MF_ATTR_INT; return 3;
   case 35: *type = MF_ATTR_INT; return 4;
   default: return 0;
   }
}

/* MTLBlendFactor -> V3D_BLEND_FACTOR_* (0xff = no V3D equivalent) */
static uint8_t
rp_blend_factor(uint8_t f)
{
   static const uint8_t map[15] = {
      0 /* zero */, 1 /* one */, 2 /* src colour */, 3, 6 /* src alpha */, 7, 4 /* dst colour */, 5,
      8 /* dst alpha */, 9, 14 /* src alpha saturated */, 10 /* blend colour */, 11, 12 /* blend alpha */, 13,
   };
   return f < 15 ? map[f] : 0xff;
}

/* MTLBlendFactor -> PIPE_BLENDFACTOR_*, for blending in the shader */
static uint8_t
rp_software_blend_factor(uint8_t f)
{
   static const uint8_t map[19] = {
      PIPE_BLENDFACTOR_ZERO, PIPE_BLENDFACTOR_ONE, PIPE_BLENDFACTOR_SRC_COLOR, PIPE_BLENDFACTOR_INV_SRC_COLOR,
      PIPE_BLENDFACTOR_SRC_ALPHA, PIPE_BLENDFACTOR_INV_SRC_ALPHA, PIPE_BLENDFACTOR_DST_COLOR,
      PIPE_BLENDFACTOR_INV_DST_COLOR, PIPE_BLENDFACTOR_DST_ALPHA, PIPE_BLENDFACTOR_INV_DST_ALPHA,
      PIPE_BLENDFACTOR_SRC_ALPHA_SATURATE, PIPE_BLENDFACTOR_CONST_COLOR, PIPE_BLENDFACTOR_INV_CONST_COLOR,
      PIPE_BLENDFACTOR_CONST_ALPHA, PIPE_BLENDFACTOR_INV_CONST_ALPHA, PIPE_BLENDFACTOR_SRC1_COLOR,
      PIPE_BLENDFACTOR_INV_SRC1_COLOR, PIPE_BLENDFACTOR_SRC1_ALPHA, PIPE_BLENDFACTOR_INV_SRC1_ALPHA,
   };
   return f < 19 ? map[f] : PIPE_BLENDFACTOR_ONE;
}

/* The tile buffer keeps an alpha for some formats that have none: blending reads 1. */
static uint8_t
reference_target_factor(enum mf_format format, uint8_t f)
{
   if ((format == MF_FORMAT_RG11B10F || format == MF_FORMAT_RGB565 || format == MF_FORMAT_R8_UNORM ||
        format == MF_FORMAT_RG8_UNORM) && f >= 8 && f <= 10)
      f = f == 8;
   return rp_blend_factor(f);
}

/* MTLStencilOperation -> V3D (Keep and Zero are swapped) */
static uint8_t
rp_stencil_op(uint8_t op)
{
   return op == 0 ? MF_STENCIL_KEEP : op == 1 ? MF_STENCIL_ZERO : op;
}

static uint8_t
rp_prim(uint8_t mtl, bool *ok)
{
   *ok = true;
   switch (mtl) {
   case 0: return MF_PRIM_POINTS;
   case 1: return MF_PRIM_LINES;
   case 2: return MF_PRIM_LINE_STRIP;
   case 3: return MF_PRIM_TRIANGLES;
   case 4: return MF_PRIM_TRIANGLE_STRIP;
   default: *ok = false; return 0;
   }
}


static uint8_t
reference_scaled(uint8_t type)
{
   static const uint8_t scaled[] = {
      [MF_ATTR_UBYTE] = MF_ATTR_UBYTE_SCALED,   [MF_ATTR_BYTE] = MF_ATTR_BYTE_SCALED,
      [MF_ATTR_USHORT] = MF_ATTR_USHORT_SCALED, [MF_ATTR_SHORT] = MF_ATTR_SHORT_SCALED,
      [MF_ATTR_UINT] = MF_ATTR_UINT_SCALED,     [MF_ATTR_INT] = MF_ATTR_INT_SCALED,
   };
   return type < sizeof(scaled) ? scaled[type] : 0;
}

static uint8_t
reference_mode(const struct mfrp_color_desc *c, enum mf_format format, unsigned i, bool msaa,
               bool alpha_to_one, bool blendable)
{
   if (format == MF_FORMAT_BGR10_XR && (i || msaa || c->blend || alpha_to_one))
      return PECTIN_BLEND_INVALID_XR;
   if (c->blend && (c->src_rgb > 18 || c->dst_rgb > 18 || c->src_a > 18 || c->dst_a > 18 || c->op_rgb > 4 ||
                    c->op_a > 4))
      return PECTIN_BLEND_INVALID_FACTOR_OR_OP;
   const bool no_alpha = (format == MF_FORMAT_R16F || format == MF_FORMAT_RG16F) &&
                         (c->src_rgb == 4 || c->src_rgb == 5 || c->dst_rgb == 4 || c->dst_rgb == 5);
   if (c->blend && (!blendable || no_alpha || c->src_rgb > 14 || c->dst_rgb > 14 || c->src_a > 14 || c->dst_a > 14))
      return PECTIN_BLEND_SOFTWARE;
   return PECTIN_BLEND_HARDWARE;
}

static struct pectin_shader_blend
reference_shader(const struct mfrp_color_desc *c)
{
   struct pectin_shader_blend blend;
   const bool on = c->blend;
   blend.src_rgb = on ? rp_software_blend_factor(c->src_rgb) : PIPE_BLENDFACTOR_ONE;
   blend.dst_rgb = on ? rp_software_blend_factor(c->dst_rgb) : PIPE_BLENDFACTOR_ZERO;
   blend.op_rgb = on ? c->op_rgb : PIPE_BLEND_ADD;   /* MTLBlendOperation has the same order */
   blend.src_a = on ? rp_software_blend_factor(c->src_a) : PIPE_BLENDFACTOR_ONE;
   blend.dst_a = on ? rp_software_blend_factor(c->dst_a) : PIPE_BLENDFACTOR_ZERO;
   blend.op_a = on ? c->op_a : PIPE_BLEND_ADD;
   return blend;
}

static struct mf_draw_rt
reference_draw(const struct mfrp_color_desc *c, enum mf_format format, bool software)
{
   struct mf_draw_rt rt = {0};
   if (!c->pixel_format)
      return rt;
   rt.write_mask = (uint8_t)(((c->write_mask >> 3) & 1) | ((c->write_mask >> 1) & 2) |
                                 ((c->write_mask << 1) & 4) | ((c->write_mask << 3) & 8));
   if (format == MF_FORMAT_BGR10_XR)
      rt.write_mask = (c->write_mask & 14u) ? 1 : 0;
   rt.blend = c->blend != 0 && !software;
   rt.src_rgb = reference_target_factor(format, c->src_rgb);
   rt.dst_rgb = reference_target_factor(format, c->dst_rgb);
   rt.mode_rgb = c->op_rgb;
   rt.src_a = reference_target_factor(format, c->src_a);
   rt.dst_a = reference_target_factor(format, c->dst_a);
   rt.mode_a = c->op_a;
   return rt;
}

static struct pectin_primitive
reference_primitive(struct pectin_shader_io io, uint8_t metal, bool vertex_only,
                    uint8_t fill_mode, bool flip_point_coord, uint8_t restart)
{
   bool ok;
   const uint8_t prim = rp_prim(vertex_only ? 0 : metal, &ok);
   if (!ok)
      return (struct pectin_primitive){ .kind = UINT8_MAX };
   struct pectin_primitive key = { .kind = prim };
   if (io.writes_layer)
      key.layer_prim = 1 + (prim == MF_PRIM_POINTS ? MF_GS_PRIM_POINTS
                            : prim == MF_PRIM_LINES || prim == MF_PRIM_LINE_STRIP ? MF_GS_PRIM_LINES
                            : prim == MF_PRIM_TRIANGLE_STRIP                     ? MF_GS_PRIM_TRIANGLE_STRIP
                                                                                  : MF_GS_PRIM_TRIANGLES);
   key.points = (prim == MF_PRIM_POINTS || fill_mode == 2) && (io.writes_point_size || io.reads_point_coord)
                   ? 1 + (flip_point_coord && io.reads_point_coord) : 0;
   key.restart = restart ? restart == 2 : metal == 2 || metal == 4;
   return key;
}

/* rp_cover_draw's coordinate calculation from 20fd91c with packed test inputs. */
static bool
reference_coverage(struct pectin_coverage *result, const struct pectin_transform *transform,
                   uint32_t width, uint32_t height, unsigned n, bool strip, const struct pectin_position *positions)
{
   const float *m = transform->m;
   /* Require an affine 2D transform with exactly unit w. No perspective
    * division or positional displacement by z. */
   if (m[3] != 0 || m[7] != 0 || m[11] != 0 || m[15] != 1 || m[8] != 0 || m[9] != 0)
      return false;
   for (unsigned j = 0; j < 16; ++j)
      if (!(m[j] >= -8 && m[j] <= 8))
         return false;
   struct mf_rect rects[64];
   unsigned count = 0;
   double lo[2] = {0}, hi[2] = {0};
   for (unsigned i = 0; i < n; ++i) {
      const float *v = positions[i].v;
      /* Bound source magnitudes as well as products. Flush-to-zero of
       * tiny scales cannot move a vertex by a pixel in this domain. */
      if (v[3] != 1 || !(v[0] >= -65536 && v[0] <= 65536 && v[1] >= -65536 && v[1] <= 65536 &&
                         v[2] >= -8192 && v[2] <= 8192))
         return false;
      for (unsigned j = 0; j < 2; ++j) {
         const double a = (double)m[j] * v[0], b = (double)m[j + 4] * v[1];
         if (!(a >= -8 && a <= 8 && b >= -8 && b <= 8))
            return false;
         const double clip = a + b + m[j + 12];
         if (!(clip >= -2 && clip <= 2))
            return false;
         const double pos = j ? (1 - clip) * 0.5 * height : (1 + clip) * 0.5 * width;
         if (i == 0 || (!strip && i % 3 == 0)) {
            lo[j] = hi[j] = pos;
         } else {
            if (pos < lo[j]) lo[j] = pos;
            if (pos > hi[j]) hi[j] = pos;
         }
      }
      if (strip ? i + 1 == n : i % 3 == 2) {
         /* Absolute terms sum to at most 24, hence float rounding is
          * below 24*4*2^-23*4096 < 0.05 pixels. Round outward and pad
          * for viewport conversion and subpixel rasterization. */
         rects[count++] = (struct mf_rect){
            (int)(lo[0] - 2), (int)(lo[1] - 2), (int)(hi[0] + 3), (int)(hi[1] + 3)
         };
      }
   }
   result->count = count;
   memcpy(result->rects, rects, count * sizeof(*rects));
   return true;
}

/* Fragment specialization from mfcs.c at 4a3868b with NIR and buffer access factored out. */
struct reference_pipeline {
   struct rp_field field[RP_MAX_FIELDS];
   uint32_t nfields, nvalue_variants;
   struct rp_wanted wanted[8];
};

static int
rp_find_field(const struct reference_pipeline *p, uint64_t buffer, uint64_t offset, unsigned bytes)
{
   for (uint32_t i = 0; i < p->nfields; i++)
      if (p->field[i].buffer == buffer && p->field[i].offset == offset && p->field[i].bytes == bytes)
         return (int)i;
   return -1;
}

static void
reference_record(struct reference_pipeline *p, uint64_t buffer, uint64_t at, unsigned bytes, unsigned components)
{
   for (unsigned c = 0; c < components; c++) {
      const uint64_t offset = at + c * bytes;
      if (buffer < MFCS_MAX_BUFFERS && offset < 4096 && bytes && bytes <= 4 && p->nfields < RP_MAX_FIELDS &&
          rp_find_field(p, buffer, offset, bytes) < 0)
         p->field[p->nfields++] = (struct rp_field){ (uint16_t)offset, (uint8_t)buffer, (uint8_t)bytes };
   }
}

static bool
reference_pack(const struct reference_pipeline *p, const uint32_t *words, uint8_t *values)
{
   bool any = false;
   for (uint32_t i = 0; i < p->nfields; i++) {
      const struct rp_field *f = &p->field[i];
      uint32_t v = words[i];
      const enum rp_value x = !v                                                               ? RP_ZERO
                              : (f->bytes == 4 && v == 0x3f800000) || (f->bytes == 2 && v == 0x3c00) ? RP_ONE_FLOAT
                              : v == 1                                                         ? RP_ONE_INT
                                                                                               : RP_ANY;
      values[i / 4] |= (uint8_t)(x << i % 4 * 2);
      any |= x != RP_ANY;
   }
   return any;
}

/* Whether to make a version for these values: not for ones that appear once and are gone. */
static bool
rp_want_values_locked(struct reference_pipeline *p, const uint8_t values[RP_MAX_FIELDS / 4])
{
   enum { ENOUGH_DRAWS = 8, MAX_VERSIONS = 16 };
   if (p->nvalue_variants >= MAX_VERSIONS)
      return false;
   unsigned at = 0;
   for (unsigned i = 0; i < 8; i++) {
      if (p->wanted[i].draws && !memcmp(p->wanted[i].values, values, sizeof(p->wanted[i].values))) {
         if (++p->wanted[i].draws < ENOUGH_DRAWS)
            return false;
         p->wanted[i].draws = 0;
         p->nvalue_variants++;
         return true;
      }
      if (p->wanted[i].draws < p->wanted[at].draws)
         at = i;
   }
   memcpy(p->wanted[at].values, values, sizeof(p->wanted[at].values));
   p->wanted[at].draws = 1;
   return false;
}

/* In-process and persistent pipeline key bytes from mfcs.c at 802c3b6. */
/* the bytes that make two deferred pipeline descriptions the same pipeline */
struct rp_keybuf {
   uint8_t *b;
   size_t n, cap;
   bool oom;
};

static void
rp_kb_put(struct rp_keybuf *k, const void *p, size_t n)
{
   if (k->oom)
      return;
   if (k->n + n > k->cap) {
      size_t cap = k->cap ? k->cap * 2 : 1024;
      while (cap < k->n + n)
         cap *= 2;
      uint8_t *b = realloc(k->b, cap);
      if (!b) {
         k->oom = true;
         return;
      }
      k->b = b;
      k->cap = cap;
   }
   memcpy(k->b + k->n, p, n);
   k->n += n;
}

#define RP_KB(k, v) rp_kb_put((k), &(v), sizeof(v))

static void
rp_share_key(const struct mfrp_pipeline_desc *d, struct rp_keybuf *k)
{
   RP_KB(k, d->vs_bitcode);
   RP_KB(k, d->vs_size);
   RP_KB(k, d->fs_bitcode);
   RP_KB(k, d->fs_size);
   rp_kb_put(k, d->vs_name ? d->vs_name : "", strlen(d->vs_name ? d->vs_name : "") + 1);
   rp_kb_put(k, d->fs_name ? d->fs_name : "", strlen(d->fs_name ? d->fs_name : "") + 1);
   for (unsigned i = 0; i < MFRP_MAX_RTS; i++) {
      const struct mfrp_color_desc *c = &d->color[i];
      const uint8_t b[8] = { c->blend, c->src_rgb, c->dst_rgb, c->op_rgb, c->src_a, c->dst_a, c->op_a, c->write_mask };
      RP_KB(k, c->pixel_format);
      RP_KB(k, b);
   }
   RP_KB(k, d->depth_format);
   RP_KB(k, d->stencil_format);
   RP_KB(k, d->sample_count);
   const uint8_t f[10] = { d->alpha_to_coverage, d->alpha_to_one, d->rasterization_enabled, d->has_vertex_desc,
                          d->topology_class, d->fs_config, d->opengl, d->logic_op, d->has_sample_mask, d->sample_mask };
   RP_KB(k, f);
   RP_KB(k, d->sample_coverage);
   for (unsigned i = 0; i < MFRP_MAX_ATTRS; i++) {
      RP_KB(k, d->attr[i].format);
      RP_KB(k, d->attr[i].buffer);
      RP_KB(k, d->attr[i].offset);
   }
   for (unsigned i = 0; i < MFCS_MAX_BUFFERS; i++) {
      RP_KB(k, d->layout[i].stride);
      RP_KB(k, d->layout[i].step_function);
      RP_KB(k, d->layout[i].step_rate);
   }
   for (unsigned s = 0; s < 2; s++) {
      const struct mfcs_constants *c = s ? d->fs_constants : d->vs_constants;
      const uint64_t none[2] = { 0, 0 };
      rp_kb_put(k, c ? c->set : none, sizeof(none));
      for (unsigned i = 0; c && i < 128; i++)
         if ((c->set[i >> 6] >> (i & 63)) & 1u)
            rp_kb_put(k, c->bytes[i], 16);
   }
}
#undef RP_KB

/* rp_draw at e0a1237, restricted to the raster fields of the zeroed draw.
 * Expand the old single-face helper using the original operation table. */
static struct mf_stencil_face
reference_stencil(struct mfrp_stencil_face f, uint32_t ref)
{
   return (struct mf_stencil_face){
      f.compare, rp_stencil_op(f.fail), rp_stencil_op(f.depth_fail), rp_stencil_op(f.pass),
      f.read_mask, f.write_mask, (uint8_t)ref,
   };
}

static bool
reference_raster(struct mf_draw *d, const struct mfrp_draw_state *st, const struct mfrp_draw *dr,
                 bool has_zs, bool has_depth, bool has_stencil)
{
   d->vp_x = (float)st->viewport[0];
   d->vp_y = (float)st->viewport[1];
   d->vp_w = (float)st->viewport[2];
   d->vp_h = (float)st->viewport[3];
   d->vp_zmin = (float)st->viewport[4];
   d->vp_zmax = (float)st->viewport[5];
   if (st->has_scissor && (!st->scissor[2] || !st->scissor[3]))
      return false;
   if (st->has_scissor) {
      d->has_scissor = true;
      d->sc_x0 = st->scissor[0];
      d->sc_y0 = st->scissor[1];
      d->sc_x1 = st->scissor[0] + st->scissor[2];
      d->sc_y1 = st->scissor[1] + st->scissor[3];
   }
   d->cull_mode = st->cull_mode == 1 ? MF_CULL_FRONT : st->cull_mode == 2 ? MF_CULL_BACK : MF_CULL_NONE;
   d->front_ccw = st->winding == 1;
   if (has_zs) {
      d->depth_enable = has_depth && (st->depth_compare != 7 || st->depth_write);
      d->depth_write = d->depth_enable && st->depth_write;
      d->depth_func = st->depth_compare;
      d->depth_clamp = st->depth_clamp;
      d->depth_bias_enable = st->depth_bias != 0.0f || st->depth_slope != 0.0f;
      d->depth_bias_units = st->depth_bias;
      d->depth_bias_factor = st->depth_slope;
      d->depth_bias_limit = st->depth_bias_clamp;
      d->depth_bounds_enable = has_depth && st->depth_bounds;
      d->depth_bounds_min = st->depth_bounds_min;
      d->depth_bounds_max = st->depth_bounds_max;
      d->stencil_enable = has_stencil && st->stencil_enabled;
      if (d->stencil_enable) {
         d->stencil_front = reference_stencil(st->stencil_front, st->stencil_ref_front);
         d->stencil_back = reference_stencil(st->stencil_back, st->stencil_ref_back);
         d->stencil_two_sided = memcmp(&d->stencil_front, &d->stencil_back, sizeof(d->stencil_front)) != 0;
      }
   }
   d->provoking_first = !st->provoking_last;
   d->wireframe = st->fill_mode != 0;
   d->wirepoints = st->fill_mode == 2;
   if (dr->indexed)
      d->index_type = dr->index_type == 1 ? MF_INDEX_U32 : MF_INDEX_U16;
   return true;
}
