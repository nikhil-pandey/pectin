# P082 · Rust warns that the x18 reservation flag will stop working

[Tracker](../README.md) / [Open](README.md) · Toolchain · Seen at `a3ce293`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

XNU reserves register x18. During the 26B131 build on December 28, 2026, the pinned Rust 1.100.0 compiler
warned that `-Ctarget-feature=+reserve-x18` will become an error. Its proposed `-Zfixed-x18` requires a nightly
compiler. Keep the current toolchain pinned and continue inspecting generated code. A compiler-generated
copy already used the reserved register during the [header target port](../../rust-migration.md#graphics-drivers-and-boot-image).

The [driver object checks](../../../kernel/interfaces/build.py) and [linked instruction checks](../../../tools/freestanding.py)
passed in the current build. The warning concerns future compiler compatibility. No reserved-register use was
observed in those checked outputs.

On December 29, 2026, the same object check rejected an intermediate storage build. Moving a 72-byte
firmware declaration by value pulled in a compiler-provided `memcpy` with three instructions using `w18`.
At `0d8ed9d`, [firmware collection](../../../crates/driver-storage/src/firmware.rs) began borrowing the
declaration through finalization, then resetting it.
The [storage build](../../rust-migration.md#storage-requests-and-shader-operands)
passed the original check. The warning about future compiler support remains open.

On December 30, 2026, the object check rejected two intermediate freestanding builds after `3b4a9627`.
The [direct scanout decoder](../../../crates/driver-display/src/scanout/direct.rs) copied a 24-byte command
and a 72-byte matrix. The [queue reply](../../../crates/driver-gpu/src/queue.rs) copied a variable-length
prefix of seven words. The linked `memcpy` wrote `w18` in both objects. Writing the command in place,
emitting three coefficients per row and storing only the requested queue words removed the calls.
The object check then accepted both modules on Linux ARM64. The compiler warning remains.

An intermediate [HDMI rate filter](../../../crates/driver-audio/src/stream.rs) also copied the nine-byte LPCM
record through a helper that used the reserved register. Filtering the caller's record in place removed that
copy. Both synthetic driver links passed the existing instruction checks with all three changes together.

## Next check

Before changing the pin, verify a supported reservation mechanism against the freestanding target. Recheck
both driver configurations, EL1 and the Rosetta hook, including linked compiler helpers. Compare EL1 code
size and run the [CPU workloads](../../../tests/cpu/run.py). Preserve the distinct EL2 register contract.
