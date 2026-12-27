/* Texture helpers and the texture dispatch in emit_call from
 * graphics/compiler/air2nir.c at b989af5 with texture shape guards.
 * The fixture supplies the operands and records the result. False
 * leaves other calls untouched. */
/* Texture dimension metadata helper for all Metal texture/depth types. */
struct tex_dim_info {
   enum glsl_sampler_dim glsl_dim;
   bool is_array;
   bool is_depth;
   bool has_offset;    /* cube / cube_array have no integer offset operand */
   unsigned base_dims; /* non-array coordinate components (1, 2, or 3) */
};

static struct tex_dim_info
tex_dim_props(int dim)
{
   switch (dim) {
   case MF_AIR_TEX_1D:
      return (struct tex_dim_info){ GLSL_SAMPLER_DIM_1D, false, false, true, 1 };
   case MF_AIR_TEX_1D_ARRAY:
      return (struct tex_dim_info){ GLSL_SAMPLER_DIM_1D, true, false, true, 1 };
   case MF_AIR_TEX_2D:
      return (struct tex_dim_info){ GLSL_SAMPLER_DIM_2D, false, false, true, 2 };
   case MF_AIR_TEX_2D_ARRAY:
      return (struct tex_dim_info){ GLSL_SAMPLER_DIM_2D, true, false, true, 2 };
   case MF_AIR_TEX_3D:
      return (struct tex_dim_info){ GLSL_SAMPLER_DIM_3D, false, false, true, 3 };
   case MF_AIR_TEX_CUBE:
      return (struct tex_dim_info){ GLSL_SAMPLER_DIM_CUBE, false, false, false, 3 };
   case MF_AIR_TEX_CUBE_ARRAY:
      return (struct tex_dim_info){ GLSL_SAMPLER_DIM_CUBE, true, false, false, 3 };
   case MF_AIR_TEX_2D_DEPTH:
      return (struct tex_dim_info){ GLSL_SAMPLER_DIM_2D, false, true, true, 2 };
   case MF_AIR_TEX_2D_ARRAY_DEPTH:
      return (struct tex_dim_info){ GLSL_SAMPLER_DIM_2D, true, true, true, 2 };
   case MF_AIR_TEX_CUBE_DEPTH:
      return (struct tex_dim_info){ GLSL_SAMPLER_DIM_CUBE, false, true, false, 3 };
   case MF_AIR_TEX_CUBE_ARRAY_DEPTH:
      return (struct tex_dim_info){ GLSL_SAMPLER_DIM_CUBE, true, true, false, 3 };
   case MF_AIR_TEX_2D_MS:
      return (struct tex_dim_info){ GLSL_SAMPLER_DIM_MS, false, false, false, 2 };
   case MF_AIR_TEX_2D_MS_DEPTH:
      return (struct tex_dim_info){ GLSL_SAMPLER_DIM_MS, false, true, false, 2 };
   default:
      return (struct tex_dim_info){ GLSL_SAMPLER_DIM_2D, false, false, true, 2 };
   }
}

/* Parse texture dimension suffix ("texture_2d", "texture_2d_array", "texture_3d",
 * "texture_cube", "texture_cube_array", "texture_1d", "texture_1d_array",
 * "depth_2d", "depth_2d_array", "depth_cube", "depth_cube_array", "texture_2d_ms", "depth_2d_ms") with exact
 * boundary check ('.' or '\0'). The multisample arrays (texture_2d_ms_array,
 * depth_2d_ms_array) are not in the table: they fail as unknown intrinsics. */
static int
parse_tex_dim_suffix(const char *s)
{
   static const struct { const char *tag; int dim; } tbl[] = {
      { "texture_2d_array",   MF_AIR_TEX_2D_ARRAY },
      { "texture_1d_array",   MF_AIR_TEX_1D_ARRAY },
      { "texture_cube_array", MF_AIR_TEX_CUBE_ARRAY },
      { "texture_cube",       MF_AIR_TEX_CUBE },
      { "texture_3d",         MF_AIR_TEX_3D },
      { "texture_2d",         MF_AIR_TEX_2D },
      { "texture_1d",         MF_AIR_TEX_1D },
      { "depth_2d_array",     MF_AIR_TEX_2D_ARRAY_DEPTH },
      { "depth_cube_array",   MF_AIR_TEX_CUBE_ARRAY_DEPTH },
      { "depth_cube",         MF_AIR_TEX_CUBE_DEPTH },
      { "depth_2d",           MF_AIR_TEX_2D_DEPTH },
      { "texture_2d_ms",      MF_AIR_TEX_2D_MS },
      { "depth_2d_ms",        MF_AIR_TEX_2D_MS_DEPTH },
   };
   for (unsigned i = 0; i < sizeof(tbl) / sizeof(tbl[0]); i++) {
      size_t n = strlen(tbl[i].tag);
      if (!strncmp(s, tbl[i].tag, n) && (s[n] == '\0' || s[n] == '.' || !strncmp(s + n, "_grad.", 6)))
         return tbl[i].dim;
   }
   return -1;
}

static nir_alu_type
tex_dest_type_from_name(const char *name, bool is_float)
{
   if (is_float)
      return nir_type_float32;
   return strstr(name, ".s.") ? nir_type_int32 : nir_type_uint32;
}

static nir_def *
null_texel(struct texture_context *c, unsigned n, unsigned bits)
{
   if (!nir_num_components_valid(n) ||
       (bits != 1 && bits != 8 && bits != 16 && bits != 32 && bits != 64)) {
      texture_fail(c, "unsupported texture vector shape");
      return NULL;
   }
   return nir_imm_zero(&c->b, n, bits);
}

/* Append an integer array layer (converted to float for sample/gather or kept int for txf) */
static nir_def *
append_coord_layer(struct texture_context *c, nir_def *coord, nir_def *layer, bool as_float)
{
   if (coord->num_components >= 4) {
      texture_fail(c, "unsupported texture vector shape");
      return NULL;
   }
   nir_builder *b = &c->b;
   nir_def *l = as_float ? nir_u2f32(b, nir_u2u32(b, layer)) : nir_u2u32(b, layer);
   unsigned nc = coord->num_components;
   nir_def *comps[4];
   for (unsigned i = 0; i < nc; i++)
      comps[i] = nir_channel(b, coord, i);
   comps[nc] = l;
   return nir_vec(b, comps, nc + 1);
}

/* air.sample_texture_{1d,1d_array,2d,2d_array,3d,cube,cube_array}.*
 * air.sample_depth_{2d,2d_array,cube}.*
 * air.sample_compare_depth_{2d,2d_array,cube}.* */
static nir_def *
sample_tex(struct texture_context *c, LLVMValueRef call, const char *name, int dim, bool is_compare)
{
   const struct tex_dim_info di = tex_dim_props(dim);
   const unsigned nargs = LLVMGetNumArgOperands(call);
   struct texture_value *tex = get_tex(c, LLVMGetOperand(call, 0));
   struct texture_value *smp = texture_get(c, LLVMGetOperand(call, 1));
   /* Depth sample/compare intrinsics have an i32 mode operand at index 2 before coord */
   unsigned idx = di.is_depth ? 3 : 2;
   nir_def *coord = texture_getd(c, LLVMGetOperand(call, idx++));
   nir_def *layer = di.is_array ? texture_getd(c, LLVMGetOperand(call, idx++)) : NULL;
   nir_def *cmp_ref = is_compare ? texture_getd(c, LLVMGetOperand(call, idx++)) : NULL;
   /* gradient2d(dx, dy) and its kind: then the min_lod_clamp, the offset and an i32, no level or bias */
   const bool grad = strstr(name, "_grad.") != NULL;
   nir_def *ddx = grad ? texture_getd(c, LLVMGetOperand(call, idx++)) : NULL;
   nir_def *ddy = grad ? texture_getd(c, LLVMGetOperand(call, idx++)) : NULL;
   LLVMValueRef grad_min_lod = grad ? LLVMGetOperand(call, idx++) : NULL;
   if (c->failed)
      return NULL;
   /* a null texture samples as zero whatever the sampler (may be undef too) */
   if (tex->kind != AV_TEXTURE || (tex->res != ~0u && smp->kind != AV_SAMPLER)) {
      texture_fail(c, "texture sample with non-argument texture/sampler (argument buffers)");
      return NULL;
   }
   nir_builder *b = &c->b;
   LLVMTypeRef ret_st = LLVMTypeOf(call);
   LLVMTypeRef ret_v = LLVMGetTypeKind(ret_st) == LLVMStructTypeKind
      ? LLVMStructGetTypeAtIndex(ret_st, 0) : ret_st;
   unsigned rn = 4, rbits = 32;
   bool rf = true;
   type_shape(ret_v, &rn, &rbits, &rf);
   if (tex->res == ~0u)
      return null_texel(c, rn, rbits);

   LLVMValueRef offset = NULL;
   if (di.has_offset) {
      idx++; /* skip i1 unnormalized/clamp flag */
      offset = idx < nargs ? LLVMGetOperand(call, idx++) : NULL;
   }
   LLVMValueRef is_lod_v = !grad && idx < nargs ? LLVMGetOperand(call, idx++) : NULL;
   LLVMValueRef bias_or_lod = !grad && idx < nargs ? LLVMGetOperand(call, idx++) : NULL;
   /* min_lod_clamp(m), 0 without one */
   LLVMValueRef min_lod_v = grad ? grad_min_lod : idx < nargs ? LLVMGetOperand(call, idx++) : NULL;
   const bool zero_mlc = !min_lod_v || LLVMGetTypeKind(LLVMTypeOf(min_lod_v)) != LLVMFloatTypeKind ||
                         (LLVMIsAConstantFP(min_lod_v) && LLVMConstRealGetDouble(min_lod_v, &(LLVMBool){0}) == 0.0);
   const bool zero_off = !offset || LLVMIsAConstantAggregateZero(offset) ||
                         (LLVMIsAConstantInt(offset) && LLVMConstIntGetZExtValue(offset) == 0);
   const bool zero_bl = !bias_or_lod ||
                        (LLVMIsAConstantFP(bias_or_lod) &&
                         LLVMConstRealGetDouble(bias_or_lod, &(LLVMBool){0}) == 0.0);
   const bool is_explicit_lod = is_lod_v && LLVMIsAConstantInt(is_lod_v) &&
                                LLVMConstIntGetZExtValue(is_lod_v) != 0;
   if (tex->res < 16)
      c->info->texture_dim[tex->res] = (uint8_t)dim;
   if (coord->bit_size == 16)
      coord = nir_f2f32(b, coord);
   unsigned ncoord = di.base_dims;
   if (di.is_array) {
      coord = append_coord_layer(c, coord, layer, true);
      if (!coord)
         return NULL;
      ncoord = di.base_dims + 1;
   }
   const bool non_fs = b->shader->info.stage != MESA_SHADER_FRAGMENT;
   const bool use_txl = !grad && (non_fs || is_explicit_lod);
   const bool use_txb = !grad && !use_txl && !zero_bl;
   unsigned nsrcs = 1 + (!zero_off ? 1 : 0) + (grad ? 2 : (use_txl || use_txb) ? 1 : 0) + (is_compare ? 1 : 0) + (zero_mlc ? 0 : 1);
   nir_tex_instr *t = nir_tex_instr_create(b->shader, nsrcs);
   t->sampler_dim = di.glsl_dim;
   t->is_array = di.is_array;
   t->is_shadow = is_compare;
   t->op = grad ? nir_texop_txd : use_txl ? nir_texop_txl : (use_txb ? nir_texop_txb : nir_texop_tex);
   if (!zero_mlc) {
      nir_def *m = texture_getd(c, min_lod_v);
      if (m && m->bit_size == 16)
         m = nir_f2f32(b, m);
      t->src[nsrcs - 1] = nir_tex_src_for_ssa(nir_tex_src_min_lod, m ? m : nir_imm_float(b, 0.0f));
   }
   t->dest_type = tex_dest_type_from_name(name, rf);
   t->coord_components = ncoord;
   t->texture_index = tex->res;
   t->sampler_index = smp->res;
   unsigned si = 0;
   t->src[si++] = nir_tex_src_for_ssa(nir_tex_src_coord, coord);
   if (is_compare) {
      if (cmp_ref->bit_size == 16)
         cmp_ref = nir_f2f32(b, cmp_ref);
      t->src[si++] = nir_tex_src_for_ssa(nir_tex_src_comparator, cmp_ref);
   }
   if (!zero_off)
      t->src[si++] = nir_tex_src_for_ssa(nir_tex_src_offset, texture_getd(c, offset));
   if (grad) {
      c->has_gradients = true;
      t->src[si++] = nir_tex_src_for_ssa(nir_tex_src_ddx, ddx->bit_size == 16 ? nir_f2f32(b, ddx) : ddx);
      t->src[si++] = nir_tex_src_for_ssa(nir_tex_src_ddy, ddy->bit_size == 16 ? nir_f2f32(b, ddy) : ddy);
   } else if (use_txl) {
      /* kernels (no derivatives) sample at LOD 0: bias(b) adds to it (Apple's GPU, r2u/lod.m:
       * bias and level give the same in a kernel) */
      nir_def *lod = !zero_bl ? texture_getd(c, bias_or_lod) : nir_imm_float(b, 0.0f);
      if (lod && lod->bit_size == 16) lod = nir_f2f32(b, lod);
      t->src[si++] = nir_tex_src_for_ssa(nir_tex_src_lod, lod ? lod : nir_imm_float(b, 0.0f));
   } else if (use_txb) {
      nir_def *bi = texture_getd(c, bias_or_lod);
      if (bi && bi->bit_size == 16) bi = nir_f2f32(b, bi);
      t->src[si++] = nir_tex_src_for_ssa(nir_tex_src_bias, bi ? bi : nir_imm_float(b, 0.0f));
   }
   if (c->failed)
      return NULL;
   nir_def_init(&t->instr, &t->def, is_compare ? 1 : 4, 32);
   nir_builder_instr_insert(b, &t->instr);
   nir_def *res = &t->def;
   if (di.is_depth && !is_compare && rn == 1)
      res = nir_channel(b, res, 0);
   if (rbits == 16)
      res = rf ? nir_f2f16(b, res) : (t->dest_type == nir_type_int32 ? nir_i2i16(b, res) : nir_u2u16(b, res));
   return res;
}

/* air.gather_texture_{2d,2d_array,cube}.*
 * air.gather_depth_{2d,2d_array,cube}.*
 * air.gather_compare_depth_{2d,2d_array,cube}.* */
static nir_def *
gather_tex(struct texture_context *c, LLVMValueRef call, const char *name, int dim, bool is_compare)
{
   const struct tex_dim_info di = tex_dim_props(dim);
   const unsigned nargs = LLVMGetNumArgOperands(call);
   struct texture_value *tex = get_tex(c, LLVMGetOperand(call, 0));
   struct texture_value *smp = texture_get(c, LLVMGetOperand(call, 1));
   unsigned idx = di.is_depth ? 3 : 2;
   nir_def *coord = texture_getd(c, LLVMGetOperand(call, idx++));
   nir_def *layer = di.is_array ? texture_getd(c, LLVMGetOperand(call, idx++)) : NULL;
   nir_def *cmp_ref = is_compare ? texture_getd(c, LLVMGetOperand(call, idx++)) : NULL;
   if (c->failed)
      return NULL;
   if (tex->kind != AV_TEXTURE || (tex->res != ~0u && smp->kind != AV_SAMPLER)) {
      texture_fail(c, "texture gather with non-argument texture/sampler");
      return NULL;
   }
   nir_builder *b = &c->b;
   LLVMTypeRef ret_st = LLVMTypeOf(call);
   LLVMTypeRef ret_v = LLVMGetTypeKind(ret_st) == LLVMStructTypeKind
      ? LLVMStructGetTypeAtIndex(ret_st, 0) : ret_st;
   unsigned rn = 4, rbits = 32;
   bool rf = true;
   type_shape(ret_v, &rn, &rbits, &rf);
   if (tex->res == ~0u)
      return null_texel(c, rn, rbits);

   LLVMValueRef offset = NULL;
   if (di.has_offset) {
      idx++; /* skip i1 clamp/coord flag */
      offset = idx < nargs ? LLVMGetOperand(call, idx++) : NULL;
   }
   unsigned comp = 0;
   if (!di.is_depth && idx < nargs) {
      LLVMValueRef cv = LLVMGetOperand(call, idx++);
      if (LLVMIsAConstantInt(cv))
         comp = (unsigned)LLVMConstIntGetZExtValue(cv) & 3u;
   }
   const bool zero_off = !offset || LLVMIsAConstantAggregateZero(offset) ||
                         (LLVMIsAConstantInt(offset) && LLVMConstIntGetZExtValue(offset) == 0);
   if (tex->res < 16)
      c->info->texture_dim[tex->res] = (uint8_t)dim;
   if (coord->bit_size == 16)
      coord = nir_f2f32(b, coord);
   unsigned ncoord = di.base_dims;
   if (di.is_array) {
      coord = append_coord_layer(c, coord, layer, true);
      if (!coord)
         return NULL;
      ncoord = di.base_dims + 1;
   }
   unsigned nsrcs = 1 + (!zero_off ? 1 : 0) + (is_compare ? 1 : 0);
   nir_tex_instr *t = nir_tex_instr_create(b->shader, nsrcs);
   t->sampler_dim = di.glsl_dim;
   t->is_array = di.is_array;
   t->is_shadow = is_compare;
   t->op = nir_texop_tg4;
   t->component = comp;
   t->dest_type = tex_dest_type_from_name(name, rf);
   t->coord_components = ncoord;
   t->texture_index = tex->res;
   t->sampler_index = smp->res;
   unsigned si = 0;
   t->src[si++] = nir_tex_src_for_ssa(nir_tex_src_coord, coord);
   if (is_compare) {
      if (cmp_ref->bit_size == 16)
         cmp_ref = nir_f2f32(b, cmp_ref);
      t->src[si++] = nir_tex_src_for_ssa(nir_tex_src_comparator, cmp_ref);
   }
   if (!zero_off)
      t->src[si++] = nir_tex_src_for_ssa(nir_tex_src_offset, texture_getd(c, offset));
   if (c->failed)
      return NULL;
   nir_def_init(&t->instr, &t->def, 4, 32);
   nir_builder_instr_insert(b, &t->instr);
   nir_def *res = &t->def;
   if (rbits == 16)
      res = rf ? nir_f2f16(b, res) : (t->dest_type == nir_type_int32 ? nir_i2i16(b, res) : nir_u2u16(b, res));
   return res;
}

/* air.read_texture_{1d,1d_array,2d,2d_array,3d,cube,cube_array,2d_ms}[.i16].*
 * air.read_depth_{2d,2d_array,cube,cube_array,2d_ms}[.i16].*
 * A cube face is read as image 'face' of a 2D array, a cube array's as image 6 * index + face. */
static nir_def *
read_tex(struct texture_context *c, LLVMValueRef call, const char *name, int dim)
{
   const struct tex_dim_info di = tex_dim_props(dim);
   const bool is_cube_face = di.glsl_dim == GLSL_SAMPLER_DIM_CUBE;
   const bool is_ms = di.glsl_dim == GLSL_SAMPLER_DIM_MS;
   const unsigned nargs = LLVMGetNumArgOperands(call);
   struct texture_value *tex = get_tex(c, LLVMGetOperand(call, 0));
   /* op(0)=tex, op(1)=read_sampler, [op(2)=i32 mode if depth], coord, [layer/face], [offset], lod;
    * multisampled: coord, sample, (an i32 1).
    * Shaders from the iOS simulator arrive without the read sampler and the offset. */
   const bool has_sampler = nargs > 1 && LLVMGetTypeKind(LLVMTypeOf(LLVMGetOperand(call, 1))) == LLVMPointerTypeKind;
   unsigned idx = has_sampler ? 2 : 1;
   /* depth coordinates are always vectors, the mode is not */
   if (di.is_depth && idx < nargs && LLVMGetTypeKind(LLVMTypeOf(LLVMGetOperand(call, idx))) != LLVMVectorTypeKind)
      idx++;
   nir_def *coord = texture_getd(c, LLVMGetOperand(call, idx++));
   if (is_ms) {
      nir_def *sample = idx < nargs ? texture_getd(c, LLVMGetOperand(call, idx)) : NULL;
      if (c->failed)
         return NULL;
      if (!tex || tex->kind != AV_TEXTURE || !sample) {
         texture_fail(c, "read of a multisample texture with a non-argument texture or no sample index");
         return NULL;
      }
      nir_builder *b = &c->b;
      LLVMTypeRef ret_st = LLVMTypeOf(call);
      LLVMTypeRef ret_v = LLVMGetTypeKind(ret_st) == LLVMStructTypeKind ? LLVMStructGetTypeAtIndex(ret_st, 0) : ret_st;
      unsigned rn = 4, rbits = 32;
      bool rf = true;
      type_shape(ret_v, &rn, &rbits, &rf);
      if (tex->res == ~0u)
         return null_texel(c, rn, rbits);
      if (tex->res < 16)
         c->info->texture_dim[tex->res] = (uint8_t)dim;
      if (coord->bit_size != 32)
         coord = nir_u2u32(b, coord);
      /* the sample of pixel 'coord' (the back end knows the samples' layout) */
      nir_tex_instr *t = nir_tex_instr_create(b->shader, 2);
      t->sampler_dim = GLSL_SAMPLER_DIM_MS;
      t->op = nir_texop_txf_ms;
      t->dest_type = tex_dest_type_from_name(name, rf);
      t->coord_components = 2;
      t->texture_index = tex->res;
      t->sampler_index = tex->res;
      t->src[0] = nir_tex_src_for_ssa(nir_tex_src_coord, coord);
      t->src[1] = nir_tex_src_for_ssa(nir_tex_src_ms_index, nir_u2u32(b, sample));
      nir_def_init(&t->instr, &t->def, 4, 32);
      nir_builder_instr_insert(b, &t->instr);
      nir_def *res = &t->def;
      if (di.is_depth && rn == 1)
         res = nir_channel(b, res, 0);
      if (rbits == 16)
         res = rf ? nir_f2f16(b, res) : (t->dest_type == nir_type_int32 ? nir_i2i16(b, res) : nir_u2u16(b, res));
      return res;
   }
   nir_def *layer = (di.is_array || is_cube_face) ? texture_getd(c, LLVMGetOperand(call, idx++)) : NULL;
   /* cube arrays: face, then the array index */
   nir_def *cube_index = is_cube_face && di.is_array ? texture_getd(c, LLVMGetOperand(call, idx++)) : NULL;
   /* read_texture_cube has no offset operand; non-cube read has an offset operand before lod */
   if (has_sampler && !is_cube_face && idx < nargs)
      idx++; /* skip offset (zero in Metal read()) */
   nir_def *lod = idx < nargs ? texture_getd(c, LLVMGetOperand(call, idx)) : NULL;
   if (c->failed)
      return NULL;
   if (!tex || tex->kind != AV_TEXTURE) {
      texture_fail(c, "read_texture with non-argument texture");
      return NULL;
   }
   nir_builder *b = &c->b;
   LLVMTypeRef ret_st = LLVMTypeOf(call);
   LLVMTypeRef ret_v = LLVMGetTypeKind(ret_st) == LLVMStructTypeKind
      ? LLVMStructGetTypeAtIndex(ret_st, 0) : ret_st;
   unsigned rn = 4, rbits = 32;
   bool rf = true;
   type_shape(ret_v, &rn, &rbits, &rf);
   if (tex->res == ~0u)
      return null_texel(c, rn, rbits);
   if (coord->bit_size != 32)
      coord = nir_u2u32(b, coord);
   unsigned ncoord = is_cube_face ? 2 : di.base_dims;
   if (cube_index)
      layer = nir_iadd(b, nir_imul_imm(b, nir_u2u32(b, cube_index), 6), nir_u2u32(b, layer));
   if (di.is_array || is_cube_face) {
      coord = append_coord_layer(c, coord, layer, false);
      if (!coord)
         return NULL;
      ncoord += 1;
   }
   if (tex->res < 16)
      c->info->texture_dim[tex->res] = (uint8_t)dim;
   nir_tex_instr *t = nir_tex_instr_create(b->shader, 2);
   /* Cube texelFetch uses 2D-array addressing (x, y, face) on V3D TMU */
   t->sampler_dim = is_cube_face ? GLSL_SAMPLER_DIM_2D : di.glsl_dim;
   t->is_array = di.is_array || is_cube_face;
   t->op = nir_texop_txf;
   t->dest_type = tex_dest_type_from_name(name, rf);
   t->coord_components = ncoord;
   t->texture_index = tex->res;
   t->sampler_index = tex->res;
   t->src[0] = nir_tex_src_for_ssa(nir_tex_src_coord, coord);
   t->src[1] = nir_tex_src_for_ssa(nir_tex_src_lod, lod ? nir_u2u32(b, lod) : nir_imm_int(b, 0));
   nir_def_init(&t->instr, &t->def, 4, 32);
   nir_builder_instr_insert(b, &t->instr);
   nir_def *res = &t->def;
   if (di.is_depth && rn == 1)
      res = nir_channel(b, res, 0);
   if (rbits == 16)
      res = rf ? nir_f2f16(b, res) : (t->dest_type == nir_type_int32 ? nir_i2i16(b, res) : nir_u2u16(b, res));
   return res;
}

/* air.write_texture_{1d,1d_array,2d,2d_array,3d,cube,cube_array}[.i16].* (a cube array's image
 * 6 * index + face, as image_store's third coordinate) */
static void
write_tex(struct texture_context *c, LLVMValueRef call, const char *name, int dim)
{
   const struct tex_dim_info di = tex_dim_props(dim);
   const bool is_cube_face = di.glsl_dim == GLSL_SAMPLER_DIM_CUBE;
   struct texture_value *tex = get_tex(c, LLVMGetOperand(call, 0));
   unsigned idx = 1;
   nir_def *coord = texture_getd(c, LLVMGetOperand(call, idx++));
   nir_def *layer = (di.is_array || is_cube_face) ? texture_getd(c, LLVMGetOperand(call, idx++)) : NULL;
   nir_def *cube_index = is_cube_face && di.is_array ? texture_getd(c, LLVMGetOperand(call, idx++)) : NULL;
   nir_def *val = texture_getd(c, LLVMGetOperand(call, idx++));
   const unsigned nargs = LLVMGetNumArgOperands(call);
   nir_def *lod = NULL;
   if (dim != MF_AIR_TEX_1D && dim != MF_AIR_TEX_1D_ARRAY && idx + 1 < nargs)
      lod = texture_getd(c, LLVMGetOperand(call, idx));
   if (c->failed)
      return;
   if (!tex || tex->kind != AV_TEXTURE) {
      texture_fail(c, "write_texture on non-texture");
      return;
   }
   if (tex->res == ~0u)
      return;
   nir_builder *b = &c->b;
   if (coord->bit_size != 32)
      coord = nir_u2u32(b, coord);
   if (cube_index)
      layer = nir_iadd(b, nir_imul_imm(b, nir_u2u32(b, cube_index), 6), nir_u2u32(b, layer));
   if (di.is_array || is_cube_face) {
      coord = append_coord_layer(c, coord, layer, false);
      if (!coord)
         return;
   }
   if (coord->num_components > 4 || val->num_components > 4) {
      texture_fail(c, "unsupported texture vector shape");
      return;
   }
   if (tex->res < 16)
      c->info->texture_dim[tex->res] = (uint8_t)dim;
   nir_def *c4 = nir_pad_vec4(b, coord);
   nir_def *lod32 = lod ? (lod->bit_size == 32 ? lod : nir_u2u32(b, lod)) : nir_imm_int(b, 0);
   const bool is_signed = strstr(name, ".s.") != NULL;
   const bool is_uint = strstr(name, ".u.") != NULL;
   const bool is_float = !is_signed && !is_uint;
   nir_def *v32 = val;
   if (val->bit_size != 32)
      v32 = is_float ? nir_f2f32(b, val) : (is_signed ? nir_i2i32(b, val) : nir_u2u32(b, val));
   nir_def *v4 = nir_pad_vec4(b, v32);
   nir_image_store(b, nir_imm_int(b, tex->res), c4, nir_imm_int(b, 0), v4, lod32,
                   .image_dim = di.glsl_dim,
                   .image_array = di.is_array,
                   .format = is_float ? PIPE_FORMAT_R32G32B32A32_FLOAT
                             : is_signed ? PIPE_FORMAT_R32G32B32A32_SINT
                                         : PIPE_FORMAT_R32G32B32A32_UINT,
                   .src_type = is_float ? nir_type_float32
                               : is_signed ? nir_type_int32
                                           : nir_type_uint32);
   if (tex->res + 1 > b->shader->info.num_images)
      b->shader->info.num_images = tex->res + 1;
   b->shader->info.writes_memory = true;
}

static nir_def *
query_tex_size(struct texture_context *c, LLVMValueRef call, int dim, unsigned comp)
{
   const struct tex_dim_info di = tex_dim_props(dim);
   struct texture_value *tex = get_tex(c, LLVMGetOperand(call, 0));
   nir_def *lod = LLVMGetNumArgOperands(call) > 1 ? texture_getd(c, LLVMGetOperand(call, 1)) : NULL;
   if (c->failed)
      return NULL;
   if (!tex || tex->kind != AV_TEXTURE) {
      texture_fail(c, "texture query on non-argument texture");
      return NULL;
   }
   nir_builder *b = &c->b;
   if (tex->res == ~0u)
      return nir_imm_int(b, 0);
   if (tex->res < 16)
      c->info->texture_dim[tex->res] = (uint8_t)dim;
   /* txs result components: 1D->1, 1D_array->2, 2D/cube->2, 2D_array/3D/cube_array->3 */
   unsigned txs_base = (di.glsl_dim == GLSL_SAMPLER_DIM_CUBE) ? 2 : di.base_dims;
   unsigned nres = txs_base + (di.is_array ? 1 : 0);
   nir_tex_instr *t = nir_tex_instr_create(b->shader, 1);
   t->sampler_dim = di.glsl_dim;
   t->is_array = di.is_array;
   t->op = nir_texop_txs;
   t->dest_type = nir_type_int32;
   t->texture_index = tex->res;
   t->sampler_index = tex->res;
   t->src[0] = nir_tex_src_for_ssa(nir_tex_src_lod, lod ? nir_i2i32(b, lod) : nir_imm_int(b, 0));
   nir_def_init(&t->instr, &t->def, nres, 32);
   nir_builder_instr_insert(b, &t->instr);
   if (nres > 1 && comp >= nres) {
      texture_fail(c, "unsupported texture vector shape");
      return NULL;
   }
   return nres > 1 ? nir_channel(b, &t->def, comp) : &t->def;
}

static bool
reference_texture_call(struct texture_context *c, LLVMValueRef inst)
{
   nir_builder *b = &c->b;
   LLVMValueRef callee = LLVMGetCalledValue(inst);
   size_t len;
   const char *name = LLVMGetValueName2(callee, &len);
   if (starts(name, "air.sample_")) {
      bool is_cmp = starts(name, "air.sample_compare_");
      int dim = parse_tex_dim_suffix(name + (is_cmp ? 19 : 11));
      if (dim >= 0) {
         nir_def *s = sample_tex(c, inst, name, dim, is_cmp);
         if (!s)
            return true;
         struct texture_value *r = texture_new(c, inst, AV_AGG);
         r->m[0] = s;
         r->m[1] = nir_imm_intN_t(b, 0, 8);
         r->nm = 2;
         return true;
      }
   }
   if (starts(name, "air.gather_")) {
      bool is_cmp = starts(name, "air.gather_compare_");
      int dim = parse_tex_dim_suffix(name + (is_cmp ? 19 : 11));
      if (dim >= 0) {
         nir_def *s = gather_tex(c, inst, name, dim, is_cmp);
         if (!s)
            return true;
         struct texture_value *r = texture_new(c, inst, AV_AGG);
         r->m[0] = s;
         r->m[1] = nir_imm_intN_t(b, 0, 8);
         r->nm = 2;
         return true;
      }
   }
   if (starts(name, "air.read_")) {
      int dim = parse_tex_dim_suffix(name + 9);
      if (dim >= 0) {
         nir_def *s = read_tex(c, inst, name, dim);
         if (!s)
            return true;
         struct texture_value *r = texture_new(c, inst, AV_AGG);
         r->m[0] = s;
         r->m[1] = nir_imm_intN_t(b, 0, 8);
         r->nm = 2;
         return true;
      }
   }
   if (starts(name, "air.write_")) {
      int dim = parse_tex_dim_suffix(name + 10);
      if (dim >= 0) {
         write_tex(c, inst, name, dim);
         return true;
      }
   }
   if (starts(name, "air.get_width_")) {
      int dim = parse_tex_dim_suffix(name + 14);
      if (dim >= 0) {
         texture_set(c, inst, query_tex_size(c, inst, dim, 0));
         return true;
      }
   }
   if (starts(name, "air.get_height_")) {
      int dim = parse_tex_dim_suffix(name + 15);
      if (dim >= 0) {
         texture_set(c, inst, query_tex_size(c, inst, dim, 1));
         return true;
      }
   }
   if (!strcmp(name, "air.get_depth_texture_3d")) {
      texture_set(c, inst, query_tex_size(c, inst, MF_AIR_TEX_3D, 2));
      return true;
   }
   if (starts(name, "air.get_array_size_")) {
      int dim = parse_tex_dim_suffix(name + 19);
      if (dim >= 0) {
         const struct tex_dim_info di = tex_dim_props(dim);
         unsigned comp = (di.glsl_dim == GLSL_SAMPLER_DIM_CUBE) ? 2 : di.base_dims;
         texture_set(c, inst, query_tex_size(c, inst, dim, comp));
         return true;
      }
   }
   if (starts(name, "air.get_num_samples_")) {
      const int dim = parse_tex_dim_suffix(name + 20);
      if (dim == MF_AIR_TEX_2D_MS || dim == MF_AIR_TEX_2D_MS_DEPTH) {
         struct texture_value *tex = get_tex(c, LLVMGetOperand(inst, 0));
         if (!tex || tex->kind != AV_TEXTURE) {
            texture_fail(c, "get_num_samples on non-argument texture");
            return true;
         }
         if (tex->res < 16)
            c->info->texture_dim[tex->res] = (uint8_t)dim;
         /* every multisample texture of this device has 4 samples - V3D's one multisample mode
          * (supportsTextureSampleCount: 1 and 4 only); the null texture 0 */
         texture_set(c, inst, nir_imm_int(b, tex->res == ~0u ? 0 : 4));
         return true;
      }
   }
   /* the pass's sample count: mfv3d writes it in when it compiles for a pass */
   if (!strcmp(name, "air.get_num_samples.i32") && b->shader->info.stage == MESA_SHADER_FRAGMENT) {
      texture_set(c, inst, nir_load_rasterization_samples_amd(b));
      return true;
   }
   if (starts(name, "air.get_num_mip_levels_")) {
      int dim = parse_tex_dim_suffix(name + 23);
      if (dim >= 0) {
         const struct tex_dim_info di = tex_dim_props(dim);
         struct texture_value *tex = get_tex(c, LLVMGetOperand(inst, 0));
         if (!tex || tex->kind != AV_TEXTURE) {
            texture_fail(c, "get_num_mip_levels on non-texture");
            return true;
         }
         if (tex->res == ~0u) {
            texture_set(c, inst, nir_imm_int(b, 0));
            return true;
         }
         if (tex->res < 16)
            c->info->texture_dim[tex->res] = (uint8_t)dim;
         nir_tex_instr *t = nir_tex_instr_create(b->shader, 0);
         t->sampler_dim = di.glsl_dim;
         t->is_array = di.is_array;
         t->op = nir_texop_query_levels;
         t->dest_type = nir_type_int32;
         t->texture_index = tex->res;
         t->sampler_index = tex->res;
         nir_def_init(&t->instr, &t->def, 1, 32);
         nir_builder_instr_insert(b, &t->instr);
         texture_set(c, inst, &t->def);
         return true;
      }
   }
   if (starts(name, "air.calculate_unclamped_lod_") || starts(name, "air.calculate_clamped_lod_")) {
      const bool unclamped = name[14] == 'u';
      const int dim = parse_tex_dim_suffix(name + (unclamped ? 28 : 26));
      if (dim >= 0) {
         const struct tex_dim_info di = tex_dim_props(dim);
         struct texture_value *tex = get_tex(c, LLVMGetOperand(inst, 0)), *smp = texture_get(c, LLVMGetOperand(inst, 1));
         if (!tex || tex->kind != AV_TEXTURE || !smp || smp->kind != AV_SAMPLER) {
            texture_fail(c, "%s without a texture and a sampler", name);
            return true;
         }
         if (tex->res == ~0u) {
            texture_set(c, inst, nir_imm_float(b, 0.0f));
            return true;
         }
         if (tex->res < 16)
            c->info->texture_dim[tex->res] = (uint8_t)dim;
         nir_tex_instr *t = nir_tex_instr_create(b->shader, 1);
         t->sampler_dim = di.glsl_dim;
         t->is_array = di.is_array;
         t->op = nir_texop_lod;
         t->dest_type = nir_type_float32;
         t->coord_components = di.base_dims;
         t->texture_index = tex->res;
         t->sampler_index = smp->res;
         t->src[0] = nir_tex_src_for_ssa(nir_tex_src_coord, texture_getd(c, LLVMGetOperand(inst, 2)));
         nir_def_init(&t->instr, &t->def, 2, 32);
         nir_builder_instr_insert(b, &t->instr);
         texture_set(c, inst, nir_channel(b, &t->def, unclamped ? 1 : 0));
         return true;
      }
   }
   if (!strcmp(name, "air.get_read_sampler")) {
      struct texture_value *s = texture_new(c, inst, AV_SAMPLER);
      s->res = 0;
      return true;
   }
   if (starts(name, "air.get_null_texture_") || starts(name, "air.get_null_depth_")) {
      struct texture_value *t = texture_new(c, inst, AV_TEXTURE);
      t->res = ~0u;
      return true;
   }
   if (starts(name, "air.is_null_texture_") || starts(name, "air.is_null_depth_")) {
      struct texture_value *tex = texture_get(c, LLVMGetOperand(inst, 0));
      if (tex && tex->kind == AV_TEXTURE && tex->nn) {   /* in an argument buffer */
         texture_set(c, inst, nir_inot(b, tex->nn));
         return true;
      }
      texture_set(c, inst, nir_imm_bool(b, !tex || tex->kind == AV_NULL_PTR ||
                                       tex->kind != AV_TEXTURE || tex->res == ~0u));
      return true;
   }
   return false;
}
