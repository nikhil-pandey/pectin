/* Test-only expression recorder. The native graphics suite separately
 * compares serialized instructions using Mesa's generated builders. */
#pragma once

#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>

typedef struct nir_def {
   const char *op;
   unsigned num_components;
   uint64_t immediate[3];
   struct nir_def *args[4];
} nir_def;

typedef struct {
   unsigned count;
   nir_def nodes[256];
} nir_builder;

static inline nir_def *record(nir_builder *b, nir_def def)
{
   assert(b->count < 256);
   nir_def *out = &b->nodes[b->count++];
   *out = def;
   return out;
}

static inline uint64_t bits(double value)
{
   uint64_t out;
   memcpy(&out, &value, sizeof(out));
   return out;
}

#define NODE(op, width, ...) record(b, (nir_def){ #op, width, __VA_ARGS__ })
#define UNARY(op) static inline nir_def *nir_##op(nir_builder *b, nir_def *x) \
   { return NODE(op, x->num_components, .args = {x}); }
#define BINARY(op) static inline nir_def *nir_##op(nir_builder *b, nir_def *x, nir_def *y) \
   { return NODE(op, x->num_components, .args = {x, y}); }
#define IMM(op) static inline nir_def *nir_##op(nir_builder *b, nir_def *x, uint64_t y) \
   { return NODE(op, x->num_components, .immediate = {y}, .args = {x}); }
#define EXTRACT(op) static inline nir_def *nir_##op(nir_builder *b, nir_def *x, unsigned at, unsigned size) \
   { return NODE(op, 1, .immediate = {at, size}, .args = {x}); }

UNARY(b2f32)
UNARY(u2f32)
UNARY(i2f32)
UNARY(inot)
BINARY(iand)
BINARY(ior)
BINARY(ishl)
BINARY(ushr)
BINARY(uge)
BINARY(ilt)
BINARY(fmax)
BINARY(fmul)
IMM(iadd_imm)
IMM(imul_imm)
IMM(iand_imm)
IMM(ieq_imm)
IMM(uge_imm)
IMM(ult_imm)
IMM(ishl_imm)
IMM(ushr_imm)
EXTRACT(ubitfield_extract_imm)
EXTRACT(ibitfield_extract_imm)

static inline nir_def *nir_imm_false(nir_builder *b)
{ return NODE(imm_false, 1, .immediate = {0}); }
static inline nir_def *nir_imm_float(nir_builder *b, float x)
{ return NODE(imm_float, 1, .immediate = {bits(x)}); }
static inline nir_def *nir_imm_vec3(nir_builder *b, float x, float y, float z)
{ return NODE(imm_vec3, 3, .immediate = {bits(x), bits(y), bits(z)}); }
static inline nir_def *nir_fmul_imm(nir_builder *b, nir_def *x, double y)
{ return NODE(fmul_imm, 1, .immediate = {bits(y)}, .args = {x}); }
static inline nir_def *nir_isub_imm(nir_builder *b, uint64_t x, nir_def *y)
{ return NODE(isub_imm, 1, .immediate = {x}, .args = {y}); }
static inline nir_def *nir_channel(nir_builder *b, nir_def *x, unsigned i)
{ assert(i < x->num_components); return NODE(channel, 1, .immediate = {i}, .args = {x}); }
static inline nir_def *nir_replicate(nir_builder *b, nir_def *x, unsigned count)
{ return NODE(replicate, count, .args = {x}); }
static inline nir_def *nir_vector_insert_imm(nir_builder *b, nir_def *x, nir_def *y, unsigned i)
{ return NODE(vector_insert, x->num_components, .immediate = {i}, .args = {x, y}); }
static inline nir_def *nir_bcsel(nir_builder *b, nir_def *cond, nir_def *x, nir_def *y)
{ return NODE(bcsel, x->num_components, .args = {cond, x, y}); }
static inline nir_def *nir_flrp(nir_builder *b, nir_def *x, nir_def *y, nir_def *t)
{ return NODE(flrp, x->num_components, .args = {x, y, t}); }
static inline nir_def *nir_vec(nir_builder *b, nir_def **c, unsigned n)
{ assert(n == 3); return NODE(vec, 3, .args = {c[0], c[1], c[2]}); }
static inline nir_def *nir_vec4(nir_builder *b, nir_def *x, nir_def *y, nir_def *z, nir_def *w)
{ return NODE(vec4, 4, .args = {x, y, z, w}); }
