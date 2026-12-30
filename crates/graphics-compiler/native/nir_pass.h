/*
 * Mesa 26.3.2 src/compiler/nir/nir.h (_PASS, NIR_PASS) and
 * src/compiler/nir/nir_builder.h (instruction and intrinsic passes).
 * Split the native pass envelope and safe list iteration at each Rust visit.
 *
 * Copyright © 2014 Connor Abbott
 * Copyright © 2014-2015 Broadcom
 *
 * Permission is hereby granted, free of charge, to any person obtaining a
 * copy of this software and associated documentation files (the "Software"),
 * to deal in the Software without restriction, including without limitation
 * the rights to use, copy, modify, merge, publish, distribute, sublicense,
 * and/or sell copies of the Software, and to permit persons to whom the
 * Software is furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice (including the next
 * paragraph) shall be included in all copies or substantial portions of the
 * Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 * IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 * FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.  IN NO EVENT SHALL
 * THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 * LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
 * FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS
 * IN THE SOFTWARE.
 */

#ifndef PECTIN_NIR_PASS_H
#define PECTIN_NIR_PASS_H

/* Each private compiler job has its own stationary builder and snapshots.
 * The next block is saved on entry, before a visitor can split the block.
 * Each SSA edit can also remove the current instruction. */
enum {
   PECTIN_NIR_COMPUTE, PECTIN_NIR_FRAGMENT, PECTIN_NIR_VERTEX,
   PECTIN_NIR_PARTIAL, PECTIN_NIR_PLACE, PECTIN_NIR_PACK,
   PECTIN_NIR_CONFIG, PECTIN_NIR_VALUES, PECTIN_NIR_XR, PECTIN_NIR_POINT, PECTIN_NIR_BASE,
};

struct pectin_nir_cursor {
   struct shader_scan walk;
   nir_block *next_block;
   nir_builder builder;
   nir_metadata preserved;
   const char *name, *when;
   struct blob before;
   bool intrinsics, skipped, changed, progress;
};

struct pectin_nir_ops {
   nir_instr *(*next)(struct pectin_nir_cursor *, bool);
   bool (*finish)(struct pectin_nir_cursor *);
   const struct pectin_texture_ops *textures;
};

struct pectin_nir_pass {
   struct pectin_nir_cursor *cursor;
   const struct pectin_nir_ops *ops;
   struct pectin_nir_alu alu;
   const void *context;
};

_Static_assert(sizeof(struct pectin_nir_ops) == 24 && _Alignof(struct pectin_nir_ops) == 8 &&
               offsetof(struct pectin_nir_ops, next) == 0 && offsetof(struct pectin_nir_ops, finish) == 8 &&
               offsetof(struct pectin_nir_ops, textures) == 16, "pectin_nir_ops");
_Static_assert(sizeof(struct pectin_nir_pass) == 40 && _Alignof(struct pectin_nir_pass) == 8 &&
               offsetof(struct pectin_nir_pass, cursor) == 0 && offsetof(struct pectin_nir_pass, ops) == 8 &&
               offsetof(struct pectin_nir_pass, alu) == 16 && offsetof(struct pectin_nir_pass, context) == 32,
               "pectin_nir_pass");

static void
pectin_nir_before(nir_builder *b, nir_instr *instr)
{
   b->cursor = nir_before_instr(instr);
}

static nir_instr *
pectin_nir_next(struct pectin_nir_cursor *pass, bool changed)
{
   if (pass->skipped)
      return NULL;
   pass->changed |= changed;
   struct shader_scan *walk = &pass->walk;
   for (;;) {
      while (walk->block) {
         while (walk->instruction) {
            nir_instr *instr = walk->instruction;
            walk->instruction = nir_instr_next(instr);
            if (!pass->intrinsics || instr->type == nir_instr_type_intrinsic)
               return instr;
         }
         walk->block = pass->next_block;
         if (walk->block) {
            pass->next_block = nir_block_cf_tree_next(walk->block);
            walk->instruction = nir_block_first_instr(walk->block);
         }
      }
      if (walk->function)
         pass->progress |= nir_progress(pass->changed, walk->function->impl, pass->preserved);
      nir_function_impl *impl = scan_next_function(walk);
      if (!impl)
         return NULL;
      pass->changed = false;
      pass->builder = nir_builder_create(impl);
      pass->next_block = nir_block_cf_tree_next(walk->block);
   }
}

static bool
pectin_nir_finish(struct pectin_nir_cursor *pass)
{
   if (pass->skipped)
      return false;
   nir_shader *s = pass->walk.shader;
   if (pass->progress) {
      nir_validate_shader(s, pass->when);
      if (should_print_nir(s)) {
         if (s->nir_pass_recursed)
            printf("%s (finished)\n", pass->name);
         nir_print_shader_dbg(s, stdout);
      }
      nir_metadata_check_validation_flag(s);
   } else if (NIR_DEBUG(EXTENDED_VALIDATION)) {
      nir_validate_shader(s, pass->when);
   }
   nir_validate_progress_finish(s, &pass->before, pass->progress, pass->when);
   if (should_print_nir(s) && --s->nir_pass_depth == 0) {
      simple_mtx_unlock(&nir_print_lock);
      s->nir_pass_recursed = false;
   }
   if (NIR_DEBUG(CLONE)) {
      nir_shader *clone = nir_shader_clone(ralloc_parent(s), s);
      nir_shader_replace(s, clone);
   }
   if (NIR_DEBUG(SERIALIZE))
      nir_shader_serialize_deserialize(s);
   return pass->progress;
}

static void
pectin_nir_begin(struct pectin_nir_pass *out, struct pectin_nir_cursor *pass, nir_shader *s,
                 bool intrinsics, nir_metadata preserved, const void *context, const char *when)
{
   static const struct pectin_nir_ops ops = {
      .next = pectin_nir_next, .finish = pectin_nir_finish, .textures = &texture_ops,
   };
   *pass = (struct pectin_nir_cursor){
      .walk.shader = s, .preserved = preserved, .intrinsics = intrinsics, .when = when,
      .name = intrinsics ? "nir_shader_intrinsics_pass" : "nir_shader_instructions_pass",
   };
   *out = (struct pectin_nir_pass){pass, &ops, nir_alu_builder(&pass->builder), context};
   if (should_skip_nir(pass->name)) {
      printf("skipping %s\n", pass->name);
      pass->skipped = true;
      return;
   }
   if (NIR_DEBUG(INVALIDATE_METADATA))
      nir_metadata_invalidate(s);
   else if (NIR_DEBUG(EXTENDED_VALIDATION))
      nir_metadata_require_most(s);
   nir_metadata_set_validation_flag(s);
   if (should_print_nir(s)) {
      if (s->nir_pass_depth++ == 0)
         simple_mtx_lock(&nir_print_lock);
      else
         s->nir_pass_recursed = true;
      printf("%s\n", pass->name);
   }
   pass->before = nir_validate_progress_setup(s);
}

#define PECTIN_NIR_PASS(out, cursor, shader, intrinsics, preserved, context) \
   pectin_nir_begin(out, cursor, shader, intrinsics, preserved, context, \
      (intrinsics ? "after nir_shader_intrinsics_pass in " __FILE__ ":" NIR_STRINGIZE(__LINE__) : \
                    "after nir_shader_instructions_pass in " __FILE__ ":" NIR_STRINGIZE(__LINE__)))

#endif
