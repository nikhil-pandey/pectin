# P045 · Failed geometry compilation leaves shader buffers allocated

[Tracker](../README.md) / [Open](README.md) · Memory · Inherited from C · Present at `ab88ef7`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `ab88ef7`, `rp_destroy_locked` calls `mf_pipeline_destroy` only for successful variants. The layered
compiler can return early during geometry setup with previously compiled stages still owned by a failed variant.

## Mac verification

On December 27, 2026, at `67db4c3` on Apple silicon running macOS 27.3 (26C62), an offline probe combined
the C variant cleanup with the Rust V3D compiler. It failed each shader buffer allocation separately and
counted live buffers after `rp_destroy_locked`. Two runs per case gave the same results.

- Failure at the geometry stage left one buffer live. Failure at the binning geometry stage left two.
- Successful compilation and failures at the fragment, coordinate or vertex stage all returned to zero.
- Explicitly destroying the saved partial pipeline returned both failing cases to zero.

The probe counted buffers. It did not measure retained bytes or run a full Metal application.

## Next check

Repeat the failures through the production variant lifecycle, including retries. Require normal destruction
to return all buffer counts to baseline without a second cleanup call.

## Code and checks

- [`mfcs.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c)
- [`ffi.rs`](../../../crates/graphics-v3d/src/shader/ffi.rs)
- [`shader_parity.c`](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/tests/graphics/shader_parity.c)
