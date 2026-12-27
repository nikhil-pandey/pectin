/* The original draw_locked producer scan, byte offset, and allocation rule.
 * Native waits can retire a later slot in the same scan. */
static struct pectin_blur_copy
reference_blur(struct pectin_bound *textures, struct blur_region crop, const struct mf_bo *previous)
{
   for (int i = 0; i < 24; i++)
      if (queue.pending[i] && queue.jobs[i].target.handle == textures->buffers[0]->handle)
         wait_slot(i);
   uint32_t offset = textures->offsets[0] + crop.y * textures->pitch[0] + crop.x * 8;
   return (struct pectin_blur_copy){offset, true, !previous || previous->size < crop.size};
}

static bool
reference_clean(const struct mfws_surface *s)
{
   const struct pectin_content content = {s->handle, s->va, s->gen};
   return s->gpu_clean || (pectin_synced_at(&synced, content) && !no_track);
}

/* Hardware clear selection from the old mfws_clear. Keep the submission
 * and metadata transitions on the same order controller as production. */
static bool
reference_clear(const struct mfws_surface *dst, struct pectin_clear plan,
                bool (*hardware)(uint32_t, const struct mfws_surface *, const struct pectin_color *),
                bool (*fallback)(uint32_t, const struct mfws_surface *, const struct pectin_quad *))
{
   if (plan.action == PECTIN_CLEAR_REJECT)
      return false;
   if (plan.action == PECTIN_CLEAR_HW && hardware(47, dst, &plan.color))
      return true;
   const struct pectin_quad quad = pectin_full_quad(dst->width, dst->height, plan.color, false);
   return fallback(47, dst, &quad);
}

static bool
reference_hardware(const struct mfws_surface *dst, const struct pectin_color *color,
                   void (*replace)(const struct pectin_color *),
                   bool (*start)(const struct mfws_surface *, const struct pectin_color *))
{
   uint32_t action = pectin_order_clear(&order, target_key(dst));
   if (action == PECTIN_ORDER_REPLACE)
      replace(color);
   else if (action != PECTIN_ORDER_BEGIN || !start(dst, color))
      return false;
   pectin_ws_drawn(0, true);
   return true;
}
