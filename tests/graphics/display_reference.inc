/* The pairing table and admission tests from mfws.c before the display port. */
struct reference_displays {
   struct { struct mfws_surface src, bgra; } pairs[12];
   uint32_t next;
};

static bool
reference_same(const struct mfws_surface *a, const struct mfws_surface *b)
{
   return a->handle == b->handle && a->va == b->va && a->bo_offset == b->bo_offset && a->width == b->width &&
          a->height == b->height && a->pitch == b->pitch && a->fmt == b->fmt &&
          a->alpha_off == b->alpha_off && a->alpha_pitch == b->alpha_pitch;
}

static const struct mfws_surface *
reference_find(const struct reference_displays *table, const struct mfws_surface *dst)
{
   if (!dst->handle)
      return NULL;
   for (uint32_t i = 0; i < 12; i++)
      if (table->pairs[i].bgra.handle && reference_same(&table->pairs[i].src, dst))
         return &table->pairs[i].bgra;
   return NULL;
}

static void
reference_pair(struct reference_displays *table, const struct mfws_surface *src, const struct mfws_surface *bgra)
{
   uint32_t at = ~0u;
   for (uint32_t i = 0; i < 12; i++)
      if (table->pairs[i].bgra.handle && table->pairs[i].src.handle == src->handle && table->pairs[i].src.va == src->va)
         at = i;
   if (pectin_display_pair(display_fields(src), display_storage(bgra))) {
      if (at == ~0u)
         at = table->next++ % 12;
      table->pairs[at].src = *src;
      table->pairs[at].bgra = *bgra;
   }
}

static void
reference_forget(struct reference_displays *table, uint32_t handle)
{
   for (uint32_t i = 0; i < 12; ++i)
      if (table->pairs[i].bgra.handle == handle)
         memset(&table->pairs[i], 0, sizeof(table->pairs[i]));
}

static uint32_t
reference_presentation(struct pectin_output output, const struct mfws_surface *dst, const struct mfws_surface *src,
                       uint32_t handle, int n)
{
   if (src->fmt == MFWS_FMT_BGRA8) {
      if (!output.draws || n <= 0 || n > 96 || !reference_same(dst, src) || !src->handle)
         return PECTIN_PRESENT_REJECT;
      return PECTIN_PRESENT_COPY;
   }
   if (!output.second || output.stored || n <= 0 || n > 96 || !reference_same(dst, src) || output.handle != handle)
      return PECTIN_PRESENT_REJECT;
   return PECTIN_PRESENT_CONVERT;
}

static struct pectin_selected
reference_streams(struct pectin_draw_room room)
{
   const struct pectin_streams plan = pectin_draw_streams(room.usage, 6 * 40, 1024);
   return (struct pectin_selected){
      .vertex = plan.vertex_compact ? room.streams.compact : room.streams.vertex,
      .params = plan.params_compact ? room.streams.compact : room.streams.params,
      .param_offset = plan.param_offset,
   };
}

static bool
reference_conversion(struct pectin_draw_room room, struct mf_bo *const *bos)
{
   if (!room.active || room.usage.vertex + 6 * 40 > (512 << 10) || room.usage.params + 1024 > (148 << 10) ||
       !room.commands_fit || !pectin_draw_fits(bos, room.count, room.usage, 6 * 40, 1024, room.streams))
      return false;
   return true;
}
