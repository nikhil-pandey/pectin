# Runtime image builder

The [image packer](../../kernel/pack.py) builds this host tool with Bazel and runs it locally. The
[encoder](src/boot_args.rs) and [layout](src/layout.rs) port `BootArguments` and `ImageLayout` from
[kernel/image.py](../../kernel/image.py) at `78de17a` for macOS 27.2.1 (26B131).
The [runtime verifier](../../tests/runtime.py) independently checks AMFI options with the Python reference.

## Boot logo

The offline [boot-logo](src/logo.rs) target reads a 336 × 224 BGRA frame on standard input and writes
the palette and run stream to standard output. It checks opacity, rounds grayscale values and assigns
indices in encounter order. Runs can cross rows and split at 255 pixels. The
[Swift command](../../tools/graphics/boot_logo.swift) renders the SVG with AppKit and atomically replaces
the checked-in RLE file after a successful encode. Normal builds embed that file directly.

## Stage 1 memory

The [memory planner](src/memory.rs) ports the reservations from [kernel/pack.py](../../kernel/pack.py) at
`000f4ee`. The packer supplies the same addresses it uses for linking, assembling the startup code and copying
payloads. Both commands take decimal integers and return little-endian 64-bit words.

- `memory` takes the fallback profile (3, 7 or 15), physical base, panic size, EL2 address and size, Wi-Fi and
  Bluetooth addresses, radio limit and tree address. It checks the reservations before firmware is read. It returns
  the fallback width, height, stride, framebuffer reservation and address, managed bytes, panic address and DRAM
  size. The panic log belongs inside DRAM and above the managed pages. The framebuffer starts at the end of DRAM.
- `kernel` takes the boot argument address, RAM disk address and size, virtual and physical bases, kernel address
  and linked USB MSI frame address. It returns the 4 MiB-aligned kernel data limit, the guard 16 MiB above it,
  the physical frame address and its offset in the kernel. The packer checks the frame bytes in the loaded image.
  Stage 1 uses the guard when checking RAM detected from the board revision.

## Radio firmware

The [radio encoder](src/radio.rs) ports the Bluetooth header reader, boot option checks and two
`/chosen` records from [kernel/pack.py](../../kernel/pack.py) at `21108cf`. The packer checks the memory
reservations before reading firmware. It still owns file access, the size limits and all SHA-256 pins.
Both manual and installer source builds run these private commands locally. The prebuilt installer uses
the packaged image without invoking the encoder.

- `radio header` reads the manual build's UTF-8 C++ firmware header and returns the lowercase `0xNNu` bytes
  in the first matching `kBcm4345C0Hcd[63806]` array. Installer source builds read the raw HCD directly.
  The packer checks the same payload length and digest on both paths.
- `radio bluetooth ADDRESS` consumes those checked bytes and returns the 24-byte `pi5-bluetooth-hcd` record.
  The little-endian 64-bit address and length precede the 32-bit IEEE CRC32 and a zero reserved word.
- `radio options DIRECTORY_PRESENT` reads the extra boot argument string after the Bluetooth record is ready.
  It checks the interrupt, scan and firmware prerequisites in that order. The three output bytes select the
  pinned Wi-Fi firmware check and the HEVC and Wi-Fi interrupt providers.
- `radio wifi ADDRESS BINARY_BYTES NVRAM_BYTES CLM_BYTES` consumes the three files in that order and returns
  the 32-byte `pi5-wifi-firmware` record. It starts with the same address and length fields, followed by the three
  little-endian 32-bit file lengths and the IEEE CRC32 of the concatenated bytes. The packer still reads and
  checks each file against the remaining reservation before opening the next one.

The [Wi-Fi image verifier](../../tests/wifi/verify_wifi_image.py) independently decodes both records and compares
the payloads. Its [prefix layout limitation](../../docs/issues/open/098-wifi-image-layout.md) remains open.

## ARM boot arguments

The packer sends eleven little-endian 64-bit integers in the field order of [BootArguments](src/boot_args.rs),
then the command bytes without a terminator. The device tree length must fit its 32-bit field. The
[command](src/main.rs) without arguments writes the 4096-byte record, a little-endian 32-bit offset to the
command terminator and the nine bytes of ` serial=3`. Only the record goes into the boot arguments payload.
The Stage 1 generator uses the same suffix constant directly.
Stage 1 appends the suffix and a NUL at that offset when the selected UART can transmit and verbose output is enabled.
Encoding accepts up to 1023 command bytes. Packing also requires room for the serial suffix and terminator.

## Layout and assembly

The packer needs the image size and copy instructions before it can assemble Stage 1. Both commands take
the prefix reservation and mailbox limit in bytes, a command-specific length and an ordered list of payloads.
Each payload supplies its name, byte length, destination address, exclusive limit and cache clean flag
(`true` or `false`). Numbers are decimal.

- `stage1` takes the length of the separately staged RAM disk and reads the startup parameters below from
  standard input. It returns the image size, a NUL and the complete ARM64 source for the prefix. Payloads
  are EL2, records, tree, arguments, kernel, Wi-Fi and Bluetooth in that order. Empty payloads retain their
  position and emit no instructions. A transfer may end at its limit. The image must end before the mailbox.
- `write` takes the assembled prefix length. It reads the prefix followed by the same ordered payloads from
  standard input and writes the complete image to standard output. Rust zero-fills the unused prefix and pads
  each payload to 64 bytes. The packer's shared `output_file` context replaces the destination only after the
  writer succeeds and the temporary file closes.

The [generator](src/stage1.rs) places transfer instructions and [device tree patches](native/) from
`kernel/pack.py` at `cc34ed2` in the [startup template](native/stage1.S.in) from `4bdb1a2`. The tree and
boot argument payload destinations supply the addresses used by the patches. The boot argument limit is
the RAM disk destination. The [tree builder](../tools-device-tree/README.md#stage-1) validates the property
widths and offsets and supplies the fields after the serial slot. The packer forwards the following
space-separated decimal values and runs the native assembler and linker.

1. RP1 UART and debug UART addresses, mailbox buffer and register addresses, physical base, RAM disk
   staging address and kernel data limit.
2. Serial slot, USB ranges, UART register, serial property name and firmware FDT offsets, then the packed
   timer frequency in Hz.
3. Root clock offset, then the timebase and fixed frequency offsets for each of four CPUs. The root takes
   a single word. The CPU fields each take two aligned word stores while the MMU is off.
4. When OTP identity is enabled, the dynamic RAM flag, framebuffer and panic sizes and panic guard.
   Eleven tree offsets follow for the serial, MLB serial, unique chip ID, die ID, chip ID, board ID,
   DRAM size, memory, panic region, framebuffer and seed.

Run `bazelisk test //crates/tools-image-builder:tests` for the [Rust cases](src/tests.rs) and
`make test-fileset` for the [Python reference](../../tests/test_fileset.py).
