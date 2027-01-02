// The QEMU workloads use native EL0 threads or a translated thread already
// bound to a CPU. Any attempt to move it to a different processor must trap.
.text
.global cpu_to_processor, thread_bind
cpu_to_processor:
    brk     #1000
thread_bind:
    brk     #1000
