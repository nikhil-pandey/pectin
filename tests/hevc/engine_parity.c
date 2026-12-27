// Run the native and Rust queues against the same callbacks, V3D transport
// and synthetic decoder workload. No physical hardware or media is needed.
#include "media/hevc/src/engine.h"
#include "decoder_samples.h"
#ifdef __APPLE__
#include <IOKit/IOKitLib.h>
#else
#include "IOKit/IOKitLib.h"
mach_port_t mach_task_self_ = 1;
#endif
#include <assert.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

_Static_assert(sizeof(pthread_attr_t) <= 64 && _Alignof(pthread_attr_t) <= 8, "pthread attributes");
_Static_assert(sizeof(pthread_t) == 8, "thread identity");
#ifdef __APPLE__
_Static_assert(PTHREAD_CREATE_DETACHED == 2 && QOS_CLASS_USER_INITIATED == 0x19 && CLOCK_UPTIME_RAW == 8, "Darwin");
#else
_Static_assert(PTHREAD_CREATE_DETACHED == 1 && CLOCK_MONOTONIC == 1, "Linux");
#endif
_Static_assert(sizeof(struct mhe_client) == 64 && _Alignof(struct mhe_client) == 8, "callback table");
_Static_assert(sizeof(struct mhe_info) == 16 && offsetof(struct mhe_info, full_range) == 12, "format");
_Static_assert(sizeof(enum mhe_status) == 4 && MHE_OK == 0 && MHE_SKIPPED == 1 && MHE_LEADING == 2 &&
    MHE_DAMAGED == 3 && MHE_NO_REFERENCE == 4 && MHE_UNSUPPORTED == 5 && MHE_DEAD == 6 && MHE_TAKEN_OVER == 7,
    "decode status");
#define OFFSET(field, offset) _Static_assert(offsetof(struct mhe_client, field) == offset, #field)
OFFSET(context, 0);
OFFSET(take, 8);
OFFSET(emit, 16);
OFFSET(software_open, 24);
OFFSET(software_give, 32);
OFFSET(software_take, 40);
OFFSET(software_close, 48);
OFFSET(note, 56);

#define API(X) X(mhe_probe) X(mhe_create) X(mhe_create_software) X(mhe_parameters) X(mhe_decode) \
               X(mhe_in_software) X(mhe_finish) X(mhe_destroy) X(mhe_available)
#define DECLARE(name) extern __typeof__(name) native_##name;
API(DECLARE)
#define MEMBER(name) __typeof__(&name) name;
struct api { API(MEMBER) };
#define NATIVE(name) native_##name,
#define RUST(name) name,
static const struct api original = {API(NATIVE)}, replacement = {API(RUST)};

enum { MAX_CALLS = 512, MAX_BUFFERS = MH_MAX_FRAMES + MH_MAX_BITSTREAMS + 1 };
struct trace {
    unsigned submissions, waits, sessions, closes, maps, unmaps;
    unsigned soft_opens, soft_closes, gives, takes, emits, notes;
    uint64_t given[MAX_CALLS], emitted[MAX_CALLS];
    int reasons[MAX_CALLS];
    uint8_t commands[128 * 1024];
    size_t bytes;
};

static struct trace *trace;
static struct {
    void *storage[MAX_BUFFERS];
    size_t size[MAX_BUFFERS];
    struct mh_open open;
    uint32_t state;
    unsigned busy, fail_map, allocated;
    bool unavailable;
} device;

static void record(const void *message, size_t n) {
    assert(trace->bytes + n <= sizeof trace->commands);
    memcpy(trace->commands + trace->bytes, message, n);
    trace->bytes += n;
}

CFMutableDictionaryRef IOServiceMatching(const char *name) {
    assert(!strcmp(name, "PectinV3DAccelerator"));
    return (CFMutableDictionaryRef)&device;
}
io_service_t IOServiceGetMatchingService(mach_port_t port, CFDictionaryRef dict) {
    return device.unavailable ? 0 : 11;
}
kern_return_t IOServiceOpen(io_service_t service, task_port_t task, uint32_t type, io_connect_t *connection) {
    assert(service == 11);
    *connection = 12;
    return 0;
}
kern_return_t IOObjectRelease(io_object_t service) { return 0; }
kern_return_t IOServiceClose(io_connect_t connection) {
    assert(connection == 12 && !device.allocated);
    return 0;
}
kern_return_t IOConnectCallStructMethod(mach_port_t connection, uint32_t selector, const void *in,
                                        size_t size, void *out, size_t *bytes) {
    assert(selector == MH_SEL_QUERY && *bytes == sizeof(struct mh_caps));
    struct mh_caps caps = {MH_VERSION, 1, 4096, 4096, 8912896, 10, 4, 0};
    memcpy(out, &caps, sizeof caps);
    return 0;
}
kern_return_t IOConnectCallMethod(mach_port_t connection, uint32_t selector, const uint64_t *in,
                                  uint32_t inputs, const void *message, size_t size, uint64_t *out,
                                  uint32_t *count, void *output, size_t *bytes) {
    assert(connection == 12 && *count == 1);
    if (selector == MH_SEL_OPEN) {
        assert(size == sizeof device.open);
        memcpy(&device.open, message, size);
        assert(device.open.frames > 1 && device.open.bitstreams == MH_MAX_BITSTREAMS);
        record(message, size);
        *out = ++trace->sessions;
        return 0;
    }
    assert(selector == MH_SEL_SUBMIT && size >= sizeof(struct mh_job));
    const struct mh_job *job = message;
    assert(size == sizeof *job + 8 * job->fifo_entries);
    assert(job->session == trace->sessions && job->bitstream < device.open.bitstreams);
    if (device.busy) { --device.busy; return kIOReturnBusy; }
    unsigned bo = device.open.bitstream_bo[job->bitstream];
    assert(job->bitstream_bytes <= device.size[bo]);
    record(message, size);
    record(device.storage[bo], job->bitstream_bytes);
    *out = ++trace->submissions;
    return 0;
}
kern_return_t IOConnectCallScalarMethod(mach_port_t connection, uint32_t selector, const uint64_t *in,
                                        uint32_t inputs, uint64_t *out, uint32_t *count) {
    assert(connection == 12);
    if (selector == MH_SEL_WAIT) {
        assert(inputs == 3 && *count == 2 && (in[2] == 0 || in[2] == 50000));
        ++trace->waits;
        out[0] = device.state;
        out[1] = 50;
    } else if (selector == MH_SEL_CLOSE) {
        ++trace->closes;
    } else if (selector == 2) {
        unsigned handle = ++device.allocated;
        assert(handle < MAX_BUFFERS && !device.storage[handle]);
        device.size[handle] = *in;
        out[0] = handle;
    } else if (selector == 3) {
        assert(!device.storage[*in] && device.allocated);
        --device.allocated;
    } else {
        assert(selector == 7 && device.storage[*in]);
    }
    return 0;
}
kern_return_t IOConnectMapMemory64(io_connect_t connection, uint32_t handle, task_port_t task,
                                   mach_vm_address_t *address, mach_vm_size_t *size, IOOptionBits options) {
    if (handle == device.fail_map) return kIOReturnNoResources;
    *size = device.size[handle];
    device.storage[handle] = calloc(1, *size);
    assert(device.storage[handle]);
    *address = (uintptr_t)device.storage[handle];
    ++trace->maps;
    return 0;
}
kern_return_t IOConnectUnmapMemory64(io_connect_t connection, uint32_t handle, task_port_t task,
                                     mach_vm_address_t address) {
    assert((uintptr_t)device.storage[handle] == address);
    free(device.storage[handle]);
    device.storage[handle] = NULL;
    ++trace->unmaps;
    return 0;
}

struct context {
    const struct api *api;
    struct mhe *engine;
    bool nested, refuse, hidden[MAX_CALLS];
};

static void *take(void *context, void *token, const struct sand_picture *s, uint32_t full_range) {
    assert(s->base && s->bytes && s->pitch && s->chroma && !s->x && !s->y);
    assert(s->width == 256 && s->height == 128 && s->depth == device.open.depth);
    ++trace->takes;
    return token;
}
static void *software_open(void *context, const struct kept *first) {
    struct context *c = context;
    assert(first->sets && first->length == 1);
    if (c->refuse) return NULL;
    ++trace->soft_opens;
    return context;
}
static void software_close(void *context) { ++trace->soft_closes; }
static void software_give(void *session, struct kept *k, bool hidden, bool reset) {
    struct context *c = session;
    assert(k->sets && k->number < MAX_CALLS && trace->gives < MAX_CALLS);
    c->hidden[k->number] = hidden;
    trace->given[trace->gives++] = (k->number << 16) | (k->depth << 8) | (hidden << 1) | reset;
}
static void *software_take(void *context, void *session, struct kept *k, enum mhe_status *status) {
    struct context *c = context;
    assert(c == session);
    *status = k->kind == KEPT_RASL ? MHE_NO_REFERENCE : MHE_OK;
    return c->hidden[k->number] || *status ? NULL : context;
}
static void note(const char *what, int value) {
    assert(what && trace->notes < MAX_CALLS);
    trace->reasons[trace->notes++] = value;
}
static void decode(struct context *c, unsigned token, const uint8_t *nal, size_t size, unsigned flags) {
    uint8_t data[256];
    assert(size && size < sizeof data);
    data[0] = (uint8_t)size;
    memcpy(data + 1, nal, size);
    assert(c->api->mhe_decode(c->engine, data, size + 1, (void *)(uintptr_t)token, MHE_NO_TIME, flags) == MHE_OK);
}
#define SEND(c, token, nal, flags) decode(c, token, nal, sizeof nal, flags)

static void emit(void *context, void *token, enum mhe_status status, void *taken, bool async) {
    struct context *c = context;
    assert(trace->emits < MAX_CALLS);
    trace->emitted[trace->emits++] = ((uintptr_t)token << 8) | (status << 2) | (async << 1) | !!taken;
    if (c->nested) {
        c->nested = false;
        assert(c->api->mhe_in_software(c->engine));
        SEND(c, 55, pframe, MHE_HIDDEN);
        c->api->mhe_finish(c->engine);
    }
}

static size_t header(uint8_t *out, const uint8_t *sps, size_t n) {
    memset(out, 0, 23);
    out[0] = 1;
    out[22] = 3;
    size_t at = 23;
    const uint8_t *parts[] = {vps, sps, pps};
    const size_t sizes[] = {sizeof vps, n, sizeof pps};
    for (unsigned i = 0; i < 3; ++i) {
        out[at++] = 32 + i;
        out[at++] = 0;
        out[at++] = 1;
        out[at++] = 0;
        out[at++] = sizes[i];
        memcpy(out + at, parts[i], sizes[i]);
        at += sizes[i];
    }
    return at;
}

static void workload(const struct api *api, struct trace *result) {
    trace = result;
    memset(&device, 0, sizeof device);
    device.state = MH_DONE;
    struct context c = {.api = api};
    struct mhe_client client = {&c, take, emit, software_open, software_give, software_take, software_close, note};
    uint8_t data[256];
    size_t size = header(data, sps8, sizeof sps8);
    struct mhe_info info = {0};
    for (size_t i = 0; i < size; ++i) {
        assert(api->mhe_probe(data, i, &info) == MHE_UNSUPPORTED);
        assert(!info.width);
    }
    assert(api->mhe_probe(data, size, &info) == MHE_OK);
    assert(info.width == 256 && info.height == 128 && info.depth == 8);
    data[21] = 2;
    assert(api->mhe_probe(data, size, &info) == MHE_UNSUPPORTED);
    data[21] = 0;
    device.unavailable = true;
    assert(!api->mhe_available() && api->mhe_create(data, size, &client, &c.engine) == MHE_UNSUPPORTED);
    device.unavailable = false;
    assert(api->mhe_available());
    device.fail_map = 3;
    assert(api->mhe_create(data, size, &client, &c.engine) == MHE_UNSUPPORTED && !c.engine);
    device.fail_map = 0;
    assert(api->mhe_create(data, size, &client, &c.engine) == MHE_OK);
    assert(!api->mhe_in_software(c.engine));
    device.busy = 1;
    SEND(&c, 1, idr, 0);
    SEND(&c, 2, pframe, MHE_HIDDEN);
    device.state = MH_ERROR;
    SEND(&c, 3, bframe, 0);
    assert(api->mhe_in_software(c.engine) && trace->gives == 3);
    device.state = MH_DONE;
    SEND(&c, 4, idr, MHE_RESET);
    assert(!api->mhe_in_software(c.engine));
    size = header(data, sps10, sizeof sps10);
    assert(api->mhe_parameters(c.engine, data, size - 1) == MHE_UNSUPPORTED);
    assert(api->mhe_parameters(c.engine, data, size) == MHE_OK);
    SEND(&c, 5, idr, MHE_RESET);
    assert(device.open.depth == 10);
    device.state = MH_PENDING;
    SEND(&c, 6, pframe, 0);
    assert(api->mhe_in_software(c.engine));
    device.state = MH_DONE;
    SEND(&c, 7, idr, MHE_RESET);
    assert(!api->mhe_in_software(c.engine));
    device.state = MH_TIMEOUT;
    SEND(&c, 8, pframe, 0);
    device.state = MH_DONE;
    SEND(&c, 9, idr, MHE_RESET);
    assert(api->mhe_in_software(c.engine));
    api->mhe_destroy(c.engine);
    c.engine = NULL;

    c.refuse = true;
    assert(api->mhe_create_software(data, size, &client, &c.engine) == MHE_UNSUPPORTED);
    c.refuse = false;
    assert(api->mhe_create_software(data, size, &client, &c.engine) == MHE_OK);
    SEND(&c, 10, pframe, MHE_RESET);
    c.nested = true;
    SEND(&c, 11, idr, 0);
    const uint8_t rasl[] = {16, 1, 0x80};
    SEND(&c, 12, rasl, 0);
    SEND(&c, 13, pps, 0);
    const uint8_t broken[] = {8, 1};
    assert(api->mhe_decode(c.engine, broken, sizeof broken, (void *)14, 0, 0) == MHE_OK);
    for (unsigned i = 0; i < 150; ++i)
        SEND(&c, 100 + i, pframe, MHE_ASYNCHRONOUS | (i % 3 ? 0 : MHE_HIDDEN));
    api->mhe_finish(c.engine);
    api->mhe_destroy(c.engine);
    assert(trace->emits == 165 && trace->maps == trace->unmaps);
    assert(trace->soft_opens == trace->soft_closes && trace->sessions == trace->closes);
}

int main(void) {
    static struct trace expected, actual;
    workload(&original, &expected);
    workload(&replacement, &actual);
    assert(!memcmp(&expected, &actual, sizeof expected));
    printf("HEVC engine matched for %u emits, %u software submissions, %u hardware jobs and %zu command/input bytes\n",
           actual.emits, actual.gives, actual.submissions, actual.bytes);
    return 0;
}
