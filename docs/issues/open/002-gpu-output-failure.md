# P002 · GPU diagnostic aborts when stdout is full

[Tracker](../README.md) / [Open](README.md) · Diagnostics · Regression · Changed in `0ba96e3`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

The first `println!` in `workload::start` panics on a failed write. It runs inside `pectin_gpu_main`, an
`extern "C"` entry point. A full log volume can terminate the diagnostic before it reports a GPU result.
The C tool ignored the failed write and completed the offline workload.

## Reproduction

On Linux ARM64 run each diagnostic with `--offline` and no optional AIR file, then repeat with stdout redirected
to `/dev/full`. The second command below deliberately triggers the current write failure.

```sh
pectin-gpu-test --offline
pectin-gpu-test --offline > /dev/full
```

| Run | C at `20bc2cf` | Rust at `815aa3d` |
| --- | --- | --- |
| Writable output | Exit 0 | Exit 0 |
| Full output | Exit 0 | SIGABRT, shell status 134 |

The ordinary runs with `--dump` produced identical logs and 11 identical CLIF files. The C comparison used the
[corrected diagnostic](../fixed/028-gpu-counter-type.md) with the same V3D backend as Rust.

## Mac verification

On December 27, 2026, at `67db4c3` on Apple silicon running macOS 27.3 (26C62), the two offline runs produced
identical output with writable stdout. With a file size limit blocking writes, Rust panicked while printing
to stdout with `File too large` (OS error 27). The C reference emitted no diagnostic. This reproduces the
Rust failure without a GPU or a full disk.

## Next check

Handle write failures consistently across the tool. Repeat both runs and confirm a failed write cannot abort the
process. Preserve the C workload status unless an explicit output-error policy is adopted.

## Code and checks

- [`workload.rs`](../../../crates/tools-gpu-test/src/workload.rs)
- [`ffi.rs`](../../../crates/tools-gpu-test/src/ffi.rs)
- [`gpu_test.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tools/graphics/gpu_test/gpu_test.c)
