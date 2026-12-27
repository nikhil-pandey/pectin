// Script a synchronous V3D user client without opening a device.
#ifndef TEST_HEVC_KERN_IOKIT_H
#define TEST_HEVC_KERN_IOKIT_H
#include "media/hevc/src/kern.h"

enum { SERVICE = 11, CONNECTION = 23, SESSION = 49, BUFFER = 31 };
#define SERIAL UINT64_C(0x123456789abcdef0)
#define REQUEST_BYTES UINT64_C(0x100002000)

extern const int32_t busy_codes[3], pending_codes[2];
extern struct response {
    int32_t status;
    uint32_t service, connection;
    struct mh_caps caps;
    size_t caps_bytes;
    uint64_t handle, mapped;
    uint8_t *address;
    int32_t map_status;
    const void *message;
    size_t message_size;
    uint64_t output[2];
    uint32_t count, timeout;
} reply;

void check_calls(const char *expected);
#endif
