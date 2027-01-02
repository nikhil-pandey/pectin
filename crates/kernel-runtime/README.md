# Pectin kernel startup and process identity

[Startup](src/startup.rs) consumes the single discovery opportunity, checks the board argument and decides which
actions follow each root lookup. A named failure still reports media for verification. A successful named lookup
also publishes its UUID. The [BSD entry point](src/ffi.rs) and the Apple silicon workload call the same
[discovery sequence](src/discovery.rs) from `kernel/runtime/root_search.cpp` at `164adca9`. It starts board
services once, releases deferred SD devices on every retry and dispatches [add-on callbacks](src/addon.rs).

The [service bindings](src/services.rs) call the Rust RP1, Ethernet, identity, [board information](../platform-bcm2712/README.md),
power, RTC, NVRAM, fan and Bluetooth owners directly. Other services still expose their freestanding C++ names. The
[driver builder](../../kernel/interfaces/build.py) checks each Rust owner's imports separately and links one copy of each
service and its state from the runtime archive. Its four method lists use the same verified release profile
as the remaining native interfaces.

The [startup thread](src/discovery.rs) allocates the FlagM table and clears all 16,384 entries with volatile
64-bit stores. It [release-stores the pointer](src/services.rs) to the first driver data word.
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
`90a38f77`. The two test-only binaries link the shared sequence with [scripted services](src/startup_host/services.rs).
Each of the five scenarios runs in a fresh process with each [Mach-O slot](src/startup_host/addon.rs).
The filled slot checks the five installed callback addresses and exercises the corresponding Rust
implementations directly, including the zero-owner guard.
Build the portable workload with `bazelisk build //crates/kernel-runtime:unit`.
The full Apple silicon suite is `//crates/kernel-runtime:tests`.
