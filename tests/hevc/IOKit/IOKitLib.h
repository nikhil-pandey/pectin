// LP64 subset for compiling the C reference on Linux. macOS uses its SDK.
#ifndef TEST_HEVC_IOKITLIB_H
#define TEST_HEVC_IOKITLIB_H
#include <stddef.h>
#include <stdint.h>

typedef uint32_t mach_port_t, task_port_t, io_object_t, io_connect_t, io_service_t, IOOptionBits;
typedef uint64_t mach_vm_address_t, mach_vm_size_t;
typedef int32_t kern_return_t;
typedef void *CFMutableDictionaryRef;
typedef const void *CFDictionaryRef;
extern mach_port_t mach_task_self_;
#define mach_task_self() mach_task_self_

#define kIOMapAnywhere 1u
#define kIOMapCopybackCache 0x300u
#define kIOReturnNoResources ((kern_return_t)0xe00002beu)
#define kIOReturnBusy ((kern_return_t)0xe00002d5u)
#define kIOReturnTimeout ((kern_return_t)0xe00002d6u)
#define kIOReturnNoSpace ((kern_return_t)0xe00002dbu)
#define kIOReturnAborted ((kern_return_t)0xe00002ebu)

CFMutableDictionaryRef IOServiceMatching(const char *);
io_service_t IOServiceGetMatchingService(mach_port_t, CFDictionaryRef);
kern_return_t IOServiceOpen(io_service_t, task_port_t, uint32_t, io_connect_t *);
kern_return_t IOObjectRelease(io_object_t);
kern_return_t IOServiceClose(io_connect_t);
kern_return_t IOConnectCallScalarMethod(mach_port_t, uint32_t, const uint64_t *, uint32_t, uint64_t *, uint32_t *);
kern_return_t IOConnectCallStructMethod(mach_port_t, uint32_t, const void *, size_t, void *, size_t *);
kern_return_t IOConnectCallMethod(mach_port_t, uint32_t, const uint64_t *, uint32_t, const void *, size_t,
                                  uint64_t *, uint32_t *, void *, size_t *);
kern_return_t IOConnectMapMemory64(io_connect_t, uint32_t, task_port_t, mach_vm_address_t *, mach_vm_size_t *, IOOptionBits);
kern_return_t IOConnectUnmapMemory64(io_connect_t, uint32_t, task_port_t, mach_vm_address_t);
#endif
