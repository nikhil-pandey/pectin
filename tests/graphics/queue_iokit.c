/* The queue workload supplies the two submission entry points. Fail if it
 * tries to open a service, probe a connection or allocate a real buffer. */
#include <mach/mach.h>
#include <stdlib.h>

mach_port_t mach_task_self_ = 1;

CFMutableDictionaryRef IOServiceMatching(const char *name) { abort(); }
CFMutableDictionaryRef IOServiceNameMatching(const char *name) { abort(); }
io_service_t IOServiceGetMatchingService(mach_port_t port, CFDictionaryRef spec) { abort(); }
kern_return_t IOServiceOpen(io_service_t service, task_port_t task, uint32_t type, io_connect_t *conn) { abort(); }
kern_return_t IOServiceClose(io_connect_t conn) { abort(); }
kern_return_t IOObjectRelease(io_object_t object) { abort(); }

kern_return_t IOConnectCallStructMethod(mach_port_t conn, uint32_t method, const void *in, size_t bytes,
                                        void *out, size_t *size)
{
   abort();
}

kern_return_t IOConnectMapMemory64(io_connect_t conn, uint32_t type, task_port_t task,
                                   mach_vm_address_t *address, mach_vm_size_t *size, IOOptionBits options)
{
   abort();
}

kern_return_t IOConnectUnmapMemory64(io_connect_t conn, uint32_t type, task_port_t task, mach_vm_address_t address)
{
   abort();
}
