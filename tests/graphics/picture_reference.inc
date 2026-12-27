/* Same-picture decisions from mfws.c at 009ddcf with projected fields. */
static bool reference_record(struct drawn *g_drawn, uint32_t handle, uint64_t h, uint64_t before, uint64_t after)
{
   struct drawn *e = &g_drawn[handle % 256];
   const bool same = e->handle == handle && e->hash == h && e->gen == before;
   *e = (struct drawn){ handle, h, after };
   return same;
}
