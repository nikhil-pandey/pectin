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
               "Metal indirect buffer");

bool pectin_metal_owned_buffer(PectinMetalBacking);
void pectin_metal_note_mirror(struct rv_mirror_set *, id, PectinMetalBacking, bool window_server, bool mirrored,
                              id (*retain)(id));
// Refresh the draw state's GPU pointer after every call, including a failed second allocation.
bool pectin_metal_use_resource(struct rv_used_set *, id, PectinMetalBacking, uint32_t handle, uint32_t va,
                               id (*retain)(id));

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
    void (*release)(id object);
    PectinMetalChild (*child)(id recorder);
    void (*reset)(id encoder);
    void (*invoke)(id invocation, id encoder);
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
_Static_assert(sizeof(PectinMetalRecordingOps) == 72 && _Alignof(PectinMetalRecordingOps) == 8 &&
               offsetof(PectinMetalRecordingOps, pointer) == 0 && offsetof(PectinMetalRecordingOps, count) == 8 &&
               offsetof(PectinMetalRecordingOps, replace) == 16 && offsetof(PectinMetalRecordingOps, prepare) == 24 &&
               offsetof(PectinMetalRecordingOps, retain) == 32 && offsetof(PectinMetalRecordingOps, release) == 40 &&
               offsetof(PectinMetalRecordingOps, child) == 48 && offsetof(PectinMetalRecordingOps, reset) == 56 &&
               offsetof(PectinMetalRecordingOps, invoke) == 64, "Metal recording messages");

// Return NULL on success, a borrowed diagnostic on failure. An empty diagnostic
// asks the caller to describe the unsupported argument or unended sub-encoder.
const char *pectin_metal_capture(PectinMetalRecording *, const PectinMetalRecordingOps *,
                                 id signature, id invocation, const char *name, size_t arguments, size_t *index);
const char *pectin_metal_merge(PectinMetalRecording *, const PectinMetalRecordingOps *,
                               const id *children, size_t count, id tail, bool failed, size_t *index);
void pectin_metal_replay(const PectinMetalRecording *, const PectinMetalRecordingOps *, id encoder, bool render);
void pectin_metal_dispose(PectinMetalRecording *, const PectinMetalRecordingOps *);

// Storage for the private operation list. Initialized to zero with its
// command buffer. The single runner owns the cursor through completion.
typedef struct {
    PectinMetalList commands;
    size_t current;
} PectinMetalCommands;

// Parked waits and pending signals lend the event to the native runner.
// The command still owns its event until the runner resumes.
typedef struct {
    id event;
    uint64_t value;
} PectinMetalPendingEvent;

typedef struct {
    const PectinMetalRecordingOps *recording;
    uint64_t (*value)(id event);
    double (*now)(void);
    id (*create)(id recorder, id buffer);
    void (*end)(id encoder);
} PectinMetalCommandOps;

typedef enum : uint32_t {
    PectinMetalComplete, PectinMetalBarrier, PectinMetalParked, PectinMetalSignal,
} PectinMetalProgress;

typedef enum : uint32_t {
    PectinMetalStart, PectinMetalAfterBarrier, PectinMetalAfterSignal,
} PectinMetalResume;

_Static_assert(sizeof(PectinMetalCommands) == 32 && _Alignof(PectinMetalCommands) == 8 &&
               offsetof(PectinMetalCommands, commands) == 0 && offsetof(PectinMetalCommands, current) == 24,
               "Metal command list");
_Static_assert(sizeof(PectinMetalPendingEvent) == 16 && _Alignof(PectinMetalPendingEvent) == 8 &&
               offsetof(PectinMetalPendingEvent, event) == 0 && offsetof(PectinMetalPendingEvent, value) == 8,
               "Metal pending event");
_Static_assert(sizeof(PectinMetalCommandOps) == 40 && _Alignof(PectinMetalCommandOps) == 8 &&
               offsetof(PectinMetalCommandOps, recording) == 0 && offsetof(PectinMetalCommandOps, value) == 8 &&
               offsetof(PectinMetalCommandOps, now) == 16 && offsetof(PectinMetalCommandOps, create) == 24 &&
               offsetof(PectinMetalCommandOps, end) == 32, "Metal deferred operations");
_Static_assert(sizeof(PectinMetalProgress) == 4 && PectinMetalComplete == 0 && PectinMetalBarrier == 1 &&
               PectinMetalParked == 2 && PectinMetalSignal == 3, "Metal command progress");
_Static_assert(sizeof(PectinMetalResume) == 4 && PectinMetalStart == 0 && PectinMetalAfterBarrier == 1 &&
               PectinMetalAfterSignal == 2, "Metal command resumption");

bool pectin_metal_enqueue(PectinMetalCommands *, const PectinMetalRecordingOps *, int kind,
                          id object, uint64_t value, int encoder_kind);
PectinMetalProgress pectin_metal_run(PectinMetalCommands *, const PectinMetalCommandOps *,
                                    id buffer, double *start, PectinMetalResume, PectinMetalPendingEvent *);
void pectin_metal_discard(PectinMetalCommands *, const PectinMetalRecordingOps *);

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
