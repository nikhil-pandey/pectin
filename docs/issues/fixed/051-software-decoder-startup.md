# P051 · Software decoding could use partially initialized resources

[Tracker](../README.md) / [Fixed](README.md) · Reliability · Rust port · Landed in `35fe571`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

At `68f9813`, `software.c` ignores errors from pthread key, mutex and condition
creation and unconditionally releases the specification dictionary. These failures could allow use of invalid
synchronization storage or a null CoreFoundation reference. The Rust boundary returns a failed resolve or open
and releases initialized resources. It publishes the framework table only after successful resolution. This is a
safety requirement for the port. These rare OS resource failures have not been reproduced on the Pi.

## Pending verification

Check failures of key, lock, condition and dictionary creation separately. On the Pi exercise software fallback
and repeated open and close. Confirm that failure leaves no partially published framework table or live session.

## Code and checks

- [`software.c`](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/media/hevc/src/software.c)
- [`software_ffi.rs`](../../../crates/hevc-videotoolbox/src/software_ffi.rs)
- [`framework.rs`](../../../crates/hevc-videotoolbox/src/framework.rs)
- [`software_parity.c`](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/hevc/software_parity.c)
