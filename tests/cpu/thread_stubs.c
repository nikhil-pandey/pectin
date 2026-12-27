// The native emulation tests use EL0 threads or a translated thread already
// bound to a CPU. Neither may ask XNU to move to another processor.
#include <stdint.h>

uint64_t cpu_to_processor(int cpu) {
    (void)cpu;
    __builtin_trap();
}

uint64_t thread_bind(uint64_t processor) {
    (void)processor;
    __builtin_trap();
}
