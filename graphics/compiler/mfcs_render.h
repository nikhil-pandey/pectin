/* Private render pipeline and draw state shared with graphics-compiler. */
#ifndef PECTIN_MFCS_RENDER_H
#define PECTIN_MFCS_RENDER_H

#include "mfcs.h"
#include "mfv3d.h"

/* A variant is compiled once, by whichever thread gets to it first: a
 * background compile thread (variants predicted at pipeline creation) or a
 * draw that needs it. Others wait for it (mfrp_pipeline.cond). */
enum rp_variant_state {
   RP_V_QUEUED,      /* waiting for a compile thread; a draw may take it over */
   RP_V_COMPILING,
   RP_V_DONE,        /* ok says whether it compiled */
};

enum rp_xlate {
   RP_X_DONE = 0,     /* translated (every pipeline made without defer_translation) */
   RP_X_PENDING,      /* not translated, not queued (made, or its queued job was cancelled) */
   RP_X_QUEUED,       /* waiting for a compile thread; mfrp_draw may take it over */
   RP_X_RUNNING,
   RP_X_FAILED,       /* xlate_err says why */
};

/* Once published, update under the pipeline lock. Close drops the
 * application claim before removal from the shared pipeline list.
 * Release drops the corresponding reference after unlocking that list. */
struct pectin_pipeline_refs {
   uint32_t total, creators;
   bool destroyed;
};
/* The render comparison fixture also exercises individual transitions. */
enum { RP_REF_CREATE = 0, RP_REF_SHARE = 1, RP_REF_QUEUE = 2, RP_REF_CLOSE = 3, RP_REF_RELEASE = 4 };
struct pectin_pipeline_refs pectin_pipeline_refs(struct pectin_pipeline_refs refs, uint8_t event);
_Static_assert(sizeof(struct pectin_pipeline_refs) == 12 && _Alignof(struct pectin_pipeline_refs) == 4 &&
               offsetof(struct pectin_pipeline_refs, total) == 0 && offsetof(struct pectin_pipeline_refs, creators) == 4 &&
               offsetof(struct pectin_pipeline_refs, destroyed) == 8, "pipeline references");

struct rp_job {
   struct rp_job *next;
   struct mfrp_pipeline *p;
   struct rp_variant *v;
};

struct pectin_compile_queue {
   struct rp_job *head, *tail;
};

enum { RP_PREDICT_START = 1, RP_PREDICT_FREE = 2 };

struct pectin_compile_options {
   uint8_t layer, points;
   bool stencil;
   uint32_t targets, first, outputs;
};
_Static_assert(sizeof(struct pectin_compile_options) == 16 && _Alignof(struct pectin_compile_options) == 4 &&
               offsetof(struct pectin_compile_options, layer) == 0 && offsetof(struct pectin_compile_options, points) == 1 &&
               offsetof(struct pectin_compile_options, stencil) == 2 && offsetof(struct pectin_compile_options, targets) == 4 &&
               offsetof(struct pectin_compile_options, first) == 8 && offsetof(struct pectin_compile_options, outputs) == 12, "variant options");
enum {
   RP_CLONE_FS = 0, RP_PACK_XR = 1, RP_XR_PACKED = 2, RP_CLEAN_XR = 3,
   RP_LOWER_FS = 4, RP_VALIDATE_FS = 5, RP_LOWER_STENCIL = 6, RP_FLIP_POINTS = 7,
   RP_CLONE_VS = 8, RP_LOWER_POINT_SIZE = 9, RP_LOWER_VS = 10, RP_PREPARE_VS = 11,
   RP_FREE_FS = 12, RP_FREE_VS = 13, RP_COMPILE_LAYER_FS = 14, RP_COMPILE_LAYER_VS = 15,
   RP_START_CS = 16, RP_COMPILE_FS = 17, RP_JOIN_CS = 18, RP_RUN_CS = 19,
   RP_VS_STARTED = 20, RP_JOIN_VS = 21, RP_STOP_VS_TIMER = 22,
};
struct pectin_compile_stats {
   uint64_t start, fragment, coordinate, parallel;
   uint32_t vs, gs, fs, spill, units;
};
_Static_assert(sizeof(struct pectin_compile_stats) == 56 && _Alignof(struct pectin_compile_stats) == 8 &&
               offsetof(struct pectin_compile_stats, start) == 0 && offsetof(struct pectin_compile_stats, fragment) == 8 &&
               offsetof(struct pectin_compile_stats, coordinate) == 16 && offsetof(struct pectin_compile_stats, parallel) == 24 &&
               offsetof(struct pectin_compile_stats, vs) == 32 && offsetof(struct pectin_compile_stats, gs) == 36 &&
               offsetof(struct pectin_compile_stats, fs) == 40 && offsetof(struct pectin_compile_stats, spill) == 44 &&
               offsetof(struct pectin_compile_stats, units) == 48, "variant statistics");

/* After joining both workers, consume each remaining compiler resource once. */
enum {
   RP_VS_INPUTS_MATCH = 0, RP_VS_DROP_VERTEX = 1, RP_VS_REPORT_MISMATCH = 2, RP_VS_DROP_COORDINATE = 3,
   RP_VS_FREE_SOURCE = 4, RP_VS_DROP_PIPELINE = 5, RP_VS_FIND_LENDER = 6, RP_VS_START_TIMER = 7,
   RP_VS_BORROW = 8, RP_VS_FINISH = 9, RP_VS_COMPILE = 10,
};
enum { RP_VS_FAILED = 0, RP_VS_BORROWED = 1, RP_VS_PARALLEL = 2, RP_VS_SERIAL = 3 };
uint8_t pectin_finish_vertex(bool started, bool vertex, bool fragment, bool coordinate,
                             void *context, bool (*perform)(void *, uint8_t));

enum { RP_V_MISSING = 3 };
enum { RP_POLL, RP_DRAW, RP_PREDICT, RP_WORKER, RP_CANCEL, RP_ENQUEUE };
enum { RP_READY, RP_FAILED, RP_WAIT, RP_RUN, RP_QUEUE, RP_IGNORE, RP_RESET, RP_RELEASE, RP_FORGET, RP_CREATE };

_Static_assert(RP_POLL == 0 && RP_DRAW == 1 && RP_PREDICT == 2 && RP_WORKER == 3 &&
               RP_CANCEL == 4 && RP_ENQUEUE == 5, "schedule requests");
_Static_assert(RP_READY == 0 && RP_FAILED == 1 && RP_WAIT == 2 && RP_RUN == 3 && RP_QUEUE == 4 &&
               RP_IGNORE == 5 && RP_RESET == 6 && RP_RELEASE == 7 && RP_FORGET == 8 && RP_CREATE == 9,
               "schedule actions");
_Static_assert(sizeof(struct rp_job) == 24 && _Alignof(struct rp_job) == 8 &&
               offsetof(struct rp_job, next) == 0 && offsetof(struct rp_job, p) == 8 &&
               offsetof(struct rp_job, v) == 16, "rp_job");
_Static_assert(sizeof(struct pectin_compile_queue) == 16 && _Alignof(struct pectin_compile_queue) == 8 &&
               offsetof(struct pectin_compile_queue, head) == 0 && offsetof(struct pectin_compile_queue, tail) == 8,
               "pectin_compile_queue");
_Static_assert(RP_X_DONE == 0 && RP_X_PENDING == 1 && RP_X_QUEUED == 2 && RP_X_RUNNING == 3 && RP_X_FAILED == 4,
               "translation states");
_Static_assert(RP_V_QUEUED == 0 && RP_V_COMPILING == 1 && RP_V_DONE == 2 && RP_V_MISSING == 3, "variant states");

/* The render comparison checks scheduling decisions separately. */
uint8_t pectin_translation_action(uint8_t state, uint8_t request, bool destroyed);
uint8_t pectin_variant_action(uint8_t state, uint8_t request, bool ok, bool destroyed);
/* Under the queue or pipeline lock, respectively. The variant cursor
 * returns RP_V_MISSING at the end. The status output is optional. */
uint32_t pectin_compile_pending(const struct pectin_compile_queue *);
uint32_t pectin_pipeline_status(uint8_t state, const void *cursor, uint8_t (*next)(const void **), int *translated);
bool pectin_render_writes_memory(bool vertex_read_only, bool fragment_read_only);
bool pectin_render_can_join(bool fixed, bool vertex_read_only, bool fragment_read_only,
                            uint32_t vertex, uint32_t fragment);
uint32_t pectin_compile_threads(int setting, uint32_t configured, int (*active)(void));

/* Each callback completes synchronously and keeps its context private to the
 * calling thread. The caller retains the pipeline across waits and compiles.
 * Advance handles RP_WAIT or RP_RUN, returning the new state under the lock. */
bool pectin_ensure_translated(uint8_t state, void *context, uint8_t (*advance)(void *, uint8_t));

enum {
   RP_TRANSLATE = 0, RP_DISCARD_TEMPLATES = 1, RP_FIND_FIELDS = 2,
   RP_PUBLISH_FAILURE = 3, RP_PUBLISH_SUCCESS = 4, RP_PREDICT_KEY = 5, RP_COMPILE_PREDICTION = 6,
};
void pectin_run_translation(bool configured, void *context, bool (*perform)(void *, uint8_t));

/* Enter with the pipeline locked and leave it unlocked. The return value
 * reports whether a draw acquired a successfully compiled variant. */
enum {
   RP_CREATE_VARIANT = 0, RP_TAKE_VARIANT = 1, RP_RELEASE_VARIANT = 2,
   RP_BEGIN_WAIT = 3, RP_WAIT_VARIANT = 4, RP_END_WAIT = 5, RP_UNLOCK_PIPELINE = 6,
   RP_COMPILE_VARIANT = 7, RP_RELOCK_PIPELINE = 8, RP_CHECK_VARIANT = 9, RP_VARIANT_OOM = 10,
};
bool pectin_schedule_variant(uint8_t state, uint8_t request, bool destroyed, void *context,
                             bool (*perform)(void *, uint8_t));

enum { RP_QUEUE_TRANSLATION = 0, RP_STILL_MISSING = 1, RP_QUEUE_VARIANT = 2, RP_NO_WORKERS = 3 };
struct rp_key;
struct pectin_lifetime_ops;
struct pectin_pipeline_jobs;
/* The render comparison supplies synthetic queue callbacks. */
int pectin_draw_ready(uint8_t translation, void *context, uint8_t (*lookup)(void *),
                      bool (*perform)(void *, uint8_t));
uint32_t pectin_cancel_background(const struct pectin_lifetime_ops *ops);
void pectin_pipeline_release(const struct pectin_lifetime_ops *ops, struct mfrp_pipeline *pipeline,
                             bool shared);

/* Standalone queue checks in the render comparison archive. */
#ifdef PECTIN_COMPILER_COMPARISON
void pectin_compile_push(struct pectin_compile_queue *, struct rp_job *);
struct rp_job *pectin_compile_pop(struct pectin_compile_queue *);
struct rp_job *pectin_compile_drain(struct pectin_compile_queue *);
#endif

/* What is known of a value that a fragment function reads from a buffer. */
enum rp_value { RP_ANY, RP_ZERO, RP_ONE_FLOAT, RP_ONE_INT };
#define RP_MAX_FIELDS 128
struct rp_field {
   uint16_t offset;
   uint8_t buffer, bytes;
};

struct rp_wanted {
   uint8_t values[RP_MAX_FIELDS / 4];
   uint32_t draws;
};

_Static_assert(MFCS_MAX_BUFFERS == 31 && RP_MAX_FIELDS == 128, "fragment field limits");
_Static_assert(sizeof(struct rp_field) == 4 && _Alignof(struct rp_field) == 2 &&
               offsetof(struct rp_field, offset) == 0 && offsetof(struct rp_field, buffer) == 2 &&
               offsetof(struct rp_field, bytes) == 3, "rp_field");
_Static_assert(sizeof(struct rp_wanted) == 36 && _Alignof(struct rp_wanted) == 4 &&
               offsetof(struct rp_wanted, values) == 0 && offsetof(struct rp_wanted, draws) == 32, "rp_wanted");

/* Pass complete, initialized arrays. Only the translator records fields. Hold the pipeline lock for want. */
#ifdef PECTIN_COMPILER_COMPARISON
void pectin_render_record(struct rp_field fields[RP_MAX_FIELDS], uint32_t *count, uint64_t buffer,
                          uint64_t base, uint32_t bytes, uint8_t components);
uint8_t pectin_render_known(const struct rp_field fields[RP_MAX_FIELDS], uint32_t count,
                            const uint8_t key[RP_MAX_FIELDS / 4], uint64_t buffer, uint64_t offset, uint32_t bytes);
/* Comparison probes for the packing and demand policies. */
bool pectin_render_pack(const struct rp_field fields[RP_MAX_FIELDS], uint32_t count,
                        const uint32_t words[RP_MAX_FIELDS], uint8_t key[RP_MAX_FIELDS / 4]);
bool pectin_render_want(struct rp_wanted wanted[8], uint32_t *versions, const uint8_t key[RP_MAX_FIELDS / 4]);
#endif

/* Constant UBO addresses extracted from the current Mesa instruction. */
struct pectin_fragment_load {
   uint64_t buffer, offset;
   uint8_t bits, components;
};
_Static_assert(sizeof(struct pectin_fragment_load) == 24 && _Alignof(struct pectin_fragment_load) == 8 &&
               offsetof(struct pectin_fragment_load, buffer) == 0 && offsetof(struct pectin_fragment_load, offset) == 8 &&
               offsetof(struct pectin_fragment_load, bits) == 16 && offsetof(struct pectin_fragment_load, components) == 17,
               "fragment load");
_Static_assert(MFRP_MAX_CONFIG == 64 && RP_ANY == 0 && RP_ZERO == 1 && RP_ONE_FLOAT == 2 && RP_ONE_INT == 3,
               "fragment specialization");

#ifdef PECTIN_COMPILER_COMPARISON
/* Supply separate output storage for 16 eight-byte constants or 16 value tags.
 * On false the instruction and the output stay untouched. */
bool pectin_fragment_config(struct pectin_fragment_load, const uint8_t config[MFRP_MAX_CONFIG],
                            uint8_t size, void *constants);
bool pectin_fragment_values(struct pectin_fragment_load, const struct rp_field fields[RP_MAX_FIELDS],
                            uint32_t count, const uint8_t key[RP_MAX_FIELDS / 4], uint8_t values[16]);
#endif

/* The caller owns the private shader and executes each step synchronously.
 * Read reports a cache hit, pack reports success and NIR passes report progress. */
enum {
   RP_FS_READ = 0, RP_FS_CLONE = 1, RP_FS_CONFIG = 2, RP_FS_VALUES = 3, RP_FS_CONSTANT_FOLDING = 4,
   RP_FS_DEAD_CF = 5, RP_FS_REMOVE_PHIS = 6, RP_FS_COPY_PROP = 7, RP_FS_DCE = 8, RP_FS_ALGEBRAIC = 9,
   RP_FS_CSE = 10, RP_FS_PACK = 11, RP_FS_STORE = 12, RP_FS_FINISH = 13,
};
#ifdef PECTIN_COMPILER_COMPARISON
bool pectin_fragment_fields(uint32_t instructions, uint32_t threshold, void *context, bool (*apply)(void *, uint8_t));
void pectin_fragment_shader(bool cacheable, uint8_t size, const uint8_t key[RP_MAX_FIELDS / 4],
                            void *context, bool (*apply)(void *, uint8_t));
#endif

/* Serialized stage sizes precede the two native mf_air_info records.
 * Payload size excludes this header and both records. */
struct pectin_template_header {
   uint32_t vs_size, fs_size, varying_count, reserved;
};
_Static_assert(sizeof(struct pectin_template_header) == 16 && _Alignof(struct pectin_template_header) == 4 &&
               offsetof(struct pectin_template_header, vs_size) == 0 &&
               offsetof(struct pectin_template_header, fs_size) == 4 &&
               offsetof(struct pectin_template_header, varying_count) == 8 &&
               offsetof(struct pectin_template_header, reserved) == 12, "template header");
enum {
   RP_TEMPLATE_COPY = 0, RP_TEMPLATE_CLONE = 1, RP_TEMPLATE_RESET = 2, RP_TEMPLATE_RELEASE = 3,
   RP_TEMPLATE_PACK_VS = 4, RP_TEMPLATE_PACK_FS = 5, RP_TEMPLATE_STORE = 6,
   RP_TEMPLATE_DISK_KEY = 7, RP_TEMPLATE_READ = 8, RP_TEMPLATE_HIT = 9,
   RP_TEMPLATE_LOCK = 10, RP_TEMPLATE_VERTEX = 11, RP_TEMPLATE_FRAGMENT = 12, RP_TEMPLATE_NULL_FRAGMENT = 13,
   RP_TEMPLATE_UNLOCK = 14, RP_TEMPLATE_STAGES_READY = 15, RP_TEMPLATE_VALIDATE = 16,
   RP_TEMPLATE_VALIDATE_VERTEX_ONLY = 17, RP_TEMPLATE_INSPECT = 18, RP_TEMPLATE_PACK_FAILED = 19,
};
bool pectin_restore_templates(struct pectin_template_header header, size_t payload, int vertex, int fragment,
                              void *context, bool (*apply)(void *, uint8_t));
bool pectin_finish_templates(bool hit, bool cacheable, void *context, bool (*apply)(void *, uint8_t));
bool pectin_template_header(size_t vertex, size_t fragment, uint32_t varyings, struct pectin_template_header *out);

#ifdef PECTIN_COMPILER_COMPARISON
/* Supply a disjoint AIR table and four or sixteen initialized bytes per
 * selected word or raw row. An empty mask leaves the output untouched. */
bool pectin_pack_constants(const uint64_t set[2], const void *values, bool raw, struct mf_air_constants *out);
#endif

/* The registry owns a read-only Rust allocation. Only the comparison
 * fixture requests and releases individual keys directly. */
struct pectin_pipeline_key {
   const uint8_t *b;
   size_t n, cap;
};
_Static_assert(sizeof(struct pectin_pipeline_key) == 24 && _Alignof(struct pectin_pipeline_key) == 8 &&
               offsetof(struct pectin_pipeline_key, n) == 8 && offsetof(struct pectin_pipeline_key, cap) == 16,
               "pipeline key allocation");
struct pectin_pipeline_key pectin_render_share_key(const struct mfrp_pipeline_desc *d, bool disk);
void pectin_release_key(struct pectin_pipeline_key key);

/* Compiler operations run synchronously. Queue lock protects the queue
 * and thread count through worker assignment. New workers acquire it
 * before touching the queue. Allocate returns a fresh zero-linked job or
 * null. Cancellation detaches the whole queue before locking any pipeline.
 * The registry lock protects next and key. Read other published fields
 * under the corresponding pipeline lock. */
struct pectin_pipeline_fields {
   struct mfrp_pipeline **next;
   struct pectin_pipeline_key *key;
   int *translation;
   struct rp_variant **variants;
   uint32_t *count;
   const char *name;
   char *error;
};
struct pectin_variant_fields {
   struct rp_variant **next;
   const struct rp_key *key;
   enum rp_variant_state *state;
   bool *ok;
   uint32_t *serial;
   char *error;
};
_Static_assert(sizeof(int) == 4 && _Alignof(int) == 4 &&
               sizeof(enum rp_variant_state) == 4 && _Alignof(enum rp_variant_state) == 4 &&
               RP_V_QUEUED == 0 && RP_V_COMPILING == 1 && RP_V_DONE == 2, "pipeline states");
_Static_assert(sizeof(struct pectin_pipeline_fields) == 56 && _Alignof(struct pectin_pipeline_fields) == 8 &&
               offsetof(struct pectin_pipeline_fields, next) == 0 && offsetof(struct pectin_pipeline_fields, key) == 8 &&
               offsetof(struct pectin_pipeline_fields, translation) == 16 &&
               offsetof(struct pectin_pipeline_fields, variants) == 24 &&
               offsetof(struct pectin_pipeline_fields, count) == 32 && offsetof(struct pectin_pipeline_fields, name) == 40 &&
               offsetof(struct pectin_pipeline_fields, error) == 48, "pipeline fields");
_Static_assert(sizeof(struct pectin_variant_fields) == 48 && _Alignof(struct pectin_variant_fields) == 8 &&
               offsetof(struct pectin_variant_fields, next) == 0 && offsetof(struct pectin_variant_fields, key) == 8 &&
               offsetof(struct pectin_variant_fields, state) == 16 && offsetof(struct pectin_variant_fields, ok) == 24 &&
               offsetof(struct pectin_variant_fields, serial) == 32 && offsetof(struct pectin_variant_fields, error) == 40,
               "variant fields");
struct pectin_pipeline_jobs {
   struct pectin_compile_queue *queue;
   uint32_t *threads;
   uint32_t (*lock)(void);
   void (*unlock)(bool signal);
   int32_t (*active)(void);
   bool (*start)(void);
   struct rp_job *(*allocate)(struct mfrp_pipeline *);
   struct rp_variant *(*allocate_variant)(const struct rp_key *, uint8_t);
   struct pectin_pipeline_fields (*pipeline)(struct mfrp_pipeline *);
   void (*log)(const char *, ...);
   void (*free)(struct rp_job *);
   struct pectin_variant_fields (*variant)(struct rp_variant *);
   void (*notify)(struct mfrp_pipeline *);
   struct pectin_pipeline_refs *(*lock_refs)(struct mfrp_pipeline *, uint8_t *translation);
   void (*unlock_refs)(struct mfrp_pipeline *);
};
_Static_assert(sizeof(struct pectin_pipeline_jobs) == 120 && _Alignof(struct pectin_pipeline_jobs) == 8 &&
               offsetof(struct pectin_pipeline_jobs, queue) == 0 && offsetof(struct pectin_pipeline_jobs, threads) == 8 &&
               offsetof(struct pectin_pipeline_jobs, lock) == 16 && offsetof(struct pectin_pipeline_jobs, unlock) == 24 &&
               offsetof(struct pectin_pipeline_jobs, active) == 32 &&
               offsetof(struct pectin_pipeline_jobs, start) == 40 && offsetof(struct pectin_pipeline_jobs, allocate) == 48 &&
               offsetof(struct pectin_pipeline_jobs, allocate_variant) == 56 &&
               offsetof(struct pectin_pipeline_jobs, pipeline) == 64 &&
               offsetof(struct pectin_pipeline_jobs, log) == 72 && offsetof(struct pectin_pipeline_jobs, free) == 80 &&
               offsetof(struct pectin_pipeline_jobs, variant) == 88 &&
               offsetof(struct pectin_pipeline_jobs, notify) == 96 &&
               offsetof(struct pectin_pipeline_jobs, lock_refs) == 104 &&
               offsetof(struct pectin_pipeline_jobs, unlock_refs) == 112, "pectin_pipeline_jobs");

/* The pipeline lock lends the reference counts exclusively through unlock.
 * The registry pins its list and immutable keys. Lock the device only after
 * removing a pipeline and dropping the last reference, or on creation failure.
 * drop_stages transfers the original key. Finish frees the pipeline and
 * unlocks the device after all deferred GPU work has drained. */
struct pectin_pending_ops;
struct pectin_retired_variant {
   struct rp_variant *next;
   struct mf_device *device;
   struct mf_render_pipeline *pipeline;
};
_Static_assert(sizeof(struct pectin_retired_variant) == 24 && _Alignof(struct pectin_retired_variant) == 8 &&
               offsetof(struct pectin_retired_variant, next) == 0 && offsetof(struct pectin_retired_variant, device) == 8 &&
               offsetof(struct pectin_retired_variant, pipeline) == 16, "retired variant");
struct pectin_lifetime_ops {
   const struct pectin_pipeline_jobs *jobs;
   const struct pectin_pending_ops *pending;
   struct mfrp_pipeline **(*lock_registry)(void);
   void (*unlock_registry)(void);
   struct rp_variant *(*lock_device)(struct mfrp_pipeline *);
   struct pectin_retired_variant (*retire)(struct rp_variant *);
   struct pectin_pipeline_key (*drop_stages)(struct mfrp_pipeline *);
   void (*finish)(struct mfrp_pipeline *);
   void (*free_variant)(void *);
};
_Static_assert(sizeof(struct pectin_lifetime_ops) == 72 && _Alignof(struct pectin_lifetime_ops) == 8 &&
               offsetof(struct pectin_lifetime_ops, jobs) == 0 && offsetof(struct pectin_lifetime_ops, pending) == 8 &&
               offsetof(struct pectin_lifetime_ops, lock_registry) == 16 &&
               offsetof(struct pectin_lifetime_ops, unlock_registry) == 24 &&
               offsetof(struct pectin_lifetime_ops, lock_device) == 32 &&
               offsetof(struct pectin_lifetime_ops, retire) == 40 &&
               offsetof(struct pectin_lifetime_ops, drop_stages) == 48 &&
               offsetof(struct pectin_lifetime_ops, finish) == 56 &&
               offsetof(struct pectin_lifetime_ops, free_variant) == 64, "pectin_lifetime_ops");

_Static_assert(MFRP_MAX_ATTRS == 16 && MFRP_MAX_RTS == 8, "pipeline key limits");
_Static_assert(sizeof(struct mfrp_vertex_attr) == 8 && _Alignof(struct mfrp_vertex_attr) == 4 &&
               offsetof(struct mfrp_vertex_attr, format) == 0 && offsetof(struct mfrp_vertex_attr, buffer) == 1 &&
               offsetof(struct mfrp_vertex_attr, offset) == 4, "mfrp_vertex_attr");
_Static_assert(sizeof(struct mfcs_constants) == 2064 && _Alignof(struct mfcs_constants) == 8 &&
               offsetof(struct mfcs_constants, set) == 0 && offsetof(struct mfcs_constants, bytes) == 16,
               "mfcs_constants");
_Static_assert(sizeof(struct mfrp_pipeline_desc) == 720 && _Alignof(struct mfrp_pipeline_desc) == 8 &&
               offsetof(struct mfrp_pipeline_desc, vs_bitcode) == 0 &&
               offsetof(struct mfrp_pipeline_desc, vs_size) == 8 &&
               offsetof(struct mfrp_pipeline_desc, vs_name) == 16 &&
               offsetof(struct mfrp_pipeline_desc, fs_bitcode) == 24 &&
               offsetof(struct mfrp_pipeline_desc, fs_size) == 32 &&
               offsetof(struct mfrp_pipeline_desc, fs_name) == 40 &&
               offsetof(struct mfrp_pipeline_desc, vs_linked) == 48 &&
               offsetof(struct mfrp_pipeline_desc, fs_linked) == 56 &&
               offsetof(struct mfrp_pipeline_desc, vs_linked_count) == 64 &&
               offsetof(struct mfrp_pipeline_desc, fs_linked_count) == 68 &&
               offsetof(struct mfrp_pipeline_desc, color) == 72 &&
               offsetof(struct mfrp_pipeline_desc, depth_format) == 168 &&
               offsetof(struct mfrp_pipeline_desc, stencil_format) == 172 &&
               offsetof(struct mfrp_pipeline_desc, sample_count) == 176 &&
               offsetof(struct mfrp_pipeline_desc, alpha_to_coverage) == 180 &&
               offsetof(struct mfrp_pipeline_desc, alpha_to_one) == 181 &&
               offsetof(struct mfrp_pipeline_desc, opengl) == 182 &&
               offsetof(struct mfrp_pipeline_desc, logic_op) == 183 &&
               offsetof(struct mfrp_pipeline_desc, has_sample_mask) == 184 &&
               offsetof(struct mfrp_pipeline_desc, sample_mask) == 185 &&
               offsetof(struct mfrp_pipeline_desc, sample_coverage) == 188 &&
               offsetof(struct mfrp_pipeline_desc, rasterization_enabled) == 192 &&
               offsetof(struct mfrp_pipeline_desc, has_vertex_desc) == 193 &&
               offsetof(struct mfrp_pipeline_desc, attr) == 196 &&
               offsetof(struct mfrp_pipeline_desc, layout) == 324 &&
               offsetof(struct mfrp_pipeline_desc, vs_constants) == 696 &&
               offsetof(struct mfrp_pipeline_desc, fs_constants) == 704 &&
               offsetof(struct mfrp_pipeline_desc, fs_config) == 712 &&
               offsetof(struct mfrp_pipeline_desc, topology_class) == 713 &&
               offsetof(struct mfrp_pipeline_desc, defer_translation) == 714, "mfrp_pipeline_desc");

struct pectin_position { float v[4]; };
struct pectin_transform { float m[16]; };
struct pectin_coverage {
   struct mf_rect rects[64];
   uint32_t count; /* zero if the draw cannot be bounded */
};

/* Synthetic geometry source for the render comparison. */
struct pectin_coverage pectin_render_coverage(struct pectin_transform matrix, uint32_t width, uint32_t height,
                                             uint32_t n, bool strip, const void *context,
                                             struct pectin_position (*read)(const void *, uint32_t));

_Static_assert(sizeof(struct pectin_position) == 16 && _Alignof(struct pectin_position) == 4 &&
               sizeof(struct pectin_transform) == 64 && _Alignof(struct pectin_transform) == 4,
               "position and transform");
_Static_assert(sizeof(struct mf_rect) == 16 && _Alignof(struct mf_rect) == 4 &&
               offsetof(struct mf_rect, x0) == 0 && offsetof(struct mf_rect, y0) == 4 &&
               offsetof(struct mf_rect, x1) == 8 && offsetof(struct mf_rect, y1) == 12,
               "mf_rect");
_Static_assert(sizeof(struct pectin_coverage) == 1028 && _Alignof(struct pectin_coverage) == 4 &&
               offsetof(struct pectin_coverage, rects) == 0 && offsetof(struct pectin_coverage, count) == 1024,
               "pectin_coverage");

struct pectin_shader_inputs {
   uint32_t vertex_inputs, fetch, outputs;
   bool vertex, fragment, deferred, alpha_to_coverage, alpha_to_one, msaa;
};

enum {
   PECTIN_INPUT_READY,
   PECTIN_INPUT_WRONG_STAGES,
   PECTIN_INPUT_INDIRECT_RESOURCES,
   PECTIN_INPUT_MISSING_COLOR,
   PECTIN_INPUT_ALPHA_OUTPUTS,
   PECTIN_INPUT_MULTISAMPLE_FETCH,
   PECTIN_INPUT_MISSING_DESCRIPTOR,
   PECTIN_INPUT_UNSUPPORTED_FORMAT,
   PECTIN_INPUT_CONSTANT_STEP,
};

struct pectin_input_status {
   uint8_t error, index;
};

_Static_assert(sizeof(struct pectin_shader_inputs) == 20 && _Alignof(struct pectin_shader_inputs) == 4 &&
               offsetof(struct pectin_shader_inputs, vertex_inputs) == 0 &&
               offsetof(struct pectin_shader_inputs, fetch) == 4 && offsetof(struct pectin_shader_inputs, outputs) == 8 &&
               offsetof(struct pectin_shader_inputs, vertex) == 12 && offsetof(struct pectin_shader_inputs, fragment) == 13 &&
               offsetof(struct pectin_shader_inputs, deferred) == 14 &&
               offsetof(struct pectin_shader_inputs, alpha_to_coverage) == 15 &&
               offsetof(struct pectin_shader_inputs, alpha_to_one) == 16 && offsetof(struct pectin_shader_inputs, msaa) == 17,
               "pectin_shader_inputs");
_Static_assert(sizeof(struct pectin_input_status) == 2 && _Alignof(struct pectin_input_status) == 1 &&
               offsetof(struct pectin_input_status, error) == 0 && offsetof(struct pectin_input_status, index) == 1,
               "pectin_input_status");

/* The translator has exclusive access to stage and attribute fields until publication.
 * Query only active inputs and append accepted attributes in location order, stopping
 * at the first diagnostic. Other threads may retain a deferred pipeline. */
struct pectin_input_status pectin_render_inputs(
   struct pectin_shader_inputs, const struct mfrp_pipeline_desc *, struct mfrp_pipeline *,
   bool (*indirect)(const struct mfrp_pipeline *), bool (*float_input)(const struct mfrp_pipeline *, uint8_t),
   void (*append)(struct mfrp_pipeline *, const struct mfrp_pipeline_desc *, uint8_t, uint8_t, uint8_t));

struct pectin_vertex_format {
   uint8_t kind, scaled, components;   /* zero components for unsupported formats */
};

struct pectin_vertex_binding {
   uint32_t stride, divisor;
   uint8_t buffers[5];   /* start each draw with all five entries zero */
   uint8_t slot;         /* UINT8_MAX if full */
   bool fresh;
};

enum { RP_VERTEX_READY, RP_VERTEX_FULL, RP_VERTEX_UNBOUND, RP_VERTEX_UPLOAD_FAILED };
struct pectin_vertex_slots {
   uint32_t divisors[MFRP_MAX_ATTRS];
   uint8_t slots[MFRP_MAX_ATTRS];
   uint8_t count, status, buffer; /* completed attributes, status and unbound Metal index */
};
_Static_assert(sizeof(struct pectin_vertex_slots) == 84 && _Alignof(struct pectin_vertex_slots) == 4 &&
               offsetof(struct pectin_vertex_slots, divisors) == 0 && offsetof(struct pectin_vertex_slots, slots) == 64 &&
               offsetof(struct pectin_vertex_slots, count) == 80 && offsetof(struct pectin_vertex_slots, status) == 81 &&
               offsetof(struct pectin_vertex_slots, buffer) == 82, "pectin_vertex_slots");
/* Comparison only. Bind each new slot synchronously before visiting
 * the next attribute. Only selected layouts and buffers need to be initialized. */
struct pectin_vertex_slots pectin_bind_vertices(uint32_t count, const uint8_t indices[MFRP_MAX_ATTRS],
                                                const struct mfrp_vertex_layout layouts[MFCS_MAX_BUFFERS],
                                                const struct mfcs_buffer buffers[MFCS_MAX_BUFFERS], void *context,
                                                bool (*bind)(void *, uint8_t buffer, uint8_t slot,
                                                             uint32_t stride, bool upload));

struct pectin_shader_blend {
   uint8_t src_rgb, dst_rgb, op_rgb, src_a, dst_a, op_a;
};

enum {
   PECTIN_BLEND_HARDWARE,
   PECTIN_BLEND_SOFTWARE,
   PECTIN_BLEND_INVALID_XR,
   PECTIN_BLEND_INVALID_FACTOR_OR_OP,
};

struct pectin_samples {
   uint8_t count;
   bool msaa, coverage, mask;
};
struct pectin_samples pectin_render_samples(uint32_t count, bool coverage, bool mask);

/* Supply the initialized immutable descriptor. Each callback borrows its
 * inputs only until return. Allocate initializes the native synchronization
 * objects and returns a zero record on failure. */
struct pectin_color_plan;
/* Fresh fields are disjoint, zeroed and unpublished. Reserve returns
 * descriptor storage only after both names and the key have been saved.
 * The registry lock pins every key during iteration and insertion. */
struct pectin_fresh_pipeline {
   struct mfrp_pipeline *pipeline;
   struct pectin_pipeline_refs *refs;
   char (*names)[2][128];
   struct mfcs_constants (*tables)[2];
};
/* Both creation and the worker retain this source and lend exclusive
 * diagnostic storage until translation finishes. Only the translator can
 * access the unpublished stages. The Mesa operations live in mfcs.c. */
struct pectin_template_ops;
struct pectin_creation_ops {
   const struct pectin_lifetime_ops *lifetime;
   struct pectin_fresh_pipeline (*allocate)(const struct mfrp_pipeline_desc *, const struct pectin_samples *, const char *);
   void (*colors)(struct mfrp_pipeline *, const struct mfrp_pipeline_desc *, const struct pectin_color_plan *);
   struct mfrp_pipeline_desc *(*reserve)(struct mfrp_pipeline *);
   void (*count_translation)(void);
   void (*refused)(const struct mfrp_pipeline *, const char *);
   const struct pectin_template_ops *templates;
};
_Static_assert(sizeof(struct pectin_fresh_pipeline) == 32 && _Alignof(struct pectin_fresh_pipeline) == 8 &&
               offsetof(struct pectin_fresh_pipeline, pipeline) == 0 && offsetof(struct pectin_fresh_pipeline, refs) == 8 &&
               offsetof(struct pectin_fresh_pipeline, names) == 16 && offsetof(struct pectin_fresh_pipeline, tables) == 24,
               "pectin_fresh_pipeline");
_Static_assert(sizeof(struct pectin_creation_ops) == 56 && _Alignof(struct pectin_creation_ops) == 8 &&
               offsetof(struct pectin_creation_ops, lifetime) == 0 && offsetof(struct pectin_creation_ops, allocate) == 8 &&
               offsetof(struct pectin_creation_ops, colors) == 16 && offsetof(struct pectin_creation_ops, reserve) == 24 &&
               offsetof(struct pectin_creation_ops, count_translation) == 32 &&
               offsetof(struct pectin_creation_ops, refused) == 40 && offsetof(struct pectin_creation_ops, templates) == 48,
               "pectin_creation_ops");
struct mf_air_info;
int pectin_render_arg_resource(const struct mf_air_info *vertex, const struct mf_air_info *fragment, int stage,
                               uint32_t index, struct mfcs_arg_resource *out);
struct mfrp_pipeline *pectin_render_create(bool ready, const struct mfrp_pipeline_desc *, char *, size_t,
                                            const struct pectin_creation_ops *ops);

enum { PECTIN_COLOR_OK, PECTIN_COLOR_FORMAT, PECTIN_COLOR_XR, PECTIN_COLOR_BLEND };
struct pectin_color_plan {
   struct mfrp_color_desc colors[MFRP_MAX_RTS];
   enum mf_format formats[MFRP_MAX_RTS];
   struct pectin_shader_blend blends[MFRP_MAX_RTS];
   bool software;
   uint8_t count, error, failed;
};
_Static_assert(sizeof(struct pectin_samples) == 4 && _Alignof(struct pectin_samples) == 1, "sample state");
_Static_assert(MFRP_MAX_RTS == 8 && sizeof(enum mf_format) == 4 &&
               sizeof(struct pectin_color_plan) == 180 && _Alignof(struct pectin_color_plan) == 4 &&
               offsetof(struct pectin_color_plan, formats) == 96 &&
               offsetof(struct pectin_color_plan, blends) == 128 &&
               offsetof(struct pectin_color_plan, software) == 176 &&
               offsetof(struct pectin_color_plan, failed) == 179, "pipeline colors");

/* Supply all eight initialized colors. The format query runs synchronously. */
struct pectin_color_plan pectin_test_render_colors(const struct mfrp_color_desc colors[MFRP_MAX_RTS], bool fragment,
                                              bool msaa, bool alpha_to_one, bool (*blends)(enum mf_format));

struct pectin_shader_io {
   bool writes_layer, writes_point_size, reads_point_coord;
};

struct pectin_primitive {
   uint8_t kind, layer_prim, points;   /* kind is UINT8_MAX for unsupported primitives */
   bool restart;
};

/* Variant inputs are read only after publishing translation. The pipeline
 * lock pins its list, requests and demand table. No queued pointer may
 * survive unlock without a worker claim. A compile job belongs to the
 * calling thread and stays live until both nested workers are joined. */
struct rp_variant;
struct rp_variant_cursor;
struct rp_translation;
struct pectin_key_stage;
struct pectin_pass_diagnostic;
struct sampler_key;

struct pectin_variant_shader {
   struct pectin_shader_io io;
   uint8_t topology;
   bool vertex_only;
   uint32_t vs_tex;
   uint32_t vs_smp;
   uint32_t fs_tex;
   uint32_t fs_smp;
   uint32_t tmu_tex;
   uint32_t tmu_smp;
   const uint32_t *texture_samplers;
   const char *name;
};
_Static_assert(sizeof(struct pectin_variant_shader) == 48 && _Alignof(struct pectin_variant_shader) == 8 &&
               offsetof(struct pectin_variant_shader, io) == 0 &&
               offsetof(struct pectin_variant_shader, topology) == 3 &&
               offsetof(struct pectin_variant_shader, vertex_only) == 4 &&
               offsetof(struct pectin_variant_shader, vs_tex) == 8 &&
               offsetof(struct pectin_variant_shader, vs_smp) == 12 &&
               offsetof(struct pectin_variant_shader, fs_tex) == 16 &&
               offsetof(struct pectin_variant_shader, fs_smp) == 20 &&
               offsetof(struct pectin_variant_shader, tmu_tex) == 24 &&
               offsetof(struct pectin_variant_shader, tmu_smp) == 28 &&
               offsetof(struct pectin_variant_shader, texture_samplers) == 32 &&
               offsetof(struct pectin_variant_shader, name) == 40, "pectin_variant_shader");

struct pectin_variant_config {
   const uint8_t *bytes;
   uint8_t size;
   uint8_t stencil;
};
_Static_assert(sizeof(struct pectin_variant_config) == 16 && _Alignof(struct pectin_variant_config) == 8 &&
               offsetof(struct pectin_variant_config, bytes) == 0 &&
               offsetof(struct pectin_variant_config, size) == 8 &&
               offsetof(struct pectin_variant_config, stencil) == 9, "pectin_variant_config");

struct pectin_variant_values {
   const struct rp_field *fields;
   const struct mfcs_buffer *buffers;
   struct rp_wanted *wanted;
   uint32_t *versions;
   uint32_t count;
   bool enabled;
};
_Static_assert(sizeof(struct pectin_variant_values) == 40 && _Alignof(struct pectin_variant_values) == 8 &&
               offsetof(struct pectin_variant_values, fields) == 0 &&
               offsetof(struct pectin_variant_values, buffers) == 8 &&
               offsetof(struct pectin_variant_values, wanted) == 16 &&
               offsetof(struct pectin_variant_values, versions) == 24 &&
               offsetof(struct pectin_variant_values, count) == 32 &&
               offsetof(struct pectin_variant_values, enabled) == 36, "pectin_variant_values");

struct pectin_variant_draw {
   struct mfrp_pipeline *pipeline;
   const struct mfrp_draw_state *state;
   struct rp_key *key;
   struct sampler_key *original;
   struct rp_variant **selected;
   struct pectin_primitive *primitive;
   char *error;
   size_t size;
   void *job;
   uint8_t metal;
   uint8_t fill;
   bool flip;
   uint8_t restart;
};
_Static_assert(sizeof(struct pectin_variant_draw) == 80 && _Alignof(struct pectin_variant_draw) == 8 &&
               offsetof(struct pectin_variant_draw, pipeline) == 0 &&
               offsetof(struct pectin_variant_draw, state) == 8 &&
               offsetof(struct pectin_variant_draw, key) == 16 &&
               offsetof(struct pectin_variant_draw, original) == 24 &&
               offsetof(struct pectin_variant_draw, selected) == 32 &&
               offsetof(struct pectin_variant_draw, primitive) == 40 &&
               offsetof(struct pectin_variant_draw, error) == 48 &&
               offsetof(struct pectin_variant_draw, size) == 56 &&
               offsetof(struct pectin_variant_draw, job) == 64 &&
               offsetof(struct pectin_variant_draw, metal) == 72 &&
               offsetof(struct pectin_variant_draw, fill) == 73 &&
               offsetof(struct pectin_variant_draw, flip) == 74 &&
               offsetof(struct pectin_variant_draw, restart) == 75, "pectin_variant_draw");

struct pectin_variant_lookup {
   const struct pectin_pipeline_jobs *jobs;
   struct pectin_variant_shader (*shader)(const struct mfrp_pipeline *);
   uint32_t (*stages)(const struct mfrp_pipeline *, const struct mfrp_draw_state *, void *, struct pectin_key_stage *);
   float (*half_to_float)(uint16_t);
   struct pectin_variant_config (*config)(const struct mfrp_draw_state *);
};
_Static_assert(sizeof(struct pectin_variant_lookup) == 40 && _Alignof(struct pectin_variant_lookup) == 8 &&
               offsetof(struct pectin_variant_lookup, jobs) == 0 &&
               offsetof(struct pectin_variant_lookup, shader) == 8 &&
               offsetof(struct pectin_variant_lookup, stages) == 16 &&
               offsetof(struct pectin_variant_lookup, half_to_float) == 24 &&
               offsetof(struct pectin_variant_lookup, config) == 32, "pectin_variant_lookup");

/* V3D consumes the fragment root on entry. The private compile job
 * keeps every other field live through prediction and worker joins. */
struct pectin_fragment_stage {
   struct mf_device *dev;
   struct nir_shader *fs;
   const uint8_t *attrs;
   const enum mf_format *formats;
   const struct mf_fs_ms *samples;
   struct mf_render_pipeline *out;
   FILE *log;
   uint32_t count, n, mask;
};
_Static_assert(sizeof(struct pectin_fragment_stage) == 72 && _Alignof(struct pectin_fragment_stage) == 8 &&
               offsetof(struct pectin_fragment_stage, dev) == 0 && offsetof(struct pectin_fragment_stage, fs) == 8 &&
               offsetof(struct pectin_fragment_stage, attrs) == 16 && offsetof(struct pectin_fragment_stage, formats) == 24 &&
               offsetof(struct pectin_fragment_stage, samples) == 32 && offsetof(struct pectin_fragment_stage, out) == 40 &&
               offsetof(struct pectin_fragment_stage, log) == 48 && offsetof(struct pectin_fragment_stage, count) == 56 &&
               offsetof(struct pectin_fragment_stage, n) == 60 && offsetof(struct pectin_fragment_stage, mask) == 64,
               "pectin_fragment_stage");
struct pectin_fragment_target {
   struct pectin_fragment_stage fragment;
   void *vertex;
   bool *started;
   uint64_t *elapsed;
};
_Static_assert(sizeof(struct pectin_fragment_target) == 96 && _Alignof(struct pectin_fragment_target) == 8 &&
               offsetof(struct pectin_fragment_target, fragment) == 0 && offsetof(struct pectin_fragment_target, vertex) == 72 &&
               offsetof(struct pectin_fragment_target, started) == 80 && offsetof(struct pectin_fragment_target, elapsed) == 88,
               "pectin_fragment_target");

/* A worker consumes exactly one independent clone. The compiler starts
 * either task with pthread_create and runs an unstarted coordinate task
 * itself. Only inspect a started task's output after pthread_join. */
struct pectin_vertex_work {
   struct mf_device *dev;
   struct nir_shader *source;
   const struct mf_fs_inputs *prediction;
   struct mf_shader *output;
   FILE *log;
   uint64_t (*now)(void);
   bool ok;
   uint64_t elapsed;
};
_Static_assert(sizeof(struct pectin_vertex_work) == 64 && _Alignof(struct pectin_vertex_work) == 8 &&
               offsetof(struct pectin_vertex_work, dev) == 0 && offsetof(struct pectin_vertex_work, source) == 8 &&
               offsetof(struct pectin_vertex_work, prediction) == 16 && offsetof(struct pectin_vertex_work, output) == 24 &&
               offsetof(struct pectin_vertex_work, log) == 32 && offsetof(struct pectin_vertex_work, now) == 40 &&
               offsetof(struct pectin_vertex_work, ok) == 48 && offsetof(struct pectin_vertex_work, elapsed) == 56,
               "vertex worker");
void *pectin_compile_vertex_worker(void *);
struct pectin_vertex_stages {
   struct mf_device *dev;
   struct nir_shader **source;
   struct mf_shader *coordinate, *vertex;
   struct mf_render_pipeline *out;
   FILE *log;
};
_Static_assert(sizeof(struct pectin_vertex_stages) == 48 && _Alignof(struct pectin_vertex_stages) == 8 &&
               offsetof(struct pectin_vertex_stages, dev) == 0 && offsetof(struct pectin_vertex_stages, source) == 8 &&
               offsetof(struct pectin_vertex_stages, coordinate) == 16 && offsetof(struct pectin_vertex_stages, vertex) == 24 &&
               offsetof(struct pectin_vertex_stages, out) == 32 && offsetof(struct pectin_vertex_stages, log) == 40,
               "vertex stages");
struct pectin_vertex_target {
   struct pectin_vertex_stages stages;
   struct pectin_vertex_work *coordinate;
   void (*prepared)(void *);
};
_Static_assert(sizeof(struct pectin_vertex_target) == 64 && _Alignof(struct pectin_vertex_target) == 8 &&
               offsetof(struct pectin_vertex_target, stages) == 0 && offsetof(struct pectin_vertex_target, coordinate) == 48 &&
               offsetof(struct pectin_vertex_target, prepared) == 56, "vertex target");

struct pectin_lender_ops {
   const struct pectin_variant_lookup *lookup;
   const struct rp_key *(*key)(const struct rp_variant *);
   const struct mf_render_pipeline *(*pipeline)(const struct rp_variant *);
   bool (*predict)(void *, const struct mf_fs_inputs *, uint8_t);
   struct pectin_fragment_target (*target)(void *, bool);
   uint64_t (*now)(void);
};
_Static_assert(sizeof(struct pectin_lender_ops) == 48 && _Alignof(struct pectin_lender_ops) == 8 &&
               offsetof(struct pectin_lender_ops, lookup) == 0 && offsetof(struct pectin_lender_ops, key) == 8 &&
               offsetof(struct pectin_lender_ops, pipeline) == 16 && offsetof(struct pectin_lender_ops, predict) == 24 &&
               offsetof(struct pectin_lender_ops, target) == 32 && offsetof(struct pectin_lender_ops, now) == 40,
               "pectin_lender_ops");

struct pectin_attribute_ops;
struct pectin_fragment_ops;
struct pectin_nir_pass;
struct pectin_variant_ops {
   const struct pectin_lender_ops *lenders;
   struct mfcs_texture *(*prediction)(void **);
   void (*free_prediction)(void *);
   struct pectin_variant_values (*values)(struct mfrp_pipeline *, const struct mfrp_draw_state *);
   void (*claim)(struct mfrp_pipeline *, struct rp_variant *);
   struct pectin_compile_options (*begin)(void *, struct mfrp_pipeline *, struct rp_variant *);
   bool (*compile)(void *, uint8_t);
   struct pectin_vertex_target (*vertex)(void *);
   struct pectin_compile_stats (*stats)(const void *);
   uint8_t (*wait)(struct mfrp_pipeline *, const struct rp_variant *);
   const struct mfrp_pipeline_desc *(*descriptor)(const struct mfrp_pipeline *);
   void (*discard)(struct mfrp_pipeline *, const char *);
   const struct pectin_template_ops *templates;
   const struct pectin_fragment_ops *fragments;
   const struct pectin_attribute_ops *attributes;
   void (*open)(void *job, uint8_t kind, struct pectin_nir_pass *);
};
_Static_assert(sizeof(struct pectin_variant_ops) == 128 && _Alignof(struct pectin_variant_ops) == 8 &&
               offsetof(struct pectin_variant_ops, lenders) == 0 &&
               offsetof(struct pectin_variant_ops, prediction) == 8 &&
               offsetof(struct pectin_variant_ops, free_prediction) == 16 &&
               offsetof(struct pectin_variant_ops, values) == 24 &&
               offsetof(struct pectin_variant_ops, claim) == 32 &&
               offsetof(struct pectin_variant_ops, begin) == 40 &&
               offsetof(struct pectin_variant_ops, compile) == 48 &&
               offsetof(struct pectin_variant_ops, vertex) == 56 &&
               offsetof(struct pectin_variant_ops, stats) == 64 &&
               offsetof(struct pectin_variant_ops, wait) == 72 &&
               offsetof(struct pectin_variant_ops, descriptor) == 80 &&
               offsetof(struct pectin_variant_ops, discard) == 88 &&
               offsetof(struct pectin_variant_ops, templates) == 96 &&
               offsetof(struct pectin_variant_ops, fragments) == 104 &&
               offsetof(struct pectin_variant_ops, attributes) == 112 &&
               offsetof(struct pectin_variant_ops, open) == 120, "pectin_variant_ops");

uint32_t pectin_pipeline_unsampled(const struct pectin_variant_ops *, struct mfrp_pipeline *, bool fragment, void *job);
#ifdef PECTIN_COMPILER_COMPARISON
bool pectin_pipeline_ensure(const struct pectin_variant_ops *, struct mfrp_pipeline *, char *, size_t, void *job);
#endif
_Noreturn void pectin_pipeline_worker(const struct pectin_variant_ops *, const struct pectin_lifetime_ops *,
                                      void *job, uint32_t *idle, void (*wait)(void));
int pectin_pipeline_ready(const struct pectin_variant_lookup *, struct mfrp_pipeline *,
                          const struct mfrp_draw_state *, char *, size_t);
#ifdef PECTIN_COMPILER_COMPARISON
void pectin_test_attributes(const struct pectin_attribute_ops *, void *job, bool stencil, uint32_t step);
struct rp_variant *pectin_test_variant(const struct pectin_variant_ops *, struct mfrp_pipeline *, const struct rp_key *,
                                        char *, size_t, void *job);
bool pectin_test_prediction(const struct pectin_variant_ops *, struct mfrp_pipeline *, struct rp_key *);
struct rp_variant *pectin_test_values(const struct pectin_variant_ops *, struct mfrp_pipeline *,
                                       const struct mfrp_draw_state *, const struct rp_key *);
bool pectin_render_values_key(struct rp_key *key, const struct rp_field fields[RP_MAX_FIELDS],
                              uint32_t count, const struct mfcs_buffer buffers[MFCS_MAX_BUFFERS]);
#endif

/* Individual vertex and blend queries for the render comparison. */
struct pectin_vertex_format pectin_render_vertex_format(uint8_t metal);
struct pectin_vertex_binding pectin_render_binding(struct pectin_vertex_binding previous, uint8_t buffer,
                                                     struct mfrp_vertex_layout layout, uint32_t dynamic_stride);
uint8_t pectin_render_blend_mode(struct mfrp_color_desc color, uint32_t format, uint8_t index, bool msaa,
                                  bool alpha_to_one, bool blendable);
struct pectin_shader_blend pectin_render_shader_blend(struct mfrp_color_desc color);
struct mf_draw_rt pectin_render_target(struct mfrp_color_desc color, uint32_t format, bool software);
uint8_t rp_target_blend_factor(uint32_t format, uint8_t factor);
/* Comparison probes for the two primitive selectors. */
struct pectin_primitive pectin_render_predict(struct pectin_shader_io io, uint8_t topology);
struct pectin_primitive pectin_render_primitive(struct pectin_shader_io io, uint8_t metal, bool vertex_only,
                                                uint8_t fill, bool flip, uint8_t restart);

struct pectin_stencil_step {
   uint8_t number, reference, depth_write, front, back;
};
struct pectin_stencil_draws {
   uint8_t count;
   struct pectin_stencil_step steps[9];
};
_Static_assert(sizeof(struct pectin_stencil_step) == 5 && _Alignof(struct pectin_stencil_step) == 1 &&
               sizeof(struct pectin_stencil_draws) == 46 && _Alignof(struct pectin_stencil_draws) == 1 &&
               offsetof(struct pectin_stencil_draws, steps) == 1, "stencil draw sequence");
struct pectin_stencil_draws pectin_render_stencil_draws(uint8_t front, uint8_t back, bool depth_write);

/* All callbacks are synchronous on the drawing thread. Keep the pass and
 * its bindings live across compiler waits and splits. Stencil output uses
 * a private state copy. Between LOCK and FINISH the compiler lock is held.
 * The budget callback samples the bound job before making texture copies. */
struct pectin_draw_batch {
   uint32_t samples, pass_samples, targets, layers;
   uint32_t pass_format, pipeline_format;
   bool first_attached, reads_addresses[2];
   bool vertex_read_only, fragment_read_only, fixed_position, stencil;
   uint8_t front_compare, back_compare, front_pass, back_pass, depth_compare;
   bool depth_bounds;
   uint8_t front_mask, back_mask;
   bool depth_write;
};
struct pectin_draw_budget {
   uint32_t draws, units, buffers, new_buffers, new_copies, shadows;
   bool transient_depth, transient_stencil;
};
_Static_assert(sizeof(struct pectin_draw_batch) == 40 && _Alignof(struct pectin_draw_batch) == 4 &&
               offsetof(struct pectin_draw_batch, samples) == 0 && offsetof(struct pectin_draw_batch, pass_samples) == 4 &&
               offsetof(struct pectin_draw_batch, targets) == 8 && offsetof(struct pectin_draw_batch, layers) == 12 &&
               offsetof(struct pectin_draw_batch, pass_format) == 16 && offsetof(struct pectin_draw_batch, pipeline_format) == 20 &&
               offsetof(struct pectin_draw_batch, first_attached) == 24 &&
               offsetof(struct pectin_draw_batch, reads_addresses) == 25 &&
               offsetof(struct pectin_draw_batch, vertex_read_only) == 27 && offsetof(struct pectin_draw_batch, fragment_read_only) == 28 &&
               offsetof(struct pectin_draw_batch, fixed_position) == 29 && offsetof(struct pectin_draw_batch, stencil) == 30 &&
               offsetof(struct pectin_draw_batch, front_compare) == 31 && offsetof(struct pectin_draw_batch, back_compare) == 32 &&
               offsetof(struct pectin_draw_batch, front_pass) == 33 && offsetof(struct pectin_draw_batch, back_pass) == 34 &&
               offsetof(struct pectin_draw_batch, depth_compare) == 35 && offsetof(struct pectin_draw_batch, depth_bounds) == 36 &&
               offsetof(struct pectin_draw_batch, front_mask) == 37 && offsetof(struct pectin_draw_batch, back_mask) == 38 &&
               offsetof(struct pectin_draw_batch, depth_write) == 39, "pectin_draw_batch");
_Static_assert(sizeof(struct pectin_draw_budget) == 28 && _Alignof(struct pectin_draw_budget) == 4 &&
               offsetof(struct pectin_draw_budget, draws) == 0 && offsetof(struct pectin_draw_budget, units) == 4 &&
               offsetof(struct pectin_draw_budget, buffers) == 8 && offsetof(struct pectin_draw_budget, new_buffers) == 12 &&
               offsetof(struct pectin_draw_budget, new_copies) == 16 && offsetof(struct pectin_draw_budget, shadows) == 20 &&
               offsetof(struct pectin_draw_budget, transient_depth) == 24 &&
               offsetof(struct pectin_draw_budget, transient_stencil) == 25, "pectin_draw_budget");

/* Steps return success unless they query a count, visibility or bounds slot.
 * HAS_ROOM takes indirect bytes. FINISH receives the outcome and releases all
 * per-draw allocations even when encoding fails or a scissor is empty. */
enum {
   RP_DRAW_NONEMPTY, RP_DRAW_PREPARE, RP_DRAW_VALUES_VARIANT, RP_DRAW_GENERAL_VARIANT,
   RP_DRAW_LOCK, RP_DRAW_PARAMS, RP_DRAW_BIND_VERTEX, RP_DRAW_BIND_FRAGMENT, RP_DRAW_BIND_USED,
   RP_DRAW_TARGETS, RP_DRAW_VIEWPORT, RP_DRAW_VISIBILITY, RP_DRAW_COUNTER, RP_DRAW_VERTICES,
   RP_DRAW_HAS_ROOM, RP_DRAW_SPLIT_RESOURCES, RP_DRAW_SPLIT_LIST, RP_DRAW_BIND_TEXTURE,
   RP_DRAW_BUFFERS, RP_DRAW_ENCODE, RP_DRAW_MARK_WRITE, RP_DRAW_BOUNDS_SLOT, RP_DRAW_FIXED,
   RP_DRAW_CLIP, RP_DRAW_REPORT, RP_DRAW_FINISH,
};
enum {
   RP_DRAW_BAD_STENCIL, RP_DRAW_BAD_FORMAT, RP_DRAW_BAD_SAMPLES, RP_DRAW_BAD_TARGETS,
   RP_DRAW_TOO_LARGE, RP_DRAW_TOO_MANY_BUFFERS, RP_DRAW_ENCODING_FAILED,
   RP_DRAW_PARAMETERS_FAILED, RP_DRAW_UPLOAD_FAILED, RP_DRAW_WRAP_FAILED, RP_DRAW_MISSING_INDEX,
};
/* These views last from successful variant binding to FINISH. Only the
 * selected descriptors are read. Every texture header needs dimensions,
 * layers, format and pitch (kind for Stencil8). Selected textures need
 * handles and complete descriptors when bound. Read the UBO table and
 * stride only after publication. Sample the zero BO afresh at each stage. */
struct pectin_draw_inputs {
   const struct mfrp_draw_state *state;
   const struct mfrp_draw *draw;
   const struct mfrp_color_desc *colors;
   const enum mf_format *formats;
   const uint32_t *stride;
   struct mf_bo **const *ubos;
   struct mf_bo *const *zero;
   const uint8_t *indices;
   const struct mfrp_vertex_layout *layouts;
   size_t visibility_size;
   uint32_t width, height, mip_used, raster, targets, attributes;
   uint32_t vertex_buffers, fragment_buffers, vertex_textures, fragment_textures;
   bool vertex_read_only, fragment_read_only, tracing, logging, software, has_zs, has_depth, has_stencil;
   const struct rp_unit *units;
   const struct sampler_key *samplers;
   const char *name;
   struct mf_bo *const *target;
   uint32_t instructions, first_offset;
   uint8_t first_components;
   bool fixed;
};
struct pectin_upload_arena {
   struct mf_bo *(*buffers)[64];
   uint32_t *count, *used;
   struct mf_bo **upload;
   uint32_t *offset;
};
_Static_assert(MFRP_MAX_RTS == 8 && MF_MAX_RTS == 8 && MFRP_MAX_ATTRS == 16 && sizeof(enum mf_format) == 4,
               "draw target and attribute arrays");
_Static_assert(sizeof(struct mfrp_stage_bindings) == 4752 && _Alignof(struct mfrp_stage_bindings) == 8 &&
               offsetof(struct mfrp_stage_bindings, buffers) == 0 &&
               offsetof(struct mfrp_stage_bindings, textures) == 1488,
               "mfrp_stage_bindings");
_Static_assert(sizeof(struct mfrp_draw_state) == 9760 && _Alignof(struct mfrp_draw_state) == 8 &&
               offsetof(struct mfrp_draw_state, vs) == 8 && offsetof(struct mfrp_draw_state, fs) == 4760 &&
               offsetof(struct mfrp_draw_state, viewport) == 9512 &&
               offsetof(struct mfrp_draw_state, has_scissor) == 9560 &&
               offsetof(struct mfrp_draw_state, scissor) == 9564 && offsetof(struct mfrp_draw_state, cull_mode) == 9580 &&
               offsetof(struct mfrp_draw_state, winding) == 9581 &&
               offsetof(struct mfrp_draw_state, depth_compare) == 9582 &&
               offsetof(struct mfrp_draw_state, depth_write) == 9583 &&
               offsetof(struct mfrp_draw_state, stencil_enabled) == 9584 &&
               offsetof(struct mfrp_draw_state, stencil_front) == 9585 &&
               offsetof(struct mfrp_draw_state, stencil_back) == 9591 &&
               offsetof(struct mfrp_draw_state, stencil_ref_front) == 9600 &&
               offsetof(struct mfrp_draw_state, stencil_ref_back) == 9604 &&
               offsetof(struct mfrp_draw_state, depth_bias) == 9628 &&
               offsetof(struct mfrp_draw_state, depth_slope) == 9632 &&
               offsetof(struct mfrp_draw_state, depth_bounds) == 9644 &&
               offsetof(struct mfrp_draw_state, used) == 9728 && offsetof(struct mfrp_draw_state, used_count) == 9736 &&
               offsetof(struct mfrp_draw_state, visibility) == 9740 &&
               offsetof(struct mfrp_draw_state, fill_mode) == 9744 &&
               offsetof(struct mfrp_draw_state, provoking_last) == 9745 &&
               offsetof(struct mfrp_draw_state, stencil_step) == 9757,
               "mfrp_draw_state");
_Static_assert(sizeof(struct mfrp_draw) == 80 && _Alignof(struct mfrp_draw) == 8 &&
               offsetof(struct mfrp_draw, primitive) == 0 && offsetof(struct mfrp_draw, vertex_start) == 4 &&
               offsetof(struct mfrp_draw, vertex_count) == 8 && offsetof(struct mfrp_draw, instance_count) == 12 &&
               offsetof(struct mfrp_draw, base_instance) == 16 && offsetof(struct mfrp_draw, indexed) == 20 &&
               offsetof(struct mfrp_draw, index_type) == 21 && offsetof(struct mfrp_draw, index) == 24 &&
               offsetof(struct mfrp_draw, base_vertex) == 72,
               "mfrp_draw");
_Static_assert(sizeof(struct pectin_draw_inputs) == 176 && _Alignof(struct pectin_draw_inputs) == 8 &&
               offsetof(struct pectin_draw_inputs, state) == 0 && offsetof(struct pectin_draw_inputs, draw) == 8 &&
               offsetof(struct pectin_draw_inputs, colors) == 16 && offsetof(struct pectin_draw_inputs, formats) == 24 &&
               offsetof(struct pectin_draw_inputs, stride) == 32 && offsetof(struct pectin_draw_inputs, ubos) == 40 &&
               offsetof(struct pectin_draw_inputs, zero) == 48 && offsetof(struct pectin_draw_inputs, indices) == 56 &&
               offsetof(struct pectin_draw_inputs, layouts) == 64 &&
               offsetof(struct pectin_draw_inputs, visibility_size) == 72 &&
               offsetof(struct pectin_draw_inputs, width) == 80 && offsetof(struct pectin_draw_inputs, height) == 84 &&
               offsetof(struct pectin_draw_inputs, mip_used) == 88 && offsetof(struct pectin_draw_inputs, raster) == 92 &&
               offsetof(struct pectin_draw_inputs, targets) == 96 &&
               offsetof(struct pectin_draw_inputs, attributes) == 100 &&
               offsetof(struct pectin_draw_inputs, vertex_buffers) == 104 &&
               offsetof(struct pectin_draw_inputs, fragment_buffers) == 108 &&
               offsetof(struct pectin_draw_inputs, vertex_textures) == 112 &&
               offsetof(struct pectin_draw_inputs, fragment_textures) == 116 &&
               offsetof(struct pectin_draw_inputs, vertex_read_only) == 120 &&
               offsetof(struct pectin_draw_inputs, fragment_read_only) == 121 &&
               offsetof(struct pectin_draw_inputs, tracing) == 122 &&
               offsetof(struct pectin_draw_inputs, logging) == 123 &&
               offsetof(struct pectin_draw_inputs, software) == 124 &&
               offsetof(struct pectin_draw_inputs, has_zs) == 125 &&
               offsetof(struct pectin_draw_inputs, has_depth) == 126 &&
               offsetof(struct pectin_draw_inputs, has_stencil) == 127 &&
               offsetof(struct pectin_draw_inputs, units) == 128 && offsetof(struct pectin_draw_inputs, samplers) == 136 &&
               offsetof(struct pectin_draw_inputs, name) == 144 && offsetof(struct pectin_draw_inputs, target) == 152 &&
               offsetof(struct pectin_draw_inputs, instructions) == 160 &&
               offsetof(struct pectin_draw_inputs, first_offset) == 164 &&
               offsetof(struct pectin_draw_inputs, first_components) == 168 &&
               offsetof(struct pectin_draw_inputs, fixed) == 169,
               "pectin_draw_inputs");
_Static_assert(sizeof(struct pectin_upload_arena) == 40 && _Alignof(struct pectin_upload_arena) == 8 &&
               offsetof(struct pectin_upload_arena, buffers) == 0 && offsetof(struct pectin_upload_arena, count) == 8 &&
               offsetof(struct pectin_upload_arena, used) == 16 && offsetof(struct pectin_upload_arena, upload) == 24 &&
               offsetof(struct pectin_upload_arena, offset) == 32, "pectin_upload_arena");

struct pectin_draw_limits {
   const struct mfrp_draw_state *state;
   const struct rp_unit *units;
   const struct mf_bo *depth, *stencil;
   uint32_t draws, count;
   bool has_depth, has_stencil;
};
struct pectin_draw_tables {
   struct mf_bo **buffers;
   uint32_t *offsets;
   struct mf_bo *const *upload;
   const uint32_t *upload_offset;
   struct mf_bo **zero;
   uint32_t *zero_offset;
   struct mf_vertex_buffer *vertex, *extra;
   uint32_t *last_stride;
};
_Static_assert(sizeof(struct mf_vertex_buffer) == 16 && _Alignof(struct mf_vertex_buffer) == 8 &&
               offsetof(struct mf_vertex_buffer, bo) == 0 && offsetof(struct mf_vertex_buffer, offset) == 8 &&
               offsetof(struct mf_vertex_buffer, stride) == 12, "mf_vertex_buffer");
_Static_assert(sizeof(struct pectin_draw_limits) == 48 && _Alignof(struct pectin_draw_limits) == 8 &&
               offsetof(struct pectin_draw_limits, state) == 0 && offsetof(struct pectin_draw_limits, units) == 8 &&
               offsetof(struct pectin_draw_limits, depth) == 16 && offsetof(struct pectin_draw_limits, stencil) == 24 &&
               offsetof(struct pectin_draw_limits, draws) == 32 && offsetof(struct pectin_draw_limits, count) == 36 &&
               offsetof(struct pectin_draw_limits, has_depth) == 40 &&
               offsetof(struct pectin_draw_limits, has_stencil) == 41, "pectin_draw_limits");
_Static_assert(sizeof(struct pectin_draw_tables) == 72 && _Alignof(struct pectin_draw_tables) == 8 &&
               offsetof(struct pectin_draw_tables, buffers) == 0 && offsetof(struct pectin_draw_tables, offsets) == 8 &&
               offsetof(struct pectin_draw_tables, upload) == 16 &&
               offsetof(struct pectin_draw_tables, upload_offset) == 24 &&
               offsetof(struct pectin_draw_tables, zero) == 32 && offsetof(struct pectin_draw_tables, zero_offset) == 40 &&
               offsetof(struct pectin_draw_tables, vertex) == 48 && offsetof(struct pectin_draw_tables, extra) == 56 &&
               offsetof(struct pectin_draw_tables, last_stride) == 64,
               "pectin_draw_tables");

/* Each arena projection lends disjoint fields of the locked draw and pass.
 * All retained BOs own word-aligned, writable mappings of the stated size.
 * Consume the new BO and offset before any further upload. Trace modes and
 * vertex slot results are borrowed only for the synchronous callback. */
struct pectin_viewport;
struct pectin_depth_stencil;
struct pectin_stencil_faces;
struct pectin_metal_raster;
struct pectin_counter_storage;
struct pectin_fixed_layout;
struct pectin_tmu_binding;
struct pectin_shadow_ops;
struct mf_surface;
/* The selected variant lends at most 32 units. Both writable binding
 * tables have 96 slots separate from the upload and zero locations.
 * Upload sources are disjoint from the writable arena destination.
 * The primary vertex slot, four extra slots and stride are disjoint.
 * Bind only active units, using complete nonzero texture bindings and initialized argument and inline keys.
 * Bind borrows its sampler and retains a surface owned by this pass,
 * or records null on failure.
 * Selected client buffers supply their handle, VA, ownership flag and
 * surface ID. A nonempty used list covers used_count such descriptors.
 * Only indexed draws supply an index buffer and index type. */
struct pectin_draw_ops {
   struct pectin_draw_batch (*batch)(const void *);
   uint32_t (*perform)(void *, uint8_t, uint32_t);
   struct pectin_draw_limits (*limits)(void *);
   struct pectin_draw_inputs (*inputs)(void *, bool tracing);
   bool (*tables)(void *);
   struct pectin_upload_arena (*arena)(void *);
   void (*attach)(void *);
   struct pectin_draw_tables (*bindings)(void *);
   uint32_t (*targets)(void *, const struct mf_draw_rt targets[MF_MAX_RTS], const char *log);
   void (*viewport)(void *, const struct pectin_viewport *, const struct pectin_depth_stencil *,
                    const struct pectin_stencil_faces *);
   struct pectin_counter_storage (*counter)(void *);
   void (*raster)(void *, struct pectin_metal_raster, struct mf_bo *index);
   void (*slots)(void *, const struct pectin_vertex_slots *);
   void (*fixed)(void *, uint32_t slot, struct pectin_fixed_layout);
   /* Each draw split lends a fresh locked job until the split returns. */
   void *(*split)(void *, bool resources, bool *prepare);
   const struct pectin_completion_ops *completion;
   const struct pectin_variant_ops *variants;
   struct pectin_variant_draw (*selection)(void *);
   void (*log)(const char *, ...);
   void (*bind_texture)(void *, uint32_t unit, const struct pectin_tmu_binding *, const struct mf_surface *);
   /* Lend count pointer slots, separate from the descriptor list. A failed
    * prefix still belongs to the caller through Finish. */
   struct mf_bo **(*used)(void *, uint32_t count);
   void (*release_tables)(void *);
};
_Static_assert(sizeof(struct pectin_draw_ops) == 176 && _Alignof(struct pectin_draw_ops) == 8 &&
               offsetof(struct pectin_draw_ops, batch) == 0 && offsetof(struct pectin_draw_ops, perform) == 8 &&
               offsetof(struct pectin_draw_ops, limits) == 16 && offsetof(struct pectin_draw_ops, inputs) == 24 &&
               offsetof(struct pectin_draw_ops, tables) == 32 &&
               offsetof(struct pectin_draw_ops, arena) == 40 && offsetof(struct pectin_draw_ops, attach) == 48 &&
               offsetof(struct pectin_draw_ops, bindings) == 56 && offsetof(struct pectin_draw_ops, targets) == 64 &&
               offsetof(struct pectin_draw_ops, viewport) == 72 && offsetof(struct pectin_draw_ops, counter) == 80 &&
               offsetof(struct pectin_draw_ops, raster) == 88 &&
               offsetof(struct pectin_draw_ops, slots) == 96 && offsetof(struct pectin_draw_ops, fixed) == 104 &&
               offsetof(struct pectin_draw_ops, split) == 112 && offsetof(struct pectin_draw_ops, completion) == 120 &&
               offsetof(struct pectin_draw_ops, variants) == 128 && offsetof(struct pectin_draw_ops, selection) == 136 &&
               offsetof(struct pectin_draw_ops, log) == 144 &&
               offsetof(struct pectin_draw_ops, bind_texture) == 152 && offsetof(struct pectin_draw_ops, used) == 160 &&
               offsetof(struct pectin_draw_ops, release_tables) == 168,
               "pectin_draw_ops");
/* The pass's job can be replaced in place during a split. The compiler
 * accesses job, draw and jobs only while locked. The name and writable
 * error buffer remain live for early rejections before locking as well.
 * The state slot initially names the client state. Only stencil output
 * redirects it to the caller's disjoint draw-local copy. */
struct pectin_draw_recording {
   const struct mfrp_draw *source;
   struct mf_job *job;
   const struct mf_draw *draw;
   const uint32_t *jobs;
   const char *name;
   char *error;
   size_t size;
   struct mfrp_pipeline *pipeline;
   void *scratch;
   const struct mfrp_draw_state **state;
   struct mfrp_draw_state *stencil;
   bool *failed, *writes;
};
_Static_assert(sizeof(struct pectin_draw_recording) == 104 && _Alignof(struct pectin_draw_recording) == 8 &&
               offsetof(struct pectin_draw_recording, source) == 0 && offsetof(struct pectin_draw_recording, job) == 8 &&
               offsetof(struct pectin_draw_recording, draw) == 16 && offsetof(struct pectin_draw_recording, jobs) == 24 &&
               offsetof(struct pectin_draw_recording, name) == 32 &&
               offsetof(struct pectin_draw_recording, error) == 40 && offsetof(struct pectin_draw_recording, size) == 48 &&
               offsetof(struct pectin_draw_recording, pipeline) == 56 && offsetof(struct pectin_draw_recording, scratch) == 64 &&
               offsetof(struct pectin_draw_recording, state) == 72 && offsetof(struct pectin_draw_recording, stencil) == 80 &&
               offsetof(struct pectin_draw_recording, failed) == 88 && offsetof(struct pectin_draw_recording, writes) == 96,
               "pectin_draw_recording");
bool pectin_render_encode(struct pectin_draw_recording recording,
                          void *context, const struct pectin_draw_ops *ops,
                          void *request, const struct pectin_shadow_ops *);

/* Comparison archive only. The scripted fixture supplies every step. */
bool pectin_render_draw_batch(struct pectin_draw_batch batch, void *context,
                              void (*stencil)(void *, struct pectin_stencil_step),
                              uint32_t (*perform)(void *, uint8_t, uint32_t),
                              struct pectin_draw_budget (*budget)(void *));

_Static_assert(sizeof(((struct mf_fs_ms *)0)->blend[0]) == sizeof(struct pectin_shader_blend) &&
               offsetof(struct mf_fs_ms, blend[0].src_rgb) == offsetof(struct mf_fs_ms, blend) &&
               offsetof(struct mf_fs_ms, blend[0].dst_rgb) == offsetof(struct mf_fs_ms, blend) + 1 &&
               offsetof(struct mf_fs_ms, blend[0].op_rgb) == offsetof(struct mf_fs_ms, blend) + 2 &&
               offsetof(struct mf_fs_ms, blend[0].src_a) == offsetof(struct mf_fs_ms, blend) + 3 &&
               offsetof(struct mf_fs_ms, blend[0].dst_a) == offsetof(struct mf_fs_ms, blend) + 4 &&
               offsetof(struct mf_fs_ms, blend[0].op_a) == offsetof(struct mf_fs_ms, blend) + 5,
               "mf_fs_ms.blend");
_Static_assert(sizeof(struct pectin_vertex_format) == 3 && _Alignof(struct pectin_vertex_format) == 1 &&
               offsetof(struct pectin_vertex_format, kind) == 0 && offsetof(struct pectin_vertex_format, scaled) == 1 &&
               offsetof(struct pectin_vertex_format, components) == 2,
               "pectin_vertex_format");
_Static_assert(sizeof(struct mfrp_vertex_layout) == 12 && _Alignof(struct mfrp_vertex_layout) == 4 &&
               offsetof(struct mfrp_vertex_layout, stride) == 0 && offsetof(struct mfrp_vertex_layout, step_function) == 4 &&
               offsetof(struct mfrp_vertex_layout, step_rate) == 8,
               "mfrp_vertex_layout");
_Static_assert(sizeof(struct pectin_vertex_binding) == 16 && _Alignof(struct pectin_vertex_binding) == 4 &&
               offsetof(struct pectin_vertex_binding, stride) == 0 && offsetof(struct pectin_vertex_binding, divisor) == 4 &&
               offsetof(struct pectin_vertex_binding, buffers) == 8 && offsetof(struct pectin_vertex_binding, slot) == 13 &&
               offsetof(struct pectin_vertex_binding, fresh) == 14,
               "pectin_vertex_binding");
_Static_assert(sizeof(struct pectin_shader_blend) == 6 && _Alignof(struct pectin_shader_blend) == 1 &&
               offsetof(struct pectin_shader_blend, src_rgb) == 0 && offsetof(struct pectin_shader_blend, dst_rgb) == 1 &&
               offsetof(struct pectin_shader_blend, op_rgb) == 2 && offsetof(struct pectin_shader_blend, src_a) == 3 &&
               offsetof(struct pectin_shader_blend, dst_a) == 4 && offsetof(struct pectin_shader_blend, op_a) == 5,
               "pectin_shader_blend");
_Static_assert(sizeof(struct mfrp_color_desc) == 12 && _Alignof(struct mfrp_color_desc) == 4 &&
               offsetof(struct mfrp_color_desc, pixel_format) == 0 && offsetof(struct mfrp_color_desc, blend) == 4 &&
               offsetof(struct mfrp_color_desc, src_rgb) == 5 && offsetof(struct mfrp_color_desc, dst_rgb) == 6 &&
               offsetof(struct mfrp_color_desc, op_rgb) == 7 && offsetof(struct mfrp_color_desc, src_a) == 8 &&
               offsetof(struct mfrp_color_desc, dst_a) == 9 && offsetof(struct mfrp_color_desc, op_a) == 10 &&
               offsetof(struct mfrp_color_desc, write_mask) == 11,
               "mfrp_color_desc");
_Static_assert(sizeof(struct mf_draw_rt) == 8 && _Alignof(struct mf_draw_rt) == 1 &&
               offsetof(struct mf_draw_rt, blend) == 0 && offsetof(struct mf_draw_rt, src_rgb) == 1 &&
               offsetof(struct mf_draw_rt, dst_rgb) == 2 && offsetof(struct mf_draw_rt, mode_rgb) == 3 &&
               offsetof(struct mf_draw_rt, src_a) == 4 && offsetof(struct mf_draw_rt, dst_a) == 5 &&
               offsetof(struct mf_draw_rt, mode_a) == 6 && offsetof(struct mf_draw_rt, write_mask) == 7,
               "mf_draw_rt");
_Static_assert(sizeof(struct pectin_shader_io) == 3 && _Alignof(struct pectin_shader_io) == 1 &&
               offsetof(struct pectin_shader_io, writes_layer) == 0 && offsetof(struct pectin_shader_io, writes_point_size) == 1 &&
               offsetof(struct pectin_shader_io, reads_point_coord) == 2,
               "pectin_shader_io");
_Static_assert(sizeof(struct pectin_primitive) == 4 && _Alignof(struct pectin_primitive) == 1 &&
               offsetof(struct pectin_primitive, kind) == 0 && offsetof(struct pectin_primitive, layer_prim) == 1 &&
               offsetof(struct pectin_primitive, points) == 2 && offsetof(struct pectin_primitive, restart) == 3,
               "pectin_primitive");
_Static_assert(sizeof(struct mfrp_stencil_face) == 6 && _Alignof(struct mfrp_stencil_face) == 1 &&
               offsetof(struct mfrp_stencil_face, compare) == 0 && offsetof(struct mfrp_stencil_face, fail) == 1 &&
               offsetof(struct mfrp_stencil_face, depth_fail) == 2 && offsetof(struct mfrp_stencil_face, pass) == 3 &&
               offsetof(struct mfrp_stencil_face, read_mask) == 4 && offsetof(struct mfrp_stencil_face, write_mask) == 5,
               "mfrp_stencil_face");
_Static_assert(sizeof(struct mf_stencil_face) == 7 && _Alignof(struct mf_stencil_face) == 1 &&
               offsetof(struct mf_stencil_face, func) == 0 && offsetof(struct mf_stencil_face, fail_op) == 1 &&
               offsetof(struct mf_stencil_face, depth_fail_op) == 2 && offsetof(struct mf_stencil_face, pass_op) == 3 &&
               offsetof(struct mf_stencil_face, compare_mask) == 4 && offsetof(struct mf_stencil_face, write_mask) == 5 &&
               offsetof(struct mf_stencil_face, ref) == 6,
               "mf_stencil_face");

struct pectin_viewport {
   float viewport[6];
   uint32_t scissor[4]; /* half-open bounds */
   bool has_scissor, empty;
};

struct pectin_depth_stencil {
   bool depth_enable, depth_write, depth_bias_enable, depth_bounds_enable, stencil_enable;
};

struct pectin_stencil_faces {
   struct mf_stencil_face front, back;
   bool two_sided;
};

struct pectin_metal_raster {
   uint8_t cull_mode;
   bool front_ccw, provoking_first, wireframe, wirepoints;
   uint8_t index_type;
};

_Static_assert(sizeof(struct pectin_viewport) == 44 && _Alignof(struct pectin_viewport) == 4 &&
               offsetof(struct pectin_viewport, viewport) == 0 && offsetof(struct pectin_viewport, scissor) == 24 &&
               offsetof(struct pectin_viewport, has_scissor) == 40 && offsetof(struct pectin_viewport, empty) == 41,
               "pectin_viewport");
_Static_assert(sizeof(struct pectin_depth_stencil) == 5 && _Alignof(struct pectin_depth_stencil) == 1 &&
               offsetof(struct pectin_depth_stencil, depth_enable) == 0 &&
               offsetof(struct pectin_depth_stencil, depth_write) == 1 &&
               offsetof(struct pectin_depth_stencil, depth_bias_enable) == 2 &&
               offsetof(struct pectin_depth_stencil, depth_bounds_enable) == 3 &&
               offsetof(struct pectin_depth_stencil, stencil_enable) == 4, "pectin_depth_stencil");
_Static_assert(sizeof(struct pectin_stencil_faces) == 15 && _Alignof(struct pectin_stencil_faces) == 1 &&
               offsetof(struct pectin_stencil_faces, front) == 0 && offsetof(struct pectin_stencil_faces, back) == 7 &&
               offsetof(struct pectin_stencil_faces, two_sided) == 14, "pectin_stencil_faces");
_Static_assert(sizeof(struct pectin_metal_raster) == 6 && _Alignof(struct pectin_metal_raster) == 1 &&
               offsetof(struct pectin_metal_raster, cull_mode) == 0 && offsetof(struct pectin_metal_raster, front_ccw) == 1 &&
               offsetof(struct pectin_metal_raster, provoking_first) == 2 && offsetof(struct pectin_metal_raster, wireframe) == 3 &&
               offsetof(struct pectin_metal_raster, wirepoints) == 4 && offsetof(struct pectin_metal_raster, index_type) == 5,
               "pectin_metal_raster");
_Static_assert(MF_CULL_NONE == 0 && MF_CULL_FRONT == 1 && MF_CULL_BACK == 2 &&
               MF_INDEX_U16 == 0 && MF_INDEX_U32 == 1, "raster encodings");

/* Raster comparisons use the individual calls and native setters below. */
struct pectin_viewport pectin_render_viewport(const double viewport[6], bool enabled,
                                               uint32_t x, uint32_t y, uint32_t width, uint32_t height);
struct pectin_depth_stencil pectin_render_depth_stencil(bool has_depth, bool has_stencil, uint8_t compare,
                                                         bool write, bool bounds, bool stencil, float bias, float slope);
struct pectin_stencil_faces pectin_render_stencil_faces(struct mfrp_stencil_face front, struct mfrp_stencil_face back,
                                                         uint32_t front_ref, uint32_t back_ref);
struct pectin_metal_raster pectin_render_raster(uint8_t cull, uint8_t winding, bool last, uint8_t fill, uint8_t index_type);

/* Only the viewport and the selected scissor fields need to be initialized.
 * An empty scissor ends the draw before depth, visibility and buffer setup. */
static inline bool
rp_set_viewport(struct mf_draw *d, const struct mfrp_draw_state *st)
{
   const uint32_t width = st->has_scissor ? st->scissor[2] : 0;
   const uint32_t height = width ? st->scissor[3] : 0;
   const struct pectin_viewport v = pectin_render_viewport(st->viewport, st->has_scissor,
      height ? st->scissor[0] : 0, height ? st->scissor[1] : 0, width, height);
   d->vp_x = v.viewport[0];
   d->vp_y = v.viewport[1];
   d->vp_w = v.viewport[2];
   d->vp_h = v.viewport[3];
   d->vp_zmin = v.viewport[4];
   d->vp_zmax = v.viewport[5];
   d->has_scissor = v.has_scissor;
   d->sc_x0 = v.scissor[0];
   d->sc_y0 = v.scissor[1];
   d->sc_x1 = v.scissor[2];
   d->sc_y1 = v.scissor[3];
   return !v.empty;
}

static inline void
rp_set_depth_stencil(struct mf_draw *d, const struct mfrp_draw_state *st, bool has_depth, bool has_stencil)
{
   const struct pectin_depth_stencil zs = pectin_render_depth_stencil(
      has_depth, has_stencil, st->depth_compare, has_depth && st->depth_write, has_depth && st->depth_bounds,
      has_stencil && st->stencil_enabled, st->depth_bias, st->depth_slope);
   d->depth_enable = zs.depth_enable;
   d->depth_write = zs.depth_write;
   d->depth_func = st->depth_compare;
   d->depth_clamp = st->depth_clamp;
   d->depth_bias_enable = zs.depth_bias_enable;
   d->depth_bias_units = st->depth_bias;
   d->depth_bias_factor = st->depth_slope;
   d->depth_bias_limit = st->depth_bias_clamp;
   d->depth_bounds_enable = zs.depth_bounds_enable;
   d->depth_bounds_min = st->depth_bounds_min;
   d->depth_bounds_max = st->depth_bounds_max;
   d->stencil_enable = zs.stencil_enable;
   if (d->stencil_enable) {
      const struct pectin_stencil_faces faces = pectin_render_stencil_faces(
         st->stencil_front, st->stencil_back, st->stencil_ref_front, st->stencil_ref_back);
      d->stencil_front = faces.front;
      d->stencil_back = faces.back;
      d->stencil_two_sided = faces.two_sided;
   }
}

static inline void
rp_set_raster(struct mf_draw *d, const struct mfrp_draw_state *st, const struct mfrp_draw *dr)
{
   const struct pectin_metal_raster r = pectin_render_raster(st->cull_mode, st->winding, st->provoking_last,
                                                       st->fill_mode, dr->indexed ? dr->index_type : 0);
   d->cull_mode = r.cull_mode;
   d->front_ccw = r.front_ccw;
   d->provoking_first = r.provoking_first;
   d->wireframe = r.wireframe;
   d->wirepoints = r.wirepoints;
   d->index_type = r.index_type;
}

#endif
