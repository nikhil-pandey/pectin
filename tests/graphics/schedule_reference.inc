/* Scheduling branches from graphics/compositor/mfws.c at 3e40a83.
 * Record the native operations instead of executing them. */
static struct pectin_switch
reference_switch(struct pectin_target t, bool can_park)
{
   struct pectin_switch result = {0};
   if (t.before) {
      result.submit = true;
      if (t.parked) {
         if (!t.passes)
            result.restore = true;
      } else if (can_park) {
         result.try_park = true;
      }
      return result;
   }
   if (t.parked) {
      if (t.same_parked) {
         result.restore = true;
         t.active = true;
         t.same_open = true;
      } else if (!t.passes) {
         result.restore = true;
         result.submit = true;
         t.active = false;
      }
   }
   if (t.active && !t.same_open) {
      if (can_park)
         result.try_park = true;
      else
         result.submit = true;
   }
   return result;
}

static struct pectin_clear_start
reference_begin(struct pectin_held_clear *held, uint32_t handle, uint64_t gen, bool same, bool load)
{
   uint64_t held_gen = 0;
   bool fold = false, submit = false;
   if (held->active && same) {
      held->active = false;
      held_gen = held->generation;
      if (load)
         fold = true;
   } else if (held->active && handle == held->handle) {
      submit = true;
   }
   return (struct pectin_clear_start){held_gen ? held_gen : gen, fold, submit};
}

static bool
reference_needed(const struct pectin_held_clear *held, uint32_t handle, bool same, const uint32_t *tex, unsigned n)
{
   if (!held->active)
      return false;
   bool hit = handle == held->handle && !same;
   for (unsigned t = 0; t < n && !hit; ++t)
      hit = tex[t] == held->handle;
   return hit;
}

static bool
zero_color(const float c[4])
{
   return c[0] == 0.0f && c[1] == 0.0f && c[2] == 0.0f && c[3] == 0.0f;
}

static unsigned
reference_take(struct pectin_held_clear *held, bool dead, bool same, const float *open)
{
   if (dead) {
      /* nothing is held */
   } else if (held->active && same && zero_color(held->color)) {
      held->active = false;
      return PECTIN_TAKE_HELD;
   } else if (open && zero_color(open)) {
      return PECTIN_TAKE_OPEN;
   }
   return PECTIN_TAKE_NONE;
}

static struct pectin_status
reference_status(const bool slots[24], bool active, bool parked, bool held, bool dead)
{
   struct pectin_status result = {.work = active};
   if (!active) {
      for (int k = 0; k < 24; ++k)
         if (slots[k]) {
            result.work = true;
            break;
         }
   }
   if (!dead) {
      if (active || parked) {
         result.fused = true;
         result.pending = true;
      } else if (held) {
         result.pending = true;
      } else {
         for (int k = 0; k < 24; ++k)
            if (slots[k])
               result.pending = true;
      }
   }
   result.nowait = !dead && active && !held;
   return result;
}
