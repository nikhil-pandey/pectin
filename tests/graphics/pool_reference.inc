/* Pooled begin and shared-pass order from mfws.c at 212bf17. All device
 * operations use the same probes as the Rust controller. */
static bool
reference_begin(const struct mfws_surface *dst, const float *clear)
{
   const struct pectin_clear_start pass =
      pectin_begin_clear(&held, dst->handle, dst->gen, source(dst).same_clear, !clear);
   if (pass.fold)
      clear = held.color;
   else if (pass.submit)
      pectin_order_replay(&order);
   wait_slot(queue.slots.current);
   if (pectin_ws_dead())
      return false;
   const struct pectin_raster_storage storage =
      pectin_raster_storage(dst->fmt, dst->bo_offset, dst->fmt == MFWS_FMT_XR10_2P ? dst->alpha_off : 0);
   const struct pectin_scanout *twin = NULL;
   if (storage.twin && dst->handle && !off("onepass"))
      twin = pectin_find_scanout(&displays, target_key(dst));
   if (!create(dst, storage, twin, clear)) {
      destroy("job begin failed");
      return false;
   }
   configure(twin != NULL, !clear, !clear && !off("tilecover"));
   pectin_begin_recording(&open, target_key(dst), dst->surface_id, pass.generation);
   return true;
}

static bool
reference_join(bool initialized, const struct mfws_surface *dst, struct mf_job *part, uint64_t *receipt)
{
   if (!initialized || pectin_ws_dead())
      return false;
   pectin_order_restore(&order);
   uint32_t draws;
   if (!pectin_can_share(&open, target_key(dst), held.active, true) || !attach(part, &draws)) {
      pectin_order_submit(&order, PECTIN_SUBMIT);
      if (pectin_ws_dead() || !reference_begin(dst, NULL))
         return false;
      if (!attach(part, &draws)) {
         open.active = false;
         destroy(NULL);
         return false;
      }
   }
   pectin_record_part(&open, receipt, draws);
   return true;
}

static void
reference_others(const struct mfws_surface *dst)
{
   pectin_order_restore(&order);
   if (!pectin_can_share(&open, target_key(dst), held.active, false))
      pectin_order_submit(&order, PECTIN_SUBMIT);
}
