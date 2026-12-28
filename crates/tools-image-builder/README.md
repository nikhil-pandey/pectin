# ARM boot arguments

The [image packer](../../kernel/pack.py) builds this host tool with Bazel and runs it locally. The
[encoder](src/boot_args.rs) ports `BootArguments` from [kernel/image.py](../../kernel/image.py) at `78de17a`
for macOS 27.2.1 (26B131). Python still plans payload transfers, assembles Stage 1 and writes the image.
The [runtime verifier](../../tests/runtime.py) independently checks AMFI options with the Python reference.

The packer sends eleven little-endian 64-bit integers in the field order of [BootArguments](src/boot_args.rs),
then the command bytes without a terminator. The device tree length must fit its 32-bit field. The
[command](src/main.rs) writes the 4096-byte record, a little-endian 32-bit offset to the command terminator
and the nine bytes of ` serial=3`. Only the record goes into the boot arguments payload. Stage 1 appends
the suffix and a NUL at that offset when the selected UART can transmit and verbose output is enabled.

Run `bazelisk test //crates/tools-image-builder:tests` for the [Rust cases](src/tests.rs) and
`make test-fileset` for the [Python reference](../../tests/test_fileset.py). Encoding accepts up to 1023
command bytes. Packing also requires room for the serial suffix and terminator.
