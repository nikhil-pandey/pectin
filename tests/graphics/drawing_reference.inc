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
