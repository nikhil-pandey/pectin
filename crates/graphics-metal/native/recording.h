#pragma once
/* Private to PectinV3DRecEncoder. Start with zeroed storage. Only Rust
 * changes a recording's lists and every recorder disposes its own lists. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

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

// Only a parked command initializes this slot. Its command list still
// owns the event when the native runner installs the listener.
typedef struct {
    id event;
    uint64_t value;
} PectinMetalWait;

typedef struct {
    const PectinMetalRecordingOps *recording;
    uint64_t (*value)(id event);
    void (*signal)(id event, uint64_t value);
    double (*now)(void);
    id (*create)(id recorder, id buffer);
    void (*end)(id encoder);
} PectinMetalCommandOps;

typedef enum : uint32_t {
    PectinMetalComplete, PectinMetalBarrier, PectinMetalParked,
} PectinMetalProgress;

_Static_assert(sizeof(PectinMetalCommands) == 32 && _Alignof(PectinMetalCommands) == 8 &&
               offsetof(PectinMetalCommands, commands) == 0 && offsetof(PectinMetalCommands, current) == 24,
               "Metal command list");
_Static_assert(sizeof(PectinMetalWait) == 16 && _Alignof(PectinMetalWait) == 8 &&
               offsetof(PectinMetalWait, event) == 0 && offsetof(PectinMetalWait, value) == 8, "Metal wait");
_Static_assert(sizeof(PectinMetalCommandOps) == 48 && _Alignof(PectinMetalCommandOps) == 8 &&
               offsetof(PectinMetalCommandOps, recording) == 0 && offsetof(PectinMetalCommandOps, value) == 8 &&
               offsetof(PectinMetalCommandOps, signal) == 16 && offsetof(PectinMetalCommandOps, now) == 24 &&
               offsetof(PectinMetalCommandOps, create) == 32 && offsetof(PectinMetalCommandOps, end) == 40, "Metal deferred operations");
_Static_assert(sizeof(PectinMetalProgress) == 4 && PectinMetalComplete == 0 && PectinMetalBarrier == 1 &&
               PectinMetalParked == 2, "Metal command progress");

bool pectin_metal_enqueue(PectinMetalCommands *, const PectinMetalRecordingOps *, int kind,
                          id object, uint64_t value, int encoder_kind);
PectinMetalProgress pectin_metal_run(PectinMetalCommands *, const PectinMetalCommandOps *,
                                    id buffer, double *start, bool finished_pass, PectinMetalWait *wait);
void pectin_metal_discard(PectinMetalCommands *, const PectinMetalRecordingOps *);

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

void pectin_metal_queue_push(PectinMetalQueue *, PectinMetalQueueEntry *, id buffer);
void pectin_metal_queue_pop(PectinMetalQueue *, PectinMetalQueueEntry *);
bool pectin_metal_queue_first(const PectinMetalQueue *, const PectinMetalQueueEntry *, int deferring);
PectinMetalDecision pectin_metal_schedule(PectinMetalQueue *, PectinMetalQueueEvent, bool asynchronous);
