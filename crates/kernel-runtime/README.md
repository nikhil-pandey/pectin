# Pectin kernel startup and process identity

[Startup](src/startup.rs) consumes the single discovery opportunity, checks the board argument and decides which
actions follow each root lookup. A named failure still reports media for verification. A successful named lookup
also publishes its UUID. The [native entry point](../../kernel/runtime/root_search.cpp) calls the kernel and drivers
in order, releases deferred SD devices on every retry and dispatches add-on callbacks.

[Process matching](src/vmm_identity.rs) checks the full name through its terminator. The
[sysctl handler](../../kernel/runtime/vmm_identity.cpp) acquires the Bluetooth registration flag, reads the
firmware default for processes outside this set and returns the result through Darwin.

The [Rust workload](src/tests.rs) carries the portable cases from the
[startup](../../tests/drivers/startup_host_test.cpp) and [identity](../../tests/drivers/identity_host_test.cpp)
fixtures at `e917dd99`. The native probes still check all five startup scenarios with empty and filled Mach-O
slots, including scanout callbacks and the zero-owner guard, plus the process defaults before and after Bluetooth
registration. Build the portable workload with `bazelisk build //crates/kernel-runtime:unit`.
The full Apple silicon suite is `//crates/kernel-runtime:tests`.
