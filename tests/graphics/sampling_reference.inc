static float smp_lod_min_f(const struct sampler_key *k) { return k->lod_min / (float)SMP_LOD_ONE; }
static float smp_lod_max_f(const struct sampler_key *k) { return (SMP_LOD_TOP - k->lod_max_c) / (float)SMP_LOD_ONE; }

/* Original raw-memory sampling helpers from graphics/compiler/mfcs.c at 5a0441a.
 * Keep the comparison state here since it is no longer part of lower_ctx. */
static nir_def *reference_comparison;
static uint8_t reference_function;

/* Integer texel coordinate under an address mode: the coordinate to read
 * (always inside 0..n-1) and whether the texel is inside (else border). */
static nir_def *
address(nir_builder *b, nir_def *i, nir_def *n, unsigned mode, nir_def **inside)
{
   nir_def *nm1 = nir_iadd_imm(b, n, -1);
   *inside = nir_imm_true(b);
   switch (mode) {
   case MFCS_ADDR_REPEAT: {
      nir_def *r = nir_irem(b, i, n);
      return nir_bcsel(b, nir_ilt_imm(b, r, 0), nir_iadd(b, r, n), r);
   }
   case MFCS_ADDR_MIRROR_REPEAT: {
      nir_def *n2 = nir_ishl_imm(b, n, 1);
      nir_def *r = nir_irem(b, i, n2);
      r = nir_bcsel(b, nir_ilt_imm(b, r, 0), nir_iadd(b, r, n2), r);
      return nir_bcsel(b, nir_ige(b, r, n), nir_isub(b, nir_iadd_imm(b, n2, -1), r), r);
   }
   case MFCS_ADDR_MIRROR_CLAMP_EDGE:
      i = nir_bcsel(b, nir_ilt_imm(b, i, 0), nir_isub(b, nir_imm_int(b, -1), i), i);
      return nir_imin(b, nir_imax(b, i, nir_imm_int(b, 0)), nm1);
   case MFCS_ADDR_CLAMP_ZERO:
   case MFCS_ADDR_CLAMP_BORDER:
      *inside = nir_iand(b, nir_ige_imm(b, i, 0), nir_ilt(b, i, n));
      return nir_imin(b, nir_imax(b, i, nir_imm_int(b, 0)), nm1);
   default:   /* clamp to edge */
      return nir_imin(b, nir_imax(b, i, nir_imm_int(b, 0)), nm1);
   }
}

static nir_def *
border_color(nir_builder *b, const struct fmt_desc *f, const struct sampler_key *s)
{
   if (fmt_is_int(f)) {
      const bool bc = s->addr_s == MFCS_ADDR_CLAMP_BORDER || s->addr_t == MFCS_ADDR_CLAMP_BORDER;
      const int rgb = bc && s->border == MFCS_BORDER_OPAQUE_WHITE;
      return nir_imm_ivec4(b, rgb, rgb, rgb, rgb || (bc && s->border == MFCS_BORDER_OPAQUE_BLACK) || !f->has_alpha);
   }
   if (s->addr_s == MFCS_ADDR_CLAMP_BORDER || s->addr_t == MFCS_ADDR_CLAMP_BORDER) {
      if (s->border == MFCS_BORDER_OPAQUE_WHITE)
         return nir_imm_vec4(b, 1, 1, 1, 1);
      if (s->border == MFCS_BORDER_OPAQUE_BLACK)
         return nir_imm_vec4(b, 0, 0, 0, 1);
   }
   /* transparent black; formats without alpha read alpha 1 (Metal) */
   return nir_imm_vec4(b, 0, 0, 0, f->has_alpha ? 0.0f : 1.0f);
}

/* sample_compare: 1.0 where "reference <func> texel" holds, else 0.0 (in every channel's place;
 * the instruction returns the first) */
static nir_def *
tex_compare(nir_builder *b, const struct lower_ctx *lc, nir_def *v)
{
   if (!reference_comparison)
      return v;
   nir_def *r = reference_comparison, *d = nir_channel(b, v, 0), *c;
   switch (reference_function) {
   case 1: c = nir_flt(b, r, d); break;
   case 2: c = nir_feq(b, r, d); break;
   case 3: c = nir_fge(b, d, r); break;
   case 4: c = nir_flt(b, d, r); break;
   case 5: c = nir_fneu(b, r, d); break;
   case 6: c = nir_fge(b, r, d); break;
   case 7: c = nir_imm_true(b); break;
   default: c = nir_imm_false(b); break;
   }
   nir_def *one = nir_b2f32(b, c);
   return nir_vec4(b, one, one, one, nir_imm_float(b, 1.0f));
}

static nir_def *
texel_at(nir_builder *b, const struct lower_ctx *lc, const struct fmt_desc *f, unsigned t,
         const struct sampler_key *s, nir_def *ix, nir_def *iy, nir_def *w, nir_def *h, nir_def *pitch,
         nir_def *base_off)
{
   nir_def *in_x, *in_y;
   /* Apple GPUs clamp the 4:2:2 formats to the edge under clamp_to_zero / clamp_to_border
    * (measured: r2/host/g422_oracle) */
   const unsigned as = fmt_is_subsampled(f) && (s->addr_s == MFCS_ADDR_CLAMP_ZERO || s->addr_s == MFCS_ADDR_CLAMP_BORDER)
                          ? MFCS_ADDR_CLAMP_EDGE : s->addr_s;
   const unsigned at = fmt_is_subsampled(f) && (s->addr_t == MFCS_ADDR_CLAMP_ZERO || s->addr_t == MFCS_ADDR_CLAMP_BORDER)
                          ? MFCS_ADDR_CLAMP_EDGE : s->addr_t;
   nir_def *x = address(b, ix, w, as, &in_x);
   nir_def *y = address(b, iy, h, at, &in_y);
   nir_def *v = fetch_at(b, lc, f, t, x, y, w, pitch, base_off);
   return tex_compare(b, lc, nir_bcsel(b, nir_iand(b, in_x, in_y), v, border_color(b, f, s)));
}

static nir_def *
sample_level(nir_builder *b, const struct lower_ctx *lc, const struct fmt_desc *f, unsigned t,
             const struct sampler_key *s, nir_def *coord, bool is_1d, bool linear, nir_def *lod_i, nir_def *off,
             nir_def *layer)
{
   nir_def *mp = mip_param(b, lc, t, lod_i);
   nir_def *w = nir_channel(b, mp, 0), *h = is_1d ? nir_imm_int(b, 1) : nir_channel(b, mp, 1);
   nir_def *pitch = nir_channel(b, mp, 2), *base_off = nir_channel(b, mp, 3);
   base_off = layer_off(b, f, base_off, layer, nir_channel(b, mp, 1), pitch);
   nir_def *u = nir_channel(b, coord, 0);
   nir_def *v = is_1d ? nir_imm_float(b, 0.5f) : nir_channel(b, coord, 1);
   if (s->normalized) {
      u = nir_fmul(b, u, nir_u2f32(b, w));
      if (!is_1d)
         v = nir_fmul(b, v, nir_u2f32(b, h));
   }
   if (off) {
      /* Metal's sample(s, coord, offset): an integer texel offset, applied in texels of the level
       * that is read, before filtering and address modes */
      u = nir_fadd(b, u, nir_i2f32(b, nir_channel(b, off, 0)));
      if (!is_1d && off->num_components > 1)
         v = nir_fadd(b, v, nir_i2f32(b, nir_channel(b, off, 1)));
   }
   /* keep the float->int conversion defined for huge or NaN coordinates */
   u = nir_fmin(b, nir_fmax(b, u, nir_imm_float(b, -1e7f)), nir_imm_float(b, 1e7f));
   v = nir_fmin(b, nir_fmax(b, v, nir_imm_float(b, -1e7f)), nir_imm_float(b, 1e7f));
   if (!linear)
      return texel_at(b, lc, f, t, s, nir_f2i32(b, nir_ffloor(b, u)), nir_f2i32(b, nir_ffloor(b, v)),
                      w, h, pitch, base_off);
   u = nir_fadd_imm(b, u, -0.5);
   v = nir_fadd_imm(b, v, -0.5);
   nir_def *fu = nir_ffloor(b, u), *fv = nir_ffloor(b, v);
   nir_def *au = nir_fsub(b, u, fu), *av = nir_fsub(b, v, fv);
   nir_def *x0 = nir_f2i32(b, fu), *y0 = nir_f2i32(b, fv);
   nir_def *x1 = nir_iadd_imm(b, x0, 1), *y1 = nir_iadd_imm(b, y0, 1);
   if (is_1d) {
      nir_def *t0 = texel_at(b, lc, f, t, s, x0, nir_imm_int(b, 0), w, h, pitch, base_off);
      nir_def *t1 = texel_at(b, lc, f, t, s, x1, nir_imm_int(b, 0), w, h, pitch, base_off);
      return nir_flrp(b, t0, t1, au);
   }
   nir_def *t00 = texel_at(b, lc, f, t, s, x0, y0, w, h, pitch, base_off);
   nir_def *t10 = texel_at(b, lc, f, t, s, x1, y0, w, h, pitch, base_off);
   nir_def *t01 = texel_at(b, lc, f, t, s, x0, y1, w, h, pitch, base_off);
   nir_def *t11 = texel_at(b, lc, f, t, s, x1, y1, w, h, pitch, base_off);
   return nir_flrp(b, nir_flrp(b, t00, t10, au), nir_flrp(b, t01, t11, au), av);
}

/* 3D: the two images around r = coord.z * depth (nearest: the one it falls in) under the sampler's
 * r address mode, each filtered in x and y like a 2D level; outside under clamp to zero / border:
 * the border colour */
static nir_def *
sample_3d(nir_builder *b, const struct lower_ctx *lc, const struct fmt_desc *f, unsigned t,
          const struct sampler_key *s, nir_def *coord, bool linear, nir_def *lod_i, nir_def *off)
{
   nir_def *d = tex_layers(b, lc, t, true, lod_i);
   struct sampler_key sr = *s;   /* outside in r: the border colour of r's address mode */
   if (s->addr_r == MFCS_ADDR_CLAMP_BORDER)
      sr.addr_s = MFCS_ADDR_CLAMP_BORDER;
   nir_def *r = nir_channel(b, coord, 2);
   if (s->normalized)
      r = nir_fmul(b, r, nir_u2f32(b, d));
   if (off && off->num_components > 2)
      r = nir_fadd(b, r, nir_i2f32(b, nir_channel(b, off, 2)));
   r = nir_fmin(b, nir_fmax(b, r, nir_imm_float(b, -1e7f)), nir_imm_float(b, 1e7f));
   nir_def *in0, *in1;
   if (!linear) {
      nir_def *z = address(b, nir_f2i32(b, nir_ffloor(b, r)), d, s->addr_r, &in0);
      return nir_bcsel(b, in0, sample_level(b, lc, f, t, s, coord, false, false, lod_i, off, z),
                       tex_compare(b, lc, border_color(b, f, &sr)));
   }
   r = nir_fadd_imm(b, r, -0.5);
   nir_def *fr = nir_ffloor(b, r), *a = nir_fsub(b, r, fr);
   nir_def *z0i = nir_f2i32(b, fr);
   nir_def *z0 = address(b, z0i, d, s->addr_r, &in0), *z1 = address(b, nir_iadd_imm(b, z0i, 1), d, s->addr_r, &in1);
   nir_def *bc = tex_compare(b, lc, border_color(b, f, &sr));
   nir_def *v0 = nir_bcsel(b, in0, sample_level(b, lc, f, t, s, coord, false, true, lod_i, off, z0), bc);
   nir_def *v1 = nir_bcsel(b, in1, sample_level(b, lc, f, t, s, coord, false, true, lod_i, off, z1), bc);
   return nir_flrp(b, v0, v1, a);
}

/* Cube face of direction r (Apple GPUs, measured: tests/mfcs/tex_capture.m): the major axis,
 * X before Y before Z on ties, and the face's (s, t) in [0, 1] - the OpenGL / D3D face table
 * with t down. */
static void
cube_face(nir_builder *b, nir_def *x, nir_def *y, nir_def *z, nir_def **face, nir_def **s, nir_def **t)
{
   nir_def *ax = nir_fabs(b, x), *ay = nir_fabs(b, y), *az = nir_fabs(b, z);
   nir_def *xm = nir_iand(b, nir_fge(b, ax, ay), nir_fge(b, ax, az));
   nir_def *ym = nir_iand(b, nir_inot(b, xm), nir_fge(b, ay, az));
   nir_def *px = nir_fge_imm(b, x, 0.0), *py = nir_fge_imm(b, y, 0.0), *pz = nir_fge_imm(b, z, 0.0);
   *face = nir_bcsel(b, xm, nir_bcsel(b, px, nir_imm_int(b, 0), nir_imm_int(b, 1)),
                     nir_bcsel(b, ym, nir_bcsel(b, py, nir_imm_int(b, 2), nir_imm_int(b, 3)),
                               nir_bcsel(b, pz, nir_imm_int(b, 4), nir_imm_int(b, 5))));
   nir_def *sc = nir_bcsel(b, xm, nir_bcsel(b, px, nir_fneg(b, z), z),
                           nir_bcsel(b, ym, x, nir_bcsel(b, pz, x, nir_fneg(b, x))));
   nir_def *tc = nir_bcsel(b, xm, nir_fneg(b, y), nir_bcsel(b, ym, nir_bcsel(b, py, z, nir_fneg(b, z)), nir_fneg(b, y)));
   nir_def *ma = nir_bcsel(b, xm, ax, nir_bcsel(b, ym, ay, az));
   ma = nir_fmax(b, ma, nir_imm_float(b, 1e-30f));
   *s = nir_fmul_imm(b, nir_fadd_imm(b, nir_fdiv(b, sc, ma), 1.0), 0.5);
   *t = nir_fmul_imm(b, nir_fadd_imm(b, nir_fdiv(b, tc, ma), 1.0), 0.5);
}

/* texel (x, y), both inside, of face 'face' at a level */
static nir_def *
cube_fetch(nir_builder *b, const struct lower_ctx *lc, const struct fmt_desc *f, unsigned t, nir_def *face,
           nir_def *x, nir_def *y, nir_def *n, nir_def *pitch, nir_def *base_off)
{
   return tex_compare(b, lc, fetch_at(b, lc, f, t, x, y, n, pitch, layer_off(b, f, base_off, face, n, pitch)));
}

/* For seamless cube filtering, map taps beyond one edge to the adjacent face.
 * For float and depth formats, a corner tap uses the X face. */
static nir_def *
cube_tap_x(nir_builder *b, const struct lower_ctx *lc, const struct fmt_desc *f, unsigned t, nir_def *face,
           nir_def *x, nir_def *y, nir_def *n, nir_def *pitch, nir_def *base_off)
{
   nir_def *nm1 = nir_iadd_imm(b, n, -1), *zero = nir_imm_int(b, 0);
   nir_def *inx = nir_iand(b, nir_ige_imm(b, x, 0), nir_ilt(b, x, n));
   nir_def *iny = nir_iand(b, nir_ige_imm(b, y, 0), nir_ilt(b, y, n));
   nir_def *cx = nir_imin(b, nir_imax(b, x, zero), nm1), *cy = nir_imin(b, nir_imax(b, y, zero), nm1);
   nir_def *corner = nir_iand(b, nir_inot(b, inx), nir_inot(b, iny));
   nir_def *own = nir_ior(b, nir_iand(b, inx, iny), nir_iand(b, corner, nir_ult_imm(b, face, 2)));
   /* off an edge (a corner of a Y or Z face: across its x edge, onto the X face) */
   nir_def *ry = nir_bcsel(b, corner, cy, y);
   nir_def *fn = nir_u2f32(b, n);
   nir_def *sc = nir_fadd_imm(b, nir_fdiv(b, nir_fmul_imm(b, nir_fadd_imm(b, nir_i2f32(b, x), 0.5), 2.0), fn), -1.0);
   nir_def *tc = nir_fadd_imm(b, nir_fdiv(b, nir_fmul_imm(b, nir_fadd_imm(b, nir_i2f32(b, ry), 0.5), 2.0), fn), -1.0);
   nir_def *one = nir_imm_float(b, 1.0f), *mone = nir_imm_float(b, -1.0f);
   nir_def *nsc = nir_fneg(b, sc), *ntc = nir_fneg(b, tc);
   /* the face table inverted: direction of face coordinates (sc, tc) */
   nir_def *dx = nir_bcsel(b, nir_ieq_imm(b, face, 0), one, nir_bcsel(b, nir_ieq_imm(b, face, 1), mone,
                 nir_bcsel(b, nir_ieq_imm(b, face, 5), nsc, sc)));
   nir_def *dy = nir_bcsel(b, nir_ieq_imm(b, face, 2), one, nir_bcsel(b, nir_ieq_imm(b, face, 3), mone, ntc));
   nir_def *dz = nir_bcsel(b, nir_ieq_imm(b, face, 0), nsc, nir_bcsel(b, nir_ieq_imm(b, face, 1), sc,
                 nir_bcsel(b, nir_ieq_imm(b, face, 2), tc, nir_bcsel(b, nir_ieq_imm(b, face, 3), ntc,
                 nir_bcsel(b, nir_ieq_imm(b, face, 4), one, mone)))));
   nir_def *f2, *s2, *t2;
   cube_face(b, dx, dy, dz, &f2, &s2, &t2);
   nir_def *x2 = nir_imin(b, nir_imax(b, nir_f2i32(b, nir_ffloor(b, nir_fmul(b, s2, fn))), zero), nm1);
   nir_def *y2 = nir_imin(b, nir_imax(b, nir_f2i32(b, nir_ffloor(b, nir_fmul(b, t2, fn))), zero), nm1);
   return nir_bcsel(b, own, cube_fetch(b, lc, f, t, face, cx, cy, n, pitch, base_off),
                    cube_fetch(b, lc, f, t, f2, x2, y2, n, pitch, base_off));
}

/* For 8-bit normalized textures, average the three corner texels instead. */
static bool
cube_corner_mean(const struct fmt_desc *f)
{
   return f->id == F_RGBA8 || f->id == F_BGRA8 || f->id == F_R8 || f->id == F_RG8 || f->id == F_A8;
}

static nir_def *
cube_tap(nir_builder *b, const struct lower_ctx *lc, const struct fmt_desc *f, unsigned t, nir_def *face,
         nir_def *x, nir_def *y, nir_def *n, nir_def *pitch, nir_def *base_off)
{
   if (!cube_corner_mean(f))
      return cube_tap_x(b, lc, f, t, face, x, y, n, pitch, base_off);
   nir_def *nm1 = nir_iadd_imm(b, n, -1), *zero = nir_imm_int(b, 0);
   nir_def *inx = nir_iand(b, nir_ige_imm(b, x, 0), nir_ilt(b, x, n));
   nir_def *iny = nir_iand(b, nir_ige_imm(b, y, 0), nir_ilt(b, y, n));
   nir_def *corner = nir_iand(b, nir_inot(b, inx), nir_inot(b, iny));
   nir_def *cx = nir_imin(b, nir_imax(b, x, zero), nm1), *cy = nir_imin(b, nir_imax(b, y, zero), nm1);
   nir_def *v = cube_tap_x(b, lc, f, t, face, x, y, n, pitch, base_off);
   nir_def *m = nir_fadd(b, cube_fetch(b, lc, f, t, face, cx, cy, n, pitch, base_off),
                         nir_fadd(b, cube_tap_x(b, lc, f, t, face, x, cy, n, pitch, base_off),
                                  cube_tap_x(b, lc, f, t, face, cx, y, n, pitch, base_off)));
   return nir_bcsel(b, corner, nir_fmul_imm(b, m, 1.0 / 3.0), v);
}

/* Cube gathers and linear filtering use eight fractional bits for texel positions. */
static nir_def *
cube_snap(nir_builder *b, nir_def *u)
{
   return nir_fmul_imm(b, nir_fround_even(b, nir_fmul_imm(b, u, 256.0)), 1.0 / 256.0);
}

/* Cube texture sample at a level: nearest reads the texel the direction falls in, linear filters
 * the four around it across face edges. Address modes do not apply (as on Apple GPUs). */
static nir_def *
sample_cube(nir_builder *b, const struct lower_ctx *lc, const struct fmt_desc *f, unsigned t, nir_def *coord,
            bool linear, nir_def *lod_i, nir_def *first)
{
   nir_def *mp = mip_param(b, lc, t, lod_i);
   nir_def *n = nir_channel(b, mp, 0), *pitch = nir_channel(b, mp, 2);
   /* a cube array's cube: its six faces from image 'first' (6 * index) on */
   nir_def *base_off = layer_off(b, f, nir_channel(b, mp, 3), first, n, pitch);
   nir_def *face, *s, *tt;
   cube_face(b, nir_channel(b, coord, 0), nir_channel(b, coord, 1), nir_channel(b, coord, 2), &face, &s, &tt);
   nir_def *fn = nir_u2f32(b, n), *zero = nir_imm_int(b, 0), *nm1 = nir_iadd_imm(b, n, -1);
   nir_def *u = nir_fmul(b, s, fn), *v = nir_fmul(b, tt, fn);
   if (!linear) {
      nir_def *x = nir_imin(b, nir_imax(b, nir_f2i32(b, nir_ffloor(b, u)), zero), nm1);
      nir_def *y = nir_imin(b, nir_imax(b, nir_f2i32(b, nir_ffloor(b, v)), zero), nm1);
      return cube_fetch(b, lc, f, t, face, x, y, n, pitch, base_off);
   }
   u = cube_snap(b, nir_fadd_imm(b, u, -0.5));
   v = cube_snap(b, nir_fadd_imm(b, v, -0.5));
   nir_def *fu = nir_ffloor(b, u), *fv = nir_ffloor(b, v);
   nir_def *au = nir_fsub(b, u, fu), *av = nir_fsub(b, v, fv);
   nir_def *x0 = nir_f2i32(b, fu), *y0 = nir_f2i32(b, fv), *x1 = nir_iadd_imm(b, x0, 1), *y1 = nir_iadd_imm(b, y0, 1);
   nir_def *t00 = cube_tap(b, lc, f, t, face, x0, y0, n, pitch, base_off);
   nir_def *t10 = cube_tap(b, lc, f, t, face, x1, y0, n, pitch, base_off);
   nir_def *t01 = cube_tap(b, lc, f, t, face, x0, y1, n, pitch, base_off);
   nir_def *t11 = cube_tap(b, lc, f, t, face, x1, y1, n, pitch, base_off);
   return nir_flrp(b, nir_flrp(b, t00, t10, au), nir_flrp(b, t01, t11, au), av);
}

/* Array index of a sample: the coordinate's last component, clamped to the images there are
 * (Apple GPUs clamp; measured) */
static nir_def *
sample_layer(nir_builder *b, const struct lower_ctx *lc, const nir_tex_instr *tex, unsigned t, nir_def *coord)
{
   if (!tex->is_array)
      return NULL;
   nir_def *l = nir_channel(b, coord, tex->coord_components - 1);
   l = nir_f2i32(b, nir_fround_even(b, nir_fmax(b, l, nir_imm_float(b, 0.0f))));
   return nir_umin(b, l, nir_iadd_imm(b, tex_layers(b, lc, t, false, NULL), -1));
}

/* First image of the cube a cube-array sample reads: 6 x the array index (the coordinate's fourth
 * component, rounded and clamped to the cubes there are, as for 2D arrays); NULL for a cube */
static nir_def *
cube_first(nir_builder *b, const struct lower_ctx *lc, const nir_tex_instr *tex, unsigned t, nir_def *coord)
{
   if (!tex->is_array)
      return NULL;
   nir_def *l = nir_channel(b, coord, 3);
   l = nir_f2i32(b, nir_fround_even(b, nir_fmax(b, l, nir_imm_float(b, 0.0f))));
   nir_def *cubes = nir_umax(b, nir_udiv_imm(b, tex_layers(b, lc, t, false, NULL), 6), nir_imm_int(b, 1));
   return nir_imul_imm(b, nir_umin(b, l, nir_iadd_imm(b, cubes, -1)), 6);
}

/* gather from a cube (array): component 'comp' (or the comparison) of the four texels linear
 * filtering reads - across face edges as sample does (cube_tap) - in Apple's gather order
 * (x0, y1), (x1, y1), (x1, y0), (x0, y0) of the face the direction selects; level 0 */
static nir_def *
gather_cube(nir_builder *b, const struct lower_ctx *lc, const nir_tex_instr *tex, const struct fmt_desc *f,
            unsigned t, nir_def *coord)
{
   nir_def *mp = mip_param(b, lc, t, NULL);
   nir_def *n = nir_channel(b, mp, 0), *pitch = nir_channel(b, mp, 2);
   nir_def *base_off = layer_off(b, f, nir_channel(b, mp, 3), cube_first(b, lc, tex, t, coord), n, pitch);
   nir_def *face, *s, *tt;
   cube_face(b, nir_channel(b, coord, 0), nir_channel(b, coord, 1), nir_channel(b, coord, 2), &face, &s, &tt);
   nir_def *fn = nir_u2f32(b, n);
   nir_def *u = cube_snap(b, nir_fadd_imm(b, nir_fmul(b, s, fn), -0.5));
   nir_def *v = cube_snap(b, nir_fadd_imm(b, nir_fmul(b, tt, fn), -0.5));
   nir_def *x0 = nir_f2i32(b, nir_ffloor(b, u)), *y0 = nir_f2i32(b, nir_ffloor(b, v));
   nir_def *x1 = nir_iadd_imm(b, x0, 1), *y1 = nir_iadd_imm(b, y0, 1);
   const unsigned c = reference_comparison ? 0 : tex->component;
   nir_def *g[4] = {
      nir_channel(b, cube_tap(b, lc, f, t, face, x0, y1, n, pitch, base_off), c),
      nir_channel(b, cube_tap(b, lc, f, t, face, x1, y1, n, pitch, base_off), c),
      nir_channel(b, cube_tap(b, lc, f, t, face, x1, y0, n, pitch, base_off), c),
      nir_channel(b, cube_tap(b, lc, f, t, face, x0, y0, n, pitch, base_off), c),
   };
   return nir_vec(b, g, 4);
}

/* One level of any texture type: 1D / 2D (arrays: the image of the array index), 3D, cube (array) */
static nir_def *
sample_any(nir_builder *b, const struct lower_ctx *lc, const nir_tex_instr *tex, const struct fmt_desc *f,
           unsigned t, const struct sampler_key *s, nir_def *coord, bool linear, nir_def *lod_i, nir_def *off)
{
   if (tex->sampler_dim == GLSL_SAMPLER_DIM_3D)
      return sample_3d(b, lc, f, t, s, coord, linear, lod_i, off);
   if (tex->sampler_dim == GLSL_SAMPLER_DIM_CUBE)
      return sample_cube(b, lc, f, t, coord, linear, lod_i, cube_first(b, lc, tex, t, coord));
   return sample_level(b, lc, f, t, s, coord, tex->sampler_dim == GLSL_SAMPLER_DIM_1D, linear, lod_i, off,
                       sample_layer(b, lc, tex, t, coord));
}

/* gather (2D and 2D arrays, level 0): component 'comp' (or the comparison) of the four texels
 * bilinear filtering would use, in the order (x0, y1), (x1, y1), (x1, y0), (x0, y0) (Apple GPUs,
 * measured) */
static nir_def *
gather_2d(nir_builder *b, const struct lower_ctx *lc, const nir_tex_instr *tex, const struct fmt_desc *f,
          unsigned t, const struct sampler_key *s, nir_def *coord, nir_def *off)
{
   nir_def *mp = mip_param(b, lc, t, NULL);
   nir_def *w = nir_channel(b, mp, 0), *h = nir_channel(b, mp, 1), *pitch = nir_channel(b, mp, 2);
   nir_def *base_off = layer_off(b, f, nir_channel(b, mp, 3), sample_layer(b, lc, tex, t, coord), h, pitch);
   nir_def *u = nir_channel(b, coord, 0), *v = nir_channel(b, coord, 1);
   if (s->normalized) {
      u = nir_fmul(b, u, nir_u2f32(b, w));
      v = nir_fmul(b, v, nir_u2f32(b, h));
   }
   if (off) {
      u = nir_fadd(b, u, nir_i2f32(b, nir_channel(b, off, 0)));
      v = nir_fadd(b, v, nir_i2f32(b, nir_channel(b, off, 1)));
   }
   u = nir_fmin(b, nir_fmax(b, nir_fadd_imm(b, u, -0.5), nir_imm_float(b, -1e7f)), nir_imm_float(b, 1e7f));
   v = nir_fmin(b, nir_fmax(b, nir_fadd_imm(b, v, -0.5), nir_imm_float(b, -1e7f)), nir_imm_float(b, 1e7f));
   nir_def *x0 = nir_f2i32(b, nir_ffloor(b, u)), *y0 = nir_f2i32(b, nir_ffloor(b, v));
   nir_def *x1 = nir_iadd_imm(b, x0, 1), *y1 = nir_iadd_imm(b, y0, 1);
   const unsigned c = reference_comparison ? 0 : tex->component;
   nir_def *g[4] = {
      nir_channel(b, texel_at(b, lc, f, t, s, x0, y1, w, h, pitch, base_off), c),
      nir_channel(b, texel_at(b, lc, f, t, s, x1, y1, w, h, pitch, base_off), c),
      nir_channel(b, texel_at(b, lc, f, t, s, x1, y0, w, h, pitch, base_off), c),
      nir_channel(b, texel_at(b, lc, f, t, s, x0, y0, w, h, pitch, base_off), c),
   };
   return nir_vec(b, g, 4);
}

/* The implicit LOD of a fragment function's sample: log2 of the larger footprint (texels per
 * pixel along x or y; cubes: on the face the direction selects) */
static nir_def *
implicit_lod(nir_builder *b, const struct lower_ctx *lc, const nir_tex_instr *tex, unsigned t,
             const struct sampler_key *s, nir_def *coord, bool is_1d)
{
   nir_def *size = nir_u2f32(b, param(b, PARAM_TEX + 16 * (lc->tex_param_base + t), 2));
   nir_def *uv, *scale;
   if (tex->sampler_dim == GLSL_SAMPLER_DIM_CUBE) {
      nir_def *face, *fs, *ft;
      cube_face(b, nir_channel(b, coord, 0), nir_channel(b, coord, 1), nir_channel(b, coord, 2), &face, &fs, &ft);
      uv = nir_vec2(b, fs, ft);
      scale = size;
   } else if (tex->sampler_dim == GLSL_SAMPLER_DIM_3D) {
      uv = nir_trim_vector(b, coord, 3);
      nir_def *dd = nir_u2f32(b, tex_layers(b, lc, t, true, NULL));
      scale = s->normalized ? nir_vec3(b, nir_channel(b, size, 0), nir_channel(b, size, 1), dd)
                            : nir_imm_vec3(b, 1.0f, 1.0f, 1.0f);
   } else {
      uv = is_1d ? nir_channel(b, coord, 0) : nir_trim_vector(b, coord, 2);
      scale = s->normalized ? (is_1d ? nir_channel(b, size, 0) : size) : nir_imm_floatN_t(b, 1.0, 32);
   }
   nir_def *dx = nir_fmul(b, nir_ddx(b, uv), scale), *dy = nir_fmul(b, nir_ddy(b, uv), scale);
   nir_def *rho2 = nir_fmax(b, nir_fdot(b, dx, dx), nir_fdot(b, dy, dy));
   return nir_fmul_imm(b, nir_flog2(b, rho2), 0.5);
}

/* level l0 (NULL: 0), or l0 and l1 mixed by frac (linear mip filter) */
static nir_def *
sample_levels(nir_builder *b, const struct lower_ctx *lc, const nir_tex_instr *tex, const struct fmt_desc *f,
              unsigned t, const struct sampler_key *s, nir_def *coord, bool linear, nir_def *l0, nir_def *l1,
              nir_def *frac, nir_def *off)
{
   nir_def *c0 = sample_any(b, lc, tex, f, t, s, coord, linear, l0, off);
   return l1 ? nir_flrp(b, c0, sample_any(b, lc, tex, f, t, s, coord, linear, l1, off), frac) : c0;
}

/* Apply the shader minimum before the sampler clamps. The maximum wins if the bounds cross.
 * For nearest mip filtering, exact half-level ties select the lower level. */
static nir_def *
sample_filtered(nir_builder *b, const struct lower_ctx *lc, const nir_tex_instr *tex, const struct fmt_desc *f,
                unsigned t, const struct sampler_key *s, nir_def *coord, bool is_1d)
{
   const int oi = nir_tex_instr_src_index(tex, nir_tex_src_offset);
   nir_def *off = oi >= 0 ? tex->src[oi].src.ssa : NULL;
   const int li = nir_tex_instr_src_index(tex, nir_tex_src_lod);
   const int bi = nir_tex_instr_src_index(tex, nir_tex_src_bias);
   const int mi = nir_tex_instr_src_index(tex, nir_tex_src_min_lod);
   nir_def *lod = NULL;   /* NULL: LOD 0 */
   if (tex->op == nir_texop_txl && li >= 0)
      lod = tex->src[li].src.ssa;
   else if (b->shader->info.stage == MESA_SHADER_FRAGMENT && (tex->op == nir_texop_tex || tex->op == nir_texop_txb))
      lod = implicit_lod(b, lc, tex, t, s, coord, is_1d);
   if (tex->op == nir_texop_txb && bi >= 0)
      lod = lod ? nir_fadd(b, lod, tex->src[bi].src.ssa) : tex->src[bi].src.ssa;
   if (mi >= 0)
      lod = nir_fmax(b, lod ? lod : nir_imm_float(b, 0.0f), tex->src[mi].src.ssa);
   const float lmin = smp_lod_min_f(s), lmax = smp_lod_max_f(s);
   nir_def *lc_ = lod ? nir_fmin(b, nir_fmax(b, lod, nir_imm_float(b, lmin)), nir_imm_float(b, lmax))
                      : nir_imm_float(b, lmin);
   const bool const_lod = !lod;
   nir_def *l0 = NULL, *l1 = NULL, *frac = NULL;
   if (s->mip == 1) {
      if (!const_lod || lmin >= 0.5f)
         l0 = nir_f2u32(b, nir_fmax(b, nir_fceil(b, nir_fadd_imm(b, lc_, -0.5)), nir_imm_float(b, 0.0f)));
   } else if (s->mip == 2) {
      if (!const_lod || lmin > 0.0f) {
         nir_def *fl = nir_ffloor(b, lc_);
         l0 = nir_f2u32(b, fl);
         l1 = nir_iadd_imm(b, l0, 1);
         frac = nir_fsub(b, lc_, fl);
         /* Quantize explicit mip blends to 1/64. Derivative-based LODs use the full fraction. */
         if (tex->op == nir_texop_txl)
            frac = nir_fmul_imm(b, nir_ffloor(b, nir_fmul_imm(b, frac, 64.0)), 1.0 / 64.0);
      }
   }
   if (s->min_linear == s->mag_linear)
      return sample_levels(b, lc, tex, f, t, s, coord, s->mag_linear, l0, l1, frac, off);
   if (const_lod)
      return sample_levels(b, lc, tex, f, t, s, coord, lmin > 0.0f ? s->min_linear : s->mag_linear, l0, l1, frac, off);
   return nir_bcsel(b, nir_flt(b, nir_imm_float(b, 0.0f), lc_),
                    sample_levels(b, lc, tex, f, t, s, coord, s->min_linear, l0, l1, frac, off),
                    sample_levels(b, lc, tex, f, t, s, coord, s->mag_linear, l0, l1, frac, off));
}

static nir_def *
reference_sample(nir_builder *b, const struct lower_ctx *lc, const nir_tex_instr *t,
                 const struct fmt_desc *f, unsigned slot, const struct sampler_key *s, nir_def *coord)
{
   const bool is_1d = t->sampler_dim == GLSL_SAMPLER_DIM_1D;
   const bool is_cube = t->sampler_dim == GLSL_SAMPLER_DIM_CUBE;
   nir_def *res;
   if (t->op == nir_texop_lod) {
      const int ci = nir_tex_instr_src_index(t, nir_tex_src_coord);
      nir_def *lod = b->shader->info.stage == MESA_SHADER_FRAGMENT
                        ? implicit_lod(b, lc, t, slot, s, t->src[ci].src.ssa, is_1d) : nir_imm_float(b, 0.0f);
      nir_def *in = nir_fmin(b, nir_fmax(b, lod, nir_imm_float(b, smp_lod_min_f(s))), nir_imm_float(b, smp_lod_max_f(s)));
      nir_def *last = nir_i2f32(b, nir_iadd_imm(b, tex_levels(b, lc, slot), -1));
      res = nir_vec2(b, nir_fmin(b, nir_fmax(b, in, nir_imm_float(b, 0.0f)), last), lod);
      return res;
   }
   const int ri = nir_tex_instr_src_index(t, nir_tex_src_comparator);
   reference_comparison = t->is_shadow && ri >= 0 ? t->src[ri].src.ssa : NULL;
   reference_function = s->compare;
   struct sampler_key near;
   if (fmt_is_int(f)) {   /* integers are never blended: the nearest texel of the nearest level */
      near = *s;
      near.min_linear = near.mag_linear = 0;
      if (near.mip == 2)
         near.mip = 1;
      s = &near;
   }
   if (t->op == nir_texop_tg4 && is_cube) {
      res = gather_cube(b, lc, t, f, slot, coord);
   } else if (t->op == nir_texop_tg4) {
      const int oi = nir_tex_instr_src_index(t, nir_tex_src_offset);
      res = gather_2d(b, lc, t, f, slot, s, coord, oi >= 0 ? t->src[oi].src.ssa : NULL);
   } else {
      res = sample_filtered(b, lc, t, f, slot, s, coord, is_1d);
   }
   return res;
}
