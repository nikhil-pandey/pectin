/* Slot and GPU retry state transitions from mfws.c at f1935f6. */
static struct pectin_slots advance(struct pectin_slots s)
{
   s.current = s.next;
   do
      s.next = (s.next + 1) % 24;
   while (s.next == s.parked);
   return s;
}

static struct pectin_recovery failed(struct pectin_recovery state, uint64_t now)
{
   const uint64_t second = 1000000000ull;
   if (now - state.last_failure > 10 * second) {
      state.failures = 0;
      state.next_pause = second;
   }
   state.last_failure = now;
   state.delay = 0;
   if (++state.failures < 4)
      return state;
   state.failures = 3;
   state.delay = state.next_pause;
   state.next_pause *= 2;
   if (state.next_pause > 60 * second)
      state.next_pause = 60 * second;
   return state;
}
