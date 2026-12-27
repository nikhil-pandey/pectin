#include "graphics/compiler/air_bc.h"
#define mf_bc_texel reference_bc_texel
#include "graphics/compiler/air_bc.c"
#undef mf_bc_texel

#include <stdio.h>

/* C compilers may evaluate independent arguments in either order. Compare
 * the graph rooted at the returned value rather than instruction numbers. */
static void compare(const nir_def *c, const nir_def *rust)
{
   if (c == rust)
      return;
   assert(c && rust && !strcmp(c->op, rust->op));
   assert(c->num_components == rust->num_components);
   assert(!memcmp(c->immediate, rust->immediate, sizeof(c->immediate)));
   for (unsigned i = 0; i < 4; ++i)
      compare(c->args[i], rust->args[i]);
}

int main(void)
{
   nir_def x = {"x", 1}, y = {"y", 1};
   for (unsigned kind = 1; kind <= 5; ++kind) {
      nir_def block = {"block", kind == 1 || kind == 4 ? 2 : 4};
      for (unsigned sign = 0; sign <= (kind >= 4); ++sign) {
         nir_builder c = {0}, rust = {0};
         compare(reference_bc_texel(&c, kind, sign, &block, &x, &y),
                 mf_bc_texel(&rust, kind, sign, &block, &x, &y));
         assert(c.count == rust.count);
      }
   }
   puts("PASS BC1-5 expression graphs and constants");
   return 0;
}
