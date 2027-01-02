# P088 · Keep panic calls and x18 out of the display hotplug driver

[Tracker](../README.md) / [Fixed](README.md) · Build · Seen during the port based on `8858e67` · Fixed in `6201eaf`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

The [ARM64 driver check](../../../kernel/interfaces/build.py) rejected `driver_display.o` during a 26B131
build of the unfinished Rust notification port. The affected driver never shipped. Inspection found two
problems in the generated code.

[`client_plan`](../../../crates/driver-display/src/hotplug.rs) rejected notification types outside 0 through 11
before looking up the client. The compiler retained a second bounds check for `client.ports[kind as usize]`.
In the failed object, a call at `client_plan+0x14c` pulled in `panic_bounds_check`, `panic_fmt` and
`rust_begin_unwind`. The kernel build rejects the panic handler even if the earlier check rules out that call.

The registration code now uses `client.ports.get(kind as usize)` and returns `Reject` if the lookup fails. The
[native caller](../../../drivers/display/display_hotplug.hpp) still returns `kRetBadArgument` before changing
the table or releasing a port.

Both the original object and the rebuild after that change called `memcpy` at `Identity::read+0x88` to
copy ten bytes from the monitor's EDID. The freestanding `memcpy` used XNU's reserved x18 register in
three instructions. Inlining `Identity::read` into
[`pectin_display_identity`](../../../crates/driver-display/src/monitor_ffi.rs) removed the call. The identity
layout and kernel build checks are unchanged. The [x18 toolchain warning](../open/082-reserved-register.md)
remains open.

## Verification

On December 28, 2026, the full 26B131 and synthetic driver builds passed `check_rust_object` on Apple silicon
running macOS 27.3 (26C62). Both display objects exported the same 107 symbols. Each contained 5,459
instructions, with no panic handler, `memcpy` or x18 use.

The [hotplug workload](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/drivers/hotplug_host_test.cpp) passed the same 180 checks against
C++ and Rust in default, release and native sanitizer builds. They cover monitor identity, invalid
notification types, port replacement and client slot reuse. Live HDMI changes and notification delivery
still need verification on the Pi.
