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

#include "../../graphics-v3d/native/nir_cursor.h"

enum {
   PECTIN_NIR_COMPUTE, PECTIN_NIR_FRAGMENT, PECTIN_NIR_VERTEX,
   PECTIN_NIR_PARTIAL, PECTIN_NIR_PLACE, PECTIN_NIR_PACK,
   PECTIN_NIR_CONFIG, PECTIN_NIR_VALUES, PECTIN_NIR_XR, PECTIN_NIR_POINT, PECTIN_NIR_BASE,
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

static void
pectin_nir_begin(struct pectin_nir_pass *out, struct pectin_nir_cursor *pass, nir_shader *s,
                 bool intrinsics, nir_metadata preserved, const void *context, const char *when)
{
   static const struct pectin_nir_ops ops = {
      .next = pectin_nir_next, .finish = pectin_nir_finish, .textures = &texture_ops,
   };
   pectin_nir_start(pass, s, intrinsics, preserved, when);
   *out = (struct pectin_nir_pass){pass, &ops, nir_alu_builder(&pass->builder), context};
}

#define PECTIN_NIR_PASS(out, cursor, shader, intrinsics, preserved, context) \
   pectin_nir_begin(out, cursor, shader, intrinsics, preserved, context, \
      (intrinsics ? "after nir_shader_intrinsics_pass in " __FILE__ ":" NIR_STRINGIZE(__LINE__) : \
                    "after nir_shader_instructions_pass in " __FILE__ ":" NIR_STRINGIZE(__LINE__)))

#endif
