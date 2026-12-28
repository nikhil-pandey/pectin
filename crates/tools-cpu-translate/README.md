# Kernel instruction converter

The [kernel builder](../../kernel/build.py) runs this tool on the build Mac without administrator privileges.
It sends the file-backed instruction spans selected by [fileset.py](../../kernel/fileset.py) over standard input
and reads the translated bytes from standard output. The converter itself never opens the kernel image.

The [Rust loop](src/main.rs) processes little-endian 32-bit instructions. The [C adapter](native/host_abi.c)
preserves standard I/O buffering and uses the [instruction policy](../../kernel/translation/a76.h) shared with EL1.
Discard the output on a nonzero exit status. A truncated final block can leave earlier blocks on standard output.

Build from the repository root with `bazel build //crates/tools-cpu-translate`.
