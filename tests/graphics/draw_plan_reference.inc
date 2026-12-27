/* Draw decisions and byte layout from the native draw_locked and onepass_locked.
 * Use the existing lower-level pipeline, upload and ring helpers as before. */
static struct pectin_draw_plan
reference_plan(struct pectin_pipeline p, struct pectin_raster bl, uint64_t textures, uint32_t blocks,
               bool unbounded, bool cropped, uint32_t prior)
{
   const bool tiled = p.op == MFWS_OP_BLUR && cropped && !(prior & (1u << MFWS_OP_BLUR));
   const bool xr = p.target == MFWS_FMT_XR10 || p.target == MFWS_FMT_XR10_2P || p.target == MFWS_FMT_XR10_1P;
   const bool f16 = p.target == MFWS_FMT_RGBA16F;
   const uint64_t key = pectin_pipeline_key(p);
   return (struct pectin_draw_plan){
      .picture_key = key,
      .pipeline_key = key | textures | (uint64_t)(f16 && unbounded) << 44 | (uint64_t)tiled << 46,
      .vertex_bytes = bl.ntri * 3 * 40, .param_bytes = PARAM_STRIDE * (1 + blocks),
      .tiled = tiled,
      .opaque = bl.hw == 0 && bl.sb == SB_HW && bl.wdis == 0 && !xr &&
                (p.op == MFWS_OP_COLOR || p.op == MFWS_OP_IMG || p.op == MFWS_OP_COPY_CLAMP) &&
                p.inputs[0] != MFWS_IN_DST && p.inputs[1] != MFWS_IN_DST,
   };
}

static uint32_t
reference_action(struct pectin_draw_plan plan, struct pectin_draw_inputs inputs, struct pectin_draw_room room,
                 const bool readers[24], struct mf_bo *const *bos)
{
   if (pectin_drain_cache(inputs.big_miss, room.cache_used, readers))
      return PECTIN_DRAW_DRAIN;
   if (room.active && (room.second_store || room.copy ||
                       pectin_rings_full(room.usage, inputs.reservation, plan.vertex_bytes, plan.param_bytes, room.foreign) ||
                       !room.commands_fit ||
                       !pectin_draw_fits(bos, room.count, room.usage, plan.vertex_bytes, plan.param_bytes, room.streams)))
      return PECTIN_DRAW_QUEUE;
   return PECTIN_DRAW_CONTINUE;
}

static void
reference_record(struct mf_draw *md, struct pectin_draw_bindings b, const struct pectin_raster *bl)
{
   memset(md, 0, sizeof(*md));
   md->pipeline = b.pipeline;
   md->vb.bo = b.vertex;
   md->vb.stride = 40;
   md->attr_offsets[1] = 8;
   md->attr_offsets[2] = 24;
   md->first_vertex = b.vertex_offset / 40;
   md->vertex_count = b.count;
   md->ubo_bo[1] = b.params;
   md->ubo_offset[1] = b.param_offset;
   md->vp_w = (float)b.width;
   md->vp_h = (float)b.height;
   md->has_scissor = true;
   if (!bl) {
      md->sc_x1 = b.width;
      md->sc_y1 = b.height;
      return;
   }
   if (b.tiled) {
      md->num_textures = 1;
      md->textures[0].surface = b.tiled;
      md->textures[0].linear_filter = true;
      md->textures[0].clamp_to_edge = true;
   }
   md->ubo_bo[2] = b.textures[0];
   md->ubo_offset[2] = b.texture_offsets[0];
   md->ubo_bo[3] = b.textures[1];
   md->ubo_offset[3] = b.texture_offsets[1];
   md->write_disable = bl->wdis;
   if (bl->custom) {
      md->blend_custom = true;
      md->blend_src_rgb = (uint8_t)bl->f[0];
      md->blend_dst_rgb = (uint8_t)bl->f[1];
      md->blend_mode_rgb = (uint8_t)bl->f[2];
      md->blend_src_a = (uint8_t)bl->f[3];
      md->blend_dst_a = (uint8_t)bl->f[4];
      md->blend_mode_a = (uint8_t)bl->f[5];
   }
   md->sc_x0 = (uint32_t)b.clip.x0;
   md->sc_y0 = (uint32_t)b.clip.y0;
   md->sc_x1 = (uint32_t)b.clip.x1;
   md->sc_y1 = (uint32_t)b.clip.y1;
}

static uint64_t
hash_bytes(uint64_t h, const void *data, size_t n)
{
   const uint8_t *p = data;
   while (n) {
      uint64_t w = 0;
      const size_t take = n < 8 ? n : 8;
      memcpy(&w, p, take);
      const unsigned __int128 m = (unsigned __int128)(h ^ w ^ 0x9e3779b97f4a7c15u) * 0xd6e8feb86659fd93u;
      h = (uint64_t)m ^ (uint64_t)(m >> 64) ^ (h << 23 | h >> 41);
      p += take;
      n -= take;
   }
   return h ? h : 1;
}

static uint64_t
reference_hash(uint64_t initial, struct pectin_draw_plan plan, const struct mf_draw *md,
               struct pectin_raster bl, struct pectin_pixels pixels)
{
   if (!initial)
      return 0;
   const uint64_t what[] = {plan.picture_key, md->write_disable, (uint64_t)md->sc_x0 << 32 | md->sc_y0,
                            (uint64_t)md->sc_x1 << 32 | md->sc_y1, md->vertex_count, bl.custom};
   uint64_t h = plan.tiled ? 0 : hash_bytes(initial, what, sizeof(what));
   if (bl.custom && h)
      h = hash_bytes(h, bl.f, sizeof(bl.f));
   for (int t = 0; t < 2 && h; ++t) {
      const struct pectin_sample s = pixels.sources[t];
      if (s.handle) {
         if (!s.generation || !s.clean)
            return 0;
         const uint64_t source[] = {s.handle, s.va, s.offset, s.generation};
         h = hash_bytes(h, source, sizeof(source));
      } else if (pixels.packed[t]) {
         if (s.cached || mfws_fmt_has_plane1(s.format))
            return 0;
         for (uint32_t y = 0; y < s.height; ++y)
            h = hash_bytes(h, (const uint8_t *)pixels.packed[t] + (size_t)y * s.pitch,
                           (size_t)s.width * pectin_fmt_bpp(s.format));
      }
   }
   if (h) {
      h = hash_bytes(h, pixels.vertices, (size_t)md->vertex_count * 40);
      h = hash_bytes(h, pixels.params, plan.param_bytes);
   }
   return h;
}
