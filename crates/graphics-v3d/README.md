# Pectin V3D backend

The [Rust backend](src/lib.rs) provides the device, compiler, command lists, IOKit client and offline renderer.
The Metal compiler and the [GPU diagnostic](../tools-gpu-test/README.md) use the Rust interfaces directly.
Each executable links one copy of the backend. The [Bazel targets](BUILD.bazel) also provide the C interfaces
needed by the retained [native workloads](../../tests/graphics.sh).

## Shader diagnostics

The [reporter](src/shader/mesa/report.rs) follows the Pectin
[shader adapter](native/mfv3d_shader_abi.c) at `1d9bf3dc`. It prints the instruction hash before upload
and the shader log after the upload attempt. The native diagnostic setting still selects the extra
`QSTATS` line and flush. Mesa supplies the program's stage fields and unpacks the instruction union.
Rust tracks the original word index across batches, totals the instruction classes, records first use
and prints the uniforms. Each disassembly string goes back to Mesa's allocator after printing.
The compiler lends its optional log to Mesa's synchronous debug callback.

Mesa 26.3.2's `src/broadcom/qpu/qpu_pack.c` initializes signal fields only for ALU instructions.
The old fragment logger examined those fields after a successful branch decode. The adapter now skips
signal reads on branches, keeping their instruction indices in the log. This correction affects diagnostic
counts and positions only. It leaves generated code, shader identity and cache contents unchanged.

## Native consumers

The hosted renderer omits the standalone C calls for buffer destruction, compute submission, opening
and closing the IOKit client, depth-only setup, single depth attachment and 3D compilation. The
diagnostic uses the Rust operations. The standalone and comparison targets retain their native interfaces.
The shared renderer archive also serves seven native AIR workloads. Their imports and Mesa's
[DRM compatibility header](../../third_party/mesa/compat/include/xf86drm.h) account for the additional
archive symbols in the [interface inventory](../../docs/rust-ffi.md#current-interfaces).
