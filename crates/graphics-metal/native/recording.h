#pragma once
/* Private to the Metal encoders. Start with zeroed storage. Only Rust
 * changes a recording's lists and every recorder disposes its own lists. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// The direct BO identity may differ from the GPU mapping of a mirror.
typedef struct {
    uint32_t handle, va;
    bool no_copy, imported, heap;
} PectinMetalBacking;

struct rv_used_set;
struct rv_mirror_set;
_Static_assert(sizeof(PectinMetalBacking) == 12 && _Alignof(PectinMetalBacking) == 4 &&
               offsetof(PectinMetalBacking, handle) == 0 && offsetof(PectinMetalBacking, va) == 4 &&
               offsetof(PectinMetalBacking, no_copy) == 8 && offsetof(PectinMetalBacking, imported) == 9 &&
               offsetof(PectinMetalBacking, heap) == 10, "Metal buffer backing");
_Static_assert(sizeof(struct mfcs_buffer) == 48 && _Alignof(struct mfcs_buffer) == 8 &&
               offsetof(struct mfcs_buffer, handle) == 0 && offsetof(struct mfcs_buffer, va) == 4 &&
               offsetof(struct mfcs_buffer, offset) == 8 && offsetof(struct mfcs_buffer, size) == 12 &&
               offsetof(struct mfcs_buffer, bytes) == 16 && offsetof(struct mfcs_buffer, bytes_len) == 24 &&
               offsetof(struct mfcs_buffer, attr_stride) == 28 && offsetof(struct mfcs_buffer, surface_id) == 32 &&
               offsetof(struct mfcs_buffer, owned_bo) == 36 && offsetof(struct mfcs_buffer, contents) == 40,
               "Metal compiler buffer");
_Static_assert(MFRP_MAX_CONFIG == 64, "Metal fragment configuration storage");
uint8_t pectin_metal_fragment_config(uint8_t output[MFRP_MAX_CONFIG], const struct mfcs_buffer *binding,
                                     const void *bytes, size_t length);

bool pectin_metal_owned_buffer(PectinMetalBacking);
// All counted source buffers already have a successful GPU mapping.
void pectin_metal_note_mirrors(struct rv_mirror_set *, PectinV3DBuffer *const *, size_t count, bool window_server,
                               PectinMetalBacking (*backing)(PectinV3DBuffer *), id (*retain)(id));
typedef enum : uint8_t {
    PectinUploadCompute, PectinUploadApplication, PectinUploadWindow,
} PectinMetalUpload;

@class PectinV3DTexture;
typedef struct {
    PectinV3DTexture *const *colors, *const *resolves, *const *aspects;
    uint8_t store[MFRP_MAX_RTS], resolve[MFRP_MAX_RTS], depth, stencil;
} PectinMetalStores;

typedef struct {
    uint8_t *client;
    const uint8_t *mirror;
    size_t length;
} PectinMetalWriteback;

_Static_assert(sizeof(PectinMetalUpload) == 1 && PectinUploadCompute == 0 &&
               PectinUploadApplication == 1 && PectinUploadWindow == 2, "Metal upload scope");
_Static_assert(MFRP_MAX_RTS == 8 && sizeof(PectinMetalStores) == 48 && _Alignof(PectinMetalStores) == 8 &&
               offsetof(PectinMetalStores, colors) == 0 && offsetof(PectinMetalStores, resolves) == 8 &&
               offsetof(PectinMetalStores, aspects) == 16 && offsetof(PectinMetalStores, store) == 24 &&
               offsetof(PectinMetalStores, resolve) == 32 && offsetof(PectinMetalStores, depth) == 40 &&
               offsetof(PectinMetalStores, stencil) == 41, "Metal attachment stores");
_Static_assert(sizeof(PectinMetalWriteback) == 24 && _Alignof(PectinMetalWriteback) == 8 &&
               offsetof(PectinMetalWriteback, client) == 0 && offsetof(PectinMetalWriteback, mirror) == 8 &&
               offsetof(PectinMetalWriteback, length) == 16, "Metal mirror writeback");

void pectin_metal_upload_mirrors(struct rv_mirror_set *, PectinMetalUpload, void (*upload)(PectinV3DBuffer *));
// Supply stores only for an attachment-only pass. A successful begin lends
// two disjoint ranges under the native mirror lock until the matching end.
void pectin_metal_writeback(const struct rv_mirror_set *, const PectinMetalStores *,
                             bool (*begin)(id, bool attachment, PectinMetalWriteback *), void (*end)(void));
// Supply a successful mapping. Render also registers newly used mirrors here.
// Refresh the draw state's GPU pointer after every call, including a failed second allocation.
void pectin_metal_use_resource(struct rv_used_set *, struct rv_mirror_set *, id, PectinMetalBacking,
                               uint32_t handle, uint32_t va, bool window_server, id (*retain)(id));

// Application and compute bindings use the standard range. WindowServer
// additionally identifies shared surfaces, and exposes readable fragment
// bytes. Only its index buffer leaves the range open through the end of the BO.
typedef enum : uint32_t {
    PectinBufferStandard, PectinBufferWindowVertex, PectinBufferWindowFragment, PectinBufferWindowIndex,
} PectinMetalBufferRole;

typedef enum : uint32_t {
    PectinBufferOffset, PectinBufferStride,
} PectinMetalBufferChange;

typedef struct {
    PectinMetalBacking backing;
    uint32_t handle, va;
    PectinMetalBufferRole role;
    size_t offset, length;
    const void *contents;
    void *surface;
    bool window_server, mirrored;
} PectinMetalBufferMapping;

_Static_assert(sizeof(PectinMetalBufferRole) == 4 && PectinBufferStandard == 0 &&
               PectinBufferWindowVertex == 1 && PectinBufferWindowFragment == 2 && PectinBufferWindowIndex == 3,
               "Metal buffer role");
_Static_assert(sizeof(PectinMetalBufferChange) == 4 && PectinBufferOffset == 0 && PectinBufferStride == 1,
               "Metal buffer change");
_Static_assert(sizeof(PectinMetalBufferMapping) == 64 && _Alignof(PectinMetalBufferMapping) == 8 &&
               offsetof(PectinMetalBufferMapping, backing) == 0 && offsetof(PectinMetalBufferMapping, handle) == 12 &&
               offsetof(PectinMetalBufferMapping, va) == 16 && offsetof(PectinMetalBufferMapping, role) == 20 &&
               offsetof(PectinMetalBufferMapping, offset) == 24 && offsetof(PectinMetalBufferMapping, length) == 32 &&
               offsetof(PectinMetalBufferMapping, contents) == 40 && offsetof(PectinMetalBufferMapping, surface) == 48 &&
               offsetof(PectinMetalBufferMapping, window_server) == 56 && offsetof(PectinMetalBufferMapping, mirrored) == 57,
               "Metal buffer mapping");

struct mfcs_buffer pectin_metal_bind_buffer(struct rv_mirror_set *, id, PectinMetalBufferMapping,
                                           id (*retain)(id), uint32_t (*surface_id)(void *));
void pectin_metal_change_buffer(struct mfcs_buffer *, PectinMetalBufferChange, size_t);

typedef struct {
    uint32_t width, height;
    double viewport[6];
    uint32_t scissor[4];
    uint8_t has_scissor, cull_mode;
} PectinMetalRenderArea;

typedef struct {
    size_t primitive, start, count, instances, base_instance, index_type;
    intptr_t base_vertex;
    bool indexed, window;
} PectinMetalDirect;

_Static_assert(sizeof(MTLViewport) == 48 && _Alignof(MTLViewport) == 8 &&
               offsetof(MTLViewport, originX) == 0 && offsetof(MTLViewport, originY) == 8 &&
               offsetof(MTLViewport, width) == 16 && offsetof(MTLViewport, height) == 24 &&
               offsetof(MTLViewport, znear) == 32 && offsetof(MTLViewport, zfar) == 40, "Metal viewport");
_Static_assert(sizeof(MTLScissorRect) == 32 && _Alignof(MTLScissorRect) == 8 &&
               offsetof(MTLScissorRect, x) == 0 && offsetof(MTLScissorRect, y) == 8 &&
               offsetof(MTLScissorRect, width) == 16 && offsetof(MTLScissorRect, height) == 24, "Metal scissor");
_Static_assert(sizeof(PectinMetalRenderArea) == 80 && _Alignof(PectinMetalRenderArea) == 8 &&
               offsetof(PectinMetalRenderArea, width) == 0 && offsetof(PectinMetalRenderArea, height) == 4 &&
               offsetof(PectinMetalRenderArea, viewport) == 8 && offsetof(PectinMetalRenderArea, scissor) == 56 &&
               offsetof(PectinMetalRenderArea, has_scissor) == 72 && offsetof(PectinMetalRenderArea, cull_mode) == 73,
               "Metal draw area");
_Static_assert(sizeof(PectinMetalDirect) == 64 && _Alignof(PectinMetalDirect) == 8 &&
               offsetof(PectinMetalDirect, primitive) == 0 && offsetof(PectinMetalDirect, start) == 8 &&
               offsetof(PectinMetalDirect, count) == 16 && offsetof(PectinMetalDirect, instances) == 24 &&
               offsetof(PectinMetalDirect, base_instance) == 32 && offsetof(PectinMetalDirect, index_type) == 40 &&
               offsetof(PectinMetalDirect, base_vertex) == 48 && offsetof(PectinMetalDirect, indexed) == 56 &&
               offsetof(PectinMetalDirect, window) == 57, "Metal direct arguments");
_Static_assert(sizeof(struct mfrp_draw) == 80 && _Alignof(struct mfrp_draw) == 8 &&
               offsetof(struct mfrp_draw, primitive) == 0 && offsetof(struct mfrp_draw, vertex_start) == 4 &&
               offsetof(struct mfrp_draw, vertex_count) == 8 && offsetof(struct mfrp_draw, instance_count) == 12 &&
               offsetof(struct mfrp_draw, base_instance) == 16 && offsetof(struct mfrp_draw, indexed) == 20 &&
               offsetof(struct mfrp_draw, index_type) == 21 && offsetof(struct mfrp_draw, index) == 24 &&
               offsetof(struct mfrp_draw, base_vertex) == 72, "Metal direct draw");

PectinMetalRenderArea pectin_metal_render_area(uint32_t width, uint32_t height, size_t requested_width,
                                              size_t requested_height, const MTLViewport *, const MTLScissorRect *,
                                              bool cull_back);
// Only an index buffer supplies a mapping. A failed application mapping
// still describes the index range, with no mirror set to retain the buffer.
struct mfrp_draw pectin_metal_direct_draw(PectinMetalDirect, struct rv_mirror_set *, id,
                                          const PectinMetalBufferMapping *, id (*retain)(id),
                                          uint32_t (*surface_id)(void *));

typedef enum : uint32_t {
    PectinIndirectDispatch, PectinIndirectDraw, PectinIndirectIndexed,
} PectinMetalIndirect;

typedef struct {
    uint32_t words[5];
} PectinMetalArguments;

typedef struct {
    uint32_t width, height, depth;
    bool active;
} PectinMetalGrid;

typedef struct {
    size_t start;
    uint32_t count, instances;
    int32_t base_vertex;
    uint32_t base_instance;
} PectinMetalDraw;

_Static_assert(sizeof(PectinMetalIndirect) == 4 && PectinIndirectDispatch == 0 && PectinIndirectDraw == 1 &&
               PectinIndirectIndexed == 2, "Metal indirect command");
_Static_assert(sizeof(PectinMetalArguments) == 20 && _Alignof(PectinMetalArguments) == 4 &&
               offsetof(PectinMetalArguments, words) == 0, "Metal indirect arguments");
_Static_assert(sizeof(PectinMetalGrid) == 16 && _Alignof(PectinMetalGrid) == 4 &&
               offsetof(PectinMetalGrid, width) == 0 && offsetof(PectinMetalGrid, height) == 4 &&
               offsetof(PectinMetalGrid, depth) == 8 && offsetof(PectinMetalGrid, active) == 12,
               "Metal indirect dispatch");
_Static_assert(sizeof(PectinMetalDraw) == 24 && _Alignof(PectinMetalDraw) == 8 &&
               offsetof(PectinMetalDraw, start) == 0 && offsetof(PectinMetalDraw, count) == 8 &&
               offsetof(PectinMetalDraw, instances) == 12 && offsetof(PectinMetalDraw, base_vertex) == 16 &&
               offsetof(PectinMetalDraw, base_instance) == 20, "Metal indirect draw");

size_t pectin_metal_indirect_bytes(PectinMetalIndirect, size_t length, size_t offset);
PectinMetalGrid pectin_metal_indirect_dispatch(PectinMetalArguments);
PectinMetalDraw pectin_metal_indirect_draw(PectinMetalArguments, bool indexed, size_t index_type, size_t offset);

typedef struct {
    void *items;
    size_t count, capacity;
} PectinMetalList;

typedef struct {
    PectinMetalList calls, memory, objects;
    size_t *segments, segment_count;
} PectinMetalRecording;

// A borrowed projection from a parallel encoder. The owner retains each
// sub-encoder until the merge has taken its own references.
typedef struct {
    const PectinMetalRecording *recording;
    const char *error;
    bool ended;
} PectinMetalChild;

typedef struct {
    void *(*pointer)(id signature, id invocation, size_t index);
    size_t (*count)(id invocation, size_t index, bool range);
    void (*replace)(id invocation, size_t index, void *copy);
    void (*prepare)(id invocation);
    id (*retain)(id object);
    PectinMetalChild (*child)(id recorder);
} PectinMetalRecordingOps;

_Static_assert(sizeof(PectinMetalList) == 24 && _Alignof(PectinMetalList) == 8 &&
               offsetof(PectinMetalList, items) == 0 && offsetof(PectinMetalList, count) == 8 &&
               offsetof(PectinMetalList, capacity) == 16, "Metal recording list");
_Static_assert(sizeof(PectinMetalRecording) == 88 && _Alignof(PectinMetalRecording) == 8 &&
               offsetof(PectinMetalRecording, calls) == 0 && offsetof(PectinMetalRecording, memory) == 24 &&
               offsetof(PectinMetalRecording, objects) == 48 && offsetof(PectinMetalRecording, segments) == 72 &&
               offsetof(PectinMetalRecording, segment_count) == 80, "Metal recording");
_Static_assert(sizeof(PectinMetalChild) == 24 && _Alignof(PectinMetalChild) == 8 &&
               offsetof(PectinMetalChild, recording) == 0 && offsetof(PectinMetalChild, error) == 8 &&
               offsetof(PectinMetalChild, ended) == 16, "Metal sub-encoder");
_Static_assert(sizeof(PectinMetalRecordingOps) == 48 && _Alignof(PectinMetalRecordingOps) == 8 &&
               offsetof(PectinMetalRecordingOps, pointer) == 0 && offsetof(PectinMetalRecordingOps, count) == 8 &&
               offsetof(PectinMetalRecordingOps, replace) == 16 && offsetof(PectinMetalRecordingOps, prepare) == 24 &&
               offsetof(PectinMetalRecordingOps, retain) == 32 && offsetof(PectinMetalRecordingOps, child) == 40,
               "Metal recording messages");

// Zero-initialize per replay. The batch borrows calls held by the recorder.
// Send every reset before the first invocation. A zero count ends replay.
typedef struct {
    size_t call, segment;
} PectinMetalCursor;

typedef struct {
    const id *calls;
    size_t count, resets;
} PectinMetalBatch;

_Static_assert(sizeof(PectinMetalCursor) == 16 && _Alignof(PectinMetalCursor) == 8 &&
               offsetof(PectinMetalCursor, call) == 0 && offsetof(PectinMetalCursor, segment) == 8,
               "Metal replay cursor");
_Static_assert(sizeof(PectinMetalBatch) == 24 && _Alignof(PectinMetalBatch) == 8 &&
               offsetof(PectinMetalBatch, calls) == 0 && offsetof(PectinMetalBatch, count) == 8 &&
               offsetof(PectinMetalBatch, resets) == 16, "Metal replay batch");

// Return NULL on success, a borrowed diagnostic on failure. An empty diagnostic
// asks the caller to describe the unsupported argument or unended sub-encoder.
const char *pectin_metal_capture(PectinMetalRecording *, const PectinMetalRecordingOps *,
                                 id signature, id invocation, const char *name, size_t arguments, size_t *index);
const char *pectin_metal_merge(PectinMetalRecording *, const PectinMetalRecordingOps *,
                               const id *children, size_t count, id tail, bool failed, size_t *index);
PectinMetalBatch pectin_metal_replay(const PectinMetalRecording *, PectinMetalCursor *, bool render);
// Dispose a detached recording after releasing its calls, then its objects.
void pectin_metal_dispose(PectinMetalRecording *);

// Storage for the private operation list. Initialized to zero with its
// command buffer. The single runner owns the cursor through completion.
typedef struct {
    PectinMetalList commands;
    size_t current;
} PectinMetalCommands;

// A parked wait keeps its event until retry. For replay, signal or a
// satisfied wait, release the object after use and resume with AfterCommand.
typedef struct {
    id object;
    uint64_t value;
} PectinMetalPending;

typedef enum : uint32_t {
    PectinMetalComplete, PectinMetalBarrier, PectinMetalParked, PectinMetalSignal,
    PectinMetalReplay, PectinMetalSatisfied,
} PectinMetalProgress;

typedef enum : uint32_t {
    PectinMetalStart, PectinMetalAfterBarrier, PectinMetalAfterCommand,
} PectinMetalResume;

_Static_assert(sizeof(PectinMetalCommands) == 32 && _Alignof(PectinMetalCommands) == 8 &&
               offsetof(PectinMetalCommands, commands) == 0 && offsetof(PectinMetalCommands, current) == 24,
               "Metal command list");
_Static_assert(sizeof(PectinMetalPending) == 16 && _Alignof(PectinMetalPending) == 8 &&
               offsetof(PectinMetalPending, object) == 0 && offsetof(PectinMetalPending, value) == 8,
               "Metal pending command");
_Static_assert(sizeof(PectinMetalProgress) == 4 && PectinMetalComplete == 0 && PectinMetalBarrier == 1 &&
               PectinMetalParked == 2 && PectinMetalSignal == 3 && PectinMetalReplay == 4 &&
               PectinMetalSatisfied == 5, "Metal command progress");
_Static_assert(sizeof(PectinMetalResume) == 4 && PectinMetalStart == 0 && PectinMetalAfterBarrier == 1 &&
               PectinMetalAfterCommand == 2, "Metal command resumption");

bool pectin_metal_enqueue(PectinMetalCommands *, const PectinMetalRecordingOps *, int kind,
                          id object, uint64_t value, int encoder_kind);
PectinMetalProgress pectin_metal_run(PectinMetalCommands *, uint64_t (*value)(id),
                                    PectinMetalResume, PectinMetalPending *);
// Drain a detached list. Release each object before the next call.
bool pectin_metal_discard(PectinMetalCommands *, id *object);

// All three list operations require gEvLock. The detached nodes are
// transferred to the caller, which dispatches them after unlocking.
struct rv_ev_listen;
typedef enum : uint32_t {
    PectinWatchStop, PectinWatchRetry, PectinWatchWait,
} PectinMetalWatch;
_Static_assert(sizeof(PectinMetalWatch) == 4 && PectinWatchStop == 0 && PectinWatchRetry == 1 &&
               PectinWatchWait == 2, "Metal shared event watcher");

bool pectin_metal_listen(struct rv_ev_listen **, struct rv_ev_listen *, bool shared, bool watching);
struct rv_ev_listen *pectin_metal_ready_listeners(struct rv_ev_listen **, id event, volatile uint64_t *value);
PectinMetalWatch pectin_metal_watch(const struct rv_ev_listen *, id event, uint64_t current);

// Only the WindowServer recording path holds IOSurfaces through GPU completion.
bool pectin_metal_hold(PectinMetalList *, void *surface, void *(*retain)(void *), void (*increment)(void *));
void pectin_metal_release_held(PectinMetalList *, void (*decrement)(void *), void (*release)(void *));

// Zeroed ivars in stationary command buffers and queues. Each entry owns
// the buffer and queue references taken before push. Pop transfers both to
// the native caller. Read and change the links and readiness under the lock.
typedef struct PectinMetalQueueEntry {
    struct PectinMetalQueueEntry *next;
    id buffer;
    bool ready;
} PectinMetalQueueEntry;

typedef struct {
    bool running, kick, posted;
} PectinMetalScheduler;

typedef struct {
    PectinMetalQueueEntry *head, *tail;
    PectinMetalScheduler scheduler;
} PectinMetalQueue;

typedef enum : uint32_t {
    PectinQueueRequest, PectinQueueRun, PectinQueueScan, PectinQueueStalled,
} PectinMetalQueueEvent;

typedef enum : uint32_t {
    PectinQueueIdle, PectinQueuePost, PectinQueueStart, PectinQueueInspect, PectinQueueRetry, PectinQueueStop,
} PectinMetalQueueAction;

typedef struct {
    id buffer;
    PectinMetalQueueAction action;
} PectinMetalDecision;

_Static_assert(sizeof(PectinMetalQueueEntry) == 24 && _Alignof(PectinMetalQueueEntry) == 8 &&
               offsetof(PectinMetalQueueEntry, next) == 0 && offsetof(PectinMetalQueueEntry, buffer) == 8 &&
               offsetof(PectinMetalQueueEntry, ready) == 16, "Metal queue entry");
_Static_assert(sizeof(PectinMetalScheduler) == 3 && _Alignof(PectinMetalScheduler) == 1 &&
               offsetof(PectinMetalScheduler, running) == 0 && offsetof(PectinMetalScheduler, kick) == 1 &&
               offsetof(PectinMetalScheduler, posted) == 2, "Metal scheduler");
_Static_assert(sizeof(PectinMetalQueue) == 24 && _Alignof(PectinMetalQueue) == 8 &&
               offsetof(PectinMetalQueue, head) == 0 && offsetof(PectinMetalQueue, tail) == 8 &&
               offsetof(PectinMetalQueue, scheduler) == 16, "Metal queue");
_Static_assert(sizeof(PectinMetalDecision) == 16 && _Alignof(PectinMetalDecision) == 8 &&
               offsetof(PectinMetalDecision, buffer) == 0 && offsetof(PectinMetalDecision, action) == 8,
               "Metal queue decision");
_Static_assert(sizeof(PectinMetalQueueEvent) == 4 && PectinQueueRequest == 0 && PectinQueueRun == 1 &&
               PectinQueueScan == 2 && PectinQueueStalled == 3, "Metal queue events");
_Static_assert(sizeof(PectinMetalQueueAction) == 4 && PectinQueueIdle == 0 && PectinQueuePost == 1 &&
               PectinQueueStart == 2 && PectinQueueInspect == 3 && PectinQueueRetry == 4 && PectinQueueStop == 5,
               "Metal queue actions");

typedef enum : uint32_t {
    PectinRequestEncode, PectinRequestForce, PectinRequestWait, PectinRequestSignal,
} PectinMetalCommandRequest;

typedef struct {
    uint64_t current, target;
    size_t status;
    int signals;
    PectinMetalCommandRequest request;
    bool window_server, recording, has_queue;
} PectinMetalAdmission;

typedef enum : uint32_t {
    PectinInspectQueue, PectinImmediate, PectinRecord, PectinHoldSignal, PectinIgnoreWait,
} PectinMetalDisposition;

typedef struct {
    PectinMetalDisposition disposition;
    bool begin, unreached;
} PectinMetalChoice;

_Static_assert(sizeof(PectinMetalCommandRequest) == 4 && PectinRequestEncode == 0 && PectinRequestForce == 1 &&
               PectinRequestWait == 2 && PectinRequestSignal == 3, "Metal recording request");
_Static_assert(sizeof(PectinMetalAdmission) == 40 && _Alignof(PectinMetalAdmission) == 8 &&
               offsetof(PectinMetalAdmission, current) == 0 && offsetof(PectinMetalAdmission, target) == 8 &&
               offsetof(PectinMetalAdmission, status) == 16 && offsetof(PectinMetalAdmission, signals) == 24 &&
               offsetof(PectinMetalAdmission, request) == 28 && offsetof(PectinMetalAdmission, window_server) == 32 &&
               offsetof(PectinMetalAdmission, recording) == 33 && offsetof(PectinMetalAdmission, has_queue) == 34,
               "Metal command admission");
_Static_assert(sizeof(PectinMetalDisposition) == 4 && PectinInspectQueue == 0 && PectinImmediate == 1 &&
               PectinRecord == 2 && PectinHoldSignal == 3 && PectinIgnoreWait == 4, "Metal command disposition");
_Static_assert(sizeof(PectinMetalChoice) == 8 && _Alignof(PectinMetalChoice) == 4 &&
               offsetof(PectinMetalChoice, disposition) == 0 && offsetof(PectinMetalChoice, begin) == 4 &&
               offsetof(PectinMetalChoice, unreached) == 5, "Metal command choice");

void pectin_metal_queue_push(PectinMetalQueue *, PectinMetalQueueEntry *, id buffer);
void pectin_metal_queue_pop(PectinMetalQueue *, PectinMetalQueueEntry *);
// Start with null pointers. InspectQueue requests a second call with both pointers under the queue lock.
PectinMetalChoice pectin_metal_admit(PectinMetalAdmission, const PectinMetalQueue *,
                                     const PectinMetalQueueEntry *, int deferring);
PectinMetalDecision pectin_metal_schedule(PectinMetalQueue *, PectinMetalQueueEvent, bool asynchronous);
