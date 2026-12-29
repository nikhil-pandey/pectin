# Kernel instruction converter

The [kernel builder](../../kernel/build.py) runs this tool on the build Mac without administrator privileges.
It sends the file-backed instruction spans selected by [fileset.py](../../kernel/fileset.py) over standard input
and reads the translated bytes from standard output. The converter itself never opens the kernel image.

The [Rust loop](src/main.rs) processes little-endian 32-bit instructions using the
[Cortex-A76 rules](../kernel-a76/src/lib.rs) shared with EL1. The [C adapter](native/host_abi.c) exposes the
platform's standard streams. [Entering through libc](src/ffi.rs) preserves the inherited SIGPIPE disposition.
Block buffering keeps short writes distinct from a final flush failure.
Discard the output on a nonzero exit status. A truncated final block can leave earlier blocks on standard output.

Build from the repository root with `bazel build //crates/tools-cpu-translate`.
