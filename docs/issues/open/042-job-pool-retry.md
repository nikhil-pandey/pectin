# P042 · A partially allocated V3D job pool can break retries

[Tracker](../README.md) / [Open](README.md) · Memory · Inherited from C · Present at `8995a54`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Pending |

At `8995a54` the native job setup uses the binning command list (BCL) to decide whether to allocate all three
command buffers. Rust preserves this check. If BCL allocation fails, a retry overwrites the pointers to the
rendering command list (RCL) and indirect buffer. If the BCL exists, a retry skips either missing buffer.

## Mac verification

On December 27, 2026, at `67db4c3` on Apple silicon running macOS 27.3 (26C62), an offline probe failed
one allocation on the first call to `mf_job_begin_pooled`, destroyed the job and retried with the same pool.
Every injected failure rejected the first job. With allocation restored, the retry should succeed and
`mf_job_pool_finish` should release every buffer.

| First allocation to fail | Retry | Live buffers after pool cleanup |
| --- | --- | ---: |
| None (control) | Passed | 0 |
| BCL | Passed | 2 |
| RCL or indirect buffer | Failed | 0 |
| Tile allocation or tile state | Passed | 0 |

## Next check

After a correction, repeat all five failures and require a complete pool on retry and zero live buffers after
cleanup. Check recovery under ordinary device memory pressure on the Pi. The offline counts measure buffer
ownership only.

## Code and checks

- [`setup.rs`](../../../crates/graphics-v3d/src/job_ffi/setup.rs)
- [`setup.rs`](../../../crates/graphics-v3d/src/job/setup.rs)
- [`job_parity.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tests/graphics/job_parity.c)
