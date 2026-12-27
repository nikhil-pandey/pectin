/* Native submission and parking order from mfws.c before the Rust port.
 * Platform operations are shared with the event recorder in order_parity.c. */
static bool reference_submit(unsigned mode);

static void
reference_restore(void)
{
   if (!parked.active)
      return;
   if (open.active)
      reference_submit(PECTIN_QUEUE);
   if (!parked.active)
      return;
   copy_job(true);
   parked.active = false;
   queue.slots.next = queue.slots.current;
   queue.slots.current = queue.slots.parked;
   queue.slots.parked = -1;
}

static void
reference_replay(void)
{
   if (!held.active)
      return;
   held.active = false;
   if (open.active)
      reference_submit(PECTIN_FORCE);
   if (begin_clear())
      reference_submit(PECTIN_FORCE);
}

static bool
reference_submit(unsigned mode)
{
   const bool wait = mode == PECTIN_DRAIN || (!async && (mode == PECTIN_SUBMIT || mode == PECTIN_SUBMIT_OPEN));
   if (wait || mode == PECTIN_SUBMIT)
      reference_restore();
   if (mode != PECTIN_QUEUE)
      reference_replay();
   if (open.active && !open.progress.draws && load == MF_LOAD_CLEAR && !held.active &&
       mode == PECTIN_QUEUE && open.target.handle && !off("clearfold")) {
      held = (struct pectin_held_clear){.handle = open.target.handle, .generation = open.before, .active = true};
      memcpy(held.color, color, sizeof(color));
      open.active = false;
      cache = false;
      save_clear();
      return false;
   }
   const bool work = open.active || (wait && queue.pending[1]);
   const uint64_t start = work ? clock_ns() : 0;
   if (open.active) {
      open.active = false;
      const bool used = cache;
      cache = false;
      finish(!open.progress.draws && load != MF_LOAD_CLEAR, used);
   }
   if (wait)
      wait_all();
   if (work)
      elapsed(clock_ns() - start);
   return work;
}

static uint64_t
reference_run(unsigned request, uint32_t handle)
{
   if (request <= PECTIN_SUBMIT_OPEN)
      return reference_submit(request);
   reference_restore();
   if (request == FLUSH_FOR) {
      bool work = reference_submit(PECTIN_QUEUE);
      if (held.active && held.handle == handle) {
         reference_replay();
         work = true;
      }
      work = work || open.active || queue.pending[1];
      wait_all();
      return work;
   }
   if (open.active && !held.active && async) {
      reference_submit(PECTIN_QUEUE);
      if (!held.active && queue.pending[1])
         return queue.jobs[1].sequence;
   }
   return 0;
}

static bool
reference_reads(const struct pectin_job_view *view)
{
   const uintptr_t home = (uintptr_t)view->home;
   for (uint32_t i = 0; i < view->count; ++i) {
      const uintptr_t at = (uintptr_t)view->buffers[i];
      const struct mf_bo *bo = at - home < view->size ? (const struct mf_bo *)((uintptr_t)view->batch + (at - home))
                                                     : view->buffers[i];
      if (bo->handle != view->target.handle &&
          (bo->handle == view->dst.handle || (bo->surface_id && bo->surface_id == view->dst.surface_id)))
         return true;
   }
   return false;
}
