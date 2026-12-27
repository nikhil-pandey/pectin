/* Word boundaries, retry deadlines and counters from mfws.c. */
static bool
reference_off(const char *text, const char *word)
{
   const size_t length = strlen(word);
   for (const char *q = text; (q = strstr(q, word)) != NULL; q += length) {
      const bool left = q == text || q[-1] == ' ' || q[-1] == ',' || q[-1] == '\n' || q[-1] == '\t';
      const char end = q[length];
      if (left && (end == 0 || end == ' ' || end == ',' || end == '\n' || end == '\t' || end == '\r'))
         return true;
   }
   return false;
}

static uint64_t
reference_failure(struct pectin_recovery *recovery, uint64_t now)
{
   if (now - recovery->last_failure > 10 * SECOND) {
      recovery->failures = 0;
      recovery->next_pause = SECOND;
   }
   recovery->last_failure = now;
   recovery->delay = 0;
   if (++recovery->failures < 4)
      return 0;
   recovery->failures = 3;
   recovery->delay = recovery->next_pause;
   recovery->next_pause *= 2;
   if (recovery->next_pause > 60 * SECOND)
      recovery->next_pause = 60 * SECOND;
   return now + recovery->delay;
}

static void
reference_elapsed(struct pectin_timing *timing, uint64_t start, uint64_t end, bool waiting)
{
   timing->total += end - start;
   if (waiting) {
      timing->wait += end - start;
   } else {
      timing->submission += end - start;
      ++timing->batches;
   }
}
