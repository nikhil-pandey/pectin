# Runtime inputs, restore payloads and per-drive installation data

[`./pectin-prepare`](../../tools/prepare/README.md) uses this local host tool to read IM4P payloads, select
runtime downloads, create the build receipt, generate the GPT partition map, render two BOOT files, encode
the xART role and plan the drive writes on the preparation Mac.
[layout.py](../../tools/prepare/layout.py) creates the UUIDs and passes the same system partition UUID to the map
and BOOT renderers. The tool runs without elevated privileges and has no drive or volume interface.

## Installer interface

The [command](src/main.rs) takes its inputs from arguments and standard input. It writes the result to standard
output or reports an error on standard error and exits unsuccessfully.

| Arguments | Input and effect |
| --- | --- |
| `source-key ROOT BUILD MODE` | Read the [runtime inputs](src/source_key.rs) from the checkout at `ROOT`. Return the SHA-256 fingerprint for the macOS build and `arm` or `intel` mode. |
| `downloads MODE` | Read [WebKit header pins](../../media/hevc/spi/HEADERS.sha) and return the [ordered downloads](src/downloads.rs) for `arm` or `intel`. |
| `receipt BUILD RUNTIME AOT` | Read the runtime directory as raw bytes. Return the [format 5 receipt](src/products.rs) for `BUILD`. The last two arguments name the Rosetta translators under `Library/Apple/usr`. |
| `im4p KIND` | Read a single [IM4P container](src/restore.rs) and return its compressed content bytes. The installer requests `krnl` and `dtre`. |
| `gpt SIZE` | Read four type and partition GUID pairs followed by the disk GUID. Generate the [partition map](src/gpt.rs) for a drive of `SIZE` bytes. |
| `xart` | Read the volume UUID and its [iBoot checkpoints](src/xart.rs). Return the new checksum and role for each in input order. |
| `cmdline ROOT HDMI UART` | Bind the [command template](../../config/cmdline.txt) to the macOS partition UUID. Preserve default spacing and update the console, quiet and verbose options for other selections. |
| `config UART CONSOLE FAN` | Apply firmware logging, board-specific header UART edits and the optional quiet fan curve to the runtime's [firmware configuration](../../config/config.txt). |
| `extents` | Read one sparse image description and emit its JSON entries for the existing installer fixture. |
| `writes BOOT_OFFSET BACKUP_OFFSET` | Read two sparse image descriptions and three whole-file records. Emit the complete [ordered write plan](src/plan.rs) as JSON. |

### Runtime fingerprint

The source build hashes the build identifier and optional Intel marker, the fixed recipe inputs, then each
runtime tree in order. Each regular file under those trees contributes its relative path, a NUL and its bytes.
The Makefile and license finish the stream. The host `shasum` process reads the data from a pipe. A failed
read or digest command stops the lookup. Update the exact exclusions in [source_key.rs](src/source_key.rs)
when native comparisons enter or leave production. The prebuilt path still checks its receipt independently.

### Runtime downloads and receipts

On a cache miss, [sources.py](../../tools/prepare/sources.py) reads the download plan before starting any
transfer. Each line gives the relative path, HTTPS URL and SHA-256 digest separated by tabs. After Mesa,
Intel mode requests LLVM and Rosetta. ARM mode emits the single instruction `remove-rosetta` because
[Make](../../Makefile) enables Intel builds when that package exists. TF-A follows in both modes.
Python keeps the existing temporary downloads, checksum checks, file replacement and pip installation.

After Make succeeds, [prepare.py](../../tools/prepare/prepare.py) requests the complete receipt. Rust walks
BOOT and then the Metal bundle, sorting by path component, including hidden files and rejecting links in
order. If both [Rosetta translators](../../tools/rosetta/adapt.py) are present, Rust appends them in
`adapt.FILES` order. The JSON matches the format 5 layout, including two-space indentation, ASCII escapes
for Unicode and undecodable filename bytes, and no final newline.

Each product streams through the [same system SHA-256 command](src/sha256.rs) as the source key.
A read or digest failure stops creation before Python opens `installer.json`. Python writes the completed
receipt and independently checks it with its own directory walk and `hashlib` before publishing the source
key. Cache hits and explicit `--runtime` installs skip both download selection and receipt creation.

### Restore media

[restore.py](../../tools/prepare/restore.py) checks the pinned 26B131 manifest and verifies the SHA-384 digest
of each archive member before handing the kernel cache and device tree to the tool. The parser translates
`payload` at `fadd73b`. It checks the sequence, IM4P marker, requested type, description tag and octet string in
order. It accepts short lengths and one to four length bytes, checks each field against the member and then
checks the payload end against the sequence. It leaves the description and trailing fields uninterpreted.
The Mac's compression library still decodes LZFSE. Python checks the decoded length and SHA-256 digest
before writing either file. The trust caches and raw App cryptex retain their existing paths.

### Disk layout

The GPT input uses 16-byte GUIDs in on-disk order, starting with the store, BOOT, system and iBoot partitions.
The output starts with 34 sectors for the protective MBR, primary header and partition array. The final 33
sectors contain the backup array and header. Python reads the four byte ranges from the primary entries and
pads the start to 2 MiB to clear the store.
The [Swift writer](../../tools/prepare/Sources/PectinSetup/Drive.swift) retains drive selection, identity checks,
transfer and read-back.

The [installer options](../../tools/prepare/README.md#boot-settings) supply the modes. The renderer checks them
again, including the verbose HDMI and UART conflict and the requirement to enable logging for the header console.

### Detached iBoot checkpoints

[apfs.py](../../tools/prepare/apfs.py) detaches the private image and checks its geometry. It selects aligned
APSB copies with the xART volume UUID. The tool receives the 16 UUID bytes in APFS order followed by one
4,096-byte block per copy. It validates each signature, UUID, checksum, name and unassigned role before
emitting any output. Each result contains an eight-byte checksum followed by the two-byte role in little-endian
order. Python checks the result size, role and checksum independently on private copies before writing any
block at its original offset. Python then flushes the mapping, reattaches the image read-only, checks the roles
and runs `diskutil verifyVolume`. The existing `test_detached_role_change` exercises the source path.

### Write planning

[apfs.py](../../tools/prepare/apfs.py) calls `SEEK_DATA` and `SEEK_HOLE` on the detached iBoot and system
images. Each description starts with `OFFSET SIZE PATH`, followed by one `BEGIN END` line per allocated range.
All numbers are decimal byte counts. Paths are absolute and encoded with Python's `json.dumps` so control
characters, non-ASCII text and quotes stay within one line. For `writes`, send iBoot then system, each
followed by a blank line, then three `SIZE PATH` lines in disk order for the start, FAT and end files.

Rust checks the sparse ranges and bridges gaps up to and including 1 MiB. It emits iBoot and system extents
with the full `sourceSize`, followed by the complete FAT file, backup GPT and finally the primary GPT with
the cleared store. The backup offset comes from the generated GPT length, independently of the end file's
observed size. Python writes `writes.json` only after the command succeeds.

### Installation paths

Source preparation [builds the tool](../../tools/prepare/sources.py) through [Bazel](BUILD.bazel) once per
invocation, at the first IM4P member. Build or generation errors stop preparation. The
[runtime source key](../../tools/prepare/prepare.py) includes the manifests, command entry, restore parser,
download plan, receipt generator and SHA-256 helper. It excludes the per-drive modules and command template.
Drive preparation creates a fresh map, BOOT files and write plan even on a runtime cache hit. The `build`
command stops before drive assembly.

An explicit `--runtime` keeps the Python role assignment in [apfs.py](../../tools/prepare/apfs.py). It uses
`prebuilt_payload` in [restore.py](../../tools/prepare/restore.py) and `prebuilt_partition_map`,
`prebuilt_boot_command`, `prebuilt_boot_config` and `prebuilt_write_plan` in [layout.py](../../tools/prepare/layout.py).
These functions also serve as the Python reference. The installer never runs a host tool from the supplied runtime.
The format 5 receipt and signature checks are unchanged.

## Host checks

Run the two [translated cases](src/tests.rs) and the [installer suite](../../tools/prepare/test_prepare.py) from
the repository root. The file-backed installation check stops before creating a FAT volume.

```sh
bazelisk test --lockfile_mode=error //crates/tools-installer:tests
python3 -B tools/prepare/test_prepare.py
```

To compare maps, supply the same root UUID and fix `uuid4()` in the comparison process to return identical
store, BOOT, iBoot and disk UUIDs in order. Compare both complete GPT buffers, partition tuples and size
rejections. The [installer suite](../../tools/prepare/test_prepare.py) runs `test_map` through Rust.

For write planning, `test_sparse_plan` exercises the same Rust coalescing function used by `writes`.
Compare `write_plan` and `prebuilt_write_plan` on the same sparse files with fixed GUIDs. Check the full
JSON bytes, both GPT files and the cleared store. Repeat with paths containing quotes, newlines and Unicode.
See [host evidence](../../docs/rust-host-tools.md#write-plan) for the simulated assemblies.

To compare renderers, pass the same UUID, templates and modes to both sets of functions in `layout.py`.
Compare the UTF-8 output bytes and rejection messages, including the final newline, board filters and fan settings.
Keep the Python reference until the [installer and hardware checks](../../docs/rust-host-tools.md#verification)
are complete and the prebuilt installation path can use its replacement without a source-build toolchain.
