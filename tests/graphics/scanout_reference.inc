/* Submission and scanout order from mfws.c before the controller moved to
 * Rust. Use the same native operation probes for both implementations. */
static bool
reference_tiles(int n)
{
   if (!initialized || pectin_ws_dead() || n <= 0 || n > 96 ||
       !pectin_tile_copy(display_fields(&src), display_fields(&back), n) || off("tilecopy"))
      return false;
   struct mf_rect touch[96];
   memcpy(touch, damage, n * sizeof(*touch));
   pectin_order_restore(&order);
   pectin_order_replay(&order);
   pectin_order_submit(&order, PECTIN_QUEUE);
   if (pectin_ws_dead() || held.active || !begin(&src))
      return false;
   const struct pectin_scanout display = scanout_storage(&back);
   if (!copy(&display, touch, n, true)) {
      open.active = false;
      destroy(true);
      return false;
   }
   pectin_record_display(&open.progress, PECTIN_PRESENT_STANDALONE);
   return true;
}

static bool
reference_present(int n)
{
   pectin_order_restore(&order);
   if (!initialized || pectin_ws_dead() || !open.active)
      return false;
   uint32_t mode = pectin_presentation(output(), open.target, target_key(&src), handle, n);
   if (mode == PECTIN_PRESENT_REJECT)
      return false;
   struct mf_rect touch[96];
   if (mode == PECTIN_PRESENT_COPY) {
      if (!src.handle || off("onepass"))
         return false;
      const struct pectin_scanout *twin = pectin_find_scanout(&displays, target_key(&src));
      if (!twin || twin->client.handle != handle)
         return false;
      memcpy(touch, damage, n * sizeof(*touch));
      if (!copy(twin, touch, n, false))
         return false;
   } else {
      if (off("onepass"))
         return false;
      struct mf_bo *const *bos;
      const struct pectin_draw_room available = room(&bos, 1024, 4096);
      const struct pectin_conversion conversion = pectin_conversion(&available, bos);
      if (!conversion.key)
         return false;
      const struct mf_render_pipeline *pipe = pipeline(conversion.key);
      if (!pipe)
         return false;
      const struct pectin_draw_bindings bindings = {
         .pipeline = pipe, .vertex = conversion.streams.vertex, .params = conversion.streams.params,
         .vertex_offset = open.progress.vb_used, .param_offset = conversion.streams.param_offset,
         .count = 6, .width = src.width, .height = src.height,
      };
      const struct pectin_quad quad = pectin_full_quad(0, 0, (struct pectin_color){0}, true);
      if (!encode(&bindings, &quad)) {
         open.active = false;
         destroy(false);
         return false;
      }
      memcpy(touch, damage, n * sizeof(*touch));
      store(touch, n);
   }
   pectin_record_display(&open.progress, mode);
   if (mode == PECTIN_PRESENT_CONVERT)
      pectin_ws_drawn(6, false);
   return true;
}

static void
reference_detach(void)
{
   if (initialized)
      pectin_order_restore(&order);
   if (initialized && open.active && pectin_display_in_use(output(), handle))
      pectin_order_submit(&order, PECTIN_DRAIN);
   pectin_forget_scanout(&displays, handle);
}
