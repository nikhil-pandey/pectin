// Verify every argument before returning the scripted response.
#include "kern_iokit.h"
#include <IOKit/IOKitLib.h>
#include <assert.h>
#include <string.h>

#ifndef __APPLE__
mach_port_t mach_task_self_ = 812;
#endif

const int32_t busy_codes[] = {kIOReturnBusy, kIOReturnNoResources, kIOReturnNoSpace};
const int32_t pending_codes[] = {kIOReturnTimeout, kIOReturnAborted};
struct response reply;
static char calls[128];
static int matching;

static void record(const char *name) {
    assert(strlen(calls) + strlen(name) + 2 <= sizeof calls);
    if (*calls) strcat(calls, " ");
    strcat(calls, name);
}

void check_calls(const char *expected) {
    assert(strcmp(calls, expected) == 0);
    *calls = 0;
}

CFMutableDictionaryRef IOServiceMatching(const char *name) {
    assert(strcmp(name, "PectinV3DAccelerator") == 0);
    record("match");
    return (CFMutableDictionaryRef)&matching;
}

io_service_t IOServiceGetMatchingService(mach_port_t port, CFDictionaryRef dict) {
    assert(!port && dict == (CFDictionaryRef)&matching);
    record("lookup");
    return reply.service;
}

kern_return_t IOServiceOpen(io_service_t service, task_port_t task, uint32_t type, io_connect_t *connection) {
    assert(service == SERVICE && task == mach_task_self() && !type && !*connection);
    record("open");
    *connection = reply.connection;
    return reply.status;
}

kern_return_t IOObjectRelease(io_object_t service) {
    assert(service == SERVICE);
    record("release");
    return 0;
}

kern_return_t IOServiceClose(io_connect_t connection) {
    assert(connection == CONNECTION);
    record("disconnect");
    return reply.status;
}

kern_return_t IOConnectCallStructMethod(mach_port_t connection, uint32_t selector, const void *in, size_t size,
                                        void *out, size_t *bytes) {
    assert(connection == CONNECTION && selector == MH_SEL_QUERY && !in && !size);
    assert(*bytes == sizeof reply.caps && reply.caps_bytes <= *bytes);
    assert(!memcmp(out, &(struct mh_caps){0}, *bytes));
    record("query");
    memcpy(out, &reply.caps, reply.caps_bytes);
    *bytes = reply.caps_bytes;
    return reply.status;
}

kern_return_t IOConnectCallMethod(mach_port_t connection, uint32_t selector, const uint64_t *in, uint32_t inputs,
                                  const void *message, size_t size, uint64_t *out, uint32_t *count,
                                  void *output_struct, size_t *output_size) {
    assert(connection == CONNECTION && !in && !inputs && *count == 1 && !output_struct && !output_size);
    assert(size == reply.message_size && !memcmp(message, reply.message, size));
    assert(selector == MH_SEL_OPEN || selector == MH_SEL_SUBMIT);
    record(selector == MH_SEL_OPEN ? "session" : "submit");
    *out = reply.output[0];
    *count = reply.count;
    return reply.status;
}

kern_return_t IOConnectCallScalarMethod(mach_port_t connection, uint32_t selector, const uint64_t *in, uint32_t inputs,
                                        uint64_t *out, uint32_t *count) {
    assert(connection == CONNECTION);
    if (selector == MH_SEL_WAIT) {
        assert(inputs == 3 && in[0] == SESSION && in[1] == SERIAL && in[2] == reply.timeout);
        assert(*count == 2 && !out[0] && !out[1]);
        record("wait");
        memcpy(out, reply.output, sizeof reply.output);
        *count = reply.count;
    } else if (selector == 2) {
        assert(inputs == 1 && *in == REQUEST_BYTES && *count == 3 && !out[0] && !out[1] && !out[2]);
        record("create");
        out[0] = reply.handle;
        out[1] = 1234;
        out[2] = 5678;
    } else {
        assert(inputs == 1 && !out && !count);
        if (selector == MH_SEL_CLOSE) {
            assert(*in == SESSION);
            record("close");
        } else {
            assert(*in == BUFFER && (selector == 3 || selector == 7));
            record(selector == 3 ? "free" : "sync");
        }
    }
    return reply.status;
}

kern_return_t IOConnectMapMemory64(io_connect_t connection, uint32_t handle, task_port_t task,
                                   mach_vm_address_t *address, mach_vm_size_t *size, IOOptionBits options) {
    assert(connection == CONNECTION && handle == BUFFER && task == mach_task_self());
    assert(options == (kIOMapAnywhere | kIOMapCopybackCache) && !*address && !*size);
    record("map");
    *address = (uintptr_t)reply.address;
    *size = reply.mapped;
    return reply.map_status;
}

kern_return_t IOConnectUnmapMemory64(io_connect_t connection, uint32_t handle, task_port_t task, mach_vm_address_t address) {
    assert(connection == CONNECTION && handle == BUFFER && task == mach_task_self());
    assert(address == (uintptr_t)reply.address);
    record("unmap");
    return reply.status;
}
