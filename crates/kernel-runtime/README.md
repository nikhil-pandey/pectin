# Pectin kernel startup and process identity

[Startup](src/startup.rs) consumes the single discovery opportunity, checks the board argument and decides which
actions follow each root lookup. A named failure still reports media for verification. A successful named lookup
also publishes its UUID. The [native entry point](../../kernel/runtime/root_search.cpp) calls the kernel and drivers
in order, releases deferred SD devices on every retry and dispatches add-on callbacks.

The [Rust startup adapter](src/ffi.rs) clears all 16,384 FlagM table entries with volatile 64-bit stores.
The [native owner](../../kernel/runtime/root_search.cpp) allocates the table and release-stores its pointer.
At `90a38f77`, [EL1](../kernel-el1/src/memory.rs) read that pointer with `read_volatile` and
[the fast path](../../kernel/translation/fast_path.S) loaded it from the same slot. Whether either reader
can overlap publication remains unverified. Check the startup and exception ordering before changing
the synchronization contract.

[Process identity](src/vmm_identity.rs) reads the process name, acquires the Bluetooth registration flag and
checks the full name through its terminator. Processes outside this set get the firmware default.
The [sysctl entry point](src/ffi.rs) takes XNU's four arguments and directly imports the three Darwin functions.
The [linker](../../kernel/interfaces/build.py) retains this kernel-only entry even without a native caller.
The startup path publishes the flag before [Bluetooth registration](../driver-bluetooth/src/ffi/register.rs).

The [portable workload](src/tests.rs) carries the startup and identity checks at `e917dd99`, including the
property name, size and process defaults before and after Bluetooth registration.
The [Apple silicon workload](src/startup_host.rs) replaces `tests/drivers/startup_host_test.cpp` at
`90a38f77`. Both test-only archives link the real C++ root-search entry with the Rust policy and
[service doubles](src/startup_host/services.rs) bound to the driver's Darwin symbols. Each of the five
scenarios runs in a fresh process with each [Mach-O slot](src/startup_host/addon.rs). The filled slot
checks the three native scanout adapters, including the zero-owner guard. It verifies the release and
monitor function addresses before exercising their Rust implementations directly.
Build the portable workload with `bazelisk build //crates/kernel-runtime:unit`.
The full Apple silicon suite is `//crates/kernel-runtime:tests`.
