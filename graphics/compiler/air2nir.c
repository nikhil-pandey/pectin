/* Native AIR interface for crates/graphics-air. Keep Mesa's private graph
 * structures and the per-shader value cache here. Rust owns LLVM module
 * edits, translation order, operand analysis and lowering policy. */
#include "air2nir.h"
#include "air_analysis.h"
#include "air_lower.h"
#include "air_math.h"

#include <stdio.h>
#include <string.h>

#include <llvm-c/Core.h>
#include <llvm-c/Target.h>

#include "compiler/glsl_types.h"
#include "compiler/nir/nir.h"
#include "compiler/nir/nir_format_convert.h"
#include "util/u_dynarray.h"
#include "compiler/nir/nir_builder.h"
#include "compiler/nir/nir_builtin_builder.h"
#include "util/half_float.h"
#include "util/hash_table.h"
#include "util/ralloc.h"

struct aval {
   enum aval_kind kind;
   nir_def *def;          /* AV_VALUE */
#define MAX_AGG 24
#define MAX_CLIP_DISTANCES 8   /* V3D ucp_enables, two varying slots */
   nir_def *m[MAX_AGG];   /* AV_AGG members */
   unsigned nm;
   unsigned res;          /* buffer / texture / sampler slot */
   nir_def *offset;       /* AV_PTR_* byte offset (32-bit) */
   nir_def *nn;           /* AV_PTR_* that may be null (a select / phi with a null side): 1-bit
                           * "not null"; loads through it read 0 when null. NULL = never null.
                           * AV_TEXTURE from an argument buffer: always set */
   nir_variable *priv;    /* AV_PTR_PRIV: the uint[] variable backing the alloca */
   uint64_t cand;         /* AV_PTR_SSBO: the buffers (bits) a run-time choice (select / phi of pointers
                           * into different buffers) can point into; 0 = always 'res' */
   nir_def *which;        /* with cand: the chosen buffer's number (32-bit) */
};

#if 0 /* Retain the original pointer projections. Rust uses the cache directly. */
static bool
is_mem_ptr(const struct aval *a)
{
   return a && (a->kind == AV_PTR_UBO || a->kind == AV_PTR_SSBO || a->kind == AV_PTR_SHARED ||
                a->kind == AV_PTR_PRIV || a->kind == AV_PTR_GLOBAL);
}

static struct mf_air_address
address(const struct aval *a)
{
   return (struct mf_air_address){
      .root = { a->kind, a->res, a->priv, a->cand, a->nn != NULL },
      .offset = a->offset,
      .nn = a->nn,
      .which = a->which,
   };
}
#endif

_Static_assert(MAX_AGG == 24 && MAX_CLIP_DISTANCES == 8 && MF_AIR_TILE_MAX_RTS == 8 &&
               MF_AIR_IB_PARAM_UBO == 31 && MF_AIR_CL_ARGUMENTS == 3 && MF_AIR_MAX_TG_BUFFERS == 31,
               "Rust AIR interface limits");
_Static_assert(MF_AIR_MAX_VARYINGS == 32 && sizeof(struct mf_air_varyings) == 4100 &&
               _Alignof(struct mf_air_varyings) == 4 && offsetof(struct mf_air_varyings, names) == 4,
               "Rust AIR varying slots");

struct phi_var {
   LLVMValueRef phi;
   void *var;
   nir_variable *which;  /* pointer phi over several buffers: the buffer's number */
   nir_variable *nn;  /* pointer phi that may be null: its 1-bit "not null" temporary */
};

_Static_assert(sizeof(struct phi_var) == 32 && _Alignof(struct phi_var) == 8 &&
               offsetof(struct phi_var, phi) == 0 && offsetof(struct phi_var, var) == 8 &&
               offsetof(struct phi_var, which) == 16 && offsetof(struct phi_var, nn) == 24,
               "AIR phi destinations");

struct ctx {
   nir_builder b;
   LLVMTargetDataRef td;
   struct hash_table *vals;
   struct mf_air_varyings *vary;
   struct mf_air_info *info;
   char *err;
   size_t err_size;
   bool failed;
   /* control flow: LLVM block -> its NIR block and the nop that marks
    * where phi stores for its successors go (just before the jump) */
   struct hash_table *blocks;   /* LLVMBasicBlockRef -> struct ablock */
   /* The phis, in program order (their stores are emitted in this order,
    * so it must not depend on where things are in memory). */
   struct util_dynarray phis;    /* struct phi_var: phi -> nir_variable */
   struct util_dynarray aggphis; /* struct phi_var: struct phi -> nir_variable *[members] */
   bool has_priv;               /* allocas were translated (indirect derefs to lower) */
   bool has_subgroups;          /* subgroup ops emitted (lower reductions/scans/shuffles) */
   bool has_gradients;
   nir_load_const_instr *ib_base_const; /* patched to imageblock_shared_base after globals */
   nir_def *ib_size_def;        /* uvec2(imageblock_w, imageblock_h) from param UBO */
   /* tile function: implicit imageblock members (byte offset -> render target), see
    * MF_AIR_TILE_RT_SLOT */
   struct mf_air_interface io;
   struct mf_air_tile_state tile;
   bool opencl;                 /* an OpenCL kernel: see mf_air_to_nir_linked */
};

struct ablock {
   nir_block *block;
   nir_instr *end_nop;
};

#if 0 /* Rust writes the first diagnostic directly to the caller's buffer. */
#include <stdarg.h>
static void
fail(struct ctx *c, const char *fmt, ...)
{
   if (c->failed)
      return;
   c->failed = true;
   va_list ap;
   va_start(ap, fmt);
   vsnprintf(c->err, c->err_size, fmt, ap);
   va_end(ap);
}
#endif

/* ---- metadata helpers ---------------------------------------------------- */

static const char *
md_str(LLVMValueRef v)
{
   unsigned len;
   if (!v || !LLVMIsAMDString(v))
      return NULL;
   return LLVMGetMDString(v, &len);
}

/* ---- types --------------------------------------------------------------- */

#if 0 /* Retain the original type queries. The bound interface now carries the width. */
static _Thread_local bool t_int64;

static bool
type_shape(LLVMTypeRef t, unsigned *ncomp, unsigned *bits, bool *is_float)
{
   return mf_air_type_shape(t, t_int64, ncomp, bits, is_float);
}

static const struct glsl_type *
glsl_for(LLVMTypeRef t)
{
   unsigned n, bits;
   bool f;
   if (!type_shape(t, &n, &bits, &f) || bits != 32)
      return NULL;
   return glsl_vector_type(f ? GLSL_TYPE_FLOAT : GLSL_TYPE_INT, n);
}

/* any scalar/vector shape, for phi temporaries */
static const struct glsl_type *
glsl_for_any(LLVMTypeRef t)
{
   unsigned n, bits;
   bool f;
   if (!type_shape(t, &n, &bits, &f) || n > 16)
      return NULL;
#else
nir_variable *
pectin_air_phi_local(nir_builder *b, unsigned n, unsigned bits, bool f, bool aggregate)
{
#endif
   enum glsl_base_type bt;
   switch (bits) {
   case 1:  bt = GLSL_TYPE_BOOL; break;
   case 8:  bt = GLSL_TYPE_UINT8; break;
   case 16: bt = f ? GLSL_TYPE_FLOAT16 : GLSL_TYPE_UINT16; break;
   case 64: bt = GLSL_TYPE_UINT64; break;
   default: bt = f ? GLSL_TYPE_FLOAT : GLSL_TYPE_UINT; break;
   }
#if 0
   return glsl_vector_type(bt, n);
#else
   const struct glsl_type *type = glsl_vector_type(bt, n);
   return type ? nir_local_variable_create(b->impl, type, aggregate ? "sphi" : "phi") : NULL;
#endif
}

/* ---- values -------------------------------------------------------------- */

static struct aval *
new_val(struct ctx *c, LLVMValueRef v, enum aval_kind kind)
{
   struct aval *a = rzalloc(c->vals, struct aval);
   a->kind = kind;
   _mesa_hash_table_insert(c->vals, v, a);
   return a;
}

_Static_assert(sizeof(struct aval) == 256 && _Alignof(struct aval) == 8 &&
               offsetof(struct aval, kind) == 0 && offsetof(struct aval, def) == 8 &&
               offsetof(struct aval, m) == 16 && offsetof(struct aval, nm) == 208 &&
               offsetof(struct aval, res) == 212 && offsetof(struct aval, offset) == 216 &&
               offsetof(struct aval, nn) == 224 && offsetof(struct aval, priv) == 232 &&
               offsetof(struct aval, cand) == 240 && offsetof(struct aval, which) == 248,
               "shader-owned AIR cache entries");

_Static_assert(sizeof(struct mf_air_info) == 704 && _Alignof(struct mf_air_info) == 8 &&
               offsetof(struct mf_air_info, stage) == 0 && offsetof(struct mf_air_info, vertex_input_mask) == 4 &&
               offsetof(struct mf_air_info, vertex_input_components) == 8 && offsetof(struct mf_air_info, buffer_mask) == 24 &&
               offsetof(struct mf_air_info, buffer_size) == 28 && offsetof(struct mf_air_info, texture_mask) == 152 &&
               offsetof(struct mf_air_info, sampler_mask) == 156 && offsetof(struct mf_air_info, render_target_mask) == 160 &&
               offsetof(struct mf_air_info, inline_sampler_count) == 164 && offsetof(struct mf_air_info, inline_sampler_bits) == 168 &&
               offsetof(struct mf_air_info, instructions) == 232 && offsetof(struct mf_air_info, blocks) == 236 &&
               offsetof(struct mf_air_info, phis) == 240 && offsetof(struct mf_air_info, function_constants) == 248 &&
               offsetof(struct mf_air_info, fb_fetch_mask) == 264 && offsetof(struct mf_air_info, texture_dim) == 268 &&
               offsetof(struct mf_air_info, imageblock_pixel_bytes) == 284 && offsetof(struct mf_air_info, imageblock_shared_base) == 288 &&
               offsetof(struct mf_air_info, imageblock_min_w) == 292 && offsetof(struct mf_air_info, imageblock_min_h) == 296 &&
               offsetof(struct mf_air_info, tile_rt_mask) == 300 && offsetof(struct mf_air_info, tg_buffer_mask) == 304 &&
               offsetof(struct mf_air_info, tg_buffer_size) == 308 && offsetof(struct mf_air_info, writes_layer) == 432 &&
               offsetof(struct mf_air_info, reads_layer) == 433 && offsetof(struct mf_air_info, writes_stencil) == 434 &&
               offsetof(struct mf_air_info, writes_point_size) == 435 && offsetof(struct mf_air_info, reads_point_coord) == 436 &&
               offsetof(struct mf_air_info, reads_addresses) == 437 && offsetof(struct mf_air_info, writes_addresses) == 438 &&
               offsetof(struct mf_air_info, arg_resources) == 440 && offsetof(struct mf_air_info, arg_resource_count) == 696,
               "AIR shader info");

struct mf_air_values {
   struct ctx *ctx;
   nir_builder *builder;
   LLVMTargetDataRef layout;
   struct mf_air_info *info;
   bool *private_arrays;
   const bool *failed;
   bool int64;
};

_Static_assert(sizeof(struct mf_air_values) == 56 && _Alignof(struct mf_air_values) == 8 &&
               offsetof(struct mf_air_values, ctx) == 0 && offsetof(struct mf_air_values, builder) == 8 &&
               offsetof(struct mf_air_values, layout) == 16 && offsetof(struct mf_air_values, info) == 24 &&
               offsetof(struct mf_air_values, private_arrays) == 32 && offsetof(struct mf_air_values, failed) == 40 &&
               offsetof(struct mf_air_values, int64) == 48 &&
               MF_AIR_INLINE_SAMPLER_BASE == 16 && MF_AIR_MAX_INLINE_SAMPLERS == 8,
               "Rust AIR value lookup");

static struct mf_air_values
values(struct ctx *c)
{
   return (struct mf_air_values){ c, &c->b, c->td, c->info, &c->has_priv, &c->failed, c->io.int64 };
}

/* ralloc owns each entry through shader emission, including across insertions. */
struct aval *
pectin_air_cached(struct ctx *c, LLVMValueRef v)
{
   struct hash_entry *he = _mesa_hash_table_search(c->vals, v);
   return he ? he->data : NULL;
}

struct aval *
pectin_air_new(struct ctx *c, LLVMValueRef v, enum aval_kind kind)
{
   return new_val(c, v, kind);
}

void
pectin_air_shared_layout(nir_builder *b)
{
   b->shader->info.shared_memory_explicit_layout = true;
}

_Static_assert(sizeof(nir_cursor) == 16 && _Alignof(nir_cursor) == 8, "opaque cursor storage");
void
pectin_air_constant_cursor(nir_builder *b, nir_def *after, nir_cursor *saved)
{
   *saved = b->cursor;
   b->cursor = after ? nir_after_instr(nir_def_instr(after)) : nir_before_impl(b->impl);
}

#if 0 /* Retained for upstream comparison. Rust resolves all uncached operands in air2nir/values.rs. */
static struct aval *
get(struct ctx *c, LLVMValueRef v)
{
   struct hash_entry *he = _mesa_hash_table_search(c->vals, v);
   if (he)
      return he->data;
   if (LLVMIsAGlobalVariable(v)) {
      size_t len;
      const char *gname = LLVMGetValueName2(v, &len);
      LLVMValueRef init = LLVMGetInitializer(v);
      if (LLVMGetPointerAddressSpace(LLVMTypeOf(v)) == 3 &&
          c->b.shader->info.stage == MESA_SHADER_COMPUTE) {
         /* kernel-scope 'threadgroup' variable: a range of shared memory */
         nir_builder *b = &c->b;
         uint32_t align = LLVMGetAlignment(v);
         align = align < 16 ? 16 : align;
         uint32_t off = (b->shader->info.shared_size + align - 1) & ~(align - 1);
         uint64_t size = LLVMABISizeOfType(c->td, LLVMGlobalGetValueType(v));
         nir_cursor saved = b->cursor;
         b->cursor = nir_before_impl(b->impl);
         struct aval *a = new_val(c, v, AV_PTR_SHARED);
         a->res = 0;
         a->offset = nir_imm_int(b, (int)off);
         b->cursor = saved;
         b->shader->info.shared_memory_explicit_layout = true;
         b->shader->info.shared_size = off + (uint32_t)((size + 15) & ~15ull);
         return a;
      }
      if (strncmp(gname, "__air_sampler_state", 19) && LLVMGetPointerAddressSpace(LLVMTypeOf(v)) == 2 &&
          mf_air_global_is_fixed_table(v))
         return const_table(c, v, gname);
      if (strncmp(gname, "__air_sampler_state", 19) || !init) {
         fail(c, "global variable %.60s not supported yet", gname);
         return NULL;
      }
      LLVMValueRef w0 = LLVMGetAggregateElement(init, 0);
      const uint64_t bits = w0 && LLVMIsAConstantInt(w0) ? LLVMConstIntGetZExtValue(w0) : 0;
      const uint32_t slot = mf_air_inline_sampler_slot(bits, &c->info->inline_sampler_bits,
                                                       &c->info->inline_sampler_count);
      if (slot == UINT32_MAX) {
         fail(c, "more than %u distinct constexpr samplers", MF_AIR_MAX_INLINE_SAMPLERS);
         return NULL;
      }
      struct aval *a = new_val(c, v, AV_SAMPLER);
      a->res = MF_AIR_INLINE_SAMPLER_BASE + slot;
      c->info->sampler_mask |= 1u << a->res;
      return a;
   }
   if (!LLVMIsAConstant(v)) {
      char *s = LLVMPrintValueToString(v);
      fail(c, "value used before definition: %.120s", s);
      LLVMDisposeMessage(s);
      return NULL;
   }
   /* constant-expression GEPs and casts of a global's address, e.g.
    * 'getelementptr inbounds (i8, ptr addrspace(2) @table, i64 8)' */
   if (LLVMIsAConstantExpr(v) && LLVMGetTypeKind(LLVMTypeOf(v)) == LLVMPointerTypeKind &&
       (LLVMGetConstOpcode(v) == LLVMGetElementPtr || LLVMGetConstOpcode(v) == LLVMBitCast ||
        LLVMGetConstOpcode(v) == LLVMAddrSpaceCast)) {
      struct aval *p = get(c, LLVMGetOperand(v, 0));
      if (!p)
         return NULL;
      if (p->kind == AV_NULL_PTR) {
         struct aval *r = new_val(c, v, AV_NULL_PTR);
         r->res = ~0u;
         return r;
      }
      if (!is_mem_ptr(p)) {
         fail(c, "constant-expression pointer into something that is not memory");
         return NULL;
      }
      /* cached for every use: computed right after the base's offset, which a
       * global's is (at the top of the entry block) */
      nir_builder *b = &c->b;
      nir_cursor saved = b->cursor;
      b->cursor = nir_after_instr(nir_def_instr(p->offset));
      struct aval *r = new_val(c, v, p->kind);
      r->res = p->res;
      r->priv = p->priv;
      r->nn = p->nn;
      r->cand = p->cand;
      r->which = p->which;
      r->offset = LLVMGetConstOpcode(v) == LLVMGetElementPtr ? nir_iadd(b, p->offset, gep_offset(c, v)) : p->offset;
      b->cursor = saved;
      return r;
   }
   /* constant structs (e.g. <{ <4 x float>, <4 x float> }> or <{ float }>) -> AV_AGG */
   if (LLVMGetTypeKind(LLVMTypeOf(v)) == LLVMStructTypeKind) {
      LLVMTypeRef st = LLVMTypeOf(v);
      unsigned nm = LLVMCountStructElementTypes(st);
      if (nm > MAX_AGG) {
         fail(c, "constant struct with %u members (max %u)", nm, MAX_AGG);
         return NULL;
      }
      struct aval *a = new_val(c, v, AV_AGG);
      a->nm = nm;
      for (unsigned i = 0; i < nm; i++) {
         LLVMValueRef elem = LLVMGetAggregateElement(v, i);
         if (!elem) {
            LLVMTypeRef et = LLVMStructGetTypeAtIndex(st, i);
            elem = LLVMIsAConstantAggregateZero(v) ? LLVMConstNull(et) : LLVMGetUndef(et);
         }
         a->m[i] = getd(c, elem);
         if (c->failed)
            return NULL;
      }
      return a;
   }
   /* constants: scalars and vectors of scalars */
   unsigned n, bits;
   bool f;
   if (!type_shape(LLVMTypeOf(v), &n, &bits, &f) || !nir_num_components_valid(n)) {
      /* null pointer constant (e.g. ptr addrspace(1) null for unused texture or
       * buffer). An undef/poison pointer may be any pointer, so null too: that is
       * what a texture argument a function constant switched off leaves in the
       * specialised code (SceneKit's standard_frag samples 'undef' textures in
       * branches its constants never take). */
      if (LLVMGetTypeKind(LLVMTypeOf(v)) == LLVMPointerTypeKind && (LLVMIsNull(v) || LLVMIsUndef(v))) {
         struct aval *a = new_val(c, v, AV_NULL_PTR);
         a->res = ~0u;
         return a;
      }
      char *ts = LLVMPrintTypeToString(LLVMTypeOf(v));
      fail(c, "unsupported constant of type %.80s", ts);
      LLVMDisposeMessage(ts);
      return NULL;
   }
   nir_builder *b = &c->b;
   /* Constants are cached per LLVM value and may be used from any block, so
    * materialise them at the top of the entry block (which dominates all). */
   nir_cursor saved = b->cursor;
   b->cursor = nir_before_impl(b->impl);
   nir_def *d = mf_air_numeric_constant(b, v, n, bits);
   b->cursor = saved;
   if (!d) {
      fail(c, LLVMGetTypeKind(LLVMTypeOf(v)) == LLVMVectorTypeKind
                 ? "unsupported vector constant element" : "unsupported constant");
      return NULL;
   }
   struct aval *a = new_val(c, v, AV_VALUE);
   a->def = d;
   return a;
}
#endif

#if 0 /* Retain the original labels for pointer select diagnostics. */
static const char *
aval_kind_name(const struct aval *a)
{
   static const char *const names[] = { "value", "struct", "UBO pointer", "SSBO pointer", "threadgroup pointer",
                                        "private pointer", "address", "null pointer", "texture", "sampler" };
   return a && (unsigned)a->kind < sizeof(names) / sizeof(names[0]) ? names[a->kind] : "?";
}
#endif

#if 0 /* Rust validates plain operands and preserves the first diagnostic. */
static nir_def *
getd(struct ctx *c, LLVMValueRef v)
{
   struct aval *a = get(c, v);
   if (!a)
      return c->failed ? nir_undef(&c->b, 1, 32) : NULL;   /* keep the builder going; result discarded */
   if (a->kind != AV_VALUE) {
      char *vs = LLVMPrintValueToString(v);
      fail(c, "expected a plain value, got a %s: %.100s",
           a->kind == AV_AGG ? "struct" : is_mem_ptr(a) ? "memory pointer"
           : a->kind == AV_NULL_PTR ? "null pointer"
           : a->kind == AV_TEXTURE ? "texture" : "sampler", vs);
      LLVMDisposeMessage(vs);
      return nir_undef(&c->b, 1, 32);
   }
   if (a->def && !nir_num_components_valid(a->def->num_components)) {
      fail(c, "unsupported vector of %u components", a->def->num_components);
      return nir_undef(&c->b, 1, 32);
   }
   return a->def;
}

static void
set_def(struct ctx *c, LLVMValueRef inst, nir_def *d)
{
   if (!d) {
      fail(c, "internal: null result");
      return;
   }
   new_val(c, inst, AV_VALUE)->def = d;
}
#endif

/* ---- function signature ---------------------------------------------------- */

#if 0 /* Retained for upstream comparison. Rust now matches varying slots and checks I/O types. */
static int
varying_slot(struct ctx *c, const char *name)
{
   for (uint32_t i = 0; i < c->vary->count; i++)
      if (!strcmp(c->vary->names[i], name))
         return VARYING_SLOT_VAR0 + i;
   if (c->vary->count >= MF_AIR_MAX_VARYINGS) {
      fail(c, "too many varyings");
      return VARYING_SLOT_VAR0;
   }
   snprintf(c->vary->names[c->vary->count], sizeof(c->vary->names[0]), "%s", name);
   return VARYING_SLOT_VAR0 + c->vary->count++;
}

/* I/O variables are 32-bit (V3D's VPM/varyings/TLB paths are 32-bit);
 * 16-bit AIR values are converted at the boundary. */
static const struct glsl_type *
glsl_io_for(LLVMTypeRef t)
{
   unsigned n, bits;
   bool f;
   if (!type_shape(t, &n, &bits, &f) || (bits != 32 && bits != 16) || n > 4)
      return NULL;
   return glsl_vector_type(f ? GLSL_TYPE_FLOAT : GLSL_TYPE_INT, n);
}

static nir_def *
io_load(struct ctx *c, nir_variable *var, LLVMTypeRef t)
{
   nir_def *d = nir_load_var(&c->b, var);
   unsigned n, bits;
   bool f;
   if (type_shape(t, &n, &bits, &f) && bits == 16)
      d = f ? nir_f2f16(&c->b, d) : nir_i2i16(&c->b, d);
   return d;
}
#endif

#if 0 /* Rust widens return values and tracks the compact array length. */
void
pectin_air_store_output(struct ctx *c, nir_variable *var, nir_def *d)
{
   if (!var || !d)
      return;
   if (d->bit_size == 16)
      d = glsl_get_base_type(var->type) == GLSL_TYPE_FLOAT ? nir_f2f32(&c->b, d) : nir_i2i32(&c->b, d);
   else if (d->bit_size == 1)
      d = nir_b2i32(&c->b, d);
   if (var->data.compact) {
      nir_deref_instr *array = nir_build_deref_var(&c->b, var);
      /* The SSA vector can have padding lanes for six or seven distances. */
      for (unsigned i = 0; i < glsl_get_length(var->type); ++i)
         nir_store_deref(&c->b, nir_build_deref_array_imm(&c->b, array, i), nir_channel(&c->b, d, i), 1);
      return;
   }
   nir_store_var(&c->b, var, d, nir_component_mask(d->num_components));
}

/* Output variables, in return-value order. */
struct outputs {
   nir_variable *var[MAX_AGG];
   unsigned n;
};
_Static_assert(sizeof(struct outputs) == 200 && _Alignof(struct outputs) == 8 &&
               offsetof(struct outputs, var) == 0 && offsetof(struct outputs, n) == 192,
               "AIR return bindings");

/* Original binding decisions, retained for upstream comparison. */
bool
pectin_air_input(struct ctx *c, LLVMValueRef fn, const struct mf_air_io_binding *binding)
{
   nir_builder *b = &c->b;
   const unsigned argi = binding->index;
   if (!binding->present) {
      /* normally dead after specialisation; if a use survives (e.g. a
       * select on another constant), it reads an undefined value */
      if (argi < LLVMCountParams(fn)) {
         LLVMValueRef arg = LLVMGetParam(fn, argi);
         unsigned nc, bits;
         bool f;
         if (LLVMGetTypeKind(LLVMTypeOf(arg)) == LLVMPointerTypeKind) {
            /* an absent buffer / texture / sampler argument is not bound: a
             * null pointer (loads read 0, stores and atomics are dropped,
             * a texture is the null texture). Uses survive specialisation
             * when guarded by a run-time value rather than by the predicate
             * (RenderBox's 'tables' buffer under has_tables, read only for
             * table transfer functions chosen by a uniform). */
            new_val(c, arg, AV_NULL_PTR)->res = ~0u;
         } else if (type_shape(LLVMTypeOf(arg), &nc, &bits, &f)) {
            new_val(c, arg, AV_VALUE)->def = nir_undef(b, nc, bits == 1 ? 1 : bits);
         }
      }
      return !c->failed;
   }
   const char *kind = md_str(binding->kind);
   if (!kind || argi >= LLVMCountParams(fn)) {
      fail(c, "malformed argument metadata");
      return false;
   }
   LLVMValueRef arg = LLVMGetParam(fn, argi);
   LLVMTypeRef ty = LLVMTypeOf(arg);
   if (argi < 64 && binding->uniform)
      c->tile.uniform_args |= 1ull << argi;
   unsigned loc = binding->location;
   const bool unused = binding->unused;
   nir_def *thread_value;

   if (!strcmp(kind, "air.vertex_input")) {
      const struct glsl_type *gt = glsl_io_for(ty);
      if (!gt || loc >= 16) {
         fail(c, "unsupported vertex input type/location");
         return false;
      }
      /* the vertex fetch converts half/normalised formats to 32-bit */
      nir_variable *var = nir_variable_create(b->shader, nir_var_shader_in, gt, "attr");
      var->data.location = VERT_ATTRIB_GENERIC0 + loc;
      c->info->vertex_input_mask |= 1u << loc;
      c->info->vertex_input_components[loc] = glsl_get_vector_elements(gt);
      new_val(c, arg, AV_VALUE)->def = io_load(c, var, ty);
   } else if (!strcmp(kind, "air.buffer") || !strcmp(kind, "air.indirect_buffer") || !strcmp(kind, "air.constant")) {
      /* an argument buffer (air.indirect_buffer) is bound like any buffer; the pointers in it are
       * GPU addresses (AV_PTR_GLOBAL) */
      /* The iOS simulator passes on functions without this entry. The argument's own
       * pointer type carries the same number. */
      const int64_t space = binding->has_space ? binding->address_space :
                            LLVMGetTypeKind(ty) == LLVMPointerTypeKind ? LLVMGetPointerAddressSpace(ty) : -1;
      /* constant buffers (addrspace 2) become UBOs; device buffers (addrspace 1)
       * become SSBOs in compute kernels (read+write) or UBOs in graphics stages;
       * threadgroup buffers (addrspace 3) map to compute shared memory. */
      if (c->opencl && space != 3) {
         if (loc >= MF_AIR_IB_PARAM_UBO - MF_AIR_CL_ARGUMENTS) {
            fail(c, "more than %u buffer arguments", MF_AIR_IB_PARAM_UBO - MF_AIR_CL_ARGUMENTS);
            return false;
         }
         loc += MF_AIR_CL_ARGUMENTS;
      }
      if (space == 3) {
         if (b->shader->info.stage != MESA_SHADER_COMPUTE) {
            fail(c, "threadgroup buffer argument outside compute shader");
            return false;
         }
         if (loc >= MF_AIR_MAX_TG_BUFFERS || (c->info->tg_buffer_mask & (1u << loc))) {
            fail(c, "threadgroup buffer argument index %u", loc);
            return false;
         }
         struct aval *a = new_val(c, arg, AV_PTR_SHARED);
         a->res = loc;
         /* its offset depends on the lengths bound at dispatch (MF_AIR_TG_PARAM_OFF) */
         a->offset = nir_load_ubo(b, 1, 32, nir_imm_int(b, MF_AIR_IB_PARAM_UBO),
                                  nir_imm_int(b, MF_AIR_TG_PARAM_OFF + 4 * (int)loc),
                                  .align_mul = 4, .align_offset = 0, .range_base = 0, .range = ~0u);
         b->shader->info.shared_memory_explicit_layout = true;
         c->info->tg_buffer_mask |= 1u << loc;
         c->info->tg_buffer_size[loc] = binding->size;
      } else if (space != 2 && space != 1) {
         fail(c, "unsupported buffer address space %lld", (long long)space);
         return false;
      } else {
         const bool is_ssbo = space == 1 && (b->shader->info.stage == MESA_SHADER_COMPUTE || c->vertex_stores);
         struct aval *a = new_val(c, arg, is_ssbo ? AV_PTR_SSBO : AV_PTR_UBO);
         a->res = loc;
         a->offset = nir_imm_int(b, 0);
         if (loc >= 32) {
            fail(c, "unsupported buffer argument index %u", loc);
            return false;
         }
         c->info->buffer_mask |= 1u << loc;
         if (loc < 31)
            c->info->buffer_size[loc] = binding->size;
      }
   } else if (!strcmp(kind, "air.texture")) {
      new_val(c, arg, AV_TEXTURE)->res = loc;
      if (loc >= 32) {
         fail(c, "unsupported texture argument index %u", loc);
         return false;
      }
      c->info->texture_mask |= 1u << loc;
   } else if (!strcmp(kind, "air.sampler")) {
      new_val(c, arg, AV_SAMPLER)->res = loc;
      if (loc >= 32) {
         fail(c, "unsupported sampler argument index %u", loc);
         return false;
      }
      c->info->sampler_mask |= 1u << loc;
   } else if (!strcmp(kind, "air.fragment_input")) {
      const char *vname = md_str(binding->detail);
      const struct glsl_type *gt = glsl_io_for(ty);
      if (!vname || !gt) {
         fail(c, "unsupported fragment input");
         return false;
      }
      nir_variable *var = nir_variable_create(b->shader, nir_var_shader_in, gt, vname);
      var->data.location = varying_slot(c, vname);
      if (binding->flat)
         var->data.interpolation = INTERP_MODE_FLAT;
      else if (binding->linear)
         var->data.interpolation = INTERP_MODE_NOPERSPECTIVE;
      else
         var->data.interpolation = INTERP_MODE_SMOOTH;
      var->data.centroid = binding->centroid;
      var->data.sample = binding->sample;
      if (c->per_sample && var->data.interpolation != INTERP_MODE_FLAT && !var->data.centroid &&
          !var->data.sample) {
         /* V3D interpolates at the sample when shading per sample; Metal's centre inputs
          * stay at the pixel centre: interpolate at offset 0 from it (nir_to_vir.c
          * ntq_emit_load_interpolated_input) */
         nir_deref_instr *dv = nir_build_deref_var(b, var);
         nir_def *d = nir_interp_deref_at_offset(b, glsl_get_vector_elements(gt) ? glsl_get_vector_elements(gt) : 1,
                                                 32, &dv->def, nir_imm_vec2(b, 0.0f, 0.0f));
         unsigned tn, tbits;
         bool tf;
         if (type_shape(ty, &tn, &tbits, &tf) && tbits == 16)
            d = tf ? nir_f2f16(b, d) : nir_i2i16(b, d);
         new_val(c, arg, AV_VALUE)->def = d;
      } else {
         new_val(c, arg, AV_VALUE)->def = io_load(c, var, ty);
      }
   } else if (!strcmp(kind, "air.sample_id") && c->b.shader->info.stage == MESA_SHADER_FRAGMENT) {
      new_val(c, arg, AV_VALUE)->def = nir_load_sample_id(b);
   } else if (!strcmp(kind, "air.sample_mask_in") && c->b.shader->info.stage == MESA_SHADER_FRAGMENT) {
      /* the samples of the pixel the primitive covers (V3D: MSF) */
      new_val(c, arg, AV_VALUE)->def = nir_load_sample_mask_in(b);
   } else if (!strcmp(kind, "air.position") && c->b.shader->info.stage == MESA_SHADER_FRAGMENT) {
      /* V3D reads the fragment position as an FS input at VARYING_SLOT_POS
       * (what nir_lower_sysvals_to_varyings makes of gl_FragCoord). */
      if (unused) {
         new_val(c, arg, AV_VALUE)->def = nir_undef(b, 4, 32);
      } else {
         nir_variable *pv = nir_variable_create(b->shader, nir_var_shader_in, glsl_vec4_type(),
                                                "air.position");
         pv->data.location = VARYING_SLOT_POS;
         pv->data.interpolation = INTERP_MODE_NOPERSPECTIVE;
         nir_def *pos = nir_load_var(b, pv);
         if (c->per_sample && !binding->sample) {
            /* per-sample shading puts V3D's fragment coordinates at the sample; Metal's
             * [[position]] (air.center) stays at the pixel centre */
            nir_def *xy = nir_fadd_imm(b, nir_ffloor(b, nir_trim_vector(b, pos, 2)), 0.5f);
            pos = nir_vec4(b, nir_channel(b, xy, 0), nir_channel(b, xy, 1), nir_channel(b, pos, 2),
                           nir_channel(b, pos, 3));
         }
         new_val(c, arg, AV_VALUE)->def = pos;
      }
   } else if (!strcmp(kind, "air.render_target") &&
              c->b.shader->info.stage == MESA_SHADER_FRAGMENT) {
      /* [[color(n)]] input = framebuffer fetch: read the tile buffer. The
       * V3D compiler turns load_tlb_color_brcm into TLB reads after the
       * scoreboard lock (nir_to_vir.c vir_emit_tlb_color_read); the FS key
       * must describe the RT format (mfv3d_shader.c sets color_fmt). */
      const int64_t rt = binding->target;
      unsigned nc, bits;
      bool f;
      if (rt < 0 || rt >= 8 || !type_shape(ty, &nc, &bits, &f) || !f) {
         fail(c, "unsupported render_target input (index %lld)", (long long)rt);
         return false;
      }
      nir_def *comp[4];
      for (unsigned i = 0; i < 4; i++)
         comp[i] = nir_load_tlb_color_brcm(b, 1, 32, nir_imm_int(b, (int)rt), .base = 0,
                                           .component = i);
      nir_def *v = nir_vec(b, comp, nc > 4 ? 4 : nc);
      if (bits == 16)
         v = nir_f2f16(b, v);
      new_val(c, arg, AV_VALUE)->def = v;
      c->info->fb_fetch_mask |= 1u << rt;
   } else if (!strcmp(kind, "air.render_target_array_index") && c->b.shader->info.stage == MESA_SHADER_FRAGMENT) {
      /* the primitive's layer: a flat varying the geometry shader writes with it */
      nir_variable *lv = nir_variable_create(b->shader, nir_var_shader_in, glsl_uint_type(),
                                             "air.render_target_array_index");
      lv->data.location = VARYING_SLOT_LAYER;
      lv->data.interpolation = INTERP_MODE_FLAT;
      nir_def *l = nir_load_var(b, lv);
      unsigned tn, tbits;
      bool tf;
      if (type_shape(ty, &tn, &tbits, &tf) && tbits == 16)
         l = nir_u2u16(b, l);
      new_val(c, arg, AV_VALUE)->def = l;
      c->info->reads_layer = true;
   } else if (!strcmp(kind, "air.front_facing") && c->b.shader->info.stage == MESA_SHADER_FRAGMENT) {
      new_val(c, arg, AV_VALUE)->def = nir_load_front_face(b, 1);
   } else if (!strcmp(kind, "air.point_coord") && c->b.shader->info.stage == MESA_SHADER_FRAGMENT) {
      nir_variable *pv = nir_variable_create(b->shader, nir_var_shader_in, glsl_vec_type(2),
                                             "air.point_coord");
      pv->data.location = VARYING_SLOT_PNTC;
      /* Metal's origin is the point's upper left corner, y growing down the render target as
       * [[position]]; V3D's point_y grows the other way (v3dv_pipeline.c lower_point_coord_cb:
       * the same flip for Vulkan's upper left origin). Read only in point draws (mfrp keys the
       * FS with is_points then; elsewhere Metal leaves it undefined). */
      nir_def *pc = nir_load_var(b, pv);
      new_val(c, arg, AV_VALUE)->def =
         nir_vec2(b, nir_channel(b, pc, 0), nir_fsub_imm(b, 1.0, nir_channel(b, pc, 1)));
      c->info->reads_point_coord = true;
   } else if (!strcmp(kind, "air.vertex_id")) {
      new_val(c, arg, AV_VALUE)->def = nir_load_vertex_id(b);
   } else if (!strcmp(kind, "air.instance_id")) {
      /* Metal's instance_id counts from baseInstance; V3D's starts at 0 */
      new_val(c, arg, AV_VALUE)->def = nir_iadd(b, nir_load_instance_id(b), nir_load_base_instance(b));
   } else if (!strcmp(kind, "air.base_instance")) {
      new_val(c, arg, AV_VALUE)->def = nir_load_base_instance(b);
   } else if (!strcmp(kind, "air.amplification_id") || !strcmp(kind, "air.amplification_count")) {
      /* V3D has no vertex amplification: the only view */
      new_val(c, arg, AV_VALUE)->def =
         mf_air_cast_sysval(b, nir_imm_int(b, !strcmp(kind, "air.amplification_count")), arg, t_int64);
   } else if (!strcmp(kind, "air.base_vertex")) {
      new_val(c, arg, AV_VALUE)->def = nir_load_base_vertex(b);
   } else if ((thread_value = mf_air_thread_value(b, binding->kind, c->simd32 ? &c->tile_thread : NULL))) {
      new_val(c, arg, AV_VALUE)->def = mf_air_cast_sysval(b, thread_value, arg, t_int64);
   } else if (!strcmp(kind, "air.imageblock")) {
      /* Explicit compute imageblocks map to threadgroup shared memory.
       * Implicit tile imageblocks map member offsets to render targets. */
      const char *layout = md_str(binding->detail);
      const uint32_t pbytes = binding->size;
      if (b->shader->info.stage == MESA_SHADER_COMPUTE && layout && !strcmp(layout, "implicit")) {
         struct mf_air_tile_error error;
         if (!mf_air_tile_members(binding->members, c->tile_member_off, c->tile_member_rt,
                                  &c->tile_members, &c->info->tile_rt_mask, &error)) {
            fail(c, "implicit imageblock member %u: render target %lld at %lld not supported", error.index,
                 (long long)error.target, (long long)error.offset);
            return false;
         }
         if (!c->tile_members) {
            fail(c, "implicit imageblock without render target members (only [[color(n)]] tile memory is supported)");
            return false;
         }
         c->ib_size_def = nir_load_ubo(b, 2, 32, nir_imm_int(b, MF_AIR_IB_PARAM_UBO),
                                       nir_imm_int(b, MF_AIR_IB_PARAM_OFF),
                                       .align_mul = 16, .align_offset = 0,
                                       .range_base = 0, .range = ~0u);
         struct aval *a = new_val(c, arg, AV_NULL_PTR);
         a->res = ~0u;
         return !c->failed;
      }
      if (b->shader->info.stage != MESA_SHADER_COMPUTE || !layout ||
          strcmp(layout, "explicit") || !pbytes) {
         fail(c, "argument kind air.imageblock (%s) not supported on V3D",
              layout ? layout : "unknown");
         return false;
      }
      /* Allocate the imageblock at the end of shared memory (after all addrspace(3)
       * globals are placed during emit_cfg) so runtime resizing never overlaps them. */
      c->info->imageblock_pixel_bytes = pbytes;
      b->shader->info.shared_memory_explicit_layout = true;
      c->ib_base_const = nir_load_const_instr_create(b->shader, 1, 32);
      c->ib_base_const->value[0].u32 = 0;
      nir_builder_instr_insert(b, &c->ib_base_const->instr);
      c->ib_size_def = nir_load_ubo(b, 2, 32, nir_imm_int(b, MF_AIR_IB_PARAM_UBO),
                                    nir_imm_int(b, MF_AIR_IB_PARAM_OFF),
                                    .align_mul = 16, .align_offset = 0,
                                    .range_base = 0, .range = ~0u);
      /* The imageblock parameter struct is never read directly; all accesses go
       * through air.imageblock_data(). */
      struct aval *a = new_val(c, arg, AV_NULL_PTR);
      a->res = ~0u;
   } else if (unused) {
      new_val(c, arg, AV_VALUE)->def = nir_undef(b, 1, 32);
   } else {
      fail(c, "argument kind %s not supported yet", kind);
   }
   return !c->failed;
}

bool
pectin_air_output(struct ctx *c, LLVMTypeRef ret, struct outputs *o, unsigned e,
                   const struct mf_air_io_binding *binding)
{
   nir_builder *b = &c->b;
   const bool is_struct = LLVMGetTypeKind(ret) == LLVMStructTypeKind;
   if (!binding->present) {
      o->var[o->n++] = NULL; /* struct member stays; its value is not stored */
      return !c->failed;
   }
   const char *kind = md_str(binding->kind);
   if (is_struct && e >= LLVMCountStructElementTypes(ret)) {
      fail(c, "unsupported output");
      return false;
   }
   LLVMTypeRef ty = is_struct ? LLVMStructGetTypeAtIndex(ret, e) : ret;
   if (kind && !strcmp(kind, "air.clip_distance") && b->shader->info.stage == MESA_SHADER_VERTEX) {
      /* OpenGL's shaders do not say how many: a float [1] */
      const int64_t count = binding->has_clip_count ? binding->clip_count
                            : LLVMGetTypeKind(ty) == LLVMArrayTypeKind ? LLVMGetArrayLength(ty) : 0;
      if (count < 1 || count > MAX_CLIP_DISTANCES || LLVMGetTypeKind(ty) != LLVMArrayTypeKind ||
          LLVMGetArrayLength(ty) != count || LLVMGetTypeKind(LLVMGetElementType(ty)) != LLVMFloatTypeKind) {
         fail(c, "unsupported clip distance array");
         return false;
      }
      const struct glsl_type *array = glsl_array_type(glsl_float_type(), count, 0);
      nir_variable *clip = nir_variable_create(b->shader, nir_var_shader_out, array, kind);
      clip->data.location = VARYING_SLOT_CLIP_DIST0;
      clip->data.compact = true;
      b->shader->info.clip_distance_array_size = count;
      o->var[o->n++] = clip;
      return !c->failed;
   }
   const struct glsl_type *gt = glsl_io_for(ty);
   if (!kind || !gt) {
      fail(c, "unsupported output");
      return false;
   }
   nir_variable *var = nir_variable_create(b->shader, nir_var_shader_out, gt, kind);
   if (!strcmp(kind, "air.position")) {
      var->data.location = VARYING_SLOT_POS;
   } else if (!strcmp(kind, "air.point_size")) {
      var->data.location = VARYING_SLOT_PSIZ;
      c->info->writes_point_size = true;
   } else if (!strcmp(kind, "air.vertex_output")) {
      var->data.location = varying_slot(c, md_str(binding->detail) ? md_str(binding->detail) : "?");
   } else if (!strcmp(kind, "air.render_target")) {
      const int64_t rti = binding->target;
      if (rti < 0 || rti >= 8) {
         fail(c, "unsupported render_target output (index %lld)", (long long)rti);
         return false;
      }
      const unsigned rt = (unsigned)rti;
      var->data.location = FRAG_RESULT_DATA0 + rt;
      /* [[index(1)]]: the second source of the blending */
      if (binding->second_source)
         var->data.index = 1;
      else
         c->info->render_target_mask |= 1u << rt;
   } else if (!strcmp(kind, "air.depth") && b->shader->info.stage == MESA_SHADER_FRAGMENT) {
      if (LLVMGetTypeKind(ty) != LLVMFloatTypeKind || !binding->any_depth) {
         fail(c, "unsupported fragment depth type or qualifier");
         return false;
      }
      var->data.location = FRAG_RESULT_DEPTH;
      b->shader->info.fs.depth_layout = FRAG_DEPTH_LAYOUT_ANY;
   } else if (!strcmp(kind, "air.stencil") && c->b.shader->info.stage == MESA_SHADER_FRAGMENT) {
      var->data.location = FRAG_RESULT_STENCIL;
      c->info->writes_stencil = true;
   } else if (!strcmp(kind, "air.sample_mask") && c->b.shader->info.stage == MESA_SHADER_FRAGMENT) {
      /* [[sample_mask]]: ANDed with the coverage (nir_to_vir.c emit_frag_end: SETMSF) */
      var->data.location = FRAG_RESULT_SAMPLE_MASK;
   } else if (!strcmp(kind, "air.render_target_array_index") && c->b.shader->info.stage == MESA_SHADER_VERTEX) {
      /* the layer of a layered render pass: mfv3d hands it to the geometry shader it adds
       * (V3D's binner takes the layer from a GS's vertex header only) */
      var->data.location = VARYING_SLOT_LAYER;
      c->info->writes_layer = true;
   } else {
      fail(c, "output kind %s not supported yet", kind);
      return false;
   }
   o->var[o->n++] = var;
   return !c->failed;
}
#endif

#if 0 /* Retain the original materialization and output publication for comparison. */
void
pectin_air_input_value(struct ctx *c, LLVMValueRef arg, nir_def *value)
{
   new_val(c, arg, AV_VALUE)->def = value;
}

void
pectin_air_input(struct ctx *c, LLVMValueRef arg, enum mf_air_input_op op, const struct mf_air_io_plan *plan)
{
   nir_builder *b = &c->b;
   const unsigned loc = plan->location;
   nir_def *d;
   switch (op) {
   case AIR_IN_NULL:
      new_val(c, arg, AV_NULL_PTR)->res = ~0u;
      return;
   case AIR_IN_UNDEF:
      d = nir_undef(b, plan->components, plan->bits);
      break;
   case AIR_IN_UBO:
   case AIR_IN_SSBO: {
      struct aval *a = new_val(c, arg, op == AIR_IN_SSBO ? AV_PTR_SSBO : AV_PTR_UBO);
      a->res = loc;
      a->offset = nir_imm_int(b, 0);
      c->info->buffer_mask |= 1u << loc;
      if (loc < ARRAY_SIZE(c->info->buffer_size))
         c->info->buffer_size[loc] = plan->size;
      return;
   }
   case AIR_IN_SHARED: {
      struct aval *a = new_val(c, arg, AV_PTR_SHARED);
      a->res = loc;
      a->offset = nir_load_ubo(b, 1, 32, nir_imm_int(b, MF_AIR_IB_PARAM_UBO),
                               nir_imm_int(b, MF_AIR_TG_PARAM_OFF + 4 * (int)loc),
                               .align_mul = 4, .align_offset = 0, .range_base = 0, .range = ~0u);
      b->shader->info.shared_memory_explicit_layout = true;
      c->info->tg_buffer_size[loc] = plan->size;
      return;
   }
   case AIR_IN_TEXTURE:
      new_val(c, arg, AV_TEXTURE)->res = loc;
      c->info->texture_mask |= 1u << loc;
      return;
   case AIR_IN_SAMPLER:
      new_val(c, arg, AV_SAMPLER)->res = loc;
      c->info->sampler_mask |= 1u << loc;
      return;
   case AIR_IN_VERTEX:
   case AIR_IN_FLAT:
   case AIR_IN_LINEAR:
   case AIR_IN_SMOOTH: {
      const struct glsl_type *gt = glsl_vector_type(plan->floating ? GLSL_TYPE_FLOAT : GLSL_TYPE_INT, plan->components);
      const char *name = op == AIR_IN_VERTEX ? "attr" : md_str(plan->name);
      nir_variable *var = nir_variable_create(b->shader, nir_var_shader_in, gt, name);
      if (op == AIR_IN_VERTEX) {
         var->data.location = VERT_ATTRIB_GENERIC0 + loc;
         c->info->vertex_input_mask |= 1u << loc;
         c->info->vertex_input_components[loc] = glsl_get_vector_elements(gt);
      } else {
         var->data.location = VARYING_SLOT_VAR0 + loc;
         var->data.interpolation = op == AIR_IN_FLAT ? INTERP_MODE_FLAT :
                                   op == AIR_IN_LINEAR ? INTERP_MODE_NOPERSPECTIVE : INTERP_MODE_SMOOTH;
         var->data.centroid = plan->centroid;
         var->data.sample = plan->sample;
      }
      if (plan->center) {
         nir_deref_instr *dv = nir_build_deref_var(b, var);
         d = nir_interp_deref_at_offset(b, plan->components, 32, &dv->def, nir_imm_vec2(b, 0.0f, 0.0f));
      } else {
         d = nir_load_var(b, var);
      }
      if (plan->bits == 16)
         d = plan->floating ? nir_f2f16(b, d) : nir_i2i16(b, d);
      break;
   }
   case AIR_IN_SAMPLE_ID:
      d = nir_load_sample_id(b);
      break;
   case AIR_IN_SAMPLE_MASK:
      d = nir_load_sample_mask_in(b);
      break;
   case AIR_IN_POSITION: {
      nir_variable *var = nir_variable_create(b->shader, nir_var_shader_in, glsl_vec4_type(), "air.position");
      var->data.location = VARYING_SLOT_POS;
      var->data.interpolation = INTERP_MODE_NOPERSPECTIVE;
      d = nir_load_var(b, var);
      if (plan->center) {
         nir_def *xy = nir_fadd_imm(b, nir_ffloor(b, nir_trim_vector(b, d, 2)), 0.5f);
         d = nir_vec4(b, nir_channel(b, xy, 0), nir_channel(b, xy, 1), nir_channel(b, d, 2), nir_channel(b, d, 3));
      }
      break;
   }
   case AIR_IN_FETCH: {
      nir_def *comp[4];
      for (unsigned i = 0; i < 4; i++)
         comp[i] = nir_load_tlb_color_brcm(b, 1, 32, nir_imm_int(b, (int)loc), .base = 0, .component = i);
      d = nir_vec(b, comp, plan->components);
      if (plan->bits == 16)
         d = nir_f2f16(b, d);
      c->info->fb_fetch_mask |= 1u << loc;
      break;
   }
   case AIR_IN_LAYER: {
      nir_variable *var = nir_variable_create(b->shader, nir_var_shader_in, glsl_uint_type(),
                                              "air.render_target_array_index");
      var->data.location = VARYING_SLOT_LAYER;
      var->data.interpolation = INTERP_MODE_FLAT;
      d = nir_load_var(b, var);
      if (plan->bits == 16)
         d = nir_u2u16(b, d);
      c->info->reads_layer = true;
      break;
   }
   case AIR_IN_FRONT_FACE:
      d = nir_load_front_face(b, 1);
      break;
   case AIR_IN_POINT_COORD: {
      nir_variable *var = nir_variable_create(b->shader, nir_var_shader_in, glsl_vec_type(2), "air.point_coord");
      var->data.location = VARYING_SLOT_PNTC;
      nir_def *pc = nir_load_var(b, var);
      d = nir_vec2(b, nir_channel(b, pc, 0), nir_fsub_imm(b, 1.0, nir_channel(b, pc, 1)));
      c->info->reads_point_coord = true;
      break;
   }
   case AIR_IN_VERTEX_ID:
      d = nir_load_vertex_id(b);
      break;
   case AIR_IN_INSTANCE_ID:
      d = nir_iadd(b, nir_load_instance_id(b), nir_load_base_instance(b));
      break;
   case AIR_IN_BASE_INSTANCE:
      d = nir_load_base_instance(b);
      break;
   case AIR_IN_BASE_VERTEX:
      d = nir_load_base_vertex(b);
      break;
   case AIR_IN_IMAGEBLOCK:
   case AIR_IN_TILE:
      if (op == AIR_IN_IMAGEBLOCK) {
         c->info->imageblock_pixel_bytes = plan->size;
         b->shader->info.shared_memory_explicit_layout = true;
         c->ib_base_const = nir_load_const_instr_create(b->shader, 1, 32);
         c->ib_base_const->value[0].u32 = 0;
         nir_builder_instr_insert(b, &c->ib_base_const->instr);
      }
      c->ib_size_def = nir_load_ubo(b, 2, 32, nir_imm_int(b, MF_AIR_IB_PARAM_UBO), nir_imm_int(b, MF_AIR_IB_PARAM_OFF),
                                    .align_mul = 16, .align_offset = 0, .range_base = 0, .range = ~0u);
      new_val(c, arg, AV_NULL_PTR)->res = ~0u;
      return;
   }
   pectin_air_input_value(c, arg, d);
}

void
pectin_air_output(struct ctx *c, struct outputs *o, enum mf_air_output_op op, const struct mf_air_io_plan *plan)
{
   nir_shader *shader = c->b.shader;
   if (op == AIR_OUT_ABSENT) {
      o->var[o->n++] = NULL;
      return;
   }
   const struct glsl_type *type = op == AIR_OUT_CLIP ? glsl_array_type(glsl_float_type(), plan->components, 0) :
      glsl_vector_type(plan->floating ? GLSL_TYPE_FLOAT : GLSL_TYPE_INT, plan->components);
   nir_variable *var = nir_variable_create(shader, nir_var_shader_out, type, md_str(plan->name));
   switch (op) {
   case AIR_OUT_ABSENT:
      UNREACHABLE("absent output has no variable");
   case AIR_OUT_CLIP:
      var->data.location = VARYING_SLOT_CLIP_DIST0;
      var->data.compact = true;
      shader->info.clip_distance_array_size = plan->components;
      break;
   case AIR_OUT_POSITION:
      var->data.location = VARYING_SLOT_POS;
      break;
   case AIR_OUT_POINT_SIZE:
      var->data.location = VARYING_SLOT_PSIZ;
      c->info->writes_point_size = true;
      break;
   case AIR_OUT_VARYING:
      var->data.location = VARYING_SLOT_VAR0 + plan->location;
      break;
   case AIR_OUT_COLOR:
   case AIR_OUT_SECOND_SOURCE:
      var->data.location = FRAG_RESULT_DATA0 + plan->location;
      if (op == AIR_OUT_SECOND_SOURCE)
         var->data.index = 1;
      else
         c->info->render_target_mask |= 1u << plan->location;
      break;
   case AIR_OUT_DEPTH:
      var->data.location = FRAG_RESULT_DEPTH;
      shader->info.fs.depth_layout = FRAG_DEPTH_LAYOUT_ANY;
      break;
   case AIR_OUT_STENCIL:
      var->data.location = FRAG_RESULT_STENCIL;
      c->info->writes_stencil = true;
      break;
   case AIR_OUT_SAMPLE_MASK:
      var->data.location = FRAG_RESULT_SAMPLE_MASK;
      break;
   case AIR_OUT_LAYER:
      var->data.location = VARYING_SLOT_LAYER;
      c->info->writes_layer = true;
      break;
   }
   o->var[o->n++] = var;
}

#endif

_Static_assert(MF_AIR_TG_PARAM_OFF == 4384 && MF_AIR_IB_PARAM_UBO == 31 && MF_AIR_IB_PARAM_OFF == 272 &&
               MF_AIR_MAX_TG_BUFFERS == 31 && MAX_AGG == 24 && MAX_CLIP_DISTANCES == 8,
               "AIR interface parameters");

/* Only Mesa's variable layout and generated input builders require its headers. */
nir_def *
pectin_air_load_input(nir_builder *b, enum mf_air_input_op op, const struct mf_air_io_plan *plan)
{
   const unsigned loc = plan->location;
   switch (op) {
   case AIR_IN_UNDEF:
      return nir_undef(b, plan->components, plan->bits);
   case AIR_IN_VERTEX:
   case AIR_IN_FLAT:
   case AIR_IN_LINEAR:
   case AIR_IN_SMOOTH: {
      const struct glsl_type *gt = glsl_vector_type(plan->floating ? GLSL_TYPE_FLOAT : GLSL_TYPE_INT, plan->components);
      const char *name = op == AIR_IN_VERTEX ? "attr" : md_str(plan->name);
      nir_variable *var = nir_variable_create(b->shader, nir_var_shader_in, gt, name);
      if (op == AIR_IN_VERTEX) {
         var->data.location = VERT_ATTRIB_GENERIC0 + loc;
      } else {
         var->data.location = VARYING_SLOT_VAR0 + loc;
         var->data.interpolation = op == AIR_IN_FLAT ? INTERP_MODE_FLAT :
                                   op == AIR_IN_LINEAR ? INTERP_MODE_NOPERSPECTIVE : INTERP_MODE_SMOOTH;
         var->data.centroid = plan->centroid;
         var->data.sample = plan->sample;
      }
      if (plan->center) {
         nir_deref_instr *dv = nir_build_deref_var(b, var);
         return nir_interp_deref_at_offset(b, plan->components, 32, &dv->def, nir_imm_vec2(b, 0.0f, 0.0f));
      }
      return nir_load_var(b, var);
   }
   case AIR_IN_SAMPLE_ID:
      return nir_load_sample_id(b);
   case AIR_IN_SAMPLE_MASK:
      return nir_load_sample_mask_in(b);
   case AIR_IN_POSITION: {
      nir_variable *var = nir_variable_create(b->shader, nir_var_shader_in, glsl_vec4_type(), "air.position");
      var->data.location = VARYING_SLOT_POS;
      var->data.interpolation = INTERP_MODE_NOPERSPECTIVE;
      return nir_load_var(b, var);
   }
   case AIR_IN_FETCH: {
      nir_def *comp[4];
      for (unsigned i = 0; i < 4; i++)
         comp[i] = nir_load_tlb_color_brcm(b, 1, 32, nir_imm_int(b, (int)loc), .base = 0, .component = i);
      return nir_vec(b, comp, plan->components);
   }
   case AIR_IN_LAYER: {
      nir_variable *var = nir_variable_create(b->shader, nir_var_shader_in, glsl_uint_type(),
                                              "air.render_target_array_index");
      var->data.location = VARYING_SLOT_LAYER;
      var->data.interpolation = INTERP_MODE_FLAT;
      return nir_load_var(b, var);
   }
   case AIR_IN_FRONT_FACE:
      return nir_load_front_face(b, 1);
   case AIR_IN_POINT_COORD: {
      nir_variable *var = nir_variable_create(b->shader, nir_var_shader_in, glsl_vec_type(2), "air.point_coord");
      var->data.location = VARYING_SLOT_PNTC;
      return nir_load_var(b, var);
   }
   case AIR_IN_VERTEX_ID:
      return nir_load_vertex_id(b);
   case AIR_IN_INSTANCE_ID:
      return nir_load_instance_id(b);
   case AIR_IN_BASE_INSTANCE:
      return nir_load_base_instance(b);
   case AIR_IN_BASE_VERTEX:
      return nir_load_base_vertex(b);
   default:
      UNREACHABLE("resource inputs are bound directly in Rust");
   }
}

void
pectin_air_imageblock_base(struct ctx *c)
{
   c->ib_base_const = nir_load_const_instr_create(c->b.shader, 1, 32);
   c->ib_base_const->value[0].u32 = 0;
   nir_builder_instr_insert(&c->b, &c->ib_base_const->instr);
}

void
pectin_air_imageblock_size(struct ctx *c, nir_def *size)
{
   c->ib_size_def = size;
}

nir_variable *
pectin_air_output_variable(nir_builder *b, enum mf_air_output_op op, const struct mf_air_io_plan *plan)
{
   nir_shader *shader = b->shader;
   const struct glsl_type *type = op == AIR_OUT_CLIP ? glsl_array_type(glsl_float_type(), plan->components, 0) :
      glsl_vector_type(plan->floating ? GLSL_TYPE_FLOAT : GLSL_TYPE_INT, plan->components);
   nir_variable *var = nir_variable_create(shader, nir_var_shader_out, type, md_str(plan->name));
   switch (op) {
   case AIR_OUT_ABSENT:
      UNREACHABLE("absent output has no variable");
   case AIR_OUT_CLIP:
      var->data.location = VARYING_SLOT_CLIP_DIST0;
      var->data.compact = true;
      shader->info.clip_distance_array_size = plan->components;
      break;
   case AIR_OUT_POSITION:    var->data.location = VARYING_SLOT_POS; break;
   case AIR_OUT_POINT_SIZE:  var->data.location = VARYING_SLOT_PSIZ; break;
   case AIR_OUT_VARYING:     var->data.location = VARYING_SLOT_VAR0 + plan->location; break;
   case AIR_OUT_COLOR:
   case AIR_OUT_SECOND_SOURCE:
      var->data.location = FRAG_RESULT_DATA0 + plan->location;
      if (op == AIR_OUT_SECOND_SOURCE)
         var->data.index = 1;
      break;
   case AIR_OUT_DEPTH:
      var->data.location = FRAG_RESULT_DEPTH;
      shader->info.fs.depth_layout = FRAG_DEPTH_LAYOUT_ANY;
      break;
   case AIR_OUT_STENCIL:     var->data.location = FRAG_RESULT_STENCIL; break;
   case AIR_OUT_SAMPLE_MASK: var->data.location = FRAG_RESULT_SAMPLE_MASK; break;
   case AIR_OUT_LAYER:       var->data.location = VARYING_SLOT_LAYER; break;
   }
   return var;
}

void
pectin_air_store_clip(nir_builder *b, nir_variable *var, nir_def *value, unsigned count)
{
   nir_deref_instr *array = nir_build_deref_var(b, var);
   for (unsigned i = 0; i < count; ++i)
      nir_store_deref(b, nir_build_deref_array_imm(b, array, i), nir_channel(b, value, i), 1);
}

#if 0 /* Rust reports interface errors when binding the entry. */
static void
interface_error(struct ctx *c, const struct mf_air_io_error *error)
{
   const long long n = error->number;
   switch (error->problem) {
   case AIR_BAD_PREDICATE:     fail(c, "function-constant predicate did not fold"); break;
   case AIR_BAD_ARGUMENT:      fail(c, "malformed argument metadata"); break;
   case AIR_BAD_VERTEX:        fail(c, "unsupported vertex input type/location"); break;
   case AIR_BAD_CL_BUFFERS:    fail(c, "more than %u buffer arguments", MF_AIR_IB_PARAM_UBO - MF_AIR_CL_ARGUMENTS); break;
   case AIR_BAD_SHARED_STAGE:  fail(c, "threadgroup buffer argument outside compute shader"); break;
   case AIR_BAD_SHARED_INDEX:  fail(c, "threadgroup buffer argument index %lld", n); break;
   case AIR_BAD_ADDRESS_SPACE: fail(c, "unsupported buffer address space %lld", n); break;
   case AIR_BAD_BUFFER_INDEX:  fail(c, "unsupported buffer argument index %lld", n); break;
   case AIR_BAD_TEXTURE_INDEX: fail(c, "unsupported texture argument index %lld", n); break;
   case AIR_BAD_SAMPLER_INDEX: fail(c, "unsupported sampler argument index %lld", n); break;
   case AIR_BAD_FRAGMENT:      fail(c, "unsupported fragment input"); break;
   case AIR_BAD_INPUT_TARGET:  fail(c, "unsupported render_target input (index %lld)", n); break;
   case AIR_BAD_TILE_MEMBER:
      fail(c, "implicit imageblock member %u: render target %lld at %lld not supported",
           error->index, n, (long long)error->offset);
      break;
   case AIR_BAD_EMPTY_TILE:
      fail(c, "implicit imageblock without render target members (only [[color(n)]] tile memory is supported)");
      break;
   case AIR_BAD_IMAGEBLOCK: {
      const char *layout = md_str(error->name);
      fail(c, "argument kind air.imageblock (%s) not supported on V3D", layout ? layout : "unknown");
      break;
   }
   case AIR_BAD_INPUT_KIND:    fail(c, "argument kind %s not supported yet", md_str(error->name)); break;
   case AIR_BAD_OUTPUT:        fail(c, "unsupported output"); break;
   case AIR_BAD_CLIP:          fail(c, "unsupported clip distance array"); break;
   case AIR_BAD_OUTPUT_TARGET: fail(c, "unsupported render_target output (index %lld)", n); break;
   case AIR_BAD_DEPTH:         fail(c, "unsupported fragment depth type or qualifier"); break;
   case AIR_BAD_OUTPUT_KIND:   fail(c, "output kind %s not supported yet", md_str(error->name)); break;
   case AIR_BAD_VARYINGS:      fail(c, "too many varyings"); break;
   }
}

#endif

/* ---- memory -------------------------------------------------------------- */

#if 0 /* Retain the original access helpers. Rust resolves memory operands directly. */
static void
store_ptr(struct ctx *c, const struct aval *p, nir_def *val, unsigned align)
{
   const char *error = mf_air_store(&c->b, address(p), val, align, NULL, false, &c->info->writes_addresses);
   if (error)
      fail(c, "%s", error);
}

static nir_def *
load_ptr(struct ctx *c, const struct aval *p, unsigned n, unsigned bits, unsigned align)
{
   nir_def *value = mf_air_load(&c->b, address(p), n, bits, align, NULL);
   if (!value)
      fail(c, "load from an unsupported pointer or of an unsupported type");
   return value;
}
#endif

nir_variable *
pectin_air_private_array(nir_builder *b, uint32_t words)
{
   return nir_local_variable_create(b->impl, glsl_array_type(glsl_uint_type(), words, 4), "priv");
}

#if 0 /* Retain the original LLVM transfer dispatch. */
/* ---- llvm.memset / llvm.memcpy / llvm.memmove ---------------------------------
 *
 * Clang initialises private arrays it cannot break up (indexed with a run-time
 * index) with memset (zero-filled parts of an initialiser list, '= {}') and
 * copies aggregates with memcpy ('S s = buf[i];', array members of structs).
 * The length is a constant in every form MSL produces; the copy is unrolled
 * into 16-, 4- and 1-byte accesses, as wide as the pointers' alignment allows. */
#define MEM_INTRINSIC_MAX_BYTES 16384u

/* The 'align' attribute of a call's pointer argument (1 when there is none). */
static unsigned
call_arg_align(LLVMValueRef call, unsigned arg)
{
   const unsigned kind = LLVMGetEnumAttributeKindForName("align", 5);
   LLVMAttributeRef a = LLVMGetCallSiteEnumAttribute(call, arg + 1, kind);
   const uint64_t v = a ? LLVMGetEnumAttributeValue(a) : 1;
   return v ? (unsigned)v : 1;
}

static bool
emit_mem_intrinsic(struct ctx *c, LLVMValueRef inst, const char *name)
{
   const bool is_set = starts(name, "llvm.memset.");
   const bool is_move = starts(name, "llvm.memmove.");
   if (!is_set && !is_move && !starts(name, "llvm.memcpy."))
      return false;
   nir_builder *b = &c->b;
   const char *what = is_set ? "memset" : is_move ? "memmove" : "memcpy";
   LLVMValueRef lenv = LLVMGetOperand(inst, 2);
   if (!LLVMIsAConstantInt(lenv)) {
      fail(c, "%s with a run-time length", what);
      return true;
   }
   const uint64_t len = LLVMConstIntGetZExtValue(lenv);
   if (len > MEM_INTRINSIC_MAX_BYTES) {
      fail(c, "%s of %llu bytes", what, (unsigned long long)len);
      return true;
   }
   struct aval *dst = get(c, LLVMGetOperand(inst, 0));
   struct aval *src = is_set ? NULL : get(c, LLVMGetOperand(inst, 1));
   nir_def *byte = is_set ? getd(c, LLVMGetOperand(inst, 1)) : NULL;
   if (c->failed)
      return true;
   /* nothing to write, or writes through a null pointer (dropped, as a store is) */
   if (!len || (dst && dst->kind == AV_NULL_PTR))
      return true;
   if (!dst || (dst->kind != AV_PTR_SSBO && dst->kind != AV_PTR_SHARED && dst->kind != AV_PTR_PRIV &&
                dst->kind != AV_PTR_GLOBAL)) {
      fail(c, "%s to an unsupported pointer", what);
      return true;
   }
   if (!is_set && (!src || (!is_mem_ptr(src) && src->kind != AV_NULL_PTR))) {
      fail(c, "%s from an unsupported pointer", what);
      return true;
   }
   unsigned align = call_arg_align(inst, 0);
   if (!is_set) {
      const unsigned sa = call_arg_align(inst, 1);
      align = sa < align ? sa : align;
   }
   struct mf_air_address source = src ? address(src) : (struct mf_air_address){0};
   const char *error = mf_air_transfer(b, address(dst), source, byte, is_move, (uint32_t)len,
                                       align, &c->info->writes_addresses);
   if (error)
      fail(c, "%s", error);
   return true;
}
#endif

/* ---- program-scope constant tables -------------------------------------------
 *
 * 'constant T table[N] = {...};' at program scope is an addrspace(2) global with
 * an initialiser. A run-time index into it is translated like a private array:
 * a function_temp uint[] variable holding the initialiser's bytes (written at
 * the top of the function, so constant indices fold and run-time ones become
 * selects between the words). */

uint16_t
pectin_air_half_bits(float value)
{
   return _mesa_float_to_half(value);
}

#if 0 /* Retain the original table allocation for upstream comparison. */
static struct aval *
const_table(struct ctx *c, LLVMValueRef g, const char *gname)
{
   nir_builder *b = &c->b;
   LLVMValueRef init = LLVMGetInitializer(g);
   uint64_t size = 0;
   const unsigned words = mf_air_table_words(c->td, init, &size);
   if (!words) {
      fail(c, "constant table %.60s of %llu bytes", gname, (unsigned long long)size);
      return NULL;
   }
   uint8_t *bytes = calloc(words, 4);
   if (!mf_air_table_bytes(c->td, init, bytes, words)) {
      free(bytes);
      fail(c, "constant table %.60s: unsupported initialiser", gname);
      return NULL;
   }
   nir_variable *var = nir_local_variable_create(b->impl, glsl_array_type(glsl_uint_type(), words, 4), "ctab");
   nir_cursor saved = b->cursor;
   b->cursor = nir_before_impl(b->impl);
   for (unsigned i = 0; i < words; i++) {
      uint32_t w;
      memcpy(&w, bytes + 4 * i, 4);
      nir_store_deref(b, nir_build_deref_array_imm(b, nir_build_deref_var(b, var), i), nir_imm_int(b, (int)w), 1);
   }
   struct aval *a = new_val(c, g, AV_PTR_PRIV);
   a->priv = var;
   a->res = 0;
   a->offset = nir_imm_int(b, 0);
   b->cursor = saved;
   free(bytes);
   c->has_priv = true;
   return a;
}
#endif

/* Rust lends the initialized words only while Mesa emits the entry stores. */
nir_variable *
pectin_air_constant_table(nir_builder *b, const uint8_t *bytes, uint32_t words)
{
   nir_variable *var = nir_local_variable_create(b->impl, glsl_array_type(glsl_uint_type(), words, 4), "ctab");
   for (unsigned i = 0; i < words; i++) {
      uint32_t w;
      memcpy(&w, bytes + 4 * i, 4);
      nir_store_deref(b, nir_build_deref_array_imm(b, nir_build_deref_var(b, var), i), nir_imm_int(b, (int)w), 1);
   }
   return var;
}

#if 0 /* Retain the lookup adapter. Pointer walks now share the Rust resolver. */
/* The LLVM graph is immutable, but resolving a global or a constant
 * expression can emit NIR and populate the translator's value cache. */
struct pointer_walk {
   struct ctx *c;
   struct hash_table *seen;
};

static bool
pointer_lookup(void *data, LLVMValueRef v, bool resolve, struct mf_air_pointer *out)
{
   struct ctx *c = ((struct pointer_walk *)data)->c;
   struct hash_entry *he = _mesa_hash_table_search(c->vals, v);
   const struct aval *a = he ? he->data : resolve ? get(c, v) : NULL;
   if (!a)
      return false;
   *out = address(a).root;
   return true;
}

static bool
pointer_seen(void *data, LLVMValueRef v, bool record)
{
   struct hash_table *seen = ((struct pointer_walk *)data)->seen;
#else
void *
pectin_air_pointer_table(struct ctx *c)
{
   return _mesa_pointer_hash_table_create(c ? c->vals : NULL);
}

void
pectin_air_free_pointer_table(void *data)
{
   _mesa_hash_table_destroy(data, NULL);
}

bool
pectin_air_pointer_seen(void *data, void *v, bool record)
{
   struct hash_table *seen = data;
#endif
   if (_mesa_hash_table_search(seen, v))
      return true;
   if (record)
      _mesa_hash_table_insert(seen, v, v);
   return false;
}

#if 0 /* Retain the original dispatch with the pointer-phi branch below for upstream comparisons. */
static bool
pointer_query(struct ctx *c, LLVMValueRef v, enum mf_air_pointer_query query, struct mf_air_pointer *out)
{
   struct pointer_walk walk = { c, _mesa_pointer_hash_table_create(NULL) };
   bool found = mf_air_query_pointer(v, query, &walk, pointer_lookup, pointer_seen, out);
   _mesa_hash_table_destroy(walk.seen, NULL);
   return found;
}
#endif

/* ---- instructions ---------------------------------------------------------- */

/* The GEP may also be a constant expression. Dynamic indices resolve
 * through the same value cache as the rest of the instruction stream. */
#if 0 /* Retained for upstream comparison. Rust resolves index operands directly. */
bool mf_air_gep_offset(nir_builder *b, LLVMValueRef gep, LLVMTargetDataRef layout, void *data,
                       nir_def *(*lookup)(void *, LLVMValueRef, bool *), nir_def **offset);

static nir_def *
gep_index(void *data, LLVMValueRef index, bool *failed)
{
   struct ctx *c = data;
   nir_def *value = getd(c, index);
   *failed = c->failed;
   return value;
}

static nir_def *
gep_offset(struct ctx *c, LLVMValueRef inst)
{
   if (c->failed)
      return nir_imm_int(&c->b, 0);
   nir_def *offset;
   if (!mf_air_gep_offset(&c->b, inst, c->td, c, gep_index, &offset))
      fail(c, "getelementptr into unsupported type");
   return offset;
}
#endif

/* Dimension IDs in crates/graphics-air/src/air2nir/texture.rs, also
 * recorded in mf_air_info.texture_dim for the driver. */
_Static_assert(MF_AIR_TEX_2D == 0 && MF_AIR_TEX_1D == 1 && MF_AIR_TEX_1D_ARRAY == 2 &&
               MF_AIR_TEX_CUBE == 3 && MF_AIR_TEX_2D_ARRAY == 4 && MF_AIR_TEX_3D == 5 &&
               MF_AIR_TEX_CUBE_ARRAY == 6 && MF_AIR_TEX_2D_DEPTH == 7 && MF_AIR_TEX_2D_ARRAY_DEPTH == 8 &&
               MF_AIR_TEX_CUBE_DEPTH == 9 && MF_AIR_TEX_2D_MS == 10 && MF_AIR_TEX_2D_MS_DEPTH == 11 &&
               MF_AIR_TEX_CUBE_ARRAY_DEPTH == 12, "AIR texture dimension IDs");

#if 0 /* Retained for upstream comparison. Rust reads the value cache directly. */
static struct mf_air_texture_operand
texture_operand(void *data, LLVMValueRef value, bool plain)
{
   struct ctx *c = data;
   if (plain) {
      nir_def *d = getd(c, value);
      return (struct mf_air_texture_operand){ .def = c->failed ? NULL : d };
   }
   const struct aval *a = get(c, value);
   if (!a)
      return (struct mf_air_texture_operand){0};
   return (struct mf_air_texture_operand){ a->kind == AV_PTR_SHARED ? a->offset : a->nn, a->kind, a->res };
}

static bool
starts(const char *s, const char *p)
{
   return !strncmp(s, p, strlen(p));
}

static unsigned
result_bits(LLVMTypeRef t)
{
   unsigned n, bits;
   bool f;
   return type_shape(t, &n, &bits, &f) ? bits : 32;
}
#endif

_Static_assert(MF_AIR_TILE_MAX_RTS == 8 && MF_AIR_TILE_RT_SLOT(0) == 15 && MF_AIR_TILE_RT_SLOT(7) == 8,
               "AIR tile texture slots");

#if 0 /* Retain the original result dispatch for comparison. */
static bool
emit_imageblock_call(struct ctx *c, LLVMValueRef inst, const char *name, unsigned nargs)
{
   const struct mf_air_imageblock block = {
      .size = c->ib_size_def, .base = c->ib_base_const ? &c->ib_base_const->def : NULL,
      .offsets = c->io.offsets, .targets = c->io.targets, .members = c->io.members,
      .pixel_bytes = c->info->imageblock_pixel_bytes, .texture_mask = c->info->texture_mask,
   };
   struct mf_air_imageblock_result r = mf_air_imageblock_call(&c->b, inst, nargs, t_int64, &block, values(c));
   if (r.slot < ARRAY_SIZE(c->info->texture_dim))
      c->info->texture_dim[r.slot] = MF_AIR_TEX_2D;
   if (r.min_w > c->info->imageblock_min_w)
      c->info->imageblock_min_w = r.min_w;
   if (r.min_h > c->info->imageblock_min_h)
      c->info->imageblock_min_h = r.min_h;
   switch (r.status) {
   case MF_IB_OTHER: return false;
   case MF_IB_VALUE: set_def(c, inst, r.value); break;
   case MF_IB_SHARED: new_val(c, inst, AV_PTR_SHARED)->offset = r.value; break;
   case MF_IB_NULL: new_val(c, inst, AV_NULL_PTR)->res = ~0u; break;
   case MF_IB_STORE: break;
   case MF_IB_NO_ARGUMENT: fail(c, "%s: no implicit imageblock argument", name); break;
   case MF_IB_OPERANDS: fail(c, "%s: unexpected operands", name); break;
   case MF_IB_VARIABLE:
      fail(c, "%s with a variable member or a sample/layer other than 0 (multisampled tile memory)", name);
      break;
   case MF_IB_MEMBER: fail(c, "%s: no render target member at byte %u of the imageblock", name, r.detail); break;
   case MF_IB_CONFLICT:
      fail(c, "texture %u is both an argument and render target %u's tile memory", MF_AIR_TILE_RT_SLOT(r.detail), r.detail);
      break;
   case MF_IB_COORD: fail(c, "%s requires a 2-component coordinate", name); break;
   case MF_IB_INTEGER: fail(c, "%s: integer tile memory is not supported", name); break;
   case MF_IB_SAMPLE: fail(c, "air.imageblock_data with non-zero sample/layer operand %u", r.detail); break;
   case MF_IB_ARITY: fail(c, "%s with %u operands", name, nargs); break;
   case MF_IB_PIXEL: fail(c, "%s unsupported pixel type %s", name, strrchr(name, '.') + 1); break;
   case MF_IB_TEXTURE: fail(c, "%s on non-texture", name); break;
   case MF_IB_SLICE: fail(c, "%s with non-imageblock slice pointer", name); break;
   }
   return true;
}
#endif

/* Compare an LLVM instruction's translated block with its NIR definition. */
static bool
same_block(void *blocks, LLVMBasicBlockRef block, nir_def *value)
{
   const struct hash_entry *entry = _mesa_hash_table_search(blocks, block);
   const struct ablock *translated = entry ? entry->data : NULL;
   return translated && nir_def_instr(value)->block == translated->block;
}

_Static_assert(MF_AIR_CL_RANGE == 0 && MF_AIR_CL_IMAGES == 2 &&
               MF_AIR_IB_PARAM_UBO == 31 && MF_AIR_GRID_PARAM_OFF == 0, "AIR buffers in opencl.rs and compute.rs");

#if 0 /* Retained for upstream comparison. Rust reads the value cache directly. */
static struct mf_air_texture_operand
opencl_operand(void *data, LLVMValueRef value, bool plain)
{
   /* A failed dimension lookup still supplies getd's undefined value. */
   if (plain)
      return (struct mf_air_texture_operand){ .def = getd(data, value) };
   return texture_operand(data, value, false);
}

static bool
emit_opencl_call(struct ctx *c, LLVMValueRef inst, const char *name, unsigned nargs)
{
   nir_builder *b = &c->b;
   if (!c->opencl)
      return false;
   struct mf_air_opencl_result query = mf_air_opencl_query(b, inst, nargs, values(c));
   if (query.handled) {
      c->info->buffer_mask |= query.buffer_mask;
      if (query.invalid_texture)
         fail(c, "%s of a texture that is not an argument", name);
      else if (query.value)
         set_def(c, inst, query.value);
      return true;
   }
   if (!strcmp(name, "printf")) {
      /* Unlike Apple: what a kernel prints is dropped. */
      set_def(c, inst, nir_imm_int(b, 0));
      return true;
   }
   if (starts(name, "air.shuffle.") || starts(name, "air.shuffle2.")) {
      nir_def *v0 = getd(c, LLVMGetOperand(inst, 0)), *v1 = nargs == 3 ? getd(c, LLVMGetOperand(inst, 1)) : NULL;
      nir_def *mask = getd(c, LLVMGetOperand(inst, nargs - 1));
      if (c->failed)
         return true;
      nir_def *d = mf_air_opencl_shuffle(b, v0, v1, mask);
      if (d)
         set_def(c, inst, d);
      else
         fail(c, "OpenCL shuffle inputs have different element widths");
      return true;
   }
   return false;
}

static bool
memory_operand(void *data, LLVMValueRef operand, struct mf_air_address *ptr, nir_def **value)
{
   struct ctx *c = data;
   if (ptr) {
      const struct aval *a = get(c, operand);
      *ptr = a ? address(a) : (struct mf_air_address){0};
   } else {
      *value = getd(c, operand);
   }
   return !c->failed;
}

static bool
emit_memory_call(struct ctx *c, LLVMValueRef inst, const char *name, unsigned nargs)
{
   if (!starts(name, "air.atomic.") &&
       !(c->opencl && (starts(name, "air.vload") || starts(name, "air.vstore") || starts(name, "air.async_wg_"))))
      return false;
   const bool returns_void = LLVMGetTypeKind(LLVMTypeOf(inst)) == LLVMVoidTypeKind;
   struct mf_air_memory_result r = mf_air_memory_call(&c->b, inst, nargs, returns_void, t_int64, values(c));
   c->b.shader->info.writes_memory |= r.writes_memory;
   c->info->writes_addresses |= r.writes_addresses;
   if (r.error)
      fail(c, r.error, name);
   if (r.value)
      set_def(c, inst, r.value);
   return r.handled;
}

static void
store_math_result(void *data, LLVMValueRef dest, nir_def *value)
{
   struct ctx *c = data;
   store_ptr(c, get(c, dest), value, 0);
}

static void
emit_call(struct ctx *c, LLVMValueRef inst)
{
   nir_builder *b = &c->b;
   LLVMValueRef callee = LLVMGetCalledValue(inst);
   size_t len;
   const char *name = LLVMGetValueName2(callee, &len);
   const unsigned nargs = LLVMGetNumArgOperands(inst);
   struct mf_air_texture_result texture;
   if (mf_air_texture_call(b, inst, nargs, b->shader->info.stage == MESA_SHADER_FRAGMENT,
                           t_int64, values(c), &texture)) {
      if (texture.slot < ARRAY_SIZE(c->info->texture_dim))
         c->info->texture_dim[texture.slot] = texture.dimension;
      c->has_gradients |= texture.gradients;
      if (texture.error) {
         fail(c, texture.error, name);
      } else if (texture.kind == AV_AGG) {
         struct aval *r = new_val(c, inst, AV_AGG);
         r->m[0] = texture.value;
         r->m[1] = nir_imm_intN_t(b, 0, 8);
         r->nm = 2;
      } else if (texture.kind == AV_TEXTURE) {
         new_val(c, inst, AV_TEXTURE)->res = ~0u;
      } else if (texture.kind == AV_SAMPLER) {
         new_val(c, inst, AV_SAMPLER)->res = 0;
      } else if (texture.value) {
         set_def(c, inst, texture.value);
      }
      return;
   }
   if (!strcmp(name, "air.discard_fragment")) {
      nir_demote(b);
      return;
   }
   if (emit_imageblock_call(c, inst, name, nargs))
      return;
   if (starts(name, "air.atomic.fence")) {
      nir_barrier(b, .execution_scope = SCOPE_NONE, .memory_scope = SCOPE_WORKGROUP,
                  .memory_semantics = NIR_MEMORY_ACQ_REL,
                  .memory_modes = nir_var_mem_shared | nir_var_mem_ssbo);
      return;
   }
   if (starts(name, "llvm.prefetch."))
      return;
   if (starts(name, "air.wg.barrier")) {
      nir_barrier(b, .execution_scope = SCOPE_WORKGROUP, .memory_scope = SCOPE_WORKGROUP,
                  .memory_semantics = NIR_MEMORY_ACQ_REL,
                  .memory_modes = nir_var_mem_shared | nir_var_mem_ssbo);
      return;
   }
   if (starts(name, "llvm.lifetime.") || starts(name, "llvm.assume") ||
       starts(name, "llvm.experimental.noalias.scope.decl"))
      return;
   if (emit_mem_intrinsic(c, inst, name))
      return;
   if (emit_opencl_call(c, inst, name, nargs))
      return;
   if (emit_memory_call(c, inst, name, nargs))
      return;
   struct mf_air_arithmetic_result r =
      mf_air_arithmetic_call(b, inst, nargs, c->opencl, t_int64, values(c),
                             c->io.simd32 ? &c->tile : NULL, c->blocks, same_block);
   c->has_subgroups |= r.has_subgroups;
   c->info->writes_addresses |= r.writes_addresses;
   if (r.store_error)
      fail(c, "%s", r.store_error);
   if (r.error)
      fail(c, r.error, r.normalized[0] ? r.normalized : name);
   else if (r.reverse_bits)
      fail(c, "air.reverse_bits unsupported bit size %u", r.reverse_bits);
   else if (r.demote)
      nir_demote(b);
   else if (r.value)
      set_def(c, inst, r.value);
}
#endif

/* A texture or sampler in an argument buffer gets a slot of its own. */
_Static_assert(MF_AIR_MAX_ARG_RESOURCES == 32 &&
               sizeof(struct mf_air_arg_resource) == 8 && _Alignof(struct mf_air_arg_resource) == 4 &&
               offsetof(struct mf_air_arg_resource, offset) == 0 && offsetof(struct mf_air_arg_resource, buffer) == 4 &&
               offsetof(struct mf_air_arg_resource, slot) == 5 && offsetof(struct mf_air_arg_resource, sampler) == 6,
               "AIR argument resource layout");
#if 0 /* Retained for upstream comparison. Rust resolves argument-buffer slots directly. */
static void
load_resource(struct ctx *c, LLVMValueRef inst, const struct aval *p, bool sampler)
{
   struct mf_air_info *info = c->info;
   uint32_t slot;
   const char *error = mf_air_resource_slot(address(p), sampler, &info->arg_resources, &info->arg_resource_count,
                                            sampler ? &info->sampler_mask : &info->texture_mask, &slot);
   if (error) {
      fail(c, error, sampler ? "sampler" : "texture");
      return;
   }
   struct aval *a = new_val(c, inst, sampler ? AV_SAMPLER : AV_TEXTURE);
   a->res = slot;
   if (!sampler) {
      nir_def *value = load_ptr(c, p, 1, 32, 4);
      if (value)
         a->nn = nir_ine_imm(&c->b, value, 0);
   }
}
#endif

#if 0 /* Rust counts non-phi instructions and interprets LLVM fast math. */
void
pectin_air_begin_instruction(struct ctx *c, LLVMValueRef inst)
{
   nir_builder *b = &c->b;
   c->info->instructions++;
   /* Without fast math, x - x is not 0 for an infinite x */
   b->fp_math_ctrl &= ~(nir_fp_preserve_nan | nir_fp_preserve_inf);
   if (LLVMCanValueUseFastMathFlags(inst)) {
      const LLVMFastMathFlags flags = LLVMGetFastMathFlags(inst);
      b->fp_math_ctrl |= (flags & LLVMFastMathNoNaNs ? 0 : nir_fp_preserve_nan) |
                         (flags & LLVMFastMathNoInfs ? 0 : nir_fp_preserve_inf);
   }
}
#else
void
pectin_air_preserve(nir_builder *b, bool nan, bool inf)
{
   b->fp_math_ctrl &= ~(nir_fp_preserve_nan | nir_fp_preserve_inf);
   b->fp_math_ctrl |= (nan ? nir_fp_preserve_nan : 0) | (inf ? nir_fp_preserve_inf : 0);
}
#endif

#if 0 /* Retain the original dispatch. Rust now emits every non-call instruction. */
static void
emit_inst(struct ctx *c, LLVMValueRef inst, struct outputs *outs)
{
   nir_builder *b = &c->b;
   const LLVMOpcode op = LLVMGetInstructionOpcode(inst);
#define OPD(i) getd(c, LLVMGetOperand(inst, i))
   /* LLVM's arithmetic and bitwise binary operators form one contiguous
    * range, checked against the driver's headers in air_analysis.h. */
   if (op >= LLVMAdd && op <= LLVMXor) {
      nir_def *x = OPD(0), *y = OPD(1);
      if (x && y)
         set_def(c, inst, mf_air_binary(b, op, x, y));
      return;
   }
   switch (op) {
   case LLVMFNeg:
   case LLVMSIToFP:
   case LLVMUIToFP:
   case LLVMFPToSI:
   case LLVMFPToUI: {
      nir_def *x = OPD(0);
      if (x)
         set_def(c, inst, mf_air_unary(b, op, x, result_bits(LLVMTypeOf(inst))));
      break;
   }
   case LLVMFPExt:
   case LLVMFPTrunc:
   case LLVMZExt:
   case LLVMSExt:
   case LLVMTrunc: {
      unsigned n, bits;
      bool f;
      if (!type_shape(LLVMTypeOf(inst), &n, &bits, &f)) {
         fail(c, "unsupported cast result type");
         break;
      }
      nir_def *x = OPD(0);
      if (x)
         set_def(c, inst, mf_air_unary(b, op, x, bits));
      break;
   }
   case LLVMBitCast: {
      LLVMTypeRef st = LLVMTypeOf(LLVMGetOperand(inst, 0)), dt = LLVMTypeOf(inst);
      if (LLVMGetTypeKind(st) == LLVMPointerTypeKind && LLVMGetTypeKind(dt) == LLVMPointerTypeKind) {
         struct aval *src = get(c, LLVMGetOperand(inst, 0));
         if (src) {
            struct aval *r = new_val(c, inst, src->kind);
            *r = *src;
         }
         break;
      }
      nir_def *x = OPD(0);
      if (c->failed)
         break;
      unsigned sn, sbits, dn, dbits;
      bool sf, df;
      if (type_shape(st, &sn, &sbits, &sf) && type_shape(dt, &dn, &dbits, &df)) {
         nir_def *cast = mf_air_bitcast(b, x, dn, dbits, mf_air_raw_bits(st), mf_air_raw_bits(dt));
         if (!cast) {
            fail(c, "bitcast between %u x %u-bit and %u x %u-bit values", x->num_components, x->bit_size, dn, dbits);
            break;
         }
         x = cast;
      }
      set_def(c, inst, x);
      break;
   }
   case LLVMFCmp: set_def(c, inst, mf_air_fcmp(b, LLVMGetFCmpPredicate(inst), OPD(0), OPD(1))); break;
   case LLVMICmp: {
      struct aval *a0 = get(c, LLVMGetOperand(inst, 0));
      struct aval *a1 = get(c, LLVMGetOperand(inst, 1));
      if (c->failed)
         break;
      if (a0 && a1 && (a0->kind != AV_VALUE || a1->kind != AV_VALUE)) {
         nir_def *result;
         const char *error = mf_air_compare_pointer(b, LLVMGetICmpPredicate(inst), address(a0), address(a1), &result);
         if (error)
            fail(c, "%s", error);
         else
            set_def(c, inst, result);
         break;
      }
      set_def(c, inst, mf_air_icmp(b, LLVMGetICmpPredicate(inst), OPD(0), OPD(1)));
      break;
   }
   case LLVMAlloca: {
      LLVMValueRef cnt = LLVMGetOperand(inst, 0);
      uint64_t size = LLVMABISizeOfType(c->td, LLVMGetAllocatedType(inst));
      if (!LLVMIsAConstantInt(cnt)) {
         fail(c, "alloca with a run-time size");
         break;
      }
      size *= LLVMConstIntGetZExtValue(cnt);
      const unsigned words = (unsigned)((size + 3) / 4);
      if (!words || words > 4096) {
         fail(c, "alloca of %llu bytes", (unsigned long long)size);
         break;
      }
      nir_variable *var = nir_local_variable_create(b->impl, glsl_array_type(glsl_uint_type(), words, 4),
                                                    "priv");
      struct aval *r = new_val(c, inst, AV_PTR_PRIV);
      r->priv = var;
      r->res = 0;
      r->offset = nir_imm_int(b, 0);
      c->has_priv = true;
      break;
   }
   case LLVMSelect: {
      LLVMValueRef cv = LLVMGetOperand(inst, 0);
      if (LLVMGetTypeKind(LLVMTypeOf(inst)) == LLVMPointerTypeKind && !LLVMIsAConstantInt(cv)) {
         struct aval *x = get(c, LLVMGetOperand(inst, 1)), *y = get(c, LLVMGetOperand(inst, 2));
         nir_def *cond = OPD(0);
         if (c->failed)
            break;
         struct mf_air_address selected;
         if (!mf_air_select_pointer(b, cond, address(x), address(y), &selected)) {
            fail(c, "select between pointers into different buffers (%s %d, %s %d)", aval_kind_name(x),
                 (int)x->res, aval_kind_name(y), (int)y->res);
            break;
         }
         struct aval *r = new_val(c, inst, selected.root.kind);
         r->res = selected.root.res;
         r->priv = selected.root.priv;
         r->cand = selected.root.cand;
         r->which = selected.which;
         r->offset = selected.offset;
         r->nn = selected.nn;
         break;
      }
      if (LLVMIsAConstantInt(cv)) {
         struct aval *chosen = get(c, LLVMGetOperand(inst, LLVMConstIntGetZExtValue(cv) ? 1 : 2));
         if (chosen && chosen->kind != AV_VALUE) {
            struct aval *r = new_val(c, inst, chosen->kind);
            *r = *chosen;
            break;
         }
      }
      nir_def *cond = OPD(0), *x = OPD(1), *y = OPD(2);
      if (c->failed)
         break;
      set_def(c, inst, nir_bcsel(b, cond, x, y));
      break;
   }
   case LLVMExtractElement:
   case LLVMInsertElement: {
      const bool insert = op == LLVMInsertElement;
      nir_def *v = OPD(0), *element = insert ? OPD(1) : NULL;
      LLVMValueRef idx = LLVMGetOperand(inst, insert ? 2 : 1);
      if (c->failed)
         break;
      const bool immediate = LLVMIsAConstantInt(idx) != NULL;
      nir_def *index = immediate ? NULL : getd(c, idx);
      unsigned lane = immediate ? (unsigned)LLVMConstIntGetZExtValue(idx) : 0;
      /* nir_swizzle stores each source lane in a byte. */
      if (!insert)
         lane = (uint8_t)lane;
      nir_def *d = mf_air_element(b, v, element, index, lane);
      if (d)
         set_def(c, inst, d);
      else
         fail(c, "vector element index %u out of range", lane);
      break;
   }
   case LLVMShuffleVector: {
      nir_def *x = OPD(0), *y = OPD(1);
      if (c->failed)
         break;
      const unsigned n = LLVMGetNumMaskElements(inst);
      int32_t mask[NIR_MAX_VEC_COMPONENTS];
      for (unsigned i = 0; i < n && i < NIR_MAX_VEC_COMPONENTS; i++)
         mask[i] = LLVMGetMaskValue(inst, i);
      nir_def *d = mf_air_shuffle(b, x, y, mask, n, LLVMGetUndefMaskElem());
      if (d)
         set_def(c, inst, d);
      else
         fail(c, "unsupported shuffle of %u components", n);
      break;
   }
   case LLVMExtractValue: {
      struct aval *agg = get(c, LLVMGetOperand(inst, 0));
      if (!agg || LLVMGetNumIndices(inst) != 1 || agg->kind != AV_AGG) {
         fail(c, "unsupported extractvalue");
         break;
      }
      unsigned i = LLVMGetIndices(inst)[0];
      if (i >= MAX_AGG) {
         fail(c, "extractvalue index %u too large", i);
         break;
      }
      set_def(c, inst, agg->m[i]);
      break;
   }
   case LLVMInsertValue: {
      LLVMValueRef base = LLVMGetOperand(inst, 0);
      LLVMTypeRef st = LLVMTypeOf(inst);
      /* AIR assembles a clip-distance array before inserting it as a single
       * member of the vertex result. Keep its scalar lanes together until I/O. */
      if (LLVMGetTypeKind(st) == LLVMArrayTypeKind && LLVMGetNumIndices(inst) == 1 &&
          LLVMGetTypeKind(LLVMGetElementType(st)) == LLVMFloatTypeKind && LLVMGetArrayLength(st) <= MAX_CLIP_DISTANCES) {
         unsigned n = LLVMGetArrayLength(st), i = LLVMGetIndices(inst)[0];
         nir_def *v = LLVMIsAUndefValue(base) || LLVMIsAPoisonValue(base) ? nir_undef(b, nir_round_up_components(n), 32) : OPD(0);
         nir_def *x = OPD(1);
         if (v && x)
            new_val(c, inst, AV_VALUE)->def = n == 1 ? x : nir_vector_insert_imm(b, v, x, i);
         break;
      }
      struct aval *r = new_val(c, inst, AV_AGG);
      if (LLVMGetTypeKind(st) != LLVMStructTypeKind || LLVMGetNumIndices(inst) < 1) {
         fail(c, "unsupported insertvalue");
         break;
      }
      r->nm = LLVMCountStructElementTypes(st);
      if (r->nm > MAX_AGG || LLVMGetIndices(inst)[0] >= MAX_AGG) {
         fail(c, "struct with %u members (max %u)", r->nm, MAX_AGG);
         break;
      }
      if (!LLVMIsAUndefValue(base) && !LLVMIsAPoisonValue(base)) {
         struct aval *ba = get(c, base);
         if (!ba || ba->kind != AV_AGG) {
            fail(c, "insertvalue into a non-aggregate");
            break;
         }
         memcpy(r->m, ba->m, sizeof(r->m));
      }
      if (LLVMGetNumIndices(inst) == 1)
         r->m[LLVMGetIndices(inst)[0]] = OPD(1);
      else if (LLVMGetNumIndices(inst) == 2) {
         /* one clip distance into the array in the vertex result, a vector as above */
         const unsigned m = LLVMGetIndices(inst)[0], i = LLVMGetIndices(inst)[1];
         LLVMTypeRef at = LLVMStructGetTypeAtIndex(st, m);
         if (LLVMGetTypeKind(at) == LLVMArrayTypeKind && LLVMGetTypeKind(LLVMGetElementType(at)) == LLVMFloatTypeKind &&
             LLVMGetArrayLength(at) <= MAX_CLIP_DISTANCES) {
            const unsigned n = LLVMGetArrayLength(at);
            nir_def *x = OPD(1), *v = r->m[m] ? r->m[m] : nir_undef(b, nir_round_up_components(n), 32);
            if (x)
               r->m[m] = n == 1 ? x : nir_vector_insert_imm(b, v, x, i);
         }
      }
      /* Multi-index insertvalue (e.g. padding array [2 x i8] at end of a
       * vertex output struct): preserve all other fields; field remains NULL
       * so any accidental extractvalue will fail cleanly. */
      break;
   }
   case LLVMGetElementPtr: {
      struct aval *p = get(c, LLVMGetOperand(inst, 0));
      if (p && p->kind == AV_NULL_PTR) {
         struct aval *r = new_val(c, inst, AV_NULL_PTR);
         r->res = ~0u;
         break;
      }
      if (!is_mem_ptr(p)) {
         fail(c, "getelementptr on a pointer that is not a buffer");
         break;
      }
      struct aval *r = new_val(c, inst, p->kind);
      r->res = p->res;
      r->priv = p->priv;
      r->nn = p->nn;
      r->cand = p->cand;
      r->which = p->which;
      r->offset = nir_iadd(b, p->offset, gep_offset(c, inst));
      break;
   }
   case LLVMLoad: {
      struct aval *p = get(c, LLVMGetOperand(inst, 0));
      unsigned n, bits;
      bool f;
      if (p && p->kind == AV_NULL_PTR && LLVMGetTypeKind(LLVMTypeOf(inst)) == LLVMPointerTypeKind) {
         /* a pointer (e.g. a texture of an absent array_ref<texture> argument) read
          * through a null pointer: null, like any other load from it */
         new_val(c, inst, AV_NULL_PTR)->res = ~0u;
         break;
      }
      if (is_mem_ptr(p) && LLVMGetTypeKind(LLVMTypeOf(inst)) == LLVMPointerTypeKind) {
         const char *what = mf_air_opaque_use(inst);
         if (what) {
            load_resource(c, inst, p, !strcmp(what, "sampler"));
            break;
         }
         /* the high word of an address is always 0 */
         struct aval *r = new_val(c, inst, AV_PTR_GLOBAL);
         r->offset = load_ptr(c, p, 1, 32, 4);
         c->info->reads_addresses = true;
         break;
      }
      if ((!is_mem_ptr(p) && (!p || p->kind != AV_NULL_PTR)) ||
          !type_shape(LLVMTypeOf(inst), &n, &bits, &f) || bits < 8 || !nir_num_components_valid(n)) {
         fail(c, "load from an unsupported pointer or of an unsupported type");
         break;
      }
      set_def(c, inst, load_ptr(c, p, n, bits, LLVMGetAlignment(inst)));
      break;
   }
   case LLVMStore: {
      nir_def *val = getd(c, LLVMGetOperand(inst, 0));
      struct aval *p = get(c, LLVMGetOperand(inst, 1));
      if (c->failed)
         break;
      if (p && p->kind == AV_NULL_PTR)
         break;
      if (!p || (p->kind != AV_PTR_SSBO && p->kind != AV_PTR_SHARED && p->kind != AV_PTR_PRIV &&
                 p->kind != AV_PTR_GLOBAL) || !val || val->bit_size < 8) {
         fail(c, "store to an unsupported pointer or type");
         break;
      }
      const char *error = mf_air_store(b, address(p), val, LLVMGetAlignment(inst), NULL,
                                       true, &c->info->writes_addresses);
      if (error)
         fail(c, "%s", error);
      break;
   }
   case LLVMCall:
      emit_call(c, inst);
      break;
   case LLVMRet: {
      if (LLVMGetNumOperands(inst) == 0)
         break;
      LLVMValueRef rv = LLVMGetOperand(inst, 0);
      if (outs->n == 1 && LLVMGetTypeKind(LLVMTypeOf(rv)) != LLVMStructTypeKind) {
         nir_def *d = getd(c, rv);
         io_store(c, outs->var[0], d);
         break;
      }
      struct aval *r = get(c, rv);
      if (!r || r->kind != AV_AGG || r->nm < outs->n) {
         fail(c, "unsupported return value");
         break;
      }
      for (unsigned i = 0; i < outs->n; i++)
         if (r->m[i])
            io_store(c, outs->var[i], r->m[i]);
      break;
   }
   case LLVMFreeze: {
      struct aval *src = get(c, LLVMGetOperand(inst, 0));
      if (src) {
         struct aval *r = new_val(c, inst, src->kind);
         *r = *src;
      }
      break;
   }
   default:
      fail(c, "LLVM instruction opcode %d not supported yet", (int)op);
      break;
   }
#undef OPD
}
#endif

/* ---- control flow -----------------------------------------------------------
 *
 * Multi-block functions are emitted as unstructured NIR (one nir_block per
 * LLVM block, nir_goto / nir_goto_if for terminators) and then structurised
 * by nir_lower_goto_ifs, the same route spirv_to_nir takes for OpenCL
 * kernels. LLVM phis become function_temp variables: a load at the top of the
 * block, a store at the end of every predecessor (after its end_nop, before
 * the jump); nir_lower_vars_to_ssa turns them back into NIR phis. Blocks are
 * emitted in reverse post-order so every LLVM definition is translated before
 * its (dominated) uses. Switches are removed beforehand by LLVM's lower-switch.
 */

#if 0 /* Rust shares the Mesa identity table adapter with pointer walks. */
static bool
visit_block(void *data, LLVMBasicBlockRef block)
{
   struct hash_table *seen = data;
   if (_mesa_hash_table_search(seen, block))
      return false;
   _mesa_hash_table_insert(seen, block, block);
   return true;
}

#endif

static struct ablock *
ablock(struct ctx *c, LLVMBasicBlockRef bb)
{
   struct hash_entry *he = _mesa_hash_table_search(c->blocks, bb);
   return he ? he->data : NULL;
}

/* The interface and block map are stable through emission. Shader flags,
 * resource masks and tile publications remain live across calls. */
struct mf_air_calls {
   nir_def *size, *base;
   const uint32_t (*offsets)[8], (*targets)[8];
   struct mf_air_tile_state *tile;
   void *blocks;
   mf_air_same_block same_block;
   bool *gradients, *subgroups;
   uint32_t members;
   bool fragment, opencl;
};
_Static_assert(sizeof(struct mf_air_calls) == 80 && _Alignof(struct mf_air_calls) == 8 &&
               offsetof(struct mf_air_calls, size) == 0 && offsetof(struct mf_air_calls, base) == 8 &&
               offsetof(struct mf_air_calls, offsets) == 16 && offsetof(struct mf_air_calls, targets) == 24 &&
               offsetof(struct mf_air_calls, tile) == 32 && offsetof(struct mf_air_calls, blocks) == 40 &&
               offsetof(struct mf_air_calls, same_block) == 48 && offsetof(struct mf_air_calls, gradients) == 56 &&
               offsetof(struct mf_air_calls, subgroups) == 64 && offsetof(struct mf_air_calls, members) == 72 &&
               offsetof(struct mf_air_calls, fragment) == 76 && offsetof(struct mf_air_calls, opencl) == 77,
               "AIR call metadata");

LLVMBasicBlockRef *
pectin_air_block_storage(struct ctx *c, unsigned count)
{
   return ralloc_array(c->vals, LLVMBasicBlockRef, count);
}

#if 0 /* The Rust entry orders reachable blocks and drives emission. */
static void
emit_cfg(struct ctx *c, LLVMValueRef fn, struct outputs *outs)
{
   nir_builder *b = &c->b;
   nir_function_impl *impl = b->impl;
   const unsigned nbb = LLVMCountBasicBlocks(fn);
   const bool multi = nbb > 1;
   LLVMBasicBlockRef *order = ralloc_array(c->vals, LLVMBasicBlockRef, nbb);
   struct hash_table *seen = _mesa_pointer_hash_table_create(c->vals);
   const unsigned norder = mf_air_block_order(fn, order, nbb, seen, visit_block);
   _mesa_hash_table_destroy(seen, NULL);
   if (!norder) {
      fail(c, "cannot order function blocks");
      return;
   }
#else
struct mf_air_calls
pectin_air_map_blocks(struct ctx *c, LLVMBasicBlockRef const *order, unsigned norder, bool multi)
{
   nir_builder *b = &c->b;
   nir_function_impl *impl = b->impl;
#endif
   c->blocks = _mesa_pointer_hash_table_create(c->vals);
   util_dynarray_init(&c->phis, c->vals);
   util_dynarray_init(&c->aggphis, c->vals);

   if (multi)
      impl->structured = false;
   for (unsigned i = 0; i < norder; i++) {
      struct ablock *ab = rzalloc(c->vals, struct ablock);
      if (i == 0) {
         ab->block = nir_start_block(impl);
      } else {
         ab->block = nir_block_create(b->impl);
         exec_list_push_tail(&impl->body, &ab->block->cf_node.node);
         ab->block->cf_node.parent = &impl->cf_node;
      }
      _mesa_hash_table_insert(c->blocks, order[i], ab);
   }
#if 0 /* Rust publishes the reachable count after mapping. */
   if (multi)
      c->info->blocks = norder;
#endif

   struct mf_air_calls calls = {
      .size = c->ib_size_def, .base = c->ib_base_const ? &c->ib_base_const->def : NULL,
      .offsets = &c->io.offsets, .targets = &c->io.targets, .members = c->io.members,
      .tile = c->io.simd32 ? &c->tile : NULL, .blocks = c->blocks, .same_block = same_block,
      .gradients = &c->has_gradients, .subgroups = &c->has_subgroups,
      .fragment = b->shader->info.stage == MESA_SHADER_FRAGMENT, .opencl = c->opencl,
   };
#if 0 /* Original post-emission lowering. */
   mf_air_emit_blocks(c, outs, &calls, order, norder, multi, values(c));
   if (multi && !c->failed) {
      nir_lower_goto_ifs(b->shader);
      nir_lower_vars_to_ssa(b->shader);
   }
}

#else
   return calls;
}

void
pectin_air_lower_blocks(nir_builder *b)
{
   nir_lower_goto_ifs(b->shader);
   nir_lower_vars_to_ssa(b->shader);
}
#endif

/* Rust walks the immutable LLVM control flow. These operations own the
 * Mesa cursors, typed temporaries and the shader's value table. */
void
pectin_air_begin_block(struct ctx *c, LLVMBasicBlockRef bb)
{
   c->b.cursor = nir_after_block(ablock(c, bb)->block);
}

void
pectin_air_record_phi(struct ctx *c, LLVMValueRef inst, nir_variable *var, nir_variable *which, nir_variable *nn)
{
   util_dynarray_append(&c->phis, ((struct phi_var){ inst, var, which, nn }));
}

void
pectin_air_record_struct_phi(struct ctx *c, LLVMValueRef inst, nir_variable *const *members, unsigned count)
{
   nir_variable **vars = ralloc_array(c->vals, nir_variable *, count);
   if (count)
      memcpy(vars, members, sizeof(*vars) * count);
   util_dynarray_append(&c->aggphis, ((struct phi_var){ inst, vars }));
}

#if 0 /* Retain the original phi cases. Rust plans and resolves their operands. */
bool
pectin_air_emit_instruction(struct ctx *c, LLVMValueRef inst, struct outputs *outs)
{
   nir_builder *b = &c->b;
   nir_function_impl *impl = b->impl;
   if (LLVMGetInstructionOpcode(inst) == LLVMPHI &&
       LLVMGetTypeKind(LLVMTypeOf(inst)) == LLVMPointerTypeKind) {
      /* pointer phi: all incoming pointers derive from the same buffer
       * (checked), so the phi is over the byte offset */
      struct mf_air_pointer root;
      if (pointer_query(c, inst, MF_AIR_ALL_NULL, NULL)) {
         /* every incoming pointer is null (absent function-constant arguments) */
         new_val(c, inst, AV_NULL_PTR)->res = ~0u;
         return true;
      }
      if (!pointer_query(c, inst, MF_AIR_POINTER_ROOT, &root) &&
          !pointer_query(c, inst, MF_AIR_CANDIDATES, &root)) {
         fail(c, "phi of pointers into different (or unknown) buffers");
         return false;
      }
      const uint64_t many = root.cand;
      nir_variable *v = nir_local_variable_create(impl, glsl_uint_type(), "pphi");
      nir_variable *nnv = root.kind != AV_PTR_GLOBAL &&
                           pointer_query(c, inst, MF_AIR_MAY_NULL, NULL)
                             ? nir_local_variable_create(impl, glsl_bool_type(), "pphi_nn") : NULL;
      nir_variable *wv = many ? nir_local_variable_create(impl, glsl_uint_type(), "pphi_which") : NULL;
      util_dynarray_append(&c->phis, ((struct phi_var){ .phi = inst, .var = v, .which = wv, .nn = nnv }));
      struct aval *a = new_val(c, inst, root.kind);
      a->res = root.res;
      a->priv = root.priv;
      a->offset = nir_load_var(b, v);
      a->cand = many;
      if (wv)
         a->which = nir_load_var(b, wv);
      if (nnv)
         a->nn = nir_load_var(b, nnv);
      c->info->phis++;
      return true;
   }
   if (LLVMGetInstructionOpcode(inst) == LLVMPHI &&
       LLVMGetTypeKind(LLVMTypeOf(inst)) == LLVMStructTypeKind) {
      /* struct phi (e.g. a texture sample's { value, status }): one
       * temporary per member */
      LLVMTypeRef st = LLVMTypeOf(inst);
      const unsigned nm = LLVMCountStructElementTypes(st);
      if (nm > MAX_AGG) {
         fail(c, "phi of a struct with %u members", nm);
         return false;
      }
      struct aval *a = new_val(c, inst, AV_AGG);
      a->nm = nm;
      nir_variable **vars = ralloc_array(c->vals, nir_variable *, nm);
      for (unsigned m = 0; m < nm && !c->failed; m++) {
         const struct glsl_type *t = glsl_for_any(LLVMStructGetTypeAtIndex(st, m));
         if (!t) {
            char *ts = LLVMPrintTypeToString(st);
            fail(c, "phi of type %.80s not supported yet", ts);
            LLVMDisposeMessage(ts);
            return false;
         }
         vars[m] = nir_local_variable_create(impl, t, "sphi");
         a->m[m] = nir_load_var(b, vars[m]);
      }
      util_dynarray_append(&c->aggphis, ((struct phi_var){ inst, vars }));
      c->info->phis++;
      return true;
   }
   if (LLVMGetInstructionOpcode(inst) == LLVMPHI) {
      const struct glsl_type *t = glsl_for_any(LLVMTypeOf(inst));
      if (!t) {
         char *ts = LLVMPrintTypeToString(LLVMTypeOf(inst));
         fail(c, "phi of type %.80s not supported yet", ts);
         LLVMDisposeMessage(ts);
         return false;
      }
      nir_variable *v = nir_local_variable_create(impl, t, "phi");
      util_dynarray_append(&c->phis, ((struct phi_var){ inst, v }));
      set_def(c, inst, nir_load_var(b, v));
      c->info->phis++;
      return true;
   }
   emit_inst(c, inst, outs);
   return !c->failed;
}
#endif

void
pectin_air_end_block(struct ctx *c, LLVMBasicBlockRef bb)
{
   ablock(c, bb)->end_nop = &nir_nop(&c->b)->instr;
}

#if 0 /* Rust resolves branch conditions and reports unsupported terminators. */
bool
pectin_air_jump(struct ctx *c, LLVMBasicBlockRef yes, nir_def *cond, LLVMBasicBlockRef no)
{
   nir_builder *b = &c->b;
   if (!yes) {
      nir_goto(b, b->impl->end_block);
      return true;
   }
   nir_block *t = ablock(c, yes)->block;
#if 0 /* Rust resolves the predicate before handing the jump to Mesa. */
   nir_def *cond = condition ? getd(c, condition) : NULL;
#endif
   if (c->failed)
      return false;
   if (!no || yes == no)
      nir_goto(b, t);
   else
      nir_goto_if(b, t, cond, ablock(c, no)->block);
   return true;
}

void
pectin_air_bad_terminator(struct ctx *c, unsigned op)
{
   if (op == LLVMCondBr || op == LLVMUncondBr)
      fail(c, "internal: branch in a single-block function");
   else
      fail(c, "terminator opcode %d not supported yet", (int)op);
}
#else
void
pectin_air_jump(struct ctx *c, LLVMBasicBlockRef yes, nir_def *cond, LLVMBasicBlockRef no)
{
   nir_builder *b = &c->b;
   nir_block *target = yes ? ablock(c, yes)->block : b->impl->end_block;
   if (no)
      nir_goto_if(b, target, cond, ablock(c, no)->block);
   else
      nir_goto(b, target);
}
#endif

const struct phi_var *
pectin_air_phi(struct ctx *c, bool aggregate, unsigned index)
{
   struct util_dynarray *vars = aggregate ? &c->aggphis : &c->phis;
   if (index >= util_dynarray_num_elements(vars, struct phi_var))
      return NULL;
   return util_dynarray_element(vars, struct phi_var, index);
}

bool
pectin_air_phi_cursor(struct ctx *c, LLVMBasicBlockRef pred)
{
   struct ablock *block = ablock(c, pred);
   if (!block || !block->end_nop)
      return false;
   c->b.cursor = nir_after_instr(block->end_nop);
   return true;
}

#if 0 /* Retain the original predecessor stores for upstream comparisons. */
/* The Rust block walk consumes this record immediately at the current cursor. */
struct pointer_store {
   struct mf_air_pointer root;
   struct mf_air_address incoming;
   nir_variable *offset, *which, *nn;
};
_Static_assert(sizeof(struct pointer_store) == 112 && _Alignof(struct pointer_store) == 8 &&
               offsetof(struct pointer_store, root) == 0 && offsetof(struct pointer_store, incoming) == 32 &&
               offsetof(struct pointer_store, offset) == 88 && offsetof(struct pointer_store, which) == 96 &&
               offsetof(struct pointer_store, nn) == 104, "Rust pointer phi store");

bool
pectin_air_write_phi(struct ctx *c, bool aggregate, unsigned index, LLVMBasicBlockRef pred, LLVMValueRef value,
                     struct pointer_store *pointer, bool *ready)
{
   *ready = false;
   struct ablock *block = ablock(c, pred);
   if (!block || !block->end_nop)
      return true; /* unreachable predecessor */
   nir_builder *b = &c->b;
   b->cursor = nir_after_instr(block->end_nop);
   struct util_dynarray *vars = aggregate ? &c->aggphis : &c->phis;
   struct phi_var *pv = util_dynarray_element(vars, struct phi_var, index);
   if (aggregate) {
      struct aval *ia = get(c, value);
      if (!ia || ia->kind != AV_AGG) {
         fail(c, "struct phi with a non-struct incoming value");
         return false;
      }
      nir_variable **members = pv->var;
      const unsigned nm = LLVMCountStructElementTypes(LLVMTypeOf(pv->phi));
      for (unsigned m = 0; m < nm; m++)
         if (ia->m[m])
            nir_store_var(b, members[m], ia->m[m], nir_component_mask(ia->m[m]->num_components));
   } else if (pointer) {
      struct aval *pa = get(c, value);
      struct aval *self = get(c, pv->phi);
      if (!pa)
         return false;
      *pointer = (struct pointer_store){ address(self).root, address(pa), pv->var, pv->which, pv->nn };
      *ready = true;
   } else {
      nir_def *d = getd(c, value);
      if (d)
         nir_store_var(b, pv->var, d, nir_component_mask(d->num_components));
   }
   return !c->failed;
}
#endif

/* ---- function constants ------------------------------------------------------ */

_Static_assert(MF_AIR_MAX_FUNCTION_CONSTANTS == 128 && MF_AIR_FC_BYTES == 16 &&
               sizeof(struct mf_air_constants) == 2064 && _Alignof(struct mf_air_constants) == 8 &&
               offsetof(struct mf_air_constants, value) == 16, "Metal function constant values");

#if 0 /* Original specialization adapter, kept for comparison. */
bool
pectin_air_specialize(struct ctx *c, const struct mf_air_constants *fc)
{
   struct mf_air_specialization result = mf_air_specialize(c->mod, fc, c->info->function_constants);
   switch (result.status) {
   case MF_AIR_FC_DONE:
      return true;
   case MF_AIR_FC_LIMIT:
      fail(c, "%u function constants (max %u)", (unsigned)result.detail, MF_AIR_MAX_FUNCTION_CONSTANTS);
      break;
   case MF_AIR_FC_MALFORMED:
      fail(c, "malformed !air.function_constants entry");
      break;
   case MF_AIR_FC_INDEX:
      fail(c, "function constant index %lld out of range", (long long)result.detail);
      break;
   case MF_AIR_FC_UNSUPPORTED: {
      const char *name = md_str(result.name);
      char *type = LLVMPrintTypeToString(result.type);
      fail(c, "function constant %s of type %.40s not supported yet", name ? name : "?", type);
      LLVMDisposeMessage(type);
      break;
   }
   }
   return false;
}
#endif

/* ---- linked visible functions ---------------------------------------------- */

#if 0 /* Rust owns both modules, the prefix wrapper and the link diagnostics. */
/* A caller may pass a linked function more arguments than it takes: the calling convention of
 * Apple's GPUs ignores the rest, and MPSGraph relies on it (reductionStitched::write_fn). Returns a
 * function of the caller's type that passes the first ones on, or 'def' when the types differ otherwise. */
static LLVMValueRef
drop_extra_arguments(struct ctx *c, LLVMValueRef def, LLVMTypeRef want, const char *name)
{
   LLVMTypeRef have = LLVMGlobalGetValueType(def), wp[32], hp[32];
   const unsigned nw = LLVMCountParamTypes(want), nh = LLVMCountParamTypes(have);
   if (nw > 32 || nh >= nw || LLVMIsFunctionVarArg(want) || LLVMIsFunctionVarArg(have) ||
       LLVMGetReturnType(want) != LLVMGetReturnType(have))
      return def;
   LLVMGetParamTypes(want, wp);
   LLVMGetParamTypes(have, hp);
   for (unsigned i = 0; i < nh; i++)
      if (wp[i] != hp[i])
         return def;
   char wn[200];
   snprintf(wn, sizeof(wn), "%s.prefix", name);
   LLVMValueRef w = LLVMAddFunction(c->mod, wn, want), args[32];
   LLVMContextRef lc = LLVMGetModuleContext(c->mod);
   LLVMBuilderRef bld = LLVMCreateBuilderInContext(lc);
   LLVMPositionBuilderAtEnd(bld, LLVMAppendBasicBlockInContext(lc, w, ""));
   for (unsigned i = 0; i < nh; i++)
      args[i] = LLVMGetParam(w, i);
   LLVMValueRef r = LLVMBuildCall2(bld, have, def, args, nh, "");
   LLVMSetInstructionCallConv(r, LLVMGetFunctionCallConv(def));
   if (LLVMGetTypeKind(LLVMGetReturnType(want)) == LLVMVoidTypeKind)
      LLVMBuildRetVoid(bld);
   else
      LLVMBuildRet(bld, r);
   LLVMDisposeBuilder(bld);
   LLVMSetFunctionCallConv(w, LLVMGetFunctionCallConv(def));
   LLVMSetLinkage(def, LLVMInternalLinkage);
   return w;
}

/* LLVM consumes the source module on link. Compare signatures only after
 * the linker maps its structure types onto the destination types. */
bool
pectin_air_link(struct ctx *c, LLVMValueRef decl, const char *fname,
                const struct mf_air_linked_function *lf, unsigned serial)
{
   if (!lf->bitcode || !lf->size) {
      fail(c, "linked function %.80s has no AIR bitcode", fname);
      return false;
   }
   LLVMMemoryBufferRef mb = LLVMCreateMemoryBufferWithMemoryRangeCopy(lf->bitcode, lf->size, "air-linked");
   LLVMModuleRef lm = NULL;
   const bool bad = LLVMParseBitcodeInContext2(LLVMGetModuleContext(c->mod), mb, &lm) != 0;
   LLVMDisposeMemoryBuffer(mb);
   if (bad) {
      fail(c, "linked function %.80s: bitcode does not parse", fname);
      return false;
   }
   LLVMValueRef def = LLVMGetNamedFunction(lm, fname);
   if (!def || LLVMCountBasicBlocks(def) == 0) {
      LLVMDisposeModule(lm);
      fail(c, "linked function %.80s: no definition named %.80s in its module", fname, fname);
      return false;
   }
   char uname[160];
   snprintf(uname, sizeof(uname), "air2nir.linked.%u.%.120s", serial, fname);
   LLVMSetValueName2(def, uname, strlen(uname));
   if (LLVMLinkModules2(c->mod, lm)) {   /* consumes lm */
      fail(c, "linked function %.80s: modules do not link", fname);
      return false;
   }
   LLVMValueRef ldef = LLVMGetNamedFunction(c->mod, uname);
   if (!ldef) {
      fail(c, "linked function %.80s lost while linking", fname);
      return false;
   }
   /* (compared after linking: the linker maps the linked module's
    * struct types onto this module's) */
   if (LLVMGlobalGetValueType(ldef) != LLVMGlobalGetValueType(decl))
      ldef = drop_extra_arguments(c, ldef, LLVMGlobalGetValueType(decl), uname);
   if (LLVMGlobalGetValueType(ldef) != LLVMGlobalGetValueType(decl)) {
      char *want = LLVMPrintTypeToString(LLVMGlobalGetValueType(decl));
      char *have = LLVMPrintTypeToString(LLVMGlobalGetValueType(ldef));
      fail(c, "linked function %.60s: called as %.120s, defined as %.120s", fname, want, have);
      LLVMDisposeMessage(want);
      LLVMDisposeMessage(have);
      return false;
   }
   LLVMReplaceAllUsesWith(decl, ldef);
   LLVMDeleteFunction(decl);
   LLVMSetLinkage(ldef, LLVMInternalLinkage);
   return true;
}

void
pectin_air_unresolved(struct ctx *c, const char *name, bool visible)
{
   if (visible)
      fail(c, "calls visible function %.80s, which the pipeline does not link (MTLLinkedFunctions)", name);
   else
      fail(c, "calls externally defined function %.100s, which is not a linked visible function", name);
}

#endif

_Static_assert(sizeof(struct mf_air_linked_function) == 24 && _Alignof(struct mf_air_linked_function) == 8 &&
               offsetof(struct mf_air_linked_function, bitcode) == 8 &&
               offsetof(struct mf_air_linked_function, size) == 16, "linked functions in llvm/translate.rs");

struct nir_shader *mf_air_translate(struct ctx *c, struct mf_device *dev, const void *bitcode, size_t size,
                                    const char *name, const struct mf_air_constants *constants,
                                    uint64_t declared[MF_AIR_MAX_FUNCTION_CONSTANTS / 64],
                                    const struct mf_air_linked_function *linked, unsigned linked_count);

/* ---- entry ----------------------------------------------------------------- */

struct nir_shader *
mf_air_to_nir(struct mf_device *dev, const void *bitcode, size_t size, const char *name,
              const struct mf_air_constants *constants, struct mf_air_varyings *varyings,
              struct mf_air_info *info, char *err, size_t err_size)
{
   return mf_air_to_nir_linked(dev, bitcode, size, name, constants, NULL, 0, false, varyings, info, err, err_size);
}

struct nir_shader *
mf_air_to_nir_linked(struct mf_device *dev, const void *bitcode, size_t size, const char *name,
                     const struct mf_air_constants *constants, const struct mf_air_linked_function *linked,
                     unsigned linked_count, bool opencl, struct mf_air_varyings *varyings,
                     struct mf_air_info *info, char *err, size_t err_size)
{
   struct ctx c;
   memset(&c, 0, sizeof(c));
   memset(info, 0, sizeof(*info));
   c.opencl = opencl;
   c.vary = varyings;
   c.info = info;
   c.err = err;
   c.err_size = err_size;
   err[0] = 0;

   return mf_air_translate(&c, dev, bitcode, size, name, constants, info->function_constants, linked, linked_count);
}

/* Like fail(), lend the error buffer only for the first diagnostic. */
char *
pectin_air_error_buffer(struct ctx *c, size_t *size)
{
   if (c->failed)
      return NULL;
   c->failed = true;
   *size = c->err_size;
   return c->err;
}

#if 0 /* Rust reports module errors directly to the first-diagnostic buffer. */
void
pectin_air_missing_function(struct ctx *c, const char *name)
{
   fail(c, "function %s not in module", name);
}

void
pectin_air_link_depth(struct ctx *c, const char *name)
{
   fail(c, "visible function %.80s: linked functions call each other more than 8 levels deep", name);
}

#endif

struct mf_air_start {
   struct mf_air_values values;
   struct mf_air_interface *io;
   struct mf_air_varyings *vary;
   nir_shader *shader;
};
_Static_assert(sizeof(struct mf_air_start) == 80 && _Alignof(struct mf_air_start) == 8 &&
               offsetof(struct mf_air_start, values) == 0 && offsetof(struct mf_air_start, io) == 56 &&
               offsetof(struct mf_air_start, vary) == 64 && offsetof(struct mf_air_start, shader) == 72,
               "AIR entry state");

#if 0 /* Rust owns entry translation between Mesa setup and cleanup. */
struct nir_shader *
pectin_air_emit(struct ctx *c, struct mf_device *dev, const char *name, LLVMValueRef fn,
                unsigned kind, LLVMValueRef inputs, LLVMValueRef outputs)
{
#else
struct mf_air_start
pectin_air_start(struct ctx *c, struct mf_device *dev, const char *name, unsigned kind, LLVMValueRef fn)
{
#endif
   static const int stages[] = { MESA_SHADER_VERTEX, MESA_SHADER_FRAGMENT, MESA_SHADER_COMPUTE };
   const int stage = stages[kind];
   struct mf_air_info *info = c->info;
   info->stage = stage;
   c->td = LLVMCreateTargetData(LLVMGetDataLayoutStr(LLVMGetGlobalParent(fn)));
   c->vals = _mesa_pointer_hash_table_create(NULL);
   c->b = nir_builder_init_simple_shader(stage, mf_nir_options(dev), "%s", name);
   if (stage == MESA_SHADER_COMPUTE) {
      /* Default workgroup size (64, 1, 1) unless overridden by runtime dispatch metadata */
      c->b.shader->info.workgroup_size[0] = 64;
      c->b.shader->info.workgroup_size[1] = 1;
      c->b.shader->info.workgroup_size[2] = 1;
   }

#if 0 /* Rust reads the signature and owns the output table. */
   LLVMTypeRef ret = LLVMGetReturnType(LLVMGlobalGetValueType(fn));
   struct outputs outs = { 0 };
#endif
   c->io.stage = kind;
   c->io.opencl = c->opencl;
#if 0 /* Retained for upstream changes. Rust analyzes the entry in Interface::prepare. */
   t_int64 = mf_air_uses_int64(fn);
   c->io.int64 = t_int64;
   c->io.vertex_stores = stage == MESA_SHADER_VERTEX && mf_air_stores_device_memory(fn);
#endif
#if 0
   struct mf_air_io_error error;
   if (!mf_air_bind_interface(c, &c->b, fn, inputs, LLVMGetTypeKind(ret) == LLVMVoidTypeKind ? NULL : ret,
                              outputs, &outs, &c->io, c->vary, &error))
      interface_error(c, &error);
#else
   return (struct mf_air_start){
      .values = values(c), .io = &c->io, .vary = c->vary, .shader = c->b.shader,
   };
}

void
pectin_air_publish_interface(struct ctx *c)
{
   const int stage = c->b.shader->info.stage;
#endif
   c->tile.uniform_args = c->io.uniform_args;
   if (stage == MESA_SHADER_FRAGMENT)
      c->b.shader->info.fs.uses_sample_shading = c->io.per_sample;

#if 0 /* Rust emits the body, places the imageblock and runs final passes. */
   if (!c->failed)
      emit_cfg(c, fn, &outs);
   if (!c->failed && c->info->imageblock_pixel_bytes && c->ib_base_const) {
      const struct mf_air_imageblock_allocation block = mf_air_allocate_imageblock(
         c->b.shader->info.shared_size, c->info->imageblock_min_w, c->info->imageblock_min_h,
         c->info->imageblock_pixel_bytes);
      c->info->imageblock_shared_base = block.base;
      c->ib_base_const->value[0].u32 = block.base;
      c->b.shader->info.shared_size = block.shared_size;
   }
   if (!c->failed && !mf_air_finish(c->b.shader, stage == MESA_SHADER_COMPUTE, c->has_priv,
                                    c->has_subgroups, c->io.int64, c->has_gradients)) {
      if (getenv("MFCS_LOG_INT64"))
         nir_print_shader(c->b.shader, stderr);
      fail(c, "a 64-bit integer operation has no 32-bit form");
   }

#endif
}

void
pectin_air_patch_imageblock(struct ctx *c, uint32_t base)
{
   c->ib_base_const->value[0].u32 = base;
}

void
pectin_air_log_int64(struct ctx *c)
{
   if (getenv("MFCS_LOG_INT64"))
      nir_print_shader(c->b.shader, stderr);
}

nir_shader *
pectin_air_end(struct ctx *c)
{
   nir_shader *result = NULL;
   if (!c->failed) {
      nir_validate_shader(c->b.shader, "air2nir");
      result = c->b.shader;
   } else {
      ralloc_free(c->b.shader);
   }
   _mesa_hash_table_destroy(c->vals, NULL);
   LLVMDisposeTargetData(c->td);
   return result;
}
