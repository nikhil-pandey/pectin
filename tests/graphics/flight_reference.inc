/* The submission and wait state changes from mfws.c. No native device calls. */
static int
reference_publish(struct pectin_flights *queue, struct mf_bo target, const struct pectin_foreign *sources,
                  struct pectin_publication job)
{
   const int current = queue->slots.current;
   struct pectin_flight *slot = &queue->jobs[current];
   queue->pending[current] = true;
   slot->sequence = job.sequence;
   slot->post = job.post;
   slot->target = target;
   queue->cache_readers[current] = job.big;
   slot->draws = job.draws;
   slot->width = job.width;
   slot->height = job.height;
   slot->submitted = job.submitted;
   slot->ops = job.ops;
   slot->textures = sources->count;
   slot->upload_kib = (job.small + job.large) / 1024u;
   slot->sync_kib = (uint32_t)(job.sync_bytes / 1024u);
   slot->user_sync = job.user_sync;
   slot->texture_kib = 0;
   for (uint32_t i = 0; i < sources->count; ++i) {
      const struct mf_bo *bo = &sources->buffers[i];
      if (bo->handle != target.handle && bo->size != ~0u)
         slot->texture_kib += bo->size / 1024u;
   }
   queue->slots.last = current;
   queue->slots.current = queue->slots.next;
   do
      queue->slots.next = (queue->slots.next + 1) % 24;
   while (queue->slots.next == queue->slots.parked);
   return current;
}

static uint32_t
reference_start_wait(struct pectin_flights *queue, int index)
{
   if (!queue->pending[index])
      return PECTIN_WAIT_IDLE;
   queue->pending[index] = false;
   queue->cache_readers[index] = false;
   const struct pectin_flight *slot = &queue->jobs[index];
   if (slot->post)
      return slot->target.no_post_sync ? PECTIN_WAIT_SKIP_SYNC : PECTIN_WAIT_CACHE_SYNC;
   return PECTIN_WAIT_SEQUENCE;
}
