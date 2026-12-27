/* Imageblock lowering from graphics/compiler/air2nir.c at c85ca96.
 * The fixture supplies operands and records failure categories and their
 * numeric details instead of formatting diagnostic strings. */
static nir_def *
imageblock_pixel_offset(struct imageblock_context *c, nir_def *x, nir_def *y)
{
   nir_builder *b = &c->b;
   nir_def *ib_w = c->ib_size_def ? nir_channel(b, c->ib_size_def, 0)
                                  : nir_channel(b, nir_load_workgroup_size(b), 0);
   nir_def *idx = nir_iadd(b, nir_imul(b, nir_u2u32(b, y), ib_w), nir_u2u32(b, x));
   nir_def *off = nir_imul_imm(b, idx, c->info->imageblock_pixel_bytes);
   return c->ib_base_const ? nir_iadd(b, off, &c->ib_base_const->def) : off;
}

static bool
reference_imageblock_call(struct imageblock_context *c, LLVMValueRef inst, const char *name, unsigned nargs)
{
   nir_builder *b = &c->b;
   const bool tile_load = starts(name, "air.load.implicit_imageblock.");
   if (tile_load || starts(name, "air.store.implicit_imageblock.")) {
      /* load(member_off, coord, i32 0, i16 0) / store(value, member_off, coord, i32 0, i16 0):
       * the render target in memory (MF_AIR_TILE_RT_SLOT), at this threadgroup's tile */
      const unsigned o = tile_load ? 0 : 1;
      if (nargs != o + 4 || !c->tile_members) {
         imageblock_error(c, c->tile_members ? MF_IB_OPERANDS : MF_IB_NO_ARGUMENT, 0);
         return true;
      }
      LLVMValueRef mo = LLVMGetOperand(inst, o), s0 = LLVMGetOperand(inst, o + 2), s1 = LLVMGetOperand(inst, o + 3);
      if (!LLVMIsAConstantInt(mo) || !LLVMIsAConstantInt(s0) || LLVMConstIntGetZExtValue(s0) ||
          !LLVMIsAConstantInt(s1) || LLVMConstIntGetZExtValue(s1)) {
         imageblock_error(c, MF_IB_VARIABLE, 0);
         return true;
      }
      const uint32_t off = (uint32_t)LLVMConstIntGetZExtValue(mo);
      unsigned k = 0;
      while (k < c->tile_members && c->tile_member_off[k] != off)
         k++;
      if (k == c->tile_members) {
         imageblock_error(c, MF_IB_MEMBER, off);
         return true;
      }
      const unsigned slot = MF_AIR_TILE_RT_SLOT(c->tile_member_rt[k]);
      if (c->info->texture_mask & (1u << slot)) {
         imageblock_error(c, MF_IB_CONFLICT, c->tile_member_rt[k]);
         return true;
      }
      nir_def *coord = imageblock_getd(c, LLVMGetOperand(inst, o + 1));
      nir_def *val = tile_load ? NULL : imageblock_getd(c, LLVMGetOperand(inst, 0));
      if (c->failed)
         return true;
      if (coord->num_components != 2) {
         imageblock_error(c, MF_IB_COORD, 0);
         return true;
      }
      if (coord->bit_size != 32)
         coord = nir_u2u32(b, coord);
      nir_def *origin = nir_imul(b, nir_trim_vector(b, nir_load_workgroup_id(b), 2), c->ib_size_def);
      nir_def *pos = nir_iadd(b, origin, coord);
      /* Out-of-bounds tile reads return zero and writes are discarded. Never access the adjacent tile. */
      nir_def *inside = nir_iand(b, nir_ult(b, nir_channel(b, coord, 0), nir_channel(b, c->ib_size_def, 0)),
                                 nir_ult(b, nir_channel(b, coord, 1), nir_channel(b, c->ib_size_def, 1)));
      c->info->texture_dim[slot] = (uint8_t)MF_AIR_TEX_2D;
      if (tile_load) {
         unsigned rn = 4, rbits = 32;
         bool rf = true;
         type_shape(LLVMTypeOf(inst), &rn, &rbits, &rf);
         if (!rf) {
            imageblock_error(c, MF_IB_INTEGER, 0);
            return true;
         }
         nir_tex_instr *t = nir_tex_instr_create(b->shader, 2);
         t->sampler_dim = GLSL_SAMPLER_DIM_2D;
         t->op = nir_texop_txf;
         t->dest_type = nir_type_float32;
         t->coord_components = 2;
         t->texture_index = slot;
         t->sampler_index = slot;
         t->src[0] = nir_tex_src_for_ssa(nir_tex_src_coord, pos);
         t->src[1] = nir_tex_src_for_ssa(nir_tex_src_lod, nir_imm_int(b, 0));
         nir_def_init(&t->instr, &t->def, 4, 32);
         nir_builder_instr_insert(b, &t->instr);
         nir_def *res = nir_bcsel(b, inside, &t->def, nir_imm_zero(b, 4, 32));
         if (rn < 4)
            res = nir_trim_vector(b, res, rn);
         if (rbits == 16)
            res = nir_f2f16(b, res);
         imageblock_set(c, res);
      } else {
         /* nir_pad_vec4 cannot trim, and Mesa only converts 16/32/64-bit floats. */
         if (val->num_components > 4 || (val->bit_size != 16 && val->bit_size != 32 && val->bit_size != 64)) {
            imageblock_error(c, MF_IB_OPERANDS, 0);
            return true;
         }
         if (val->bit_size != 32)
            val = nir_f2f32(b, val);
         nir_block *join = mf_if_begin(&c->b, inside);
         nir_image_store(b, nir_imm_int(b, slot), nir_pad_vec4(b, pos), nir_imm_int(b, 0), nir_pad_vec4(b, val),
                         nir_imm_int(b, 0), .image_dim = GLSL_SAMPLER_DIM_2D, .image_array = false,
                         .format = PIPE_FORMAT_R32G32B32A32_FLOAT, .src_type = nir_type_float32);
         mf_if_end(&c->b, join);
         if (slot + 1 > b->shader->info.num_images)
            b->shader->info.num_images = slot + 1;
         b->shader->info.writes_memory = true;
      }
      return true;
   }
   if (!strcmp(name, "air.get_imageblock_width") || !strcmp(name, "air.get_imageblock_height")) {
      unsigned comp = strstr(name, "height") ? 1 : 0;
      nir_def *dim = c->ib_size_def ? nir_channel(b, c->ib_size_def, comp)
                                    : nir_channel(b, nir_load_workgroup_size(b), comp);
      imageblock_set(c, nir_u2uN(b, dim, result_bits(LLVMTypeOf(inst))));
      return true;
   }
   if (!strcmp(name, "air.imageblock_data")) {
      if (!c->info->imageblock_pixel_bytes) {
         struct imageblock_value *a = imageblock_new(c, AV_NULL_PTR);
         a->res = ~0u;
         return true;
      }
      nir_def *coord = nargs >= 1 ? imageblock_getd(c, LLVMGetOperand(inst, 0)) : NULL;
      if (c->failed)
         return true;
      if (!coord || coord->num_components != 2) {
         imageblock_error(c, MF_IB_COORD, 0);
         return true;
      }
      for (unsigned i = 1; i < nargs; i++) {
         LLVMValueRef op = LLVMGetOperand(inst, i);
         if (!LLVMIsAConstantInt(op) || LLVMConstIntGetZExtValue(op) != 0) {
            imageblock_error(c, MF_IB_SAMPLE, i);
            return true;
         }
      }
      struct imageblock_value *a = imageblock_new(c, AV_PTR_SHARED);
      a->res = 0;
      LLVMValueRef coord_v = LLVMGetOperand(inst, 0);
      if (LLVMIsNull(coord_v) || LLVMIsAConstantAggregateZero(coord_v))
         a->offset = c->ib_base_const ? &c->ib_base_const->def : nir_imm_int(b, 0);
      else
         a->offset = imageblock_pixel_offset(c, nir_channel(b, coord, 0), nir_channel(b, coord, 1));
      return true;
   }
   if (starts(name, "air.write_imageblock_slice_to_texture_2d.")) {
      /* air.write_imageblock_slice_to_texture_2d.<coord>.<val>(
       *    tex, slice_ptr, i1, origin, size, dst, lod, i1, i32) */
      if (!c->info->imageblock_pixel_bytes)
         return true;
      if (nargs < 7) {
         imageblock_error(c, MF_IB_ARITY, 0);
         return true;
      }
      const char *last_dot = strrchr(name, '.');
      const char *vt = last_dot ? last_dot + 1 : "";
      unsigned count = 1, bits = 0;
      char kind = 0;
      if (sscanf(vt, "v%u%c%u", &count, &kind, &bits) != 3) {
         count = 1;
         if (sscanf(vt, "%c%u", &kind, &bits) != 2)
            kind = 0;
      }
      if ((kind != 'f' && kind != 'i') || (bits != 16 && bits != 32) || count < 1 || count > 4) {
         imageblock_error(c, MF_IB_PIXEL, 0);
         return true;
      }
      struct imageblock_value *tex = imageblock_get_tex(c, LLVMGetOperand(inst, 0));
      struct imageblock_value *slice = imageblock_get(c, LLVMGetOperand(inst, 1));
      nir_def *origin = imageblock_getd(c, LLVMGetOperand(inst, 3));
      LLVMValueRef size_v = LLVMGetOperand(inst, 4);
      nir_def *size = (LLVMIsAUndefValue(size_v) || LLVMIsAPoisonValue(size_v))
         ? (c->ib_size_def ? c->ib_size_def : nir_trim_vector(b, nir_load_workgroup_size(b), 2))
         : imageblock_getd(c, size_v);
      if (LLVMIsAConstant(size_v) && !LLVMIsAUndefValue(size_v) && !LLVMIsAPoisonValue(size_v)) {
         LLVMValueRef e0 = LLVMGetAggregateElement(size_v, 0);
         LLVMValueRef e1 = LLVMGetAggregateElement(size_v, 1);
         if (e0 && LLVMIsAConstantInt(e0)) {
            uint32_t sw = (uint32_t)LLVMConstIntGetZExtValue(e0);
            if (sw > c->info->imageblock_min_w)
               c->info->imageblock_min_w = sw;
         }
         if (e1 && LLVMIsAConstantInt(e1)) {
            uint32_t sh = (uint32_t)LLVMConstIntGetZExtValue(e1);
            if (sh > c->info->imageblock_min_h)
               c->info->imageblock_min_h = sh;
         }
      }
      nir_def *dst = imageblock_getd(c, LLVMGetOperand(inst, 5));
      nir_def *lod = nir_u2u32(b, imageblock_getd(c, LLVMGetOperand(inst, 6)));
      if (c->failed)
         return true;
      if (!tex || tex->kind != AV_TEXTURE) {
         imageblock_error(c, MF_IB_TEXTURE, 0);
         return true;
      }
      if (tex->res == ~0u)
         return true;
      if (!slice || slice->kind != AV_PTR_SHARED) {
         imageblock_error(c, MF_IB_SLICE, 0);
         return true;
      }
      /* The deferred store reads three coordinate pairs and one scalar mip level. */
      if (origin->num_components < 2 || size->num_components < 2 || dst->num_components < 2 ||
          lod->num_components != 1) {
         imageblock_error(c, MF_IB_OPERANDS, 0);
         return true;
      }
      origin = nir_u2u32(b, origin);
      size = nir_u2u32(b, size);
      dst = nir_u2u32(b, dst);
      nir_def *member_off = (c->ib_base_const && slice->offset == &c->ib_base_const->def)
         ? nir_imm_int(b, 0)
         : (c->ib_base_const ? nir_isub(b, slice->offset, &c->ib_base_const->def) : slice->offset);
      const bool is_float = (kind == 'f');

      /* Emit a deferred imageblock-slice flush as a single image_store with
       * image_dim = GLSL_SAMPLER_DIM_SUBPASS. mfcs.c hoists it out of
       * single-thread `if (tid == 0)` guards and lowers it after workgroup
       * coarsening into a flat parallel loop across all physical threads
       * (0..phys_wg_size-1) with raw direct copy when formats match.
       *   src[0] (1x32): texture slot (keeps scan_template tex_write_mask intact)
       *   src[1] (4x32): uvec4(dx, dy, sx, sy)
       *   src[2] (1x32): member_off (byte offset inside imageblock pixel struct)
       *   src[3] (4x32): uvec4(ox, oy, 0, 0)
       *   src[4] (1x32): lod
       *   format:        encodes channel count (1..4)
       *   src_type:      encodes scalar kind + bit size (float16/32, uint16/32) */
      static const enum pipe_format fmt_tbl[2][2][4] = {
         /* is_float = 0 (uint) */
         {
            { PIPE_FORMAT_R16_UINT, PIPE_FORMAT_R16G16_UINT, PIPE_FORMAT_R16G16B16_UINT, PIPE_FORMAT_R16G16B16A16_UINT },
            { PIPE_FORMAT_R32_UINT, PIPE_FORMAT_R32G32_UINT, PIPE_FORMAT_R32G32B32_UINT, PIPE_FORMAT_R32G32B32A32_UINT },
         },
         /* is_float = 1 (float) */
         {
            { PIPE_FORMAT_R16_FLOAT, PIPE_FORMAT_R16G16_FLOAT, PIPE_FORMAT_R16G16B16_FLOAT, PIPE_FORMAT_R16G16B16A16_FLOAT },
            { PIPE_FORMAT_R32_FLOAT, PIPE_FORMAT_R32G32_FLOAT, PIPE_FORMAT_R32G32B32_FLOAT, PIPE_FORMAT_R32G32B32A32_FLOAT },
         },
      };
      nir_def *dst_sz = nir_vec4(b, nir_channel(b, dst, 0), nir_channel(b, dst, 1),
                                 nir_channel(b, size, 0), nir_channel(b, size, 1));
      nir_def *orig_pad = nir_vec4(b, nir_channel(b, origin, 0), nir_channel(b, origin, 1),
                                   nir_imm_int(b, 0), nir_imm_int(b, 0));
      nir_image_store(b, nir_imm_int(b, tex->res), dst_sz, member_off, orig_pad, lod,
                      .image_dim = GLSL_SAMPLER_DIM_SUBPASS,
                      .format = fmt_tbl[is_float ? 1 : 0][bits == 32 ? 1 : 0][count - 1],
                      .src_type = nir_type_uint32);

      if (tex->res + 1 > b->shader->info.num_images)
         b->shader->info.num_images = tex->res + 1;
      b->shader->info.writes_memory = true;
      return true;
   }
   return false;
}
