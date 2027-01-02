# Phase 21 · Host tools and installer

The production [26B131 packer](../kernel/pack.py) uses Rust for boot arguments, boot reservations, transfers,
radio handoffs, the Apple tree, its initial NVRAM bank, the property index and Stage 1 source.
Python coordinates assembly and publishes the image. Source builds use Rust for
[runtime downloads and receipts](#runtime-downloads-and-receipt-inputs), GPT, per-drive BOOT settings,
[detached iBoot checkpoints](#detached-iboot-checkpoints) and [ordered write plans](#write-plan). See
[partition verification](rust-migration.md#partition-maps-render-attachments-and-driver-events).

This [migration](rust-migration.md#phases-10-to-22) map uses `78de17a` as the reference for macOS 27.2.1 (26B131).
The [migration record](rust-migration.md#migration-record) tracks progress. The map gives proposed destinations
under `crates/`. Create packages only as their first implementation lands. A reference result, source move, Rust
comparison, production switch, 8 GB Pi 5 check and [final retirement](rust-retirement.md#verification-and-sign-off)
are separate events. Record original paths and revisions when removing superseded C and C++.

At `3e51b0ea` all 58 roots, 499 exclusions and 22 fixed inputs resolve. The DVFS output and
encoder fixtures stay outside the runtime key.

At `7b1258d1` all 58 roots, 497 exclusions and 22 fixed inputs resolve. The
[diagnostic header generator](../crates/driver-wifi/tools/debug_header.rs) is excluded from runtime inputs.
The driver and the version 6 ABI definitions remain included.

At `a5fffc73` all 58 source roots, 496 exclusions and 22 fixed inputs resolve. The
[installer key](../crates/tools-installer/src/source_key.rs) excludes the moved Darwin startup workload,
the shared hosted log formatter, the SD card fixture and both Wi-Fi station models. Production startup
and transport changes still invalidate the source build.

## First port

The pilot moved [BootArguments](../kernel/image.py) to [boot_args.rs](../crates/tools-image-builder/src/boot_args.rs).
[The packer](../kernel/pack.py) is the only producer. Stage 1 reads the layout before macOS starts. The Rust unit target
reuses the three boot argument cases in [`ImageAbiTests`](../tests/test_fileset.py). The fourth case exercises payload
transfers, now covered in the layout port. All four can run without a kernelcache, firmware, a disk or elevated privileges.

| Operation | Observable contract |
| --- | --- |
| Encode | Produce exactly 4,096 bytes in little-endian order. Preserve version fields, padding, the translated tree address at `0x60`, command at `0x6c` and actual RAM size at `0x478`. Reject inconsistent memory sizes and a tree below physical memory. |
| Check the command | Preserve the byte-oriented option check, including mixed case and leading dashes. Reject AMFI overrides, embedded NUL and commands over 1,023 bytes. An unrelated option value containing `amfi` is valid. |
| Locate the serial slot | Return `0x6c + command.len()`. Reject an existing `serial` option. Allow at most 1,014 bytes when reserving ` serial=3` and its NUL. A 1,023-byte command still encodes on its own. |

Run the reference and [Bazel targets](../crates/tools-image-builder/BUILD.bazel) from the repository root.

```sh
python3 -B -m unittest discover -s tests -p test_fileset.py -k ImageAbiTests
bazelisk build --lockfile_mode=error //crates/tools-image-builder
bazelisk test --lockfile_mode=error //crates/tools-image-builder:tests
```

The [host command](../crates/tools-image-builder/src/main.rs) accepts eleven little-endian 64-bit fields followed by
the command bytes. Compare the full block, 32-bit slot, suffix and rejections against Python. Only the block is an
image payload. Stage 1 uses the slot and suffix to enable serial logging when a working UART is selected for verbose
output. Keep [runtime verification](../tests/runtime.py) checking the command recovered from the final image.
The [installer source key](../crates/tools-installer/src/source_key.rs) now includes the Rust producer.

### Image layout and device tree

The [image builder](../crates/tools-image-builder/README.md) takes an ordered list of payloads. Rust checks
transfer bounds, emits the assembly and writes zero-filled gaps and aligned data. The Python `output_file`
context keeps [publication](#output-publication) with the parent process until the writer succeeds.

The [device tree builder](../crates/tools-device-tree/README.md) reads the template, edits the tree and returns
both serialized bytes and a property index. Keep the [Python reference](../crates/tools-device-tree/reference.py)
available for fixed-seed comparisons. Both Rust producers participate in the installer source key.

The [bank encoder](../crates/tools-device-tree/src/nvram.rs) creates the fixed 16 KiB CHRP v2 bank. The
[Python reference](../platform/device-tree/nvram.py) also supports other formats and generations. The packer
only needs generation one. Verify the two chosen-node values independently because the OS consumes the proxy.

### Stage 1 reservations

At `cc34ed2`, the [Rust memory planner](../crates/tools-image-builder/src/memory.rs) took over the fallback
profiles, radio bounds, panic log, framebuffer, kernel data limit and linked USB frame address.
[The packer](../kernel/pack.py) checks the linked frame bytes and preserves the order of firmware reads,
RAM disk inspection, assembly and publication.

Fixed-seed local comparisons for all three profiles matched 18 full synthetic images totaling 1,557,504 bytes.
They also matched 726,456 bytes of tree data, 427,452 bytes of assembly and 297,048 bytes of prefixes.
All six failure cases preserved the previous destination. Across the three host profiles, each run also
covered 30 accepted and 24 rejected reservations and 708 kernel address plans.
[The standalone Wi-Fi check](issues/open/098-wifi-image-layout.md) assumes a different prefix and memory layout.
Recheck the real 26B131 images and the final board memory map independently.

### Stage 1 source

At `4bdb1a2`, Rust generated six startup fragments. At `ced038d`, the
[generator](../crates/tools-image-builder/src/stage1.rs) began using validated transfer destinations
directly when it fills the [startup template](../crates/tools-image-builder/native/stage1.S.in).
The private `stage1` command replaces both `patches` and `plan`. Python passes the patch groups to the
image builder, assembles the result with the native console and USB bridge, and publishes after the Rust writer succeeds.
The [command description](../crates/tools-image-builder/README.md) gives the payload order and units.

At `431ed28` the [device tree planner](../crates/tools-device-tree/README.md#stage-1) began validating the
serialized property locations directly. It returns four reservation offsets, the frequency and nine clock
offsets, then 15 optional identity fields. A validation error can return only complete preceding groups.
Python still writes the intermediate tree after the reservation checks and rejects incomplete plans before
assembly. The no-argument tool still emits the full property index for comparisons. Both 26B131 source keys
read 1,265 files. Compare fixed and OTP identities, clock widths and late failures with real inputs.

At the first step, 18 synthetic image pairs and 384 sets of patches per profile matched. At the second,
27 pairs matched across 2,347,712 image bytes, 1,096,920 tree bytes, 585,705 assembly bytes and 449,688
linked prefix bytes. Inputs varied the RAM disk across 63, 64 and 65 bytes and included Wi-Fi data and
alternate serial slots. The comparisons used Clang and LLD. Eight rejection or cancellation cases and
two more runs with identity disabled matched. Six writer failures kept the prior file and inode and left
no scratch file behind. Two successful writes produced mode `0600`. Default, release and native sanitizer
runs each matched all 384 full sources against the Python generator and its transfer reference.

### Per-drive settings

The unprivileged [installer tool](../crates/tools-installer/README.md) renders both BOOT files from the current
templates, including on runtime cache hits. Their contents depend on the new drive and cannot be taken from a
cached image. A build or rendering failure stops preparation. The explicit `--runtime` path retains the Python
renderer because it supports Macs without a source-build toolchain. Running a host program supplied by the
external runtime would change the trust boundary. Keep this path independent until a verified local renderer
can ship with the installer. The format 5 receipt and the privileged writer are unchanged.

### Partition layout

[Python](../tools/prepare/layout.py) creates the GUIDs and supplies them in disk order. The
[Rust producer](../crates/tools-installer/src/gpt.rs) checks capacity and alignment, calculates partition
bounds and writes the protective MBR, both headers and both partition arrays. Python recovers byte ranges
from the primary entries. The explicit `--runtime` path uses `prebuilt_partition_map` without invoking Bazel.
Keep that comparison and the Swift writer independent of the Rust producer.

At fixed GUIDs, the primary and backup buffers and 8,240 partition tuples matched for 2,060 sizes.
The inputs included every sector offset within a MiB and protective MBR saturation. Six size errors matched.
Six simulated drive assemblies produced the same 42 write entries after normalizing temporary paths.
The fixtures used sparse files and simulated filesystem creation. No install or physical read-back ran.

### Output publication

**Installer scratch files.** [Swift](../tools/prepare/Sources/PectinSetup/Preparation.swift) creates a private
`0700` directory. The [launcher](../pectin-prepare) sets umask `077`. After the filesystem checks,
[layout.py](../tools/prepare/layout.py) writes `start` and `end`, obtains the complete [write plan](#write-plan)
and only then opens `writes.json` for a direct write. Redirecting the Rust tool's stdout to that file would
truncate it before validation. Keep the write in the parent. The same rule applies to explicit `--runtime`,
which generates the plan locally in Python.

The [process runner](../tools/prepare/Sources/PectinSetup/Process.swift) must report a successful exit before
Swift passes the plan to the drive workflow. A failed write may leave a partial file in scratch. Swift attempts
to remove the directory on scope exit. The [writer](../tools/prepare/Sources/PectinSetup/Drive.swift) independently
decodes the plan and checks all ranges and source files before transferring data.

On December 28, 2026, eight regular-file cases matched across source and prebuilt installations before and after
the planner switch (`3d268fa` and `d64f361`, 32 runs). New files had mode `0644` under umask `022` and `0600`
under `077`. Rewriting an existing file preserved its inode and mode `0640`. A rejected extent left the destination
untouched with or without an existing plan. Interrupting the parent before the write preserved the old plan. A 64-byte
file size limit and a simulated interrupt after 31 bytes each propagated a failure and left the corresponding
prefix in scratch.

**Kernel images.** The [shared context manager](../kernel/image.py) gives the parent a same-directory temporary
file and replaces the destination after a successful close. [`prepare_kernel`](../kernel/build.py) opens the
reference and platform contexts before binding and commits them separately in reverse order. If the reference
rename fails, the platform image is already published. [`finish`](../kernel/patch.py) opens its output only
after the final platform checks. [`PackedImage.write`](../kernel/pack.py) directs the Rust writer to the
temporary file and waits for a successful exit. Giving the child the destination path would let it replace
the image after the parent was cancelled. Move the context with its orchestrating callers when they move to Rust.

The comparison at `f9007ad` matched 8,320 bytes and mode `0600` under umasks `022` and `077`. A simulated
write failure preserved the previous file. The December 28 repeat at `f9582e1` matched permissions and all bytes.
Seven failures preserved the old destination and left no temporary file. These covered two invalid prefix
lengths, short and excess payloads, a 64-byte file size limit, an interrupt and a failed rename. Replacing a
symlink left its target intact. Four paired-context trials covered success, interruption and failure of each rename. All three
[`RuntimeImage` cases](../tests/test_fileset.py) passed. These checks cover handled errors. Power loss and
uncatchable signals remain outside that guarantee.

### Next independent steps

1. **Parent orchestration.** Repeat the [publication checks](#output-publication) as each owning process moves.
   Preserve the separate image replacements and the installer's success check before Swift consumes the plan.
2. **Prebuilt installations.** Preserve [verification without Bazel](#prebuilt-runtime-verification). Before
   replacing the Python generators, establish how the release supplies and authenticates any required host tool.

## Source map

After `3b4a9627`, two [offline graphics commands](tools.md) began building their Rust executables
locally with Bazelisk. The [AppKit launcher](../tools/graphics/boot_logo.swift) supplies the pixels and
publishes the finished file. The [Python launcher](../tools/graphics/metallib.py) retains the format
notes and forwards arguments in the caller's working directory. Both Rust programs linked for ARM64
and Intel Darwin. AppKit compilation and output comparisons are pending. The installer excludes the
two offline sources from the runtime key and still tracks the common shader digest helper.

The [HEVC launcher](../tools/hevc/contexts.py) retains the Python function and command line. Rust checks
the HM-16.22 digest before running the Clang preprocessor, then selects 154 rows from 28 table ranges.
The generator is excluded from the runtime key. The table, license and Rust emitter remain inputs.
The original HM header was unavailable for an output comparison.

At `15eaedfa`, the [host converter](../crates/tools-cpu-translate/README.md) dropped the
[C stream adapter](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/tools-cpu-translate/native/host_abi.c) from its Bazel link and the runtime key.
The [Rust bindings](../crates/tools-cpu-translate/src/ffi.rs) use the standard streams from each platform's
libc. The two Darwin architectures import `__stdinp` and `__stdoutp`. Linux imports `stdin` and `stdout`.
Both keep the four stream operations, inherited signal disposition, input-error check and final flush.
The standard Cargo workspace build now links without passing an extra archive to the linker.

At the reference revision, 31 Python files, 14 shell files and nine Swift files live outside the test suites. The
shell count includes five extensionless commands. Swift includes the package manifest. Another 15 Python files,
32 shell files and one Swift file are under `tests/` or in the installer suites. One Wi-Fi verifier there also
generates a production linker input. The counts include adapters and recipes. Keep
[the public commands](tools.md) and the [Makefile](../Makefile) working as the implementations move.

### Kernel and runtime

The [manual build](runtime.md#build-and-verify) and installer converge on `make runtime`. Graphics supplies the
signed bundle and Trusted Firmware-A supplies the startup stub. [kernel/build.py](../kernel/build.py) checks
the inputs, translates the kernel, links EL1, builds the drivers, applies the final patches, prepares optional
Rosetta translators and calls [pack.py](../kernel/pack.py). The packer links EL2 and assembles `BOOT/kernel_2712.img`.
The build then copies the firmware files and runs [tests/runtime.py](../tests/runtime.py).

| Source at `78de17a` | Owner and next boundary | Comparison |
| --- | --- | --- |
| `kernel/image.py` | `tools-image-builder` owns boot arguments and image layout. Atomic output and shared BOOT validation remain in Python. The installer also calls `verify_boot_files`. | [Fileset and image tests](../tests/test_fileset.py), missing or empty firmware and disk-specific runtime rejection in the installer tests |
| `platform/device-tree/appledt.py`, `usb_bridge.py`, `nvram.py` | `tools-device-tree` owns the Apple tree, PCIe bridge and initial CHRP v2 bank. Keep firmware DTBs and overlay separate. | [Tree](../tests/test_tree.py) and [bridge](../tests/test_apple_usb.py) fixtures. Compare the whole 16 KiB v2 bank at both chosen-node properties against `empty_bank`. No direct Python bank fixture exists. |
| `kernel/pack.py` | `tools-device-tree` plans the patch fields. `tools-image-builder` plans memory reservations and renders Stage 1. Rust writes both radio records. Separate trust records and native tool invocation. Keep native instructions and linker inputs. | Compare indexed USB, UART and firmware FDT reservations, transfer ranges, image header, startup stub and signed binary records. Run `make verify`. |
| `kernel/fileset.py`, `kernel/translation/compatibility_26b131.py`, `el1.py` | `tools-kernel-pack` validates the original executable span and imports, calls [tools-cpu-translate](../crates/tools-cpu-translate/README.md), then applies release rules and binds EL1. | `ImportSlots`, `TranslationBoundary`, `ControllerBindings` and `RecoverableFaults` in [test_fileset.py](../tests/test_fileset.py). Require the pinned translated digest before binding. |
| `kernel/interfaces/bindings.py`, `gen_pwrbtn_kpi.py`, `gen_wifi_native_boot.py` | [Rust](../crates/tools-kernel-pack/README.md) resolves the power button bindings. [Python](../kernel/interfaces/bindings.py) still reads symbols and tables and checks [26B131.json](../kernel/interfaces/26B131.json). The Wi-Fi generator imports [verify_wifi_native_wcl.py](../tests/wifi/verify_wifi_native_wcl.py) to emit `wifi_native_wcl_addrs.ld`. | [Binding tests](../tests/test_bindings.py), then byte comparisons of generated headers and linker scripts on the verified cache. Keep synthetic KPI output compile-only. |
| `kernel/interfaces/build.py`, `apple_usb.py`, `host_kext.py`, `kernel/patch.py` | `tools-kernel-pack` builds freestanding objects and applies verified changes to the working copy. Keep the translated reference separate from the EL1-bound input. | [USB import tests](../tests/test_apple_usb.py), [host kext tests](../tests/test_host_kext.py), driver suites and intermediate image comparisons |
| `kernel/build.py`, `tools/freestanding.py` | Keep top-level assembly in `tools-image-builder`. Give Bazel the compile and link steps. Preserve code checks shared by EL1, EL2 and the Rosetta hook as each caller moves. | Compare architecture, ABI, symbol and instruction checks, including EL2's distinct x18 rule. Run [CPU tests](../tests/cpu/run.py) and both runtime builds. |

For full images, `pack.py` fills `/device-tree/chosen/random-seed` with 256 fresh bytes. Compare deterministic
components byte for byte with identical inputs. For independent builds, locate and account for the seed by its
indexed property and check the rest of the tree, the embedded copy and the remaining image. Preserve production
randomness. Compare manual and installer builds against their own references because the installer omits the
manual profile's extra signature records.

### Build recipes and standalone tools

| Source at `78de17a` | Owner and dependencies | Evidence before retirement |
| --- | --- | --- |
| `third_party/{mesa,llvm,tf-a}/build.sh` | Keep recipes, patches and pins in [third_party](../third_party/). Match [installer downloads](../crates/tools-installer/src/downloads.rs), including optional Intel LLVM inputs. | Rebuild with identical inputs. Check Mesa libraries and flags, Intel LLVM archive and TF-A `bl31.bin`. |
| `graphics/build.sh`, `graphics/flags.sh`, `crates/tools-gpu-test/native/build.sh` | Bazel builds the host commands. [Renderer archives](../crates/graphics-metal/src/renderer/archives.rs) and [GPU diagnostic assembly](../crates/tools-gpu-test/src/assemble.rs) share the native flags with offline comparisons. | `make test-graphics` and [GPU diagnostic](../crates/tools-gpu-test/README.md) offline, then the physical GPU |
| `graphics/metal/shaders/link.py`, `graphics/metal/build.py`, `graphics/metal/notices.py` | [Rust](../crates/graphics-metal/README.md#build-tools) compiles fixed programs and links, stages and merges the slices. Python checks WebKit headers, invokes Bazel, signs and verifies. | [Seven shader tests](../tests/graphics/test_shaders.py), all 29 program pins, [notice tests](../tests/test_notices.py), `make test-slice test-metal test-metal-intel` and the signed bundle |
| `tools/rosetta/adapt.py`, `libraries.py` | Keep host orchestration outside the freestanding `rosetta-hook`. The [standalone command](rosetta.md#existing-installations) also uses the installer's restore and progress helpers. | Compare translator files, links, signatures, Intel libraries and cached translations. Exercise both Intel selections and run Intel apps on the Pi. |
| `tools/graphics/boot_logo.swift` | AppKit draws the SVG. [Rust](../crates/tools-image-builder/src/logo.rs) validates pixels and encodes the palette and runs. | Compare the 336 × 224 RLE output on identical pixels and check its placement in the first `0x6000` image bytes. |
| `tools/graphics/metallib.py`, `tools/hevc/contexts.py` | The [Rust archive reader](../crates/graphics-metal/src/archive.rs) builds separately from the runtime. The [offline CABAC generator](../crates/hevc-bitstream/src/generate_contexts.rs) now lives with the Rust bitstream emitter. | Compare list, slices, extract and extract-all on local archives. Regenerate [cabac.rs](../crates/hevc-bitstream/src/cabac.rs) from the pinned HM header with Clang. `make test-hevc` exercises generated data. |
| `tools/storage/boot/pectin-boot`, `setup.sh` | This [optional Pi command](../tools/storage/boot/README.md) has its own installation and permission model. Preserve explicit setup, drive selection and unprivileged inspection. | [Boot tests](../tests/test_boot.py) redirect shell paths in temporary copies. Use test-only wiring for Rust. Check selection, clones, stale mounts and uninstall on the Pi. |
| `crates/tools-lab/prepare.py`, `src/sample.sh`, `recovery/{init,lease,pctl-recovery}` | [tools-lab](../crates/tools-lab/README.md) already owns the controller. At the baseline, Python assembles recovery, the sampler runs on macOS and the other scripts run in Linux recovery. Recheck the current owner before starting. | The baseline `:tests` suite is lint and formatting only. Verify image contents, sample parsing, DHCP recovery, status, staging, rollback and one-time boot separately. |

### Renderer archives and GPU diagnostic

The Rust commands follow the two graphics build scripts at `1d9bf3dc`. Each launcher imports the
[common compiler flags](../graphics/flags.sh). A host-native `prepare-slice --archives` builds the
requested target libraries under a separate Bazel prefix. It preserves the order of the six renderer and
five compiler objects, the ARM-only fixed program build and the separate Intel LLVM include directories.
The device archive retains mode 0644. Relative `LLVM_CONFIG` paths still resolve from the caller's directory.

The [Metal launcher](../graphics/metal/build.py) checks WebKit inputs before starting the build.
[`--assemble`](../crates/graphics-metal/src/renderer.rs) links the requested slices, stages the unsigned
resources and merges the executable before Python signs and verifies it. The prebuilt installer can still
verify the notices independently. Both architecture builds include the archive builder in their runtime key.

[`assemble-gpu-test`](../crates/tools-gpu-test/src/assemble.rs) builds the shared decoder with V3D 4.2 and
7.1 packet definitions. It links the Rust diagnostic with the native device, job, shader and IOKit objects.
The offline build tool stays outside the runtime key. The [local checks](rust-migration.md#camera-controls-and-renderer-builds)
cover cross-compilation and inspection links. Full SDK integration and output comparisons remain open.

### Unsigned Metal resources

At `bf127a0` the [Rust host tool](../crates/graphics-metal/src/bundle.rs) creates the executable directory,
plist and 14 notice sections. The [registry](../graphics/metal/notices.py) supplies ordered titles and
input paths. An independent Python verifier remains available on prebuilt installs. Both default and
release builds produced the same 794-byte plist and 120,360-byte notices as `126a1bf`. The [bundle
builder](../graphics/metal/build.py) now delegates the slice links, freshness checks and architecture
verification to the [Rust renderer tool](../crates/graphics-metal/src/renderer.rs) before signing and
verifying the whole bundle. The three headers and five TAPI stubs in the
[Metal crate](../crates/graphics-metal/native/renderer/) match the former Python strings byte for byte.
The link uses the same stub order and exports only the principal class. Check the complete signed
bundle on macOS.

### Fixed Metal programs

At `65b540a` the [graphics build](../graphics/build.sh) began passing the
[29 pinned hashes](../graphics/metal/shaders/programs.sha256) and header destination to `compile-fixed`.
The [Rust linker](../crates/graphics-metal/src/link.rs) uses the existing `shasum` tool on each canonical
record. It checks all names, descriptors and limits before replacing the header in the destination directory.
Both installer settings include the Rust linker and manifest and exclude the
[Python reference](../graphics/metal/shaders/link.py).

At that revision the local Mesa build verified all 29 hashes unchanged. The 11 JSON groups matched the prior compiler across
31,056 bytes. The 42,701-byte header matched the reference and defines 11,296 resident bytes. Both Objective-C
architectures compiled against the Rust-generated header with diagnostics disabled and enabled.

After `3b4a9627`, [Rust](../crates/graphics-metal/src/nir/compiler.rs) now selects the compiler keys and
translates the ten supported uniforms directly. The rebuilt host tool linked against Mesa. Generating
and comparing the 29 pinned programs is still pending for this revision.

## Installer and drive safety

Keep [`./pectin-prepare`](../pectin-prepare) as the public entry point. The wrapper checks the Apple silicon host
and Xcode, sets the search path and a private umask, then builds and runs the Swift executable. Keep the Swift UI,
system interfaces and [package manifest](../tools/prepare/Package.swift) alongside the portable `tools-installer`
logic as it moves. The following paths are relative to [tools/prepare](../tools/prepare/).

| Stage | Reference | Contract to verify |
| --- | --- | --- |
| Consent and process control | [Sources/Prepare/main.swift](../tools/prepare/Sources/Prepare/main.swift), `Sources/PectinSetup/{Process,Progress}.swift`, `progress.py` | Keep prompts, cancellations, argument boundaries, terminal process group, exit status and per-pass byte progress. Preserve the separate confirmation for legacy setup removal. |
| Media | `Sources/PectinSetup/{Release,Media}.swift`, `restore.py`, `sources.py` | Check exact release, archive size, digest, protected partial downloads and the Erase identity. Verify compressed members and unpacked payloads. Keep LZFSE, Apple image handling, tool checks and dependency downloads at their existing interfaces. |
| Runtime | `Sources/PectinSetup/Preparation.swift`, [prepare.py](../tools/prepare/prepare.py), [tools-installer](../crates/tools-installer/README.md), `26B131.json` | Rust selects source downloads and walks new receipt trees. Keep private scratch cleanup, the build lock, source-key reuse and independent format 5 verification. `build` stops before disk planning. |
| Layout | [layout.py](../tools/prepare/layout.py), [apfs.py](../tools/prepare/apfs.py) and [tools-installer](../crates/tools-installer/README.md) | Rust generates the source installer's GPT, per-drive BOOT files, xART role and checksum fields and ordered `writes.json`. Python keeps filesystem seeks, detached image updates, System/Data group and iBoot verification. |
| Volume installation | [install.sh](../tools/prepare/install.sh) called by `apfs.populate` | Preserve device and UUID checks, read-only System and cryptex mounts, writable Data and Preboot mounts, cleanup, optional account, SSH and Rosetta choices. Keep the external APFS helper pinned. |
| Disk writer | [Sources/PectinSetup/Drive.swift](../tools/prepare/Sources/PectinSetup/Drive.swift), `Preparation.swift` | Preserve physical-store exclusions, SD eligibility, IOKit identity rechecks, exclusive open, privilege drop, write validation, sync, read-back and eject. Keep five-partition reclaim separate from new installs. |

### Runtime downloads and receipt inputs

Relative to `0eccb923`, the [download planner](../crates/tools-installer/src/downloads.rs) reads the two
[WebKit header pins](../media/hevc/spi/HEADERS.sha) and orders five device trees, the D0 overlay, four radio
files, Mesa and TF-A. Intel builds add LLVM and Rosetta between Mesa and TF-A. ARM builds remove the cached
Rosetta package at the same point because [Make](../Makefile) uses its presence to enable Intel support.
[Python](../tools/prepare/sources.py) retains the shared downloader, digest and temporary file handling,
the separate APFS helper and pip installation. A planning failure stops the build.

After Make succeeds, the [receipt generator](../crates/tools-installer/src/products.rs) reads the runtime
directory as raw bytes. It walks BOOT and then the Metal bundle. It rejects links in sorted order and includes
both [Rosetta translators](../tools/rosetta/adapt.py) in their declared order when present. The format 5 JSON
uses Python's path component order and ASCII escapes, including surrogate escapes for undecodable bytes.
The `receipt` command replaces the per-tree `products` command from `f6f54478`.

Rust hashes each file through [the host SHA-256 tool](../crates/tools-installer/src/sha256.rs) already
required for the source key. A failure of `/usr/bin/shasum` during receipt generation now stops the build
before [Python](../tools/prepare/prepare.py) opens `installer.json`. Python writes the complete receipt,
walks the files independently and checks their hashes with `hashlib` before publishing `sources.sha256`.
Cache hits and [prebuilt installations](#prebuilt-runtime-verification) use only the independent verifier.

Static comparison preserved the six firmware tree entries, eight radio and archive records and three URL
prefixes. The Mesa and LLVM digests and the TF-A Git revision agree with the manual recipes. Both Intel
settings include the download planner, receipt generator, SHA-256 helper and WebKit manifest in the
[source key](#runtime-source-key).
The Linux ARM64 installer command compiled locally. Compare the ordered downloads, rejection paths, full
receipt bytes and cache reuse on macOS with both Intel settings. No installer or hardware workload ran.

### Detached iBoot checkpoints

At `a2d17238`, [the Rust encoder](../crates/tools-installer/src/xart.rs) started validating the xART
volume copies selected by [the installer](../tools/prepare/apfs.py) after it detaches the private
iBoot image. The host tool receives only a UUID and complete 4,096-byte blocks. It checks the identity,
magic, name, checksum and unassigned role of each copy before returning any updates.

The parent checks the response length, role and checksum on private copies before writing at the
original offsets. It keeps exclusive control of the mapping and reattaches the image read-only for
verification. An explicit `--runtime` install retains the Python encoder and needs no Rust build.
The [existing detached-role workload](../tools/prepare/test_prepare.py) still checks that a later
damaged copy prevents all changes. Its execution and the macOS volume checks remain pending.

### Prebuilt runtime verification

Use [`build --runtime`](../tools/prepare/Sources/Prepare/main.swift) with a trusted installer runtime and the
matching local IPSW to check inputs without selecting a drive. This skips the Rust and Bazel build. The
[launcher](../pectin-prepare) still builds the Swift CLI with Xcode.
[Prebuilt mode](../tools/prepare/Sources/PectinSetup/Media.swift) requires Homebrew Python and `ipsw`.
Drive preparation also uses Clang to build the [pinned APFS helper](../tools/prepare/sources.py).

**26B131 host check.** Copies of both [`f1d9b0f` builds](rust-migration.md#shader-traversal-and-hosted-fixtures)
passed [verification](../tools/prepare/prepare.py) with temporary format 5 receipts covering 13 files each.
The checks included BOOT, notices, strict Metal signature verification and both ARM slice hashes in the kernel.
For each copy the verifier rejected a missing or old receipt, a wrong build and an incorrect kernel digest.
An older runtime matched its receipt but failed the wordmark check because its kernel still contained the
`7bf7d41` artwork, replaced at `2685fa3`.

The compiled Swift CLI accepted one copy with Bazel, Bazelisk, Cargo and Rust absent from `PATH`.
The [catalog](../tools/prepare/Sources/PectinSetup/Release.swift) matched the 25,595,954,706-byte IPSW.
The [restore checks](../tools/prepare/restore.py) used the pinned manifest and verified cached images.
Separately, the prebuilt generators accepted 24 settings combinations, rejected eight invalid ones and produced
three ordered write plans on regular files without starting a subprocess. The ARM-only package rejected Intel
mode. Intel installation, physical transfers, read-back, eject and [Pi startup](rust-migration.md#final-pi-verification)
remain open.

**Release boundary.** Temporary receipts establish consistency only. [CI](../.github/workflows/ci.yml) tests
the installer but publishes no authenticated runtime or standalone installer generator. Keep the Python path
for explicit `--runtime`. Use [the installer build](../tools/prepare/README.md#other-commands) to create real
receipts. [Manual builds](../Makefile) clear them. Review the [distribution terms](runtime.md#runtime-distribution)
and [host checks](rust-migration.md#graphics-layout-and-display-inputs) before packaging a replacement.

### Power button bindings

At `7cbaeff`, the [driver build](../kernel/interfaces/build.py) uses the [Rust generator](../crates/tools-kernel-pack/src/power_button.rs)
for IOHIDEventService. The generator checks the ordered symbol list, both table lengths, all five overrides
and the three standard slots when present. Python reads the kernel and writes both generated files.
Both synthetic driver links produced the same 649-byte script, 487-byte header and complete ELF as
`7cf0112`. The [Python generator](../kernel/interfaces/gen_pwrbtn_kpi.py) remains for comparison.
Both installer keys include the new tool and exclude the reference. Compare real slot values against
the verified 26B131 input before using the result on hardware.

### Radio records

At `6413624` the [image builder](../crates/tools-image-builder/src/radio.rs) reads the Bluetooth header
and encodes the 24-byte Bluetooth and 32-byte Wi-Fi records, including the payload CRC32. It checks the
Wi-Fi argument dependencies in their original order and selects Wi-Fi and HEVC interrupt settings.
The [packer](../kernel/pack.py) owns file access, input limits and firmware hash verification. At
`c1ec1d8` the option scan accepts malformed argument bytes as non-whitespace. Strict encoding of the
original arguments still occurs at the boot record step. Confirm byte parity with the actual firmware
in the full 26B131 build.

### Runtime source key

At `e41c679f` all 58 roots, 493 exclusions and 22 fixed inputs resolve. The independent Wi-Fi record builder
and V3D decoder projection are fixture inputs. Metal now uses `graphics-v3d/src/tiling.rs` in production.

At `9c0f78a4` all 58 roots, 492 exclusions and 22 fixed inputs resolve. The separate freeze diagnostic
replaces its C++ source and header in the exclusion list. The Wi-Fi frame workload is excluded individually.

At `764e1c99` all 58 roots, 492 exclusions and 22 fixed inputs resolve. The 18 additional exclusions
cover the startup, boot media, EAN and Wi-Fi fixtures and the shared SDHCI PIO model.

At `90a38f77` all 58 roots, 474 exclusions and 22 fixed inputs resolve. The WPA2 and board-identity
workloads are excluded individually. The compositor renderer key no longer lists its retired headers.

At `79e240bf` all 58 roots, 472 exclusions and 22 fixed inputs resolve. The removed WCL worker
and native headers belonged to production directories. No test input was added or removed.

At `6e7a21cc` the source key resolves all 58 roots, 472 exclusions and 22 fixed inputs. The SDIO2
register model moved to the excluded [Rust unit workload](../crates/driver-wifi/src/tests/controller.rs).
The attribute and render pass headers no longer participate in the native source glob.

At `84cc68d8` all 58 source roots, 471 exclusions and 22 fixed inputs resolve. The WCL and HDMI
admission workloads are excluded from runtime freshness. Both obsolete NIR cursor headers left the key.

At `1f10978b` all 58 roots, 470 exclusions and 22 fixed inputs resolve. The HDMI rejection, model,
timing and wait files and the two SDIO workloads are excluded. Firmware validation, scanout clearing
and the shared audio generation source remain inputs.

At `f44f76ea` all 58 roots, 464 exclusions and 22 fixed inputs resolve. Exclude the
[Skywalk packet fixture](../crates/driver-wifi/src/tests/skywalk.rs) while retaining the packet path,
Bluetooth service, HDMI register windows and renderer storage in the source key.

At `7b7c7614` all 58 roots, 463 exclusions and 22 fixed inputs resolve. The
[UART model](../crates/driver-bluetooth/src/tests/worker.rs) is excluded. Its production worker,
shared timer, HVS plane selection and HDMI completion logic remain runtime inputs.

At `99165f7d` the 58 roots, 462 exclusions and 22 fixed inputs resolve. The RTC, NVRAM, HDMI and shared
IOKit additions are production sources. The changed fixture modules already have test exclusions.

At `3d5dd8f7` the 58 roots, 462 exclusions and 22 fixed inputs resolve. All original C and test paths
are absent or excluded. The new GPU, CPU, USB, texture and ticket modules belong to production.

At `ebfacc23` the 58 input trees, 462 exclusions and 22 fixed inputs all resolved. The platform cases
use the existing pin and polling test paths in the exclusion list. The new fan, audio notification and
shader modules participate in production builds.

At `b9aeb5d9` the 58 roots, 462 excluded paths and 22 fixed inputs resolved. The Ethernet and HEVC
assertion generators and mapped audio fixture are test inputs. The shared kernel records, compute dispatch,
GPIO activity state and production packed Ethernet accesses remain runtime inputs.

At `b836665d` all 458 exclusions under 58 roots and 22 fixed inputs resolved. The installer skips the
GPU class, IOKit and HDMI cases. It tracks the production method table and service code. The Metal
renderer tracks [program layout checks](../crates/graphics-v3d/native/program_layout.h) in place of
the former job adapter and drops the four retired compositor headers.

At `9325baf2` all 58 roots, 22 fixed inputs and 452 exclusions exist. The compiler draws, comparisons
and NVMe media fixture are excluded. The SD and NVMe service methods, NIR builder, shader passes,
audio packet, DMA and session logic remain production inputs.

At `10c7539f` all 58 trees, 22 fixed inputs and 446 exclusions resolve. The [IOKit segment cases](../crates/kernel-iokit/src/segment/tests.rs),
window vectors and compiler captures are excluded. The production descriptor, QPU, Mesa stage and
registration modules remain inputs.

At `9d15ab38` the installer tracked 58 input trees and 22 fixed files. All 405 individual exclusions existed.
The [compiler](../crates/graphics-compiler/BUILD.bazel) and [window](../crates/graphics-compositor/BUILD.bazel)
comparison files stay outside the runtime key. Retiring the comparison-only pitch wrapper also removed its exclusion.

At `844f3439` all 58 roots, 22 fixed inputs and 353 exclusions resolve. The split-pass and compositor
workloads, independent shader and parity references, capture and fixture files stay out of the runtime
source key. Remove obsolete comparison headers and shadow export inputs from that list when deleted.
The display, identity, boot selection and production submission paths remain runtime inputs.

At `48ec8343` all 58 roots, 22 fixed inputs and 328 exclusions resolve. Exclude the shader references,
queue simulations, shared-job client and display comparison sources. Include presentation statistics,
color input handling and cursor upload in the driver sources.

At `4f584496` all 58 roots, 22 fixed inputs and 298 exclusions resolve. Exclude the new comparison programs
and fixture data. Keep the production interrupt, display and shared renderer sources in the key.

At `80058580` all 58 roots, 22 fixed inputs and 281 exclusions resolve. The added AIR reference code,
V3D workloads and comparison-only compiler configuration paths are excluded. The shared GPIO bank and
NVMe reporting changes remain inputs to the runtime fingerprint.

At `b86840be` all 58 roots, 22 fixed inputs and 264 exclusions resolve. Keep both fixed-scene executables,
camera and Ethernet fixture code, tint checks and standalone compiler and AIR workloads out of the runtime
fingerprint. Changes to the live pin, camera, transfer and tint paths remain visible.

At `f0c38987` all 58 roots, 22 fixed inputs and 242 exclusions resolve. All 38 original C files are gone.
Render lists, fixed Metal resources and passes, AIR and color references stay out of the runtime fingerprint.
The [GPU reference](../crates/tools-gpu-test/src/reference.rs) is outside the runtime roots.

At `948b6424` all 58 roots, 22 fixed entries and 216 exclusions resolve. Only `graphics/compiler/mfcs.c`
remains among the original C comparison files inside those roots. The installed diagnostic still uses the
production Rust paths. Keep the [AIR arithmetic](../crates/graphics-air/src/nir/math/workload.rs), KMS,
color and draw workloads out of the runtime fingerprint.

At `820cc334` the 58 roots, 22 fixed entries and 201 exact exclusions resolve. Only four original C fixtures
lie within those roots. The GPU diagnostic is outside them. [Diagnostics](../crates/graphics-metal/src/diagnostics.rs),
[texture access](../crates/graphics-compiler/src/texture/access.rs) and [blur allocation](../crates/graphics-compositor/src/drawing_ffi/blur.rs)
remain runtime inputs. Their tests and the two failure injection modules are excluded.

At `8d8e538c` the [scanout workload](../crates/graphics-compositor/src/scanout/tests.rs) brings exact exclusions
to 194. All resolve. [Draw job projection](../crates/graphics-compositor/src/draw_plan_ffi/job.rs) stays in the
runtime key.

At `7fe014b1` all 58 runtime trees, 22 fixed entries and 193 exclusions resolve. Seven of the eight remaining
C originals are explicitly excluded. The generated [CABAC module](../crates/hevc-bitstream/src/cabac.rs)
replaces the header in the key. All 462 initializers retain the same values, order and HM credit. The
[generator](../crates/hevc-bitstream/src/generate_contexts.rs) now emits a Rust array directly. Byte-for-byte
regeneration from HM-16.22 and a new runtime receipt remain open.

At `df9f083f` all 58 runtime trees, 22 fixed entries and 192 exact exclusions resolve. Eight original C
comparisons sit inside these trees and are excluded. The GPU diagnostic sits outside. Stage 1, the shared USB
reader and receipt delivery are runtime inputs. The CPU workload files and compositor expectations are
excluded. This inspection did not create a runtime receipt.

At `3af8a84c` all 58 runtime roots, 22 fixed entries and 165 exact exclusions resolve. The [Pi tools](../crates/tools-pi/)
are outside the runtime trees. They add no registry dependencies. Test-only Apple Silicon instruction,
AIR, display, bus, Metal and compositor modules stay outside the key. The [fragment implementation](../crates/graphics-metal/src/fragment/blend.rs)
and the [native interface](../crates/graphics-metal/native/fragment.h) remain covered. This check inspected
the source selection without producing a receipt.

At `520eb57e` the [selector](../crates/tools-installer/src/source_key.rs) contains 58 runtime trees,
22 fixed entries and 154 exact exclusions. Every entry resolved in the committed tree. Retiring the
comparison-only decoder crate removed one tree. Ten of the 11 remaining original C files are excluded
explicitly. The GPU diagnostic is outside these roots. This is a static check of inputs only.

At `93653ac9` all 22 fixed entries, 59 source roots and 150 exact exclusions resolve in the Git tree.
Removed comparison inputs leave the list as their Rust workloads move into test-only files. The audit
checked file selection statically. It did not generate a runtime or compare installed receipts.

The [selector](../crates/tools-installer/src/source_key.rs) still walks 59 source roots in order.
At `b6b5f222`, all 22 fixed file entries and 176 exact exclusions are present. The new
[scalar pixel comparisons](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/graphics-metal/src/pixels_ffi/comparison.rs) are excluded.
The shared renderer headers, [grid](../crates/graphics-layout/src/lib.rs), driver sequence and
[receipt hashing](../crates/tools-installer/src/sha256.rs) remain inputs for either Intel setting.
At `1082000a`, the 175 exact exclusions included the comparison-only
[native frame check](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/platform/bcm2712/property_frame.hpp). Production
[display settings](../crates/platform-mailbox-channel/src/display.rs) call the
[Rust frame check](../crates/platform-mailbox-channel/src/property.rs) directly.

After `3b4a9627`, the [installer command](../crates/tools-installer/src/source_key.rs) took over the source
key for builds with and without Intel apps. The [launcher](../tools/prepare/prepare.py) retains the build
lock, receipt publication and independent verification. The command streams the original path and content
sequence into the existing host SHA-256 tool. Static comparison matched all 59 source roots in order
and all 174 exact exclusions after the offline tool changes. The Rust selector itself is a new input.
Recheck output equivalence with the same source bytes when command execution resumes.

At `bea2754e` both Intel settings read 1,341 inputs, including 875 crate files. Neither includes the
host stream adapter, EL1 bindings, six superseded translation headers or the four direct CPU test sources.
Changing 14 production inputs individually changed both keys. These include the EL1 linker, allocation
site, table size and Rust scanner. Varying all 13 checked comparison and test inputs preserved both keys.

At `d9f2aec1` both Intel settings covered 1,346 inputs including 874 crate paths. Each key now includes
[display timing selection](../crates/driver-display/src/modes/selection.rs). Both include the installer
manifest for Bazel and its command entry point. Neither includes the per-drive xART module, any standalone
`tests.rs` module or any of the 38 original C implementations.

At `c19d85db` both Intel settings covered 1,345 inputs including 873 crate paths. The two keys include
the [mode search](../crates/driver-display/src/modes/reconnect.rs), Metal bindings and the Bluetooth
driver's shared [page](../crates/kernel-io-pages/) and [radio](../crates/platform-firmware/src/radio.rs)
libraries. The xART encoder added later runs per drive, outside runtime construction.

At `3854e084` both Intel settings covered 1,344 paths, including 872 crate files. Both include the
HDMI sink and monitor code, the native sink adapter and the recording and stream interfaces. The
original 38 C files, serial queue, DDC wire, record pairing and sink handshake headers and standalone
`tests.rs` modules are absent.

At `1d7d279c` both keys read 1,342 inputs including 869 crate files. They track the PL011 port and DDC
discovery and exclude the original queue, record pair and DDC wire headers.

At `58a274d8`, [EDID discovery](../crates/driver-display/src/ddc/discovery.rs) replaced the comparison
header `drivers/display/record_pair.hpp` in both keys. Each covered 1,343 inputs including 868 crate files.

At `a99b21e`, both Intel settings covered 1,343 inputs including 867 crate files. The [serial library](../crates/driver-serial-stream/),
Bluetooth session and all three new Metal tile files were present. The 38 original C paths and
standalone `tests.rs` modules were absent.

At `357648e`, each Intel setting covered 1,335 paths including 859 crate files. Both included the new
Bluetooth queue, ring and adapter modules, camera capture and compiler pipeline policy. Neither included
the original 38 C paths or standalone `tests.rs` modules.

At `21108cf` both Intel settings read 1,313 source paths. Neither includes an original C implementation
or a `tests.rs` file. The source installer extracts the verified kernel and Device Tree members through
[tools-installer](../crates/tools-installer/src/restore.rs). The entry point, parser and build manifests
belong to the runtime key. Per-drive GPT, settings and write planning stay outside it. Prebuilt installs
use the original Python parser without starting Bazel. Keep the manifest check before extraction and the
decoded hash check after decompression.

The [installer](../tools/prepare/prepare.py) compares `sources.sha256` with `source_key` for the selected macOS
build and Intel app setting. A match still requires a valid receipt, boot files, signatures and bundled notices.
Check a rebuild and reuse separately. `make graphics` clears the stamp and receipt. An explicit `--runtime`
skips the source comparison and cannot establish which revision produced the supplied files.

Include each producer and its build inputs when wiring a port. The key covers the shared
[A76 rules](../crates/kernel-a76/src/lib.rs), [image geometry](../crates/graphics-layout/src/lib.rs) used by
V3D, Metal and the pass compiler, and the [Wi-Fi verifier](../tests/wifi/verify_wifi_native_wcl.py)
that generates a driver linker script ([P084](issues/fixed/084-wifi-generator-key.md)). It hashes the base
`config.txt`. The [per-drive tool](../crates/tools-installer/README.md) and `cmdline.txt` stay outside the
runtime key because the installer generates fresh drive settings even on a cache hit.

At `2e7bbfa`, [`NON_RUNTIME_SOURCES`](../tools/prepare/prepare.py) excludes 84 native files, 37 Rust test sources, the hosted
[EL1](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/crates/kernel-el1/src/host.rs) and former EL2 comparison modules and the
[GPU diagnostic module](../crates/graphics-v3d/src/diagnostic.rs) by exact path. Only the
[standalone GPU tool](../crates/tools-gpu-test/README.md) links that diagnostic. The test sources include separate
`tests.rs` modules, the [HDR](../crates/driver-display/src/scanout/tests/hdr.rs) and
[RTC](../crates/driver-rtc/src/tests/firmware.rs) fixtures and the [CABAC comparison](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/crates/hevc-decoder/src/contexts.rs).
The [HDR implementation](../crates/driver-display/src/hdr.rs), files with inline tests, the shared
[decoder](../crates/hevc-bitstream/src/emit.rs) and [table](../crates/hevc-bitstream/src/cabac.rs) remain covered.

Only the [mailbox C++ reference](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) includes
[`sink_caps.hpp`](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/drivers/display/sink_caps.hpp). The [Bazel glob](../BUILD.bazel) makes it visible to
[driver tests](../tests/drivers/BUILD.bazel), but none include it. The production key covers the
[Rust block parser](../crates/driver-display/src/modes/edid/blocks.rs),
[`edid_extension.hpp`](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/drivers/display/edid_extension.hpp) in the mailbox and
[`detailed_timing.hpp`](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/drivers/display/detailed_timing.hpp) through the HDMI
[video plan](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/drivers/display/video_plan.hpp).

EL1 now uses [Rust scalar accesses](../crates/kernel-el1/src/scalar.rs), so the key skips the
[C comparison](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/scalar.h). The [allocator](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/kernel/runtime/root_search.cpp)
checks the table size in [`kept_sites.h`](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/kernel/translation/kept_sites.h), so the key includes both
that header and the [Rust index calculation](../crates/kernel-el1/src/kept_sites.rs).
Remove an exclusion in the same change that restores a production consumer.
Check both Intel settings after changing the [dependency list](rust-retirement.md#dependency-changes).

At `2e7bbfa`, both Intel settings hashed 1,138 distinct files. The six files in the
[compositor comparison module](../crates/graphics-compositor/README.md#comparison-sources) stay out of both the
installer key and the Metal source freshness check. The [shared timing library](../crates/driver-i2c-timing/)
is a production input. Changing all 124 exclusions left both keys unchanged. Eleven individual changes to
production inputs changed both keys, including the timing implementation and both driver callers.

At `2aa1434`, both settings hashed 1,143 files. The [compiler](../crates/graphics-compiler/README.md)
and [VideoToolbox](../crates/hevc-videotoolbox/README.md) each added three comparison sources to the
exclusions. Changing all 130 exclusions preserved both keys. Changing any of 11 production inputs, including
the shared image layout, sample handling, stream operations and V3D backend, changed both keys.
At `a9ca482`, the [pipeline](../crates/graphics-v3d/src/diagnostic/pipeline.rs) and
[render job](../crates/graphics-v3d/src/diagnostic/render.rs) brought the exclusion count to 132. The hashed
count remained 1,143 for both settings. The production V3D and AIR sources still changed both keys.

After the HEVC split, both settings hashed 1,150 files at `41fabb1`. All 132 exclusions stayed outside
both keys. Individual changes to the bitstream crate root and emitter, layout calculations, engine and kernel
client, compositor order and V3D submission code each invalidated both keys.

At `21171d7`, both settings hashed 1,153 files, including 664 crate inputs. Editing all 133 excluded
sources, including the [Metal block-range fixture](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/graphics-metal/src/transfer_ffi/comparison.rs),
preserved both keys. Seven individual edits covering vertex decoding, deferred commands, device code,
transfers, HEVC mapping, HDMI audio and compositor recovery each changed both keys.

At `2c8fd2e`, the key covered the [register library](../crates/hevc-registers/) in place of the
comparison-only command crate. The kernel no longer includes [check.h](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/drivers/video/check.h).
Both Intel settings hashed 1,153 inputs at that revision, including 665 crate files. Editing all 134
explicit exclusions preserved both keys. Editing each of ten production sources covering commands,
driver admission, mapping, V3D and compositor draws and pools changed both keys.

At `5dd277d` the 26B131 keys read 1,294 sources. Both graphics archives check the
[shared Mesa cursor](https://github.com/nikhil-pandey/pectin/blob/873a302e276faf3eb7f3113f8415e2f6d4eadbe4/crates/graphics-v3d/native/nir_cursor.h) for freshness. The standalone GPU change
at `6a50233` leaves the runtime key unchanged from `58f8b5a`.

At `750e2e9` both Intel settings read 1,292 sources for 26B131. Each includes the
[compiler adapter](../crates/graphics-compiler/native/compiler_abi.c) and excludes all 38 original C paths.
The [renderer tool](../crates/graphics-metal/src/renderer.rs) checks the adapter and its headers for freshness.
Rebuild and verify the signed bundle before qualifying the release.

At `358342c` both 26B131 keys read 1,285 files. The [SMC directory](../crates/driver-sensors/src/smc.rs),
[texture walk](../crates/graphics-compiler/src/nir_ffi.rs) and its [Mesa cursor](https://github.com/nikhil-pandey/pectin/blob/873a302e276faf3eb7f3113f8415e2f6d4eadbe4/crates/graphics-compiler/native/nir_pass.h)
participate. Neither key reads `smc_keys.hpp`, `texel_fetch.h` or `texture_access.h`.

At `67a3778` the [texture binding module](../crates/graphics-compiler/src/shadow_ffi/binding.rs)
brought both 26B131 keys to 1,284 inputs.

At `0f26913` both 26B131 keys selected 1,283 files. The [compute bindings](../crates/graphics-compiler/src/compiler_ffi/bindings.rs),
[pipeline registry](../crates/graphics-compiler/src/render_ffi/lifetime.rs), [cache](../crates/graphics-compiler/src/shadow_ffi/storage.rs)
and [compositor events](../crates/graphics-compositor/src/flight_ffi.rs) all participate.

At `25e9c49` both 26B131 source keys selected 1,282 files. These include [stream replay](../crates/graphics-compositor/src/stream_ffi/replay.rs),
[render setup](../crates/graphics-v3d/src/job_ffi/setup.rs), [shader inputs](../crates/graphics-v3d/src/shader/nir.rs)
and [ACT policy](../crates/driver-power/src/led.rs).

At `c5ff5ef` both Intel settings selected 1,281 files, including the [channel](../crates/platform-mailbox-channel/src/channel.rs),
[FIFO](../crates/platform-mailbox-channel/src/transport.rs), [native table](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/crates/platform-mailbox-channel/native/channel.hpp),
[RTC sender](../crates/driver-rtc/src/mailbox.rs) and [visibility counters](../crates/graphics-compiler/src/pass_ffi/counters.rs).
The count was unchanged at `4175e94`. The retained shader linker and standalone compiler comparison module
remain excluded.

At `53b9fb2`, both 26B131 keys selected 1,272 inputs, including the
[RTC calendar](../crates/driver-rtc/src/clock.rs), [loop cleanup](../crates/graphics-air/src/air2nir/unroll.rs)
and [V3D compiler queue](../crates/graphics-v3d/src/iokit/compiler.rs).

At `dc9c740`, both Intel settings selected 1,270 distinct inputs. The [heap adapter](../crates/graphics-metal/src/heap_ffi.rs),
[shader library reader](../crates/graphics-metal/src/metallib.rs) and relocated
[LLVM compatibility symbols](../crates/graphics-air/src/zstd_stubs.rs) participate. The retained
[`heap_cache.h`](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/graphics/metal/heap_cache.h) is excluded. The compiler still builds `mfcs.c`.

At `3e0a65b`, both 26B131 source keys read 1,264 files. The GPU queue, workgroup passes and deferred
Metal commands participate. The standalone compiler comparison module stays out of both keys.

At `d0e4610`, both Intel settings of the 26B131 key read 1,258 distinct files. Both keys include
`air_entry_abi.c`, `compositor_abi.c`, `mfcs.c` and the polled NVMe implementation. Neither reads
`air2nir.c`, `mfws.c` or `block_io.hpp`. The Metal freshness check follows the new compositor adapter.

At `077932b`, the last production caller of [the block comparison header](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/drivers/storage/block_io.hpp)
moved to Rust. The installer excludes that header and [the direct block cases](../crates/driver-block/src/block/tests.rs).
Keep [the NVMe request adapter](../crates/driver-nvme/src/ffi/request.rs) and the shared block implementation
in both source keys. Recheck the fingerprints on the next installer run.

At `3c38ea7`, the installer began tracking [driver-block](../crates/driver-block/) in both modes.
The GPT tests moved with their owner. SD command tests, the new half conversion tests and the
retained native integral header stay outside the key. At `d62631b`, both modes counted 1,245 inputs,
including 759 crate files. All 37 changed runtime Rust files and 15 native inputs since `bb3a295`
changed both keys. All 142 exclusions stayed inert, including the host-only V3D diagnostic.

At `28024b1` and `cf2a955`, both settings covered 1,234 inputs, including 747 crate files.
All 139 exclusions stayed inert. Relative to `ec2f421`, changing each of 27 Rust and 13 native files
at the first revision and 28 Rust and 15 native files at the second changed both runtime keys.

At `057a8de`, ten Rust and seven native edits changed both keys. At `5e98037`, 18 Rust and
nine native edits changed both keys. At `274b010`, the two settings each covered 1,227 inputs,
including 740 crate files. All 24 Rust and 11 native edits changed the key. The 139 exclusions,
including [the vertex fixture entries](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/graphics-metal/src/vertex_ffi/comparison.rs),
had no effect.

At `038f707`, 16 Rust and eight native edits changed both keys among 1,218 inputs. At `60e328f`,
23 Rust and ten native edits changed both keys among 1,221 inputs, including 734 crate files.
Neither key changed for edits to the 138 exclusions.

At `326e738`, 24 Rust edits and 11 native edits changed both keys across 1,213 inputs, including
726 crate files. The 138 exclusions had no effect. All four production Metal dependency lists
omitted [the HDR matcher](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/graphics/compositor/hdr_backdrop_match.h). Both reference architectures
still include it with diagnostics on or off.

At `48fbc1f`, 12 Rust edits and nine native edits changed both keys across 1,208 inputs, including
720 crate files. The 137 exclusions remained inert.

At `a723d2e`, both keys included 1,200 inputs. At `bed5201`, 28 Rust edits and eight native edits
changed both keys. At `e0c0164`, 33 Rust edits and ten native edits changed both keys among 1,205 inputs,
including 717 crate files. The 137 exclusions had no effect.

At `01ea78f`, both keys changed for five edits among 1,194 inputs, including 706 crate files.
At `e00e009`, both keys changed for 13 Rust edits and five native edits among 1,196 inputs, including
708 crate files. The Metal [fragment fixtures](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/crates/graphics-metal/src/draw_ffi/comparison.rs)
raised the exclusion count from 136 to 137.

At `f264b6e`, all eight edits changed both keys across 1,185 inputs, including 697 crate files.
At `ea2d29c`, all 28 edits did so among 1,187 inputs. At `669d62f` the check covered 35 edits among
1,189 inputs and at `036b129` it covered 41 among 1,190. At `d45e1ed`, both keys included 1,193 files,
including 705 crate files. All 48 edits changed both keys. The same 136 exclusions held throughout.

At `211aa1c`, 10 edits changed both runtime keys across 1,181 inputs, including 693 crate files.
At `6ef7242`, all 22 edits did so among 1,183 inputs and 695 crate files. At `938a480`, both keys
covered 1,184 inputs, including 696 crate files. All 28 edits changed the keys. The 136 exclusions
held at each revision.

At `ed15bce`, all 29 edits changed both keys across 1,180 inputs, including 692 crate files.
At `d8f74af`, all 33 edits did so across 1,181 inputs, including 693 crate files. Changing all 136
excluded files together left both keys unchanged at each revision.

At `dda4b69`, moving the stage and validation adapters out of the production key brought both settings
to 1,178 inputs, including 690 crate files. All 136 exclusions held and five production edits changed
both keys. At `b3c5a4c`, the two comparison modules had still changed the keys.

At `9051c75`, all 12 edits to compositor and V3D inputs changed both keys with 1,179 inputs,
691 crate files and 134 exclusions.

At `1fe7d57`, both keys covered 1,173 inputs and 685 crate files. All nine edits changed the keys.
At `3c7466d`, all 18 AIR edits did so among 1,175 inputs and 687 crate files. At `a10e5d7`, all nine
edits including the four [PCIe library](../crates/platform-pcie/) files changed the keys among 1,178
inputs and 690 crate files. All 134 exclusions held.

At `a49035a`, nine individual edits changed both keys. The 1,172 inputs include 684 crate files and
all four files of [kernel-io-pages](../crates/kernel-io-pages/). All 134 exclusions held. At `7dbceb6`,
13 individual AIR, V3D and compositor edits changed both keys among 1,169 inputs.

At `a9051bd`, ten edits to production Rust inputs for SDIO, AIR, V3D and compositor pipelines changed
both keys. At `2425270`, the three RTC inputs did too. Both revisions covered the same 1,169 inputs,
681 crate files and 134 exclusions.

At `cf01bba`, both settings covered 1,169 inputs, including 681 crate files. Eleven edits to firmware,
HEVC identity, compute, compositor and V3D sources each changed both keys. All 134 exclusions held.

At `3a24ab7`, the same 134 exclusions held for 1,168 inputs including 680 crate files. Both settings
tracked changes to the two new storage paths, compute dispatch, draw emission, storage, pooling and V3D.

At `ced038d`, both settings covered 1,167 inputs, including 679 crate files. All 134 exclusions held.
Edits to each of the eight templates, Stage 1 generator, compiler sampler and attachment logic, compositor
input projection and pipeline lookup changed the key in both configurations.

At `2e85b38`, both settings covered 1,157 inputs, including 669 crate files. All 134 explicit exclusions
held. Editing the image packer, memory planner, two GPU sources, AIR interface, two compositor sources
or the V3D compositor interface changed both keys.

In the earlier [26B131 check](rust-migration.md#prebuilt-arm-inputs), Clang traced 333 repository inputs across
47 synthetic and 56 native Wi-Fi driver units with EL2 diagnostics on and off. Every input was covered.
In a temporary copy, changing all 118 excluded files left both keys unchanged. Editing 33 covered files
one at a time, including the block parser and all four files in the [layout crate](../crates/graphics-layout/),
changed both keys each time. Restoring the original files restored both keys.

### Write plan

Retain 512-byte sectors and the 31,000,000,000-byte minimum, or 60,000,000,000 for Intel apps.
Use identical fixture UUIDs for byte comparisons. Preserve `file`, `offset`, `skip`, `length` and optional
`sourceSize`. Check all ranges, overlaps and file sizes before the first write. Keep iBoot and system extents
ahead of FAT, backup GPT and finally the primary GPT with the cleared store. Require the existing `ERASE`
confirmation and recheck the target. Skipping read-back still requires complete writes and synchronization.

For source installations, [layout.py](../tools/prepare/layout.py) passes file sizes, resolved paths and partition
offsets to [the Rust planner](../crates/tools-installer/src/plan.rs). [The filesystem adapter](../tools/prepare/apfs.py)
keeps the existing `SEEK_DATA` and `SEEK_HOLE` calls and checks progress before seeking again. This keeps the Rust
tool independent of native file descriptors. Rust checks the sparse ranges, bridges gaps through 1 MiB and emits
the JSON entries in write order. Python pads the primary file through the store and publishes the plan only after
the tool succeeds. Explicit `--runtime` uses `prebuilt_write_plan` and `apfs.extents` without invoking a build tool.
Swift independently validates the plan and retains all drive access.

Compared with `3d268fa`, 222 sparse cases matched, including 200 generated maps, the exact gap boundary,
empty and sparse regular files, malformed ranges and seek errors. Six simulated assemblies from 31 GB to 4 TB
produced 42 entries per path. The Rust plan matched the original JSON bytes on the same files. After switching
the caller, the source and prebuilt paths matched the reference after normalizing scratch directory names,
including quotes, newlines and Unicode. Both GPT files and the cleared store matched byte for byte. Ten malformed
path or file descriptions failed before output. A forced planner failure left `writes.json` absent and did not
invoke the prebuilt planner.

The existing [`test_sparse_plan`](../tools/prepare/test_prepare.py) compares both paths on the same regular file.
All three installer Bazel targets passed in the default, release and sanitizer profiles. Python passed 25 cases
and skipped one without the Rosetta package. Swift passed 11, including transfer and read-back on regular files.
Physical installation, read-back, eject and Pi startup remain open.

## Verification

### Reference results

On December 28, 2026, the reference tools and tests at `78de17a` gave these results on an Apple silicon Mac running
macOS 27.3 (26C62) with Python 3.15.3. These checks used temporary files. No target disk or Pi was involved.

| Command from the repository root | Result | What it covers |
| --- | --- | --- |
| `make test-fileset` | 36 passed | Fileset and image 17, bindings 7, tree 5, USB 5, host kext 2 |
| `make test-notices` | 2 passed | Complete, missing and stale notices |
| `make test-boot` | 13 passed | BOOT CLI, setup and mocked disk operations |
| `swift test --package-path tools/prepare` | 11 passed | [Swift tests](../tools/prepare/Tests/PectinSetupTests/PreparationTests.swift) with simulated drives and regular files |
| `python3 -B tools/prepare/test_prepare.py` | 25 passed, 1 skipped | Installer fixtures including selected shell fragments. The Rosetta package was absent, so the translator signature check did not run. |

### Qualifying a replacement

1. Run the same inputs through the reference and Bazel-built Rust target. Keep existing assertions and compare
   failure behavior and outputs. Preserve cases that access implementation details in the owning crate. Include
   the normal and optimized Rust tests in [CI](../.github/workflows/ci.yml). Keep private inputs, signatures and
   lab operations outside shared caches under the [cache policy](rust-migration.md#cache-and-ci-policy).
2. On a Mac with the [local inputs](runtime.md#local-prerequisites), verify a fresh `make runtime` and `make test`.
   Check [driver scripts](../tests/drivers.sh) including the [GPT fixture](../tests/drivers/gpt_fixture.py),
   [graphics](../tests/graphics.sh), [Metal](../tests/metal.sh) and [Wi-Fi](../tests/wifi.sh) as applicable.
   `make test-cpu` runs separately with QEMU. The standalone [Wi-Fi ABI](../tests/wifi/verify_wifi_native_abi.py)
   and [image](../tests/wifi/verify_wifi_image.py) checks require their own inputs. Check which Intel suites ran.
3. Run [`./pectin-prepare build`](../tools/prepare/README.md#development) from the same sources without
   `--runtime`. Confirm it rebuilt with the Rust tool and check reuse separately. Verify signatures and notices
   for every affected bundle. Consult [credits](../ACKNOWLEDGMENTS.md) and [distribution](runtime.md#runtime-distribution)
   before moving or replacing adapted work. Keep Cam396's Project Malum credit and third-party notices.
4. Before retiring a boot-affecting reference, record an authorized [8 GB Pi 5 trial](../tests/pi/README.md)
   with build, firmware, boot medium and peripherals. For the pilot verify normal and verbose UART startup,
   reported RAM, graphical login and the selected root. For graphics, run the [fixed probe](../tests/pi/build-fixed.sh)
   on the board after building it on the Mac. For the installer, separately verify a confirmed spare-drive install,
   read-back, eject and first startup. Explain any host-only exception in the migration record.
