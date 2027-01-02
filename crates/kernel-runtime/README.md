# Pectin kernel startup and process identity

[Startup](src/startup.rs) consumes the single discovery opportunity, checks the board argument and decides which
actions follow each root lookup. A named failure still reports media for verification. A successful named lookup
also publishes its UUID. The [native entry point](../../kernel/runtime/root_search.cpp) calls the kernel and drivers
in order, releases deferred SD devices on every retry and dispatches add-on callbacks.

[Process identity](src/vmm_identity.rs) reads the process name, acquires the Bluetooth registration flag and
checks the full name through its terminator. Processes outside this set get the firmware default.
The [sysctl entry point](src/ffi.rs) takes XNU's four arguments and directly imports the three Darwin functions.
The [linker](../../kernel/interfaces/build.py) retains this kernel-only entry even without a native caller.
The startup path publishes the flag before [Bluetooth registration](../driver-bluetooth/src/ffi/register.rs).

The [Rust workload](src/tests.rs) carries the portable cases from the
[startup fixture](../../tests/drivers/startup_host_test.cpp) and `tests/drivers/identity_host_test.cpp`
at `e917dd99`. It checks the property name, size and process defaults before and after Bluetooth registration.
The native startup probe checks all five scenarios with empty and filled Mach-O slots, including scanout
callbacks and the zero-owner guard. Build the portable workload with `bazelisk build //crates/kernel-runtime:unit`.
The full Apple silicon suite is `//crates/kernel-runtime:tests`.
