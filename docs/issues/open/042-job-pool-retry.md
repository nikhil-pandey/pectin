# P042 · A partially allocated V3D job pool can break retries

[Tracker](../README.md) / [Open](README.md) · Memory · Inherited from C · Present at `8995a54`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

At `8995a54` the native job setup checks the binning buffer to
decide whether to allocate the pool. A failed first allocation can leave other buffers live and a retry can
overwrite those pointers. If only the first succeeds, a retry can instead skip missing buffers. This is a
code inspection finding. The Rust translation preserves the native behavior. Reproduce allocation failures
and retries before changing ownership.

## Next check

Fail each allocation separately on the offline backend, retry the same pool and count live buffers. Confirm
that a failed attempt releases or preserves each allocation exactly once and that a successful retry has every
required buffer. Check recovery under ordinary device memory pressure on the Pi.

## Code and checks

- [`setup.rs`](../../../crates/graphics-v3d/src/job_ffi/setup.rs)
- [`setup.rs`](../../../crates/graphics-v3d/src/job/setup.rs)
- [`job_parity.c`](../../../tests/graphics/job_parity.c)
