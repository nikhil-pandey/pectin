# Kernel instruction converter

The [kernel builder](../../kernel/build.py) runs this tool on the build Mac without administrator privileges.
It sends the file-backed instruction spans selected by [fileset.py](../../kernel/fileset.py) over standard input
and reads the translated bytes from standard output. The converter itself never opens the kernel image.

The [Rust loop](src/main.rs) processes little-endian 32-bit instructions using the
[Cortex-A76 rules](../kernel-a76/src/lib.rs) shared with EL1. The [stdio bindings](src/ffi.rs) use the
`FILE` pointers declared by the host headers. Darwin's `_stdio.h` maps the standard streams to `__stdinp`
and `__stdoutp`. Linux `stdio.h` exports `stdin` and `stdout` directly. The [C adapter](native/host_abi.c)
remains available for comparison. Both Cargo and Bazel link the converter directly to libc.

Entering through libc preserves the inherited SIGPIPE disposition. The converter uses `fread` and `fwrite`
with one-byte elements and a 16 KiB buffer. A short write returns 3. A truncated instruction returns 2.
At end of input the converter checks `ferror` before calling `fflush` and returns 1 if either fails.
Discard the output on a nonzero exit status. Earlier blocks may already be on standard output.

Build from the repository root with `bazel build //crates/tools-cpu-translate` or
`cargo build --locked -p pectin-tools-cpu-translate`.
