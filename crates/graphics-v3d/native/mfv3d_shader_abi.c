/* Mesa 26.3.2's NIR builders, traversal macros, packed bitfields and SDK
 * structures have no C ABI. Keep their representations behind this file.
 * See crates/graphics-v3d/src/shader.rs for the matching LP64 records. */
#include "mfv3d.h"
#include <dirent.h>
#include <dispatch/dispatch.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <mach-o/loader.h>
#include <pthread.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <unistd.h>
#include "broadcom/common/v3d_debug.h"
#include "broadcom/common/v3d_device_info.h"
#include "broadcom/compiler/v3d_compiler.h"
#include "broadcom/qpu/qpu_disasm.h"
#include "compiler/glsl_types.h"
#include "compiler/nir/nir_builder.h"
#include "compiler/nir/nir_serialize.h"
#include "util/blob.h"
#include "util/half_float.h"
#include "util/mesa-blake3.h"
#include "util/ralloc.h"
#include "nir_options.h"
#include "nir_cursor.h"

#define SIZE(type, bytes) _Static_assert(sizeof(struct type) == (bytes), #type)
#define FIELD(type, field, offset) _Static_assert(offsetof(struct type, field) == (offset), #type "." #field)
SIZE(mf_shader, 32);
FIELD(mf_shader, bo, 8);
FIELD(mf_shader, prog_data, 24);
SIZE(mf_render_pipeline, 256);
FIELD(mf_render_pipeline, spill_bo, 120);
FIELD(mf_render_pipeline, gs_bin, 168);
SIZE(mf_compute_pipeline, 64);
FIELD(mf_compute_pipeline, spill_bo, 48);
SIZE(mf_fs_inputs, 72);
SIZE(mf_fs_ms, 55);
SIZE(vpm_config, 28);
SIZE(v3d_device_info, 36);
SIZE(v3d_key, 12);
SIZE(v3d_vs_key, 88);
FIELD(v3d_vs_key, is_coord, 84);
SIZE(v3d_gs_key, 80);
FIELD(v3d_gs_key, is_coord, 77);
SIZE(v3d_fs_key, 296);
FIELD(v3d_fs_key, color_fmt, 28);
FIELD(v3d_fs_key, logicop_func, 284);
SIZE(v3d_varying_slot, 1);
SIZE(mesa_blake3, 1912);
_Static_assert(V3D_MAX_ANY_STAGE_INPUTS == 64 && V3D_MAX_FS_INPUTS == 64 && V3D_MAX_GS_INPUTS == 64,
               "varying slot bounds");
_Static_assert(V3D_MAX_DRAW_BUFFERS == 8 && FRAG_RESULT_DATA0 == 4 && FRAG_RESULT_SAMPLE_MASK == 3,
               "fragment output masks");
_Static_assert(MESA_SHADER_VERTEX == 0 && MESA_SHADER_GEOMETRY == 3 &&
               MESA_SHADER_FRAGMENT == 4 && MESA_SHADER_COMPUTE == 5, "stage ids");
_Static_assert(VARYING_SLOT_PSIZ == 12 && VARYING_SLOT_LAYER == 22 &&
               VARYING_SLOT_VAR0 == 32 && VARYING_SLOT_VAR31 == 63, "vertex outputs");

/* u_format_gen.h is generated during the Mesa build. Fail the native build
 * if a generated enum changes under the host key parity test. */
#define CHECK_FORMAT(name, id) _Static_assert(PIPE_FORMAT_##name == (id), #name)
CHECK_FORMAT(R16G16B16A16_FLOAT, 56);
CHECK_FORMAT(R16G16_FLOAT, 54);
CHECK_FORMAT(R16_FLOAT, 53);
CHECK_FORMAT(R32G32B32A32_FLOAT, 24);
CHECK_FORMAT(R32G32_FLOAT, 22);
CHECK_FORMAT(R32_FLOAT, 21);
CHECK_FORMAT(R8_UNORM, 81);
CHECK_FORMAT(R8G8_UNORM, 82);
CHECK_FORMAT(B5G6R5_UNORM, 309);
CHECK_FORMAT(A4B4G4R4_UNORM, 307);
CHECK_FORMAT(A1B5G5R5_UNORM, 301);
CHECK_FORMAT(R10G10B10A2_UNORM, 114);
CHECK_FORMAT(R11G11B10_FLOAT, 124);
CHECK_FORMAT(R8G8B8A8_SRGB, 346);
CHECK_FORMAT(R16G16_UINT, 46);
CHECK_FORMAT(R8_SINT, 77);
CHECK_FORMAT(R8G8_UINT, 74);
CHECK_FORMAT(R8G8_SINT, 78);
CHECK_FORMAT(R8G8B8A8_UINT, 76);
CHECK_FORMAT(R8G8B8A8_SINT, 80);
CHECK_FORMAT(R16_UINT, 45);
CHECK_FORMAT(R16_SINT, 49);
CHECK_FORMAT(R16G16_SINT, 50);
CHECK_FORMAT(R16G16B16A16_UINT, 48);
CHECK_FORMAT(R16G16B16A16_SINT, 52);
CHECK_FORMAT(R32_SINT, 17);
CHECK_FORMAT(R32G32_UINT, 14);
CHECK_FORMAT(R32G32_SINT, 18);
CHECK_FORMAT(R32G32B32A32_UINT, 16);
CHECK_FORMAT(R32G32B32A32_SINT, 20);
CHECK_FORMAT(R10G10B10A2_UINT, 112);
CHECK_FORMAT(R16_UNORM, 57);
CHECK_FORMAT(R16G16_UNORM, 58);
CHECK_FORMAT(R16G16B16A16_UNORM, 60);
CHECK_FORMAT(R16_SNORM, 61);
CHECK_FORMAT(R16G16_SNORM, 62);
CHECK_FORMAT(R16G16B16A16_SNORM, 64);
CHECK_FORMAT(R8_SNORM, 85);
CHECK_FORMAT(R8G8_SNORM, 86);
CHECK_FORMAT(R8G8B8A8_SNORM, 88);
CHECK_FORMAT(R9G9B9E5_FLOAT, 367);
CHECK_FORMAT(R32_UINT, 13);
CHECK_FORMAT(R8_UINT, 73);
CHECK_FORMAT(R8G8B8A8_UNORM, 84);
#undef CHECK_FORMAT

const struct nir_shader_compiler_options *
mf_nir_options(struct mf_device *unused)
{
   return &pectin_v3d71_options;
}

void *
pectin_nir_serialize(nir_shader *s, size_t *size)
{
   struct blob b;
   blob_init(&b);
   nir_serialize(&b, s, false);
   if (b.out_of_memory) {
      blob_finish(&b);
      return NULL;
   }
   void *data;
   blob_finish_get_buffer(&b, &data, size);
   return data;
}

void
pectin_nir_replace(nir_shader *s, const void *data, size_t size)
{
   struct blob_reader reader;
   blob_reader_init(&reader, data, size);
   nir_shader_replace(s, nir_deserialize(NULL, s->options, &reader));
}

uint32_t
pectin_nir_debug(nir_shader *s, bool dump)
{
   if (dump) {
      s->info.internal = false;
      v3d_process_debug_variable();
   }
   return v3d_mesa_debug;
}

uint64_t
pectin_nir_outputs(nir_shader *s)
{
   return s->info.outputs_written;
}

int
pectin_nir_stage(nir_shader *s)
{
   return s->info.stage;
}

#if 0 /* Mesa now receives the Rust logging callback. */
void
pectin_v3d_debug_output(const char *msg, void *data)
{
   if (data && msg && *msg)
      fprintf(data, "  [v3d] %s\n", msg);
}

#endif

/* Mesa keeps a variable-size ralloc object per stage. The uniforms are
 * children of that object. Their enum type is a 32-bit word in this ABI. */
_Static_assert(sizeof(enum quniform_contents) == sizeof(uint32_t), "uniform word");
_Static_assert(offsetof(struct v3d_prog_data, uniforms) == 0 &&
               offsetof(struct v3d_uniform_list, contents) == 0 &&
               offsetof(struct v3d_uniform_list, data) == 8 &&
               offsetof(struct v3d_uniform_list, count) == 16, "uniform layout");

uint32_t
pectin_v3d_inputs(const struct v3d_prog_data *pd, int stage, uint8_t slots[64])
{
   if (stage == MESA_SHADER_FRAGMENT) {
      const struct v3d_fs_prog_data *fs = (const void *)pd;
      memcpy(slots, fs->input_slots, sizeof(fs->input_slots));
      return fs->num_inputs;
   }
   const struct v3d_gs_prog_data *gs = (const void *)pd;
   memcpy(slots, gs->input_slots, sizeof(gs->input_slots));
   return gs->num_inputs;
}

bool pectin_v3d_uses_pid(const struct v3d_fs_prog_data *pd) { return pd->uses_pid; }
bool pectin_v3d_sample_rate(const struct v3d_fs_prog_data *pd) { return pd->force_per_sample_msaa; }
#if 0 /* Rust reads these fields from the checked device and program records. */
uint32_t pectin_v3d_spill(const struct v3d_prog_data *pd) { return pd->spill_size; }
uint32_t pectin_v3d_qpus(const struct v3d_device_info *info) { return info->qpu_count; }

uint32_t
pectin_v3d_local_size(const struct v3d_compute_prog_data *pd, uint32_t size[3])
{
   for (int i = 0; i < 3; i++)
      size[i] = pd->local_size[i];
   return pd->shared_size;
}
#endif

/* Only dyld supplies this image. Its load commands remain mapped for
 * the lifetime of the caller. The Linux fixture supplies the same prefix. */
_Static_assert(LC_UUID == 0x1b && sizeof(struct load_command) == 8 &&
               offsetof(struct load_command, cmdsize) == 4 && sizeof(struct uuid_command) == 24 &&
               offsetof(struct uuid_command, uuid) == 8, "Mach-O UUID command");

const uint8_t *
pectin_shader_commands(uint32_t *count)
{
   Dl_info info;
   if (!dladdr((const void *)&pectin_shader_commands, &info) || !info.dli_fbase)
      return NULL;
   const struct mach_header_64 *mh = info.dli_fbase;
   if (mh->magic != MH_MAGIC_64)
      return NULL;
   *count = mh->ncmds;
   return (const void *)(mh + 1);
}

/* File flags, mode_t and errno come from the host headers. */
const struct pectin_shader_file_options {
   int cache, read_flags, create_flags, directory_access;
} pectin_shader_file_options = {
   _CS_DARWIN_USER_CACHE_DIR, O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK,
   O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, W_OK | X_OK,
};
SIZE(pectin_shader_file_options, 16);
_Static_assert(S_IFMT == 0170000 && S_IFDIR == 0040000 && S_IFREG == 0100000 &&
               sizeof(uid_t) == 4 && sizeof(pid_t) == 4, "cache metadata");

bool
pectin_shader_mkdir(const char *path)
{
   return !mkdir(path, 0700) || errno == EEXIST;
}

/* Keep all stat and DIR accesses on the SDK-selected inode ABI, including
 * the x86-64 slice. A null path selects the already opened descriptor. */
struct pectin_shader_status {
   uint64_t size;
   uint32_t owner, mode;
};
SIZE(pectin_shader_status, 16);
FIELD(pectin_shader_status, owner, 8);
FIELD(pectin_shader_status, mode, 12);

bool
pectin_shader_stat(const char *path, int fd, struct pectin_shader_status *out)
{
   struct stat st;
   if (path ? lstat(path, &st) : fstat(fd, &st))
      return false;
   *out = (struct pectin_shader_status){ st.st_size, st.st_uid, st.st_mode };
   return true;
}

DIR *pectin_shader_opendir(const char *path) { return opendir(path); }
void pectin_shader_closedir(DIR *dir) { closedir(dir); }

struct pectin_shader_metadata {
   uint64_t size;
   int64_t seconds, nanos;
};
SIZE(pectin_shader_metadata, 24);
#undef SIZE
#undef FIELD

const char *
pectin_shader_next(DIR *dir, struct pectin_shader_metadata *out, uint32_t *mode)
{
   struct dirent *entry = readdir(dir);
   if (!entry)
      return NULL;
   struct stat st;
   if (fstatat(dirfd(dir), entry->d_name, &st, AT_SYMLINK_NOFOLLOW)) {
      *mode = 0;
   } else {
      *mode = st.st_mode;
      *out = (struct pectin_shader_metadata){ st.st_size, st.st_mtimespec.tv_sec, st.st_mtimespec.tv_nsec };
   }
   return entry->d_name;
}

bool
pectin_shader_unlink(DIR *dir, const char *name)
{
   return !unlinkat(dirfd(dir), name, 0) || errno == ENOENT;
}

/* Keep pthread storage and dispatch queue attributes in their defining SDK. */
struct pectin_shader_sync {
   pthread_mutex_t lock;
   pthread_cond_t done;
   dispatch_queue_t writer;
};

/* The allocation stays stationary. Rust borrows the three opaque objects
 * until the last compiler returns and the writer queue has drained. */
struct pectin_shader_handles {
   pthread_mutex_t *lock;
   pthread_cond_t *done;
   dispatch_queue_t writer;
};
_Static_assert(sizeof(struct pectin_shader_handles) == 24 && _Alignof(struct pectin_shader_handles) == 8,
               "shader handles");
_Static_assert(offsetof(struct pectin_shader_handles, lock) == 0 &&
               offsetof(struct pectin_shader_handles, done) == 8 &&
               offsetof(struct pectin_shader_handles, writer) == 16, "shader handle fields");

struct pectin_shader_sync *
pectin_shader_sync_create(struct pectin_shader_handles *out)
{
   struct pectin_shader_sync *sync = calloc(1, sizeof(*sync));
   if (!sync)
      return NULL;
   if (pthread_mutex_init(&sync->lock, NULL)) {
      free(sync);
      return NULL;
   }
   if (pthread_cond_init(&sync->done, NULL)) {
      pthread_mutex_destroy(&sync->lock);
      free(sync);
      return NULL;
   }
   sync->writer = dispatch_queue_create("pectin.shader-cache", dispatch_queue_attr_make_with_qos_class(
                                             DISPATCH_QUEUE_SERIAL, QOS_CLASS_UTILITY, 0));
   *out = (struct pectin_shader_handles){&sync->lock, &sync->done, sync->writer};
   return sync;
}

#ifndef __APPLE__
/* The non-Darwin comparison headers can supply dispatch as macros. */
void
pectin_shader_async(dispatch_queue_t queue, void *arg, void (*work)(void *))
{
   dispatch_async_f(queue, arg, work);
}

void
pectin_shader_drain(dispatch_queue_t queue, void *arg, void (*work)(void *))
{
   dispatch_sync_f(queue, arg, work);
}
#endif

void
pectin_shader_sync_free(struct pectin_shader_sync *s)
{
   if (s->writer)
      dispatch_release(s->writer);
   pthread_cond_destroy(&s->done);
   pthread_mutex_destroy(&s->lock);
   free(s);
}

/* Only Mesa knows the stage-specific fields and the packed QPU unions.
 * See shader/mesa/report.rs for the matching records. */
struct pectin_shader_fields {
   uint32_t threads, spill_size, uniforms, wait_first;
   uint32_t statistics, strategy, spills, fills;
};
_Static_assert(sizeof(struct pectin_shader_fields) == 32 &&
               offsetof(struct pectin_shader_fields, statistics) == 16, "shader fields");

void
pectin_shader_fields(const struct v3d_prog_data *pd, bool fragment, struct pectin_shader_fields *out)
{
   *out = (struct pectin_shader_fields){
      .threads = pd->threads, .spill_size = pd->spill_size, .uniforms = pd->uniforms.count,
      .wait_first = fragment && ((const struct v3d_fs_prog_data *)pd)->lock_scoreboard_on_first_thrsw,
#if PECTIN_GRAPHICS_DIAGNOSTICS
      .statistics = 1, .strategy = pd->compile_strategy_idx,
      .spills = pd->tmu_spills, .fills = pd->tmu_fills,
#endif
   };
}

struct pectin_qpu_signals {
   uint8_t thread_switch, tile_read, dot, mul24, ballot, mode;
};
_Static_assert(sizeof(struct pectin_qpu_signals) == 6, "instruction signals");

void
pectin_qpu_signals(const struct v3d_device_info *info, const uint8_t *bytes, uint32_t count,
                   struct pectin_qpu_signals *out)
{
   for (uint32_t i = 0; i < count; i++) {
      struct v3d_qpu_instr op;
      uint64_t word;
      memcpy(&word, bytes + i * sizeof(word), sizeof(word));
      out[i] = (struct pectin_qpu_signals){0};
      /* Mesa's branch decoder never initializes the ALU signals. */
      if (!v3d_qpu_instr_unpack(info, word, &op) || op.type != V3D_QPU_INSTR_TYPE_ALU)
         continue;
      out[i].thread_switch = op.sig.thrsw;
      out[i].tile_read = op.sig.ldtlb || op.sig.ldtlbu;
#if PECTIN_GRAPHICS_DIAGNOSTICS
      out[i].dot = op.alu.mul.op == V3D_QPU_M_V8DOT;
      out[i].mul24 = op.alu.mul.op == V3D_QPU_M_UMUL24_RTOP0;
      out[i].ballot = op.alu.add.op == V3D_QPU_A_BALLOT;
      switch (op.alu.add.op) {
      case V3D_QPU_A_SETNNMODE_UU: out[i].mode = 1; break;
      case V3D_QPU_A_SETNNMODE_SS: out[i].mode = 2; break;
      case V3D_QPU_A_SETNNMODE_SU: out[i].mode = 4; break;
      case V3D_QPU_A_SETNNMODE_US: out[i].mode = 8; break;
      default: break;
      }
#endif
   }
}

#if 0 /* Retained diagnostic and logging implementations. */
void
pectin_shader_hash(struct mf_device *dev, const char *name, const uint64_t *code,
                   uint32_t size, const struct v3d_prog_data *pd, uint64_t hsh,
                   bool cached, uint64_t compiler_ns)
{
   printf("QHASH %s %u thr %u spill %u %016llx\n", name, size / 8, pd->threads, pd->spill_size,
          (unsigned long long)hsh);
#if PECTIN_GRAPHICS_DIAGNOSTICS
   unsigned dots = 0, modes = 0, ballots = 0, mul24 = 0;
   for (uint32_t i = 0; i < size / 8; ++i) {
      struct v3d_qpu_instr op;
      if (!v3d_qpu_instr_unpack(dev->devinfo, code[i], &op) ||
          op.type != V3D_QPU_INSTR_TYPE_ALU) continue;
      dots += op.alu.mul.op == V3D_QPU_M_V8DOT;
      mul24 += op.alu.mul.op == V3D_QPU_M_UMUL24_RTOP0;
      ballots += op.alu.add.op == V3D_QPU_A_BALLOT;
      switch (op.alu.add.op) {
      case V3D_QPU_A_SETNNMODE_UU: modes |= 1; break;
      case V3D_QPU_A_SETNNMODE_SS: modes |= 2; break;
      case V3D_QPU_A_SETNNMODE_SU: modes |= 4; break;
      case V3D_QPU_A_SETNNMODE_US: modes |= 8; break;
      default: break;
      }
   }
   printf("QSTATS %s %016llx words=%u strategy=%u spills=%u fills=%u cached=%u compile_us=%llu "
          "v8dot=%u modes=%x ballot=%u mul24=%u\n", name, (unsigned long long)hsh, size / 8,
          pd->compile_strategy_idx, pd->tmu_spills, pd->tmu_fills, cached,
          (unsigned long long)(compiler_ns / 1000), dots, modes, ballots, mul24);
   fflush(stdout);
#endif
}

void
pectin_shader_log(struct mf_device *dev, const char *name, const uint64_t *code,
                  uint32_t size, const struct v3d_prog_data *pd, int stage, FILE *log)
{
   fprintf(log, "[%s] %u QPU instructions, %u threads, %u uniforms, spill %u bytes\n",
           name, size / 8, pd->threads, pd->uniforms.count, pd->spill_size);
   if (stage == MESA_SHADER_FRAGMENT) {
      const struct v3d_fs_prog_data *fpd = (const void *)pd;
      uint32_t thrsw = 0, first_thrsw = ~0u, first_tlbr = ~0u;
      for (uint32_t i = 0; i < size / 8; i++) {
         struct v3d_qpu_instr in;
         if (!v3d_qpu_instr_unpack(dev->devinfo, code[i], &in))
            continue;
         if (in.sig.thrsw) { thrsw++; if (first_thrsw == ~0u) first_thrsw = i; }
         if ((in.sig.ldtlb || in.sig.ldtlbu) && first_tlbr == ~0u)
            first_tlbr = i;
      }
      fprintf(log, "[%s] fs: lock_scoreboard_on_first_thrsw %d, %u thrsw (first at %d), first tlb read at %d\n",
              name, fpd->lock_scoreboard_on_first_thrsw, thrsw, (int)first_thrsw, (int)first_tlbr);
   }
}

#endif

/* Accessors for NIR's tagged instruction structure, swizzles and use lists.
 * Use Mesa's generated opcode names rather than freezing enum indices. */
struct pectin_scalar {
   nir_def *def;
   uint32_t component;
};

_Static_assert(sizeof(struct pectin_scalar) == 16 && _Alignof(struct pectin_scalar) == 8 &&
               offsetof(struct pectin_scalar, def) == 0 && offsetof(struct pectin_scalar, component) == 8,
               "pectin_scalar");

struct pectin_scalar
pectin_half_component(nir_alu_instr *alu, uint32_t component)
{
   return (struct pectin_scalar){ alu->src[0].src.ssa, alu->src[0].swizzle[component] };
}

struct pectin_scalar
pectin_half_source(struct pectin_scalar value, uint32_t index)
{
   nir_scalar src = nir_scalar_chase_alu_src(nir_get_scalar(value.def, value.component), index);
   return (struct pectin_scalar){ src.def, src.comp };
}

const char *
pectin_half_info(struct pectin_scalar value, bool *constant, uint32_t *inputs, uint32_t *bits)
{
   nir_scalar s = nir_get_scalar(value.def, value.component);
   if (nir_scalar_is_const(s)) {
      float f = nir_scalar_as_float(s);
      *constant = f != f || _mesa_half_to_float(_mesa_float_to_half(f)) == f;
      return NULL;
   }
   if (!nir_scalar_is_alu(s))
      return NULL;
   nir_alu_instr *alu = nir_scalar_as_alu(s);
   *inputs = nir_op_infos[alu->op].num_inputs;
   *bits = *inputs ? alu->src[0].src.ssa->bit_size : 0;
   return nir_op_infos[alu->op].name;
}

/* Resume nir_foreach_use after the previous source. Multiple sources of the
 * same instruction can use this definition. The pass keeps the list intact. */
nir_alu_instr *
pectin_half_next_use(nir_alu_instr *alu, nir_src **previous, const char **name)
{
   struct list_head *uses = &alu->def.uses;
   struct list_head *start = *previous ? (*previous)->use_link.next : uses->next;
   list_for_each_entry_from(nir_src, src, start, uses, use_link) {
      if (nir_src_is_if(src))
         continue;
      nir_instr *instruction = nir_src_use_instr(src);
      if (instruction->type != nir_instr_type_alu)
         continue;
      nir_alu_instr *user = nir_instr_as_alu(instruction);
      *previous = src;
      *name = nir_op_infos[user->op].name;
      return user;
   }
   return NULL;
}

#if 0 /* The Rust width policy supplies decisions for the native callback. */
extern bool pectin_half_convert(nir_alu_instr *alu, const char *name, uint32_t components, bool compared);
extern uint32_t pectin_half_width(const char *name);

static bool
mark_exact(nir_builder *b, nir_instr *instruction, void *compared)
{
   if (instruction->type != nir_instr_type_alu)
      return false;
   nir_alu_instr *alu = nir_instr_as_alu(instruction);
   const nir_op_info *info = &nir_op_infos[alu->op];
   if (!info->num_inputs || nir_alu_instr_is_exact(alu) || alu->src[0].src.ssa->bit_size != 32 ||
       !pectin_half_convert(alu, info->name, alu->def.num_components, compared != NULL))
      return false;
   alu->fp_math_ctrl |= nir_op_valid_fp_math_ctrl(alu->op, nir_fp_exact);
   return true;
}

static unsigned
half_alu_width(const nir_instr *instr, void *data)
{
   if (instr->type != nir_instr_type_alu)
      return 0;
   const nir_alu_instr *alu = nir_instr_as_alu(instr);
   const nir_op_info *info = &nir_op_infos[alu->op];
   if (nir_alu_type_get_base_type(info->output_type) == nir_type_float && alu->def.bit_size == 16)
      return pectin_half_width(info->name);
   for (unsigned i = 0; i < info->num_inputs; i++)
      if (nir_alu_type_get_base_type(info->input_types[i]) == nir_type_float && alu->src[i].src.ssa->bit_size == 16)
         return pectin_half_width(info->name);
   return 0;
}

#endif

nir_alu_instr *
pectin_half_conversion(nir_instr *instr, const char **name, uint32_t *components, uint32_t *bits, bool *exact)
{
   if (instr->type != nir_instr_type_alu)
      return NULL;
   nir_alu_instr *alu = nir_instr_as_alu(instr);
   const nir_op_info *info = &nir_op_infos[alu->op];
   *name = info->name;
   *components = alu->def.num_components;
   *bits = info->num_inputs ? alu->src[0].src.ssa->bit_size : 0;
   *exact = nir_alu_instr_is_exact(alu);
   return alu;
}

void
pectin_half_set_exact(nir_alu_instr *alu)
{
   alu->fp_math_ctrl |= nir_op_valid_fp_math_ctrl(alu->op, nir_fp_exact);
}

/* Rust selects one target width per opcode. nir_lower_bit_size requires
 * a callback and may rewrite operands before reaching later instructions.
 * Read current Mesa widths only when it asks about each instruction. */
struct pectin_alu_widths {
   uint8_t source, target[nir_num_opcodes];
};

_Static_assert(nir_num_opcodes == 452 && sizeof(struct pectin_alu_widths) == 453 &&
               _Alignof(struct pectin_alu_widths) == 1 && offsetof(struct pectin_alu_widths, source) == 0 &&
               offsetof(struct pectin_alu_widths, target) == 1, "Mesa floating point width table");

void
pectin_nir_op_names(const char *(*names)[nir_num_opcodes])
{
   for (unsigned op = 0; op < nir_num_opcodes; ++op)
      (*names)[op] = nir_op_infos[op].name;
}

static unsigned
pectin_alu_width(const nir_instr *instr, void *data)
{
   if (instr->type != nir_instr_type_alu)
      return 0;
   const struct pectin_alu_widths *widths = data;
   const nir_alu_instr *alu = nir_instr_as_alu(instr);
   const nir_op_info *info = &nir_op_infos[alu->op];
   bool match = nir_alu_type_get_base_type(info->output_type) == nir_type_float &&
                alu->def.bit_size == widths->source;
   for (unsigned i = 0; i < info->num_inputs; i++)
      match |= nir_alu_type_get_base_type(info->input_types[i]) == nir_type_float &&
               alu->src[i].src.ssa->bit_size == widths->source;
   return match ? widths->target[alu->op] : 0;
}

static unsigned
type_size_vec4(const struct glsl_type *type, bool bindless)
{
   return glsl_count_attribute_slots(type, false);
}

/* [[sample_mask]] of a fragment stage for single-sampled passes: Metal keeps the fragment when
 * bit 0 (its one sample) is set; V3D ANDs the whole value into the coverage mask (SETMSF), so
 * bit 0 becomes all bits */
static bool
lower_single_sample_mask(nir_builder *b, nir_intrinsic_instr *in, void *data)
{
   (void)data;
   if (in->intrinsic != nir_intrinsic_store_output ||
       nir_intrinsic_io_semantics(in).location != FRAG_RESULT_SAMPLE_MASK)
      return false;
   b->cursor = nir_before_instr(&in->instr);
   nir_def *v = in->src[0].ssa;
   nir_src_rewrite(&in->src[0], nir_bcsel(b, nir_ine_imm(b, nir_iand_imm(b, v, 1), 0), nir_imm_int(b, ~0),
                                          nir_imm_int(b, 0)));
   return true;
}

static bool
lower_sample_count(nir_builder *b, nir_intrinsic_instr *in, void *data)
{
   if (in->intrinsic != nir_intrinsic_load_rasterization_samples_amd)
      return false;
   b->cursor = nir_before_instr(&in->instr);
   nir_def_replace(&in->def, nir_imm_int(b, *(const bool *)data ? V3D_MAX_SAMPLES : 1));
   return true;
}

/* alphaToOneEnabled: colour output 0's alpha is written as 1, at any sample count, the other
 * outputs' alpha as the shader computes it (measured on Apple GPUs). The V3D compiler's
 * sample_alpha_to_one would set every target's. */
static bool
lower_alpha_to_one(nir_builder *b, nir_intrinsic_instr *in, void *data)
{
   (void)data;
   if (in->intrinsic != nir_intrinsic_store_output ||
       nir_intrinsic_io_semantics(in).location != FRAG_RESULT_DATA0)
      return false;
   nir_def *v = in->src[0].ssa;
   const unsigned first = nir_intrinsic_component(in);
   if (first > 3 || first + v->num_components <= 3 || !(nir_intrinsic_write_mask(in) & (1u << (3 - first))))
      return false;
   b->cursor = nir_before_instr(&in->instr);
   nir_def *c[4];
   for (unsigned i = 0; i < v->num_components; i++)
      c[i] = first + i == 3 ? nir_imm_floatN_t(b, 1.0, v->bit_size) : nir_channel(b, v, i);
   nir_src_rewrite(&in->src[0], nir_vec(b, c, v->num_components));
   return true;
}

/* RGB10A2_UINT is 16 bits wide in the tile buffer; the store would cut off the higher bits. */
static bool
clamp_rgb10a2_uint(nir_builder *b, nir_intrinsic_instr *in, void *data)
{
   const int rt = nir_intrinsic_has_io_semantics(in) ? (int)nir_intrinsic_io_semantics(in).location - FRAG_RESULT_DATA0 : -1;
   if (in->intrinsic != nir_intrinsic_store_output || rt < 0 || rt > 7 || !(*(const uint8_t *)data & (1u << rt)))
      return false;
   nir_def *v = in->src[0].ssa, *c[4];
   b->cursor = nir_before_instr(&in->instr);
   for (unsigned i = 0; i < v->num_components; i++)
      c[i] = nir_umin_imm(b, nir_channel(b, v, i), nir_intrinsic_component(in) + i < 3 ? 1023 : 3);
   nir_src_rewrite(&in->src[0], nir_vec(b, c, v->num_components));
   return true;
}

/* the hardware delivers 16-bit group numbers that start at 0 in every slice (cs_run_sliced); Metal allows
 * 32 bits. The slice's start comes as a uniform, so the hardware's own offset (CSD_CFG0..2) stays 0. */
static bool
add_group_base(nir_builder *b, nir_intrinsic_instr *in, void *data)
{
   if (in->intrinsic != nir_intrinsic_load_workgroup_id)
      return false;
   b->cursor = nir_after_instr(&in->instr);
   nir_def *sum = nir_iadd(b, &in->def, nir_load_base_workgroup_id(b, in->def.bit_size));
   nir_def_rewrite_uses_after(&in->def, sum);
   return true;
}

/* One NIR_PASS per entry point. The Rust pipeline orders these calls. */
#define PASS(name, ...) \
   void pectin_nir_##name(nir_shader *s) { NIR_PASS(_, s, __VA_ARGS__); }

PASS(initializers, nir_lower_variable_initializers, nir_var_shader_out)
PASS(temporaries, nir_lower_io_vars_to_temporaries, nir_shader_get_entrypoint(s), nir_var_shader_out)
PASS(locals, nir_lower_global_vars_to_local)
PASS(split_copies, nir_split_var_copies)
PASS(lower_copies, nir_lower_var_copies)
PASS(ssa, nir_lower_vars_to_ssa)
PASS(system, nir_lower_system_values)
PASS(elements, nir_lower_io_array_vars_to_elements_no_indirects, false)
PASS(remove_dead, nir_remove_dead_variables, nir_var_shader_out, NULL)
PASS(lower_io, nir_lower_io, nir_var_shader_in | nir_var_shader_out, type_size_vec4, 0)
PASS(scalar, nir_lower_alu_to_scalar, NULL, NULL)
#if 0 /* Rust drives both conversion passes and selects widths. */
PASS(half, nir_shader_instructions_pass, mark_exact, nir_metadata_all, NULL)
PASS(widen, nir_lower_bit_size, half_alu_width, NULL)
PASS(compared, nir_shader_instructions_pass, mark_exact, nir_metadata_all, s)
#else
/* The Rust caller provides stationary opaque storage for one complete
 * iteration. The final advance closes the pass, even on an empty shader. */
_Static_assert(sizeof(struct pectin_nir_cursor) == 144 && _Alignof(struct pectin_nir_cursor) == 8,
               "Rust half conversion cursor storage");

void
pectin_nir_half_begin(nir_shader *s, struct pectin_nir_cursor *pass)
{
   pectin_nir_start(pass, s, false, nir_metadata_all,
                    "after nir_shader_instructions_pass in " __FILE__ ":" NIR_STRINGIZE(__LINE__));
}

nir_instr *
pectin_nir_half_next(struct pectin_nir_cursor *pass, bool changed)
{
   nir_instr *instr = pectin_nir_next(pass, changed);
   if (!instr)
      pectin_nir_finish(pass);
   return instr;
}

void
pectin_nir_widen(nir_shader *s, const struct pectin_alu_widths *widths)
{
   NIR_PASS(_, s, nir_lower_bit_size, pectin_alu_width, (void *)widths);
}
#endif
PASS(sample_mask, nir_shader_intrinsics_pass, lower_single_sample_mask, nir_metadata_control_flow, NULL)
PASS(alpha, nir_shader_intrinsics_pass, lower_alpha_to_one, nir_metadata_control_flow, NULL)
PASS(group_base, nir_shader_intrinsics_pass, add_group_base, nir_metadata_control_flow, NULL)
PASS(shared_types, nir_lower_vars_to_explicit_types, nir_var_mem_shared, glsl_get_natural_size_align_bytes)
PASS(shared_io, nir_lower_explicit_io, nir_var_mem_shared, nir_address_format_32bit_offset)
#undef PASS

void pectin_nir_separate(nir_shader *s) { s->info.separate_shader = true; }
void pectin_nir_gather(nir_shader *s) { nir_shader_gather_info(s, nir_shader_get_entrypoint(s)); }

void
pectin_nir_locations(nir_shader *s)
{
   nir_assign_io_var_locations(s, nir_var_shader_in);
   nir_assign_io_var_locations(s, nir_var_shader_out);
}

void
pectin_nir_varyings(nir_shader *s)
{
   const struct nir_lower_sysvals_to_varyings_options opts = { .frag_coord = true, .point_coord = true };
   NIR_PASS(_, s, nir_lower_sysvals_to_varyings, &opts);
}

void
pectin_nir_samples(nir_shader *s, bool msaa)
{
   NIR_PASS(_, s, nir_shader_intrinsics_pass, lower_sample_count, nir_metadata_control_flow, &msaa);
}

void
pectin_nir_clamp(nir_shader *s, uint8_t mask)
{
   NIR_PASS(_, s, nir_shader_intrinsics_pass, clamp_rgb10a2_uint, nir_metadata_control_flow, &mask);
}

bool pectin_nir_explicit(nir_shader *s) { return s->info.shared_memory_explicit_layout; }

uint32_t
pectin_nir_shared(nir_shader *s, bool *variable, uint32_t sizes[3])
{
   *variable = s->info.workgroup_size_variable;
   for (unsigned i = 0; i < 3; i++)
      sizes[i] = s->info.workgroup_size[i];
   return s->info.shared_size;
}

void
pectin_nir_zero_shared(nir_shader *s, uint32_t size)
{
   s->info.shared_size = size;
   NIR_PASS(_, s, nir_zero_initialize_shared_memory, size, 16u);
}

void
pectin_nir_compute_values(nir_shader *s)
{
   const struct nir_lower_compute_system_values_options opts = { .has_base_workgroup_id = false };
   NIR_PASS(_, s, nir_lower_compute_system_values, &opts);
}

struct pectin_input {
   int32_t location;
   uint32_t driver, fraction, length, elements;
   bool compact;
};
_Static_assert(sizeof(struct pectin_input) == 24 && _Alignof(struct pectin_input) == 4 &&
               offsetof(struct pectin_input, location) == 0 && offsetof(struct pectin_input, driver) == 4 &&
               offsetof(struct pectin_input, fraction) == 8 && offsetof(struct pectin_input, length) == 12 &&
               offsetof(struct pectin_input, elements) == 16 && offsetof(struct pectin_input, compact) == 20,
               "pectin_input");

#if 0 /* Rust owns the fallible input list and its iteration. */
bool
pectin_nir_inputs(nir_shader *s, void *ctx, bool (*add)(void *, const struct pectin_input *))
{
   nir_foreach_shader_in_variable(var, s) {
      const struct pectin_input input = {
         var->data.location, var->data.driver_location, var->data.location_frac,
         glsl_count_vec4_slots(var->type, false, false),
         glsl_type_is_struct(glsl_without_array(var->type)) ? 4 : glsl_get_vector_elements(var->type),
         var->data.compact,
      };
      if (!add(ctx, &input))
         return false;
   }
   return true;
}
#endif

/* Same list order and mode filter as nir_foreach_shader_in_variable.
 * The shader retains its variables throughout this read-only walk. */
nir_variable *
pectin_nir_next_input(nir_shader *s, nir_variable *previous, struct pectin_input *input)
{
   nir_variable *var = previous ? exec_node_data_next(nir_variable, previous, node)
                                : exec_node_data_head(nir_variable, &s->variables, node);
   for (; var; var = exec_node_data_next(nir_variable, var, node)) {
      if (!_nir_shader_variable_has_mode(var, nir_var_shader_in))
         continue;
      *input = (struct pectin_input){
         var->data.location, var->data.driver_location, var->data.location_frac,
         glsl_count_vec4_slots(var->type, false, false),
         glsl_type_is_struct(glsl_without_array(var->type)) ? 4 : glsl_get_vector_elements(var->type),
         var->data.compact,
      };
      return var;
   }
   return NULL;
}

uint64_t
pectin_nir_outputs_used(nir_shader *s, nir_variable **layer)
{
   uint64_t used = 0;
   nir_foreach_shader_out_variable(v, s) {
      if (v->data.location == VARYING_SLOT_LAYER)
         *layer = v;
      else if (v->data.location >= 0 && v->data.location < 64)
         used |= 1ull << v->data.location;
   }
   return used;
}

void
pectin_nir_move_layer(nir_variable *layer, unsigned slot)
{
   layer->data.location = slot;
   layer->data.interpolation = INTERP_MODE_FLAT;
}

/* nir_builder is returned by value and its instruction emitters are
 * generated static inlines. The stage and provoking vertex are selected by
 * the Rust layer pass. */
nir_shader *
pectin_nir_geometry(nir_shader *vs, unsigned layer_slot, unsigned nv,
                    unsigned input, unsigned output, bool alternate)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_GEOMETRY, &pectin_v3d71_options, "mf layer gs");
   nir_shader *gs = b.shader;
   gs->info.gs.input_primitive = input;
   gs->info.gs.output_primitive = output;
   gs->info.gs.vertices_in = nv;
   gs->info.gs.vertices_out = nv;
   gs->info.gs.invocations = 1;
   gs->info.gs.active_stream_mask = 0x1;
   nir_variable *in[VARYING_SLOT_MAX], *out[VARYING_SLOT_MAX], *in_layer = NULL;
   unsigned n = 0;
   nir_foreach_shader_out_variable(v, vs) {
      if (n >= VARYING_SLOT_MAX)
         break;
      nir_variable *iv = nir_variable_create(gs, nir_var_shader_in, glsl_array_type(v->type, nv, 0), v->name);
      iv->data.location = v->data.location;
      iv->data.location_frac = v->data.location_frac;
      iv->data.interpolation = v->data.interpolation;
      if (v->data.location == (int)layer_slot) {
         in_layer = iv;
         continue;
      }
      nir_variable *ov = nir_variable_create(gs, nir_var_shader_out, v->type, v->name);
      ov->data.location = v->data.location;
      ov->data.location_frac = v->data.location_frac;
      ov->data.interpolation = v->data.interpolation;
      in[n] = iv;
      out[n++] = ov;
   }
   nir_variable *ol = nir_variable_create(gs, nir_var_shader_out, glsl_uint_type(), "layer");
   ol->data.location = VARYING_SLOT_LAYER;
   ol->data.interpolation = INTERP_MODE_FLAT;
   nir_def *layer = in_layer ? nir_load_deref(&b, nir_build_deref_array_imm(&b, nir_build_deref_var(&b, in_layer), 0))
                             : nir_imm_int(&b, 0);
   if (layer->bit_size != 32)
      layer = nir_u2u32(&b, layer);
   if (in_layer && alternate) {
      /* an odd triangle of a strip comes in as (i + 1, i, i + 2): vertex i is input 1 (the
       * primitive ID counts the strip's triangles, from 0 for each instance) */
      nir_def *l1 = nir_load_deref(&b, nir_build_deref_array_imm(&b, nir_build_deref_var(&b, in_layer), 1));
      if (l1->bit_size != 32)
         l1 = nir_u2u32(&b, l1);
      nir_def *odd = nir_i2b(&b, nir_iand_imm(&b, nir_load_primitive_id(&b), 1));
      layer = nir_bcsel(&b, odd, l1, layer);
   }
   for (unsigned vi = 0; vi < nv; vi++) {
      for (unsigned i = 0; i < n; i++)
         nir_copy_deref(&b, nir_build_deref_var(&b, out[i]),
                        nir_build_deref_array_imm(&b, nir_build_deref_var(&b, in[i]), vi));
      nir_store_var(&b, ol, layer, 0x1);
      nir_emit_vertex(&b, 0);
   }
   nir_end_primitive(&b, 0);
   return gs;
}

#if 0 /* Rust now formats the slots, instruction words and uniforms. */
void
pectin_v3d_dump_input(uint32_t index, uint32_t slot)
{
   fprintf(stderr, "fs input %u: slot 0x%x\n", index, slot);
}

void
pectin_v3d_disasm(struct mf_device *dev, const struct mf_shader *sh, FILE *out)
{
   const uint64_t *code = (const uint64_t *)((const uint8_t *)sh->bo->map + sh->code_offset);
   for (uint32_t i = 0; i < sh->qpu_count; i++) {
      const char *d = v3d_qpu_disasm(dev->devinfo, code[i]);
      fprintf(out, "  %3u: %016llx  %s\n", i, (unsigned long long)code[i], d ? d : "<invalid>");
      ralloc_free((void *)d);
   }
   const struct v3d_uniform_list *u = &sh->prog_data->uniforms;
   fprintf(out, "  uniforms (%u):", u->count);
   for (uint32_t i = 0; i < u->count; i++)
      fprintf(out, " [%u]=%u:0x%x", i, (unsigned)u->contents[i], u->data[i]);
   fprintf(out, "\n");
}
#endif
