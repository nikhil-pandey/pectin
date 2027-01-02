# P005 · HEVC engine used unchecked pthread initialization results

[Tracker](../README.md) / [Fixed](README.md) · Reliability · Rust port · Landed in `42f1d27`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

At `35fe571`, the C engine ignored failures when creating its mutex, condition variable and thread attributes.
Using a partially initialized queue could leave a session unusable. The Rust engine releases the resources already
created and returns `MHE_UNSUPPORTED` when initialization fails. This is separate from initialization of the
[software decoder](051-software-decoder-startup.md).

The normal engine comparison passed. It does not force these resource failures.

## Pending verification

Exercise each initialization failure independently on a host. Check that no worker starts and no partial handle
escapes. Verify repeated session creation and teardown through VideoToolbox on the Pi.

## Code and checks

- [`engine.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/media/hevc/src/engine.c)
- [`engine_ffi.rs`](../../../crates/hevc-videotoolbox/src/engine_ffi.rs)
- [`engine_parity.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/hevc/engine_parity.c)
