# Phase 22 · Retiring native dependencies

[Changes](#changes-after-34a6d31) · [Retirements](#dependency-changes) · [Work order](#work-order) · [HEVC](#hevc) ·
[Graphics](#graphics-and-diagnostics) · [CPU](#cpu-and-rosetta) ·
[Drivers](#drivers-and-platform) · [Metal](#metal) · [Sign-off](#verification-and-sign-off)

**Remove superseded C and C++ after moving their last consumers.** This covers comparison branches, headers,
fragments, tools and test fixtures. Keep the workloads, independent expected results and interface obligations.
Use the last revision and original path to reconcile future [upstream changes](https://github.com/Cosmo/pectin).
Record hardware evidence and final retirement separately.
Use the [four native roles](rust-migration.md#phase-22--continuous-deprecation) per operation. A file may still
contain active code, a required adapter and a comparison after one of its operations has moved to Rust.

## Work order

Close an operation through its last caller. Include test, tool, packaging and installer callers.
The [file map](rust-migration.md#migration-order-and-file-map) tracks the 38 original C paths. Use the
following order inside the larger driver, graphics and host-tool maps.

| Priority | Work to close together | Evidence for moving on |
| --- | --- | --- |
| 1 | Driver fixture exports, graphics comparison archives and their installer inputs | Run the original workloads against Rust. Check production and comparison symbol sets separately and test the runtime key with Intel apps on and off. |
| 2 | Rust calls to Rust through an exported C function, a native callback or a second archive | Trace the registered target. Move shared decisions behind ordinary Rust functions or a library dependency. Retain the C entry point only for a named native consumer. |
| 3 | Remaining [compiler operations](rust-native-audit.md#shader-translation-and-compilation) in the crate adapter and [Metal command encoding](../crates/graphics-metal/README.md#device-source-map) | Compare complete records, first failures and callback order. Check source consumers and signed release slices separately. |
| 4 | [Driver cores](rust-driver-audit.md) through their platform adapters, then [packaging and installer operations](rust-host-tools.md) | Inspect both driver links, the boot images and the verified prebuilt path. Keep device access and platform ownership with the verified caller. |
| 5 | [Reference board verification](rust-migration.md#final-pi-verification) | Start after all ports and host builds pass. Record each hardware result against the exact image used. |

Review code and evidence independently before closing a row. A comparison archive can remove exports from
production while leaving a test dependency open. Count those outcomes separately. A source move alone closes
neither one.

1. **Finish work already wired into Rust.** Check the [FFI inventory](rust-ffi.md) against actual imports. Start
   with hosted test exports, unused production inputs and build flags whose only remaining purpose is comparison.
   Check the installer key separately. A source can invalidate a runtime build even when no compiler selects it.
2. **Follow a shared operation through every caller.** For example, follow pacing through the decoder, engine
   and parity harness. Trace the separate driver and VideoToolbox uses of HEVC layout. Check the Stage 1
   consumer of a driver header before changing its default branch. Finish each group through the relevant
   tests, build tools and packaged artifact before starting unrelated work.
3. **Split the remaining mixed units by operation.** Use the EDID mode list and late Metal store actions as
   examples. Compare the complete result, including the first error and side-effect order. Leave device access,
   callbacks and ownership with their verified native caller.
4. **Defer all Pi checks until the entire code migration and host checks are complete.** During each port,
   record the pending workload and continue with the next port. In the final hardware pass on the 8 GB Pi 5,
   begin with root selection, both USB controllers, login and restart.
   Run the [component workloads](../tests/pi/README.md#reference-board-verification-matrix) on the same verified
   image. Close individual rows as their evidence becomes available. A missing device blocks only its own checks.

When upstream changes a ported operation, trace its callers again. Compare the new behavior with the Rust owner,
record the upstream revision and relevant notices, and rerun the affected checks before adopting it. Do not
re-enable a retired path as a production fallback.

## Dependency changes

**January 2, 2027 · [through `3e51b0ea`](rust-migration.md#sensors-clocks-and-metal-fixtures).**
Retired both remaining native sensor service files, their policy bridge, the generated HID slot header,
the platform mailbox translation unit and channel declaration, clock and DVFS wrappers, the Wi-Fi scan
header and three Metal headers. The HID services consume the same Rust slot data. GPIO and SMC share
one user-client argument layout. The ARC workload and genuine platform imports remain. Pi retirement is open.

The follow-up [HEVC port](rust-native-audit.md) removed the provider header and C fixture targets,
the Linux software header target and four stand-in headers at `f93565da` and `9e4bc1b8`. The native
constructor still pulls the Rust entry point from the Metal archive. SDK layout checks and the pthread
initializer are live build inputs. The [Metal fixture](../tests/graphics.sh) dropped one unused IOKit
export at `24efdd51`.

**January 2, 2027 · [through `7b1258d1`](rust-migration.md#usb-hid-radio-and-render-passes).**
Removed both USB units, both USB headers, the USB static library target, its Rust adapter and the obsolete
RP1 DMA export. The diagnostic station now builds from Rust, including its public ioctl generator.
The HID service replaced six C entry points with direct Rust calls. SMC still uses the HID slot header.
PMIC consumers read the three published values directly. Removed the Skywalk ring header and the Metal
resource, compute, pass, draw, texture, geometry and mesh headers after moving all clients and fixtures.
The Mesa-generated packet layouts and the native Wi-Fi registry still have consumers. Hardware checks remain open.

**January 2, 2027 · [through `a5fffc73`](rust-migration.md#startup-storage-radio-and-rendering).**
Removed the native EAN service, boot media owner, expansion header controller, Wi-Fi link, firmware and probe
translation units, and the final C++ test translation unit. Boot media, EAN and both Wi-Fi profiles link Rust
fixtures directly. Removed the separate storage, HEVC and Wi-Fi kernel archives and unused fixture header
exports. Dropped two compiler headers and the C draw, logging, worker and queue adapters. The public GPIO
client layout, native station providers and Mesa interface checks still have consumers. The 36 Pi gates,
[P065](issues/open/065-nvram-sync-status.md) and [P133](issues/open/133-hdmi-ddc-ownership.md) remain open.

**2 of 38 original paths retired · 0 of the remaining 36 verified on the reference Pi.**
Both retirements cover host-only operations. Keep the 8 GB Pi 5 check open for every other path.

**January 2, 2027 · [through `29bbbd5f`](rust-migration.md#storage-providers-and-serial-publication).**
Removed PL011, both serial headers, the old serial ABI module, the standalone kernel serial link and
the separate GPIO link. Removed the I²C and SPI callback adapters, headers and standalone links.
Dropped the USB block exports, twelve file-backed provider exports and the
registry fixture aliases no longer needed after EAN discovery moved to Rust. The Wi-Fi fixture and
graphics header checks remain. P124 and the 36 original Pi retirement gates stay open.

**January 2, 2027 · [through `9c0f78a4`](rust-migration.md#shared-startup-and-storage).**
Deleted the BSD root and board publication translation units and their helper headers, the unused native
heartbeat and the V3D device, IOKit and stream adapters. Removed the Wi-Fi control header and ten journal
entry points. The three remaining original migration adapters are AIR math, V3D shader and VideoToolbox SPI.
The [inventory](rust-migration.md#baseline-and-counting-rules) also counts six later C files. No Pi retirement
changed. The file-backed workload and startup fixtures linked without running.

**January 2, 2027 · [through `764e1c99`](rust-migration.md#darwin-storage-startup-and-radio-fixtures).**
Removed the startup, EAN and boot media C++ workloads and the SDHCI host header. Their Rust archives
link the corresponding live native service. Both Wi-Fi profiles now consume Rust scenarios. The class
boundary stays until the production controller moves. Removed the Mesa lowering wrappers, QPU field
projection and compiler options accessor. These changes do not close any hardware verification gates.

**January 2, 2027 · [through `90a38f77`](rust-migration.md#board-identity-networking-and-compositor-storage).**
All 38 original files have been removed. Use `8b9bac3b`
for the last snapshot before removal began. Historical entries below describe the consumers at the time.
The 36 hardware-dependent operations still await the final Pi pass.

| Group | Removed originals | Remaining comparisons | Next consumers |
| --- | ---: | ---: | --- |
| HEVC | 16 | 0 | Native SPI, layout and framework probes |
| Graphics and diagnostics | 15 | 0 | Native compiler inputs, inline packet writers and device mocks |
| CPU and Rosetta | 7 | 0 | Native instruction probes and assembly checks remain outside the original C map |

The [driver audit](rust-driver-audit.md#driver-branches-after-8b9bac3b) records the unused production branches.
The [native audit](rust-native-audit.md#source-removal-after-8b9bac3b) covers graphics and media. The
[interface inventory](rust-ffi.md#current-interfaces) distinguishes the C ABI still used by native code from
Rust test calls. File removal does not sign off the hardware, macOS packaging or runtime workloads.

The [board and network group](rust-migration.md#board-identity-networking-and-compositor-storage)
removed `wifi_native_wpa2.cpp`, `registry.cpp`, `keystore_identity.cpp` and their retired comparison
code. The two deleted test files now build as direct Rust cases. The disk fixture still drives the
installed journal path with its original scenarios. The compositor dropped 16 private headers.
At `90a38f77` Rust also replaced `rp1.cpp` and the native endpoint record.
Standalone boot-device, startup, disk and radio link C++ fixtures remain.

The [radio and display group](rust-migration.md#firmware-joins-and-display-publication) removed the native
backplane header, WCL join worker, board plane, HVS plane and layout headers. The firmware loader,
control link, WCL registry and display service still have native owners. The graphics compiler dropped
its old pass and variant operation tables. The compositor dropped `damage.h` and its separate table
entry points. The Objective-C renderer still calls the shared Rust table through the Metal interface.
At `e31de0ac` the display driver stopped calling five mailbox wrappers. At `6583b29e` the last four
native compositor shader builders left the color fixture.

The [SDIO2 and graphics group](rust-migration.md#sdio2-display-and-shader-operations) removed the
BCM2712 host, DAT1 handler, native link model and platform mock. The former discovery table and
nine SDIO planning and discovery exports have no callers. Firmware and station owners still need
the host lifetime and transfer interfaces. The native display bus, EDID, clock, core and receiver
headers and both compiler pass headers left the build. Retain the [DDC ownership check](issues/open/133-hdmi-ddc-ownership.md).

At `89c628d3` the separate BCM2712 KMS implementation, header, register callbacks and source list entry
left the tree. At `3d660477` the shared shader walks removed `pectin_shader_instructions` and
`pectin_shader_intrinsics`. Rust owns the render worker launch and clock.

The [WCL and modeset changes](rust-migration.md#wcl-modeset-admission-and-mesa-source-order) through `84cc68d8`
retired the native scan worker and event adapters, KMS mocks, paired-mode guard, two fixture targets
and the native NIR cursor and pass headers. Keep the optional lock check with NVStore until its native
types move. The radio command gate, Mesa validation and platform worker interfaces still have native callers.

The [radio and HDMI changes](rust-migration.md#radio-handoff-hdmi-modes-and-render-jobs) through `1f10978b`
remove four radio headers, six HDMI headers and fragments, and the C++ SDIO workload. Both Wi-Fi builds
use the kernel IOKit registration library for aligned reads, mapping and logging. Display uses the shared
audio generation transition and IOKit scanout clear directly. The separate forced rejection target and
two SDIO binaries are gone. Nine C++ test sources remain. Render jobs, shader graph traversal and draw
readiness no longer need the corresponding Pectin callback tables. Mesa owns the NIR source iterator.

The [Bluetooth and Skywalk ports](rust-migration.md#bluetooth-registration-skywalk-and-compiler-ownership)
through `f44f76ea` removed the CYW43455 service, the sysctl wrapper, two Skywalk implementations and
the packet fixture. The native SDIO station still submits frames to the radio. The hardware build needs
the 26B131 registry slots. Ten C++ workloads remain under `tests/`. Five HDMI headers and the render
template and image hoist headers left their builds. The three Bluetooth and identity headers are gone.
The previous source snapshot is `e055d43d`.

The [UART, HDMI and Mesa ports](rust-migration.md#uart-hdmi-and-mesa-passes) remove the Bluetooth and
audio slot C++ fixtures, their five mock headers, thirteen display headers and the fragment and compute
pass headers. The SDIO workload uses the existing Rust descriptor and byte-copy checks, dropping its
Bluetooth archive dependency. The serial suite shares the worker fixture. The shared timer and IOKit
mapping replace a driver-local delay and Bluetooth's direct page-plan dependency. Eleven C++ fixtures
remain under `tests/`. Use `8d64de05` for the sources before these removals.

The [RTC and NVRAM ports](rust-migration.md#rtc-nvram-hdmi-and-graphics-storage) removed two service
implementations and three headers. Six RTC exports and the NVRAM bounds export gave way to one entry
per service. HDMI uses the Rust mutex and callback slots. The renderer dropped the resource and shadow
headers. Queue, cache and fixture owners now call the Rust pipeline interfaces directly.

The [reporting and storage ports](rust-migration.md#gpu-and-cpu-reporting-storage-and-render-tickets)
removed the CPU reporter, Apple block driver, its private header and the two sampler headers. The
shared disk record still serves the SD, NVMe and USB adapters. The old GPU worker callback, DVFS
helpers and block geometry exports are gone. Metal still calls the public command-buffer entry points.

The [fan, audio and graphics changes](rust-migration.md#fan-worker-hdmi-and-render-completion) removed the
fan driver, both of its control headers, the platform executable source, three audio headers and the compositor
and AIR image format headers. The DMA route and window headers and `mfcs_imageblock.h` also left the tree. Firmware discovery, the SMC service and native graphics references still have
consumers. Keep all hardware decisions open.

The [ACT, packet and SDK ports](rust-migration.md#activity-led-ethernet-and-sdk-checks) removed the
remaining three C fixtures, the Ethernet interface workload and header, the AIR entry adapter and the
ACT driver and header. The SDK compiles assertion-only inputs and supplies the actual mutex initializer.
The original Mesa packet addresses and bit packing remain independent of the encoder. Verify these
comparisons on macOS and check both LED trigger modes, GPIO sharing and network traffic on the final Pi.

The [GPU and compiler ports](rust-migration.md#gpu-services-and-compiler-ownership) removed two
C++ workloads, the GPU service template, three C adapters and four unused compositor headers.
The GPU unit target now owns the class cases. The IOKit unit owns mapping and metaclass checks.
Metal no longer enumerates the retired headers or builder objects. Keep the packed Mesa field checks,
the device comparison against Mesa and the native service and DMA ordering checks. No Pi sign-off changed.

Through `9325baf2` the [block and capture ports](rust-migration.md#block-services-and-compiler-captures)
removed the native compiler client and NVMe service fixture. The storage script now uses the four Rust unit
targets and needs no macOS SDK or kernel objects. Neither the geometry export nor the compiler comparison
archive has a remaining consumer. SD and NVMe keep their distinct reporting rules and take the slot
numbers from the [same checked interface](../drivers/storage/storage_props.hpp). The audio workload
still includes a native register and interrupt harness.

Through `10c7539f` the [driver and graphics ports](rust-migration.md#driver-interfaces-and-graphics-workloads)
removed the GPU job and request descriptor clients, the WindowServer workload, decoder and separate Mesa
device fixture. The [storage suite](../tests/drivers/run_block_tests.sh) now builds the descriptor cases
with the IOKit crate. The native media fixture continues to check the installed service methods.
The remaining [compiler captures](../crates/graphics-compiler/src/mfcs_test.rs) use the same Rust creation
and release logic as production. Keep device, presentation, registration and storage sign-off open.

Through `9d15ab38` the [storage and graphics ports](rust-migration.md#storage-gpu-and-graphics-comparisons)
removed the SDHCI and NVMe C++ workloads and the dispatch, coarsening, pass and render C suites.
The boot comparison still uses a 34-sector PIO fixture. The compiler and compositor clients still have
native cases. The [GPU](../crates/driver-gpu/README.md) keeps the native mapping lock and hardware flush.
The tree contains 99 C and C++ source files and 369 headers and fragments.

Through `844f3439` the [frame and comparison ports](rust-migration.md#display-notifications-and-compositor-comparisons)
removed the separate scanout, hot-plug and identity executables and their Bazel targets. Rust now owns the
split-pass, hoist, variant, texture and shadow comparisons. The compositor client directly exercises the
renderer and decoder. Its C vectors, CPU reference and benchmarks remain. The boot harness still checks
IOKit ownership and firmware data. Reference Pi results remain outstanding for all affected drivers.

Through `48ec8343` the [display and graphics ports](rust-migration.md#display-updates-and-shared-graphics-jobs)
removed seven C comparison programs, six independent reference fragments,
and the AIR block decoder header. The shared job client now exercises the same Rust submission code as the
renderer. Display counters and cursor upload still need live checks. The framebuffer comparison remains open.

Through `4f584496` the [next ports](rust-migration.md#interrupts-scanout-and-rendering-workloads)
removed `rp1_msi.cpp`, the HEVC interrupt bus, scanout storage, text console and their redundant test
records. The AIR reflection, survey, V3D command list, partial group and depth/stencil comparisons now
live in Rust. The shared job comparison uses the renderer's direct Rust calls. Live interrupt ordering,
display transitions, GPU completion, signature validation and Pi retirement remain open.

Between `2380d8a4` and `80058580`, [Rust took over](rust-migration.md#shared-gpio-and-compiler-workloads)
`aon_gpio.cpp` and the clip, configuration, byte-dot, register interval and prepared-cache tests. The AIR
comparisons retired ten reference and comparison fragments and `air_math.h`. Keep the XNU lock shared
between the two drivers. The Mesa graph, inline builders and QPU unpacker still need native access.

Through `b86840be` the Ethernet and camera C++ comparisons, standalone tint, fixed scene and 11 other C
workloads have moved since `f0c38987`. The [ledger](rust-migration.md#driver-transfers-and-graphics-workloads)
records each replacement. The Metal comparison archive, vertex export, tint state ABI and original I²C
header have no callers. Keep the Darwin Ethernet SDK assertions, live DMA barriers, shared Metal headers
and remaining reflection comparisons.

At `509ea608` the GPU launcher lost its last C consumer. At `e221780c` the compiler shared its production
adapter with the remaining comparisons. [Job, color, fixed renderer and AIR workloads](rust-native-audit.md#offline-references-and-shared-compiler)
now use their Rust owners. The IOKit selector, firmware tree copies, pin helper and C++ pin test are gone.

Through `948b6424`, the last three removals were the standalone compositor, AIR arithmetic and V3D job sources.
[HDMI and shader comparisons](rust-migration.md#hdmi-and-shader-comparisons) lists their replacements. Retain
Mesa inline packers, private object layouts and the register trace probes while they have native consumers.

Through `820cc334`, [AIR reflection, V3D device and shader keys](rust-migration.md#device-and-reflection-workloads)
have left the C source list. The framework, drawing, diagnostics, texture and failure workloads also moved.
The native driver and renderer interfaces still have consumers. Keep SDK, Mesa and hardware checks open.

The [PCIe](../crates/platform-pcie/src/tests.rs) and [scanout](../crates/graphics-compositor/src/scanout/tests.rs)
workloads through `8d8e538c` retired the unused arithmetic wrappers, scanout inclusion fixture, reference
fragment and 13 comparison exports. The production job projection remains part of the runtime.

From `df9f083f` through `7fe014b1` the [CPU, driver, HEVC and graphics ports](rust-migration.md#cpu-probes-and-graphics-comparisons)
removed 11 C files and a net 22 headers and fragments. The [software mock](../crates/hevc-videotoolbox/src/software_test/framework.rs)
keeps the original symbol names for address checks and dispatches directly in Rust. The C expression recorder,
BC implementation and two decoder layout fixtures have no build dependencies left. Keep the live records
checked at the [driver boundary](../crates/driver-hevc/native/service.hpp).

Through `df9f083f` the [Stage 1 and native workloads](rust-migration.md#stage-1-and-native-workloads)
removed another 23 C and C++ files and 24 headers and fragments since `3af8a84c`. Rust now calls the hosted
EL1 operations directly. The private Stage 1 archive shares Rust endpoint discovery with the driver. The last
two HEVC originals, their inclusion fixture and the provider header left at `23f21195`. Keep the production
framework probes until a replacement can check Apple layouts and real registration.

Between `520eb57e` and `3af8a84c` the tree lost a net 22 C and C++ files and 27 headers and fragments.
The Apple Silicon checks kept their instruction tables and native signal boundary. The [mailbox](rust-driver-audit.md#mailbox-and-expansion-header)
lost its generic native tag builder, fixed display wrappers, dual C++ fixtures and simulated C callback table.
The [four Pi commands](../crates/tools-pi/README.md) remain pending on the reference board. The
[Metal and compositor workloads](rust-native-audit.md#metal-and-compositor-workloads-through-3af8a84c)
preserve native shader and render checks while retiring standalone comparison exports.

**January 1, 2027 · [through `b6b5f222`](rust-migration.md#hdmi-transmitter-installer-receipts-and-fixed-metal-rendering).**
The [transmitter](../crates/driver-display/src/link/phy.rs) executes one Rust program for both ports.
The [native KMS owner](https://github.com/nikhil-pandey/pectin/blob/4f471a1f5e98ead59c5d0035261435e8eb3f17f2/drivers/display/hdmi_kms_bcm2712.cpp) still lends calibration data, region
access and waits. The HDMI KMS fixture still uses the C++ program.

The [installer](rust-host-tools.md#runtime-downloads-and-receipt-inputs) now requests a fresh format 5
receipt from Rust. The old `products` command and Python creation switch have no callers. Keep the
independent Python verifier for cache hits and prebuilt installations. Both Intel settings track the
new digest helper. Only the standalone pixel comparison source joined the exclusions.

The [renderer](rust-ffi.md#renderer-interfaces) no longer selects `PECTIN_RUST_V3D_GRID` for production.
Both Rust callers use the layout crate. Keep the standalone C grid entry in the comparison backend for
the existing draw and job fixtures. The fixed sampler calls the Rust allocator directly. Only comparison
builds expose individual uniform writes, vertex reservations and storage equality. The
[fixed scene probe](../tests/pi/build-fixed.sh) links that archive without changing its workload.
Track remaining Mesa, mapping and IOKit consumers before retiring the headers.

**December 31, 2026 · [through `4f36c752`](rust-migration.md#firmware-commands-driver-workers-and-iosurface-textures).**
The [driver inventory](rust-ffi.md#current-interfaces) dropped nine exports. Governor comparisons use the
production operations. [Board](../crates/platform-bcm2712/src/firmware.rs) and
[PMIC](../crates/driver-power/src/pmic.rs) depend directly on the existing Rust mailbox channel.
The generic command adapter has no remaining caller. The retained
[property frame header](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/platform/bcm2712/property_frame.hpp) left the production Bazel inputs and
the installer key.

The [AIR adapter](https://github.com/nikhil-pandey/pectin/blob/18b1e532f91c0fc2e38042fb37770782132b15b3/crates/graphics-air/native/air_entry_abi.c) no longer owns phi lists or stage bindings.
The [Metal device](../graphics/metal/device.m) selects Rust for display checks, plane geometry and color.
The original display and texture branches still build for comparison. Source installers use
[Rust download plans and receipt paths](rust-host-tools.md#runtime-downloads-and-receipt-inputs).
Retain independent receipt verification and the toolchain-free prebuilt path. None of these changes
retires an additional original C path.

**Desktop layers at `070139b0`.** The [device](../crates/graphics-metal/README.md#desktop-layers)
uses Rust for layer geometry, texture selection, desktop actions and quad uniforms. Keep the four
native headers in the installer key. They still declare the records and adapt native callers. The
[existing workloads](../tests/graphics.sh) select the originals with `PECTIN_METAL_RENDER_REFERENCE`
and link the device archive separately. The standalone V3D grid check needs no Metal archive.
No hardware retirement changed.

**Host instruction conversion.** The [converter](../crates/tools-cpu-translate/README.md) runs only on the build Mac.
Its original [`host.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/host.c) is dormant and excluded from the installer key.
The C and Rust streams matched across 10,698,752 kernel words, short blocks and I/O failures.
After the four release adjustments, the 81,674,240-byte translated image matched the
[pinned 26B131 digest](../kernel/interfaces/26B131.json). The converter’s Pi check is **N/A**.
Boot, EL1 instruction handling and translated applications remain separate hardware checks.
At `15eaedfa`, [Rust](../crates/tools-cpu-translate/src/ffi.rs) began calling libc directly. Both Darwin
architectures and Linux linked with the same six stream imports as their native counterparts. Repeat
the stream workloads and translated image comparison with the new bindings. The retained
[C stream adapter](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/tools-cpu-translate/native/host_abi.c) has no production consumer.

**V3D simulation.** The [offline fixture](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/graphics/offline_parity.c) was the last build consumer of
[`mfv3d_offline.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/v3d/mfv3d_offline.c). The original stays unchanged and dormant. The
[`offline_parity` target](../tests/graphics/BUILD.bazel) checks the Rust callbacks against the expected
parameters, allocations, releases and submissions. The same fixture passed separately against both backends.
Using the [original GPU launcher](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tools/graphics/gpu_test/gpu_test.c) with each backend produced identical
7,772-byte logs and 11 CLIF files without the AIR pipeline, and identical 8,686-byte logs and 12 files with it.
The [graphics suite](../tests/graphics.sh) separately compares the two launchers.

[`mfv3d_offline.h`](../graphics/v3d/mfv3d_offline.h) remains the callback ABI. The ARM plug-in links the
[Rust callbacks](../crates/graphics-v3d/src/offline_ffi.rs), but only host workloads select the simulated device.
The simulator’s Pi check is **N/A**. The [live diagnostic](../crates/tools-gpu-test/native/gpu_test_abi.c)
uses IOKit. Verify hardware submission, completion and readback separately.

The hardware workloads below belong to the [final Pi pass](../tests/pi/README.md#reference-board-verification-matrix)
after the entire code migration and host integration.

### Graphics dependencies after fb070438

- The [V3D record checks](../crates/graphics-v3d/README.md#device-and-program-records) replace eight
  native data projections and the XR conversion wrapper. Keep the Mesa header checks, private stage
  accessors, inline RGB9E5 packer and platform macros. Confirm clear colors, batch counts, spills and
  draw index support in the final workloads.
- The [compiler](../crates/graphics-compiler/README.md) uses AIR metadata directly. The reference device
  and compute workload retain six individual queries. Rebuild both sides of the private render adapter
  together. Verify error truncation and tile decisions with the application and WindowServer paths.
- The [mirror implementation](../crates/graphics-metal/src/recording/mirrors.rs) retains native mapping
  and split callbacks. Touching client memory requires a completed GPU operation and a live mapping.
  Check no-copy and read-only buffers, partial uploads, attachment aliases and invalid fragment ranges.
- All [inspection links](rust-migration.md#device-records-compiler-queries-and-mirror-transfers) resolved
  project imports. The existing [Mesa notices](../third_party/licenses/mesa.txt) cover the selected
  fields. No package, license, source root or hardware retirement changed.

### Camera and renderer changes after 1d9bf3dc

- The [camera driver](../drivers/camera/cam_rp1_csi.cpp) no longer selects the migration-only sensor
  dispatch table or separate exposure and gain callers. Keep the native register tables, reference
  implementation and layout comparison. Check probe failure, standby, failed startup, normal stop and
  live exposure changes in the final camera workloads.
- Keep the [V3D and compositor comparison entry points](rust-ffi.md#current-interfaces) with their
  standalone and comparison consumers. Seven native AIR workloads still link the production archive.
  Mesa requires the DRM entry point. The [shader adapter](../crates/graphics-v3d/native/mfv3d_shader_abi.c)
  supplies private fields and unpacked signals. Rust owns the counts, log, debug printer and disassembly.
- The [compiler](../crates/graphics-compiler/README.md) no longer needs the separate packing and pipeline
  readiness exports in production. Retain the native comparison paths and verify receipt ordering before
  retiring deferred-copy comparisons. Recompile both sides of the private pass, dispatch and shadow records.
- The [Metal argument fixture](../tests/graphics/BUILD.bazel) links the comparison archive for the raw
  record range. Keep the reference encoder, native property access and ownership callbacks. Compare direct
  and indexed draws, inline storage replacement and application and WindowServer viewports on macOS.
- The [graphics commands](rust-host-tools.md#renderer-archives-and-gpu-diagnostic) replace the two shell
  build recipes and combine the three bundle commands. Keep the common flags, WebKit checks, independent
  notice verifier and final signing path. No new dependencies or packaged licenses were introduced.

The [build record](rust-migration.md#camera-controls-and-renderer-builds) covers local links only.
Hardware-dependent retirement remains open.

### Driver and graphics changes after 3b4a9627

- The [header service](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/gpio/header.cpp) consumes the I²C and SPI transfer results directly.
  The two [divisor assertions](https://github.com/nikhil-pandey/pectin/blob/d3a24cc5613bc547845a15ab4863f06f45ec79c8/tests/drivers/header_test.cpp) now inspect the rate programmed by a real
  Rust exchange against the simulated controller. All original controller headers still compile in the
  C++ comparison. The [audio adapter](../crates/driver-audio/native/format.hpp) consumes a single stream plan.
  The [driver inventory](rust-ffi.md#current-interfaces) separates retired names from comparison consumers.
- Keep both native [HEVC session](../drivers/video/hevc_service.cpp) and [USB DMA](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb/apple_usb_dma.cpp)
  references. Both synthetic driver variants select the eight new entry points. Rebuild both sides
  of the HEVC admission interface together. Check waits, cancellation and failed references during
  decoding, then USB mapping at page boundaries on the reference board.
- The [Rust GPU command](../crates/tools-gpu-test/README.md) owns the backend and watchdog startup.
  Keep the native launcher, the signal probe and the independent command decoder. The compiler's comparison
  build retains the plane bindings, attribute, imageblock and sampler operations used by the native fixtures.
  The production renderer uses the shared Rust layout and compiler modules.
- The [compiler adapter](../crates/graphics-compiler/native/compiler_abi.c) dropped the step callback
  for stage translation and the draw texture trace callback. The join no longer calls the separate
  memory-write query. Keep that query for external native consumers, and check creation failures and
  asynchronous publication against the retained compiler.
- Only the comparison archives expose the separate block and row plans, plane transforms, `mfrp_zs_pitch`,
  `mfrp_s8_pitch` and `mfrp_format_resolves`. Retain them for the [transfer fixture](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/graphics/test_transfer.c),
  [depth and stencil fixture](https://github.com/nikhil-pandey/pectin/blob/800585803f207126a06aea142f9aa0c46bccb38a/tests/graphics/test_depth_stencil.c) and original encoder.
  Two standalone vertex and glass imports and three fixed shader compiler wrappers left production.
  Verify the 29 pinned programs before publishing the header.
- Link the [eight Metal support files](../crates/graphics-metal/native/renderer/) directly from the
  source tree. All eight match the former generated inputs. Keep them in the installer key alongside
  [renderer linking](../crates/graphics-metal/src/renderer.rs) and the fixed shader compiler.
- The [shader adapter](../crates/graphics-v3d/native/mfv3d_shader_abi.c) lost six Darwin synchronization
  wrappers and five cache helpers. Retain its SDK constants, inode projections and object lifetimes.
  Darwin dropped 15 stream wrappers. The [stream adapter](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/crates/graphics-compositor/native/stream_abi.c)
  still supplies initialized locks. Keep the Linux fixture macros and both reference implementations.
  Include [cache file handling](../crates/graphics-v3d/src/shader/files.rs) and
  [worker scheduling](../crates/graphics-compositor/src/stream_ffi/startup/priority.rs) in the runtime source key.
  Verify concurrent cache publication, worker wakeups and teardown before retirement.
- The [VideoToolbox manifest](../crates/hevc-videotoolbox/Cargo.toml) and
  [Bazel provider](../crates/hevc-videotoolbox/BUILD.bazel) now select the decoder and layout only for ARM64 production.
  In both Cargo modes the ARM64 Darwin archive contains both objects and the Intel archive contains neither.
  Keep both dependencies for the session comparison target on either architecture.
- The offline [Metal reader, logo encoder and CABAC generator](tools.md) build separately. Exclude their
  sources and the GPU diagnostic backend from the [runtime key](../crates/tools-installer/src/source_key.rs). Keep the
  shared digest helper, generated tables and production headers in the key. No new third-party code or
  dependencies were added. Preserve the HM and Metal format credits.
- The [current build evidence](rust-migration.md#driver-requests-shader-bindings-and-offline-tools) covers
  compilation, links and static inspection. Repeat the native and Rust comparisons, output checks and
  signed bundle verification before retirement. Keep every hardware gate open.

### Changes after 34a6d31

See the [host record](rust-migration.md#camera-timing-and-compositor-comparisons) and
[current interface counts](rust-ffi.md#current-interfaces). The hardware work remains open.

| Operation | Dependency retired | Remaining consumer or check |
| --- | --- | --- |
| [Camera fixture](../crates/driver-camera/README.md) | Direct Rust cases replaced [both hosted exports](#remaining-hosted-driver-helpers) at `ccd8cfe`. | The C++ bus still exercises production probes. Verify CAM0 controls and streaming. |
| [DesignWare timing](../crates/driver-i2c-timing/README.md) | Camera setup was the final consumer of `pectin_i2c_timing`. At `2dd6628`, header and camera drivers share a safe library. | The controller callbacks retain register access and waits. Verify CAM0 and I²C1 timing on the Pi. |
| [Compositor](../crates/graphics-compositor/README.md) | At `2e7bbfa`, direct Rust calls replaced two internal exports. A separate archive isolates 110 comparison exports. | Keep the C parity and shader callers. Verify both display paths, clears and recovery under WindowServer. |
| [Stream operations](../crates/graphics-compositor/src/stream_ffi.rs) | At `eb53545`, Rust waits, positions and upload copies stopped using their own C entry points. | Keep the native stream interface and check worker shutdown. |
| [VideoToolbox](../crates/hevc-videotoolbox/README.md) | At `43e9d80`, internal sample, session and kernel operations stopped exporting 22 C symbols in the ARM64 provider. | Keep the class callbacks and scripted comparison clients. Verify decode, reentry and teardown on the Pi. |
| [Compiler](../crates/graphics-compiler/README.md) | At `c7b45bc`, direct shadow acquisition and pass planning replaced the acquisition callback. Only comparisons use 23 intermediate exports. | Keep the native compiler lock, allocation, waits and submission. Check compute and render results. |
| [V3D](../crates/graphics-v3d/src/abi.rs) | At `9e941f7`, direct Rust calls took over the built-in tables, job setup, timing and shader operations. | Native and overridden tables remain valid. Recheck live queues, cache synchronization and recovery. |
| [AIR](../crates/graphics-air/src/llvm/ir/specialize.rs) | At `36beeee`, specialization and its first diagnostic moved together. Sixteen more exports joined the two private pointer checks in the comparison archive. | Keep the LLVM and Mesa calls and check the signed shader pipeline. |
| [GPU diagnostic](../crates/tools-gpu-test/README.md) | At `c7ff3c2`, 16 native forwarding exports left the diagnostic. Rust owns pipeline and command storage. | The native decoder still inspects completed records. Verify live readback, failure recovery and timeouts. |
| [HEVC libraries](issues/fixed/092-hevc-cargo-abort.md) | At `a7016c8`, two shared Rust libraries replaced the embedded `library` features. At `577ec4d`, the [driver stores](issues/fixed/095-hevc-layout-copy.md) stopped pulling in an x18-using copy. | Keep both standalone comparison workloads and the service ABI. Verify live allocations. |
| [Compositor submission](../crates/graphics-compositor/README.md) | At `aed206d`, the plug-in stopped linking V3D separately. At `41fabb1`, a typed Rust submission replaced the private C descriptor and finish callback. | The scripted scheduler uses a comparison archive. Verify post-sync, asynchronous failure and recovery under WindowServer. |
| [HEVC mapping](../crates/driver-hevc/src/address.rs) | At `8d9fe78`, both passes started using one Rust cursor. The native service stopped calculating the next window. | Keep descriptor traversal and table publication in the driver. Verify live address translations. |
| [Compositor uploads](../crates/graphics-compositor/src/storage_ffi.rs) | At `3f22b00`, `pectin_same_upload` and `pectin_copy_upload` became comparison-only. At `e006f9d`, failed waits and submissions began using direct Rust recovery. | Keep scripted failure coverage. Check stalls and clears under WindowServer. |
| [HDMI audio](../crates/driver-audio/README.md) | At `1157536`, Rust took over the format, rate, speaker and buffer checks. | Preserve IOAudioFamily stream identity and DMA ownership. Verify rate changes and teardown. |
| [Metal device](../crates/graphics-metal/README.md) | At `f949cad` and `21171d7`, production stopped selecting Rust render and texture code by flag. At `6ad324f`, the standalone block-range export left the plug-in. | The reference selectors remain for comparisons. Check replay, bindings and transfers on the signed bundle. |
| [Draws and pools](../crates/graphics-compositor/src/drawing_ffi.rs) | At `95d3cf0`, Rust took over stage selection, validation, render entry, pool setup and V3D job attachment. Seven more exports left production. | Preserve scripted failures and check live surface lifetimes and held clears. |
| [HEVC service](../crates/driver-hevc/README.md) | At `2c8fd2e`, the driver dropped the command archive and all three `hfe_*` imports. Host fixtures retain the C interface. | Recheck the full kernel link, concurrent streams, seek and failures. |
| [Draw records and coverage](../crates/graphics-compositor/src/draw_plan_ffi.rs) | At `5fd91ac`, direct Rust calls replaced four standalone operations. At `2e85b38`, the same switch handles draws, clears and independent work. | Preserve geometry and queue comparisons. Verify live dependencies, blur and recovery. |
| [GPU cache and counters](../crates/driver-gpu/README.md) | At `160a214`, the worker stopped classifying tile scratch in C++ and the service stopped computing utilization. | Retain lock ownership, cache operations and IORegistry publication. Check live counters and buffer reuse. |
| [AIR entry analysis](../crates/graphics-air/src/air2nir/interface.rs) | At `e9f2aea`, two queries moved into Rust interface binding. | Only the comparison archive exports them. Recheck the signed compiler and vertex writes. |
| [Stage 1](rust-host-tools.md#stage-1-reservations) | At `cc34ed2`, Rust replaced Python memory and kernel address calculations. | The parent checks the linked frame and publishes the image. Verify the final memory map on the Pi. |
| [Compiler](rust-ffi.md#compiler-calls-at-9af5dbc) | At `9af5dbc`, Rust took over inline sampler and attachment decisions without calling back through C. | Mesa converts half floats. Recheck the signed plug-in and disabled rasterization. |
| [Pipeline lookup](../crates/graphics-compositor/src/pipeline_ffi.rs) | At `26f7c84`, draws and scanout shared the Rust cache. Five operations left the production interface. | Native code creates the pipelines and retains their addresses. Check cold and warm starts. |
| [Startup generation](rust-host-tools.md#stage-1-source) | At `4bdb1a2` and `ced038d`, Rust took over Stage 1 generation, then combined patch placement and payload transfers. | Preserve the ARM64 templates. Recheck both final images and board startup. |
| [Emission and copies](rust-ffi.md#combined-compositor-and-v3d) | At `f6c6511` and `3a24ab7`, direct calls replaced three mapped draw helpers and four pool and copy exports. | Preserve C comparisons and check live buffer reuse, paired scanout and blur. |
| [Compute dispatch](../crates/graphics-compiler/src/compiler_ffi.rs) | At `6878705`, Rust started running each box directly under the compiler lock. Three exports left production. | Retain the native mutex, submission callbacks and timing arithmetic. Check a failed slice and a subsequent launch. |
| [SD inspection](../crates/driver-block/src/gpt/card.rs) | At `647777a`, one operation replaced five. Partition tests dropped the SDHCI archive dependency. | Retain the opt-in repair rule, verified sector copy, transfer callback and read-back. Check startup selection and card removal. |
| [Shared firmware reader](../crates/platform-firmware/src/fdt.rs) | At `f9ad0b0`, eight discovery operations dropped the indirect property lookup. HEVC no longer needs a second copy of the same pointer and length. | Preserve C++ and Stage 1 consumers. Measure code size on the full link. |
| [Compute resources](../crates/graphics-compiler/src/tmu_ffi.rs) | At `c9dd03b`, the compiler dropped two helpers from both archives. | Retain native resource ownership. Verify mip selection, shadow reuse and failures. |
| [Compositor startup](../crates/graphics-compositor/src/runtime_ffi.rs) | At `cf01bba`, startup stopped making five native calls to V3D and runtime helpers. | Other native callers remain. Verify the first live IOKit connection and failure reporting. |
| [AIR paired results](../crates/graphics-air/src/air2nir/call.rs) | At `29260ee`, the store callback and duplicate destination lookup left production. | Keep native operand lookup and the ordinary LLVM store interface. |
| [CIS and WLAN cores](../crates/driver-wifi/src/sdio.rs) | At `93af4d5`, two native callbacks stopped re-entering the Rust command planners. | Preserve command errors, window invalidation and native scratch ownership. Check firmware startup on the Pi. |
| [Pipeline cache](../crates/graphics-compositor/src/pipeline_ffi.rs) | At `a9051bd`, two named emitters and three private compiler variants left production. | Keep stack builders in the Mesa adapter. Verify failed compilations and cached draws on the Pi. |
| [RTC transport](../crates/driver-rtc/src/tests/firmware.rs) | At `2425270`, eight Rust cases dropped the C calling convention and shared thread-local state. | Keep the native workload for pointer, callback and ABI checks. |
| [AIR globals](../crates/graphics-air/src/air2nir/constants.rs) | At `e2e2877`, four calls became one. The comparison archive retains fixed-table classification. | Compare entry order, sampler exhaustion and shared size on live workloads. |
| [Compositor session](../crates/graphics-compositor/src/runtime_ffi.rs) | At `7dbceb6`, recovery, draw admission, clears and timed flushes retired four production definitions. | Keep native lock operations and caller capture. Exercise selective flush and recovery on device. |
| [RP1 mapping](../crates/platform-rp1/src/msi.rs) | At `a49035a`, the [shared library](../crates/kernel-io-pages/src/lib.rs) removed three indirect page calculations. | Keep the IOKit entry point for other native mappings. Verify interrupt delivery. |
| [Client textures](../crates/graphics-compositor/src/drawing_ffi/client.rs) | At `f7bb45f`, six projection callbacks left production. Two Rust adapters moved to the comparison module. | Keep inactive arguments unread. Check mip and two-plane uploads. |
| [Block requests](../crates/driver-block/src/block.rs) | At `1fe7d57`, one request replaced the per-chunk buffered entry point. | Verify direct and buffered transfers, failed DMA, ejection and partial completion. |
| [AIR values](../crates/graphics-air/src/air2nir/values.rs) | At `3c7466d`, five call emitters and GEP indices began using the resolver directly. | C retains the Mesa cache, cursors and shader metadata. |
| [NVMe](../crates/driver-nvme/src/trim.rs) | At `a10e5d7`, queue startup and trim began computing bus addresses directly. The standalone deallocation export retired. | Native code owns publication and completion. Verify busy slots and partial failures. |
| [Draw frames](../crates/graphics-compositor/src/drawing_ffi/frame.rs) | At `9051c75`, Rust took over the client frame, parameters, raster and geometry inputs. Three internal calls dropped the C calling convention. | Preserve inactive fields, native scale-and-add behavior and the timing of recovery and flush operations. |
| [AIR control flow](../crates/graphics-air/src/llvm/ir/flow.rs) | At `0c05c51`, branches and incoming phi stores began resolving their own operands in Rust. | Keep Mesa cursor and block ownership checks. |
| [Surface selection](../crates/graphics-compositor/src/drawing_ffi/surface.rs) | At `2b055a5`, Rust replaced nine projection and copy callbacks. | Verify held clears, target changes and post-retirement slot selection. |
| [Draw encoding](../crates/graphics-compiler/src/pass_ffi/draw.rs) | At `ed15bce`, one native entry replaced seven. Three old entries remain comparison-only. | Check allocation failures and the order of mapping, publication and cleanup. |
| [AIR dispatch](../crates/graphics-air/src/air2nir/emit.rs) | At `d8f74af`, 16 arithmetic, pointer and vector helper exports moved to comparison builds. | Keep the unordered optimizer check. Verify shader output on the final Pi pass. |
| [Stream slots and parked jobs](../crates/graphics-compositor/src/order_ffi.rs) | At `211aa1c`, five native callbacks left production. At `316d703`, pre-lock probes began reading an atomic flag. | Verify startup under [P020](issues/open/020-compositor-initialization.md) and replay after waits. |
| [Memory and returns](../crates/graphics-air/src/air2nir/emit/) | At `6ef7242`, the translator stopped importing six helpers. Two remain comparison-only. | Verify native output stores, argument buffers and error ordering. |
| [Render state](../crates/graphics-compiler/src/pass_ffi/draw/state.rs) | At `938a480`, the compiler dropped eight exports. The mip cache fixture uses the comparison archive. | Keep counter allocation, clip coverage and partial failure checks. |
| [WindowServer entries](../crates/graphics-compositor/src/entry_ffi.rs) | At `f264b6e`, Rust took over entry locking and the separate status probe left production. | Keep native caller capture and verify startup and failed jobs. |
| [AIR translator](../crates/graphics-air/README.md) | At `ea2d29c` and `036b129`, call and entry dispatch reduced native imports from 15 to one. At `d45e1ed`, four helpers became comparison-only and an unused wrapper retired. | Keep LLVM and Mesa lifetimes local to their adapters. Recheck full shaders after linking. |
| [Render completion](../crates/graphics-compiler/src/pass_ffi/finish.rs) | At `669d62f`, two entries replaced 16 in production. The draw controller splits passes directly. | Verify shared submissions, failed restarts, visibility and deferred copy order. |
| [WindowServer stages](../crates/graphics-metal/src/window.rs) | At `3635872`, Rust took over pre-binding reads, draw plans, color program packing and clipped area. | Keep the retained comparison device and verify receipt and fallback behavior. |
| [Pending passes](../crates/graphics-compiler/src/pass_ffi/pending.rs) | At `01ea78f`, three controller entries replaced seven production exports. | Verify writer waits, pre-blit pins, partial stores and retirement under load. |
| [Linked functions](../crates/graphics-air/src/llvm/translate/link.rs) | At `685e7ff`, Rust took over visible function linking and fixed [P099](issues/fixed/099-air-linked-declaration.md). | Verify the plug-in and linked application shaders. |
| [Generic fragments](../crates/graphics-metal/src/fragment.rs) | At `e00e009`, production stopped using the native image and blend grammar for generic draws. | Preserve the three paired fixtures. Check late binding and blend output on the Pi. |
| [Surface and copy planning](../crates/graphics-metal/README.md#windowserver-surface-bindings) | At `d11b3e3` and `00a5ce1`, Rust took over backing selection, clipping and vertex generation. | Check live imports, view aliases, damage and presentation. |
| [Compiler storage](../crates/graphics-compiler/src/shadow_ffi/storage.rs) | At `a723d2e`, two production exports replaced six. Three survive only in comparisons. | Check eviction, final unpin and backend changes with active queues. |
| [AIR signatures and flow](../crates/graphics-air/src/air2nir/interface/bindings.rs) | At `bed5201` and `e0c0164`, Rust took over binding, diagnostics, fast math and phi publication. | Keep the native LLVM and Mesa adapters. Check application shader behavior. |
| [Pipeline references](../crates/graphics-compiler/src/render_ffi/lifetime.rs) | At `70203b4`, eight operations left production and two entries replaced them. | Verify worker takeover, cancellation and deferred destruction under load. |
| [SD bus negotiation](../crates/driver-sdhci/src/bus.rs) | At `4c656cf`, the host control export retired and negotiation uses the clock helper directly. | Verify 400 kHz startup, UHS selection, tuning and retries. |
| [Display color programs](../crates/graphics-compositor/src/color/display.rs) | At `82e4070`, Rust took over scanout tint decoding, tone, matrix and YCC conversion. | Verify SDR, HDR, contrast and inversion on both displays. |
| [NVMe startup](../crates/driver-nvme/src/controller.rs) | At `48fbc1f`, readiness and cursor initialization became direct Rust calls. | Verify reset, queue creation and failure recovery. |
| [NVMe administration](../crates/driver-nvme/src/ffi/admin.rs) | At `7891679`, startup submits its own Rust commands and uses the same queue as standalone requests. [P100](issues/fixed/100-nvme-command-copy.md) fixed the freestanding copy. | Check timeouts, queue wrap and controller reset. |
| [Variant scheduling](../crates/graphics-compiler/src/render_ffi/variants.rs) | At `326ed9a`, the production compiler dropped from 152 to 133 exports. Polls have no compile or wait hooks. | Check concurrent compilation, cancellation and error publication. |
| [WindowServer kernels](../crates/graphics-metal/src/kernel.rs) | At `326e738`, the native HDR matcher left production and the render table dropped its scale callback. | Compare capture, downsampling, HDR and blur on the signed plug-in. |
| [Tuning](../crates/driver-sdhci/src/bus.rs) and [retry](../crates/driver-sdhci/src/retry.rs) | At `2a32b02` and `60e328f`, Rust began driving CMD6, CMD19 and CMD12. Six calls gave way to one retry entry. | Compare card removal, retuning and speed changes under load. |
| [Mip selection](../crates/graphics-metal/src/sampling.rs) | At `288b9aa`, both AIR encoders began sharing mip projection with Rust texture code. | Check fractional filtering, alpha planes and inaccessible mappings. |
| [Vertex reuse](../crates/graphics-compiler/src/render_ffi/variants/lender.rs) | At `038f707`, prediction and final selection stopped calling the native lender wrapper. | Compare simultaneous completion, failed workers and shader reuse. |
| [SD transfers](../crates/driver-sdhci/src/engine.rs) | At `687344d` and `274b010`, negotiation began using Rust retry and both engines began calling transfer planning directly. | Compare direct DMA, retries and card replacement during reinitialization. |
| [Vertex projection](../crates/graphics-metal/src/vertex/project.rs) | At `057a8de`, the single-record and diameter exports moved to comparisons. [P101](issues/fixed/101-vertex-diagnostics.md) fixed the log reader. | Verify triangle rejection, point size and line coverage. |
| [Compute variants](../crates/graphics-compiler/src/compiler_ffi/cache.rs) | At `ed5d2c5`, the compiler dropped from 132 to 125 production names. The storage span and timing update are direct calls. | Check cached failures, uneven workgroups and timing on both architectures. |
| [SD initialization](../crates/driver-sdhci/src/start.rs) | At `cf1ce10` and `cf2a955`, SDHCI went from 15 to nine exports. Recovery calls the same Rust initializer as startup. | Check card removal, voltage changes, write protection and recovery during reads. |
| [Metal uniforms](../crates/graphics-metal/src/uniform.rs) | At `a5020c2`, Rust took over stage, glass and color decoding. Native code locates the binding and traces glass values. | Verify both layouts and missing matrices with WindowServer. |
| [Texture binding](../crates/graphics-compiler/src/texture/tmu.rs) | At `28024b1`, render and compute began acquiring shadows directly in Rust. Five entries left production. | Check GPU copies, cache hits and release after failed submissions. |
| [Block library](../crates/driver-block/) | At `3c38ea7`, the storage and SD drivers began sharing Rust types. At `460c128` and `d62631b`, SD submission and inspection began calling the same engines directly. | [P103](issues/open/103-sd-recovery-buffer.md), media replacement, raw requests and read-back after repair. |
| [V3D transfers](../crates/graphics-layout/src/transfer.rs) | At `b3f657a`, two compiler exports and three V3D exports left production. Comparison archives retain the operations needed by each fixture. | Verify transfers, completion receipts and cache synchronization. |
| [WindowServer draws](../crates/graphics-metal/README.md#windowserver-blur-and-glass) | At `4d2a62c`, `9f76064` and `d543941`, Metal retired the integral header from production and combined vertex selection with geometry. | Verify exposure, blur, clipped draws and indexed inputs on the signed plug-in. |
| [Render passes](../crates/graphics-compiler/src/pass_ffi/start.rs) | At `50ca185`, shared wrapper allocation and WindowServer bounds reduced production exports by 22. | Keep the existing pass, mip, depth and shared-job comparisons. Check live submission and teardown. |
| [Metal inputs](../crates/graphics-metal/src/window.rs) | At `c5806f2`, three combined operations took over uniform, fragment and texture queries. | Check the signed slices, incomplete inputs, dirty textures and WindowServer rendering. |
| [NVMe](../crates/driver-nvme/README.md) | At `077932b`, ordinary and raw I/O began calling the block and queue libraries directly. The storage submission export left both builds. | Check retry, discard and polled completion. Verify boot and sustained I/O in the final Pi pass. |
| [Polled NVMe and admin](../crates/driver-nvme/README.md) | `2b9845a`, `ce4d164` and `7362b7c` reduced 36 exports to 20. | Verify power transitions, memory ownership, flushes and completion on hardware. |
| [Pipeline variants](../crates/graphics-compiler/src/render_ffi/variants.rs) | Through `8c618a4`, both compiler slices use 81 production names. | Compare complete shader output, prediction and failure publication. |
| [AIR and compositor](rust-migration.md#air-and-compositor-production-switches) | Two original files left production. Neither participates in installer source keys. | Verify the signed slices and live shader and display workloads. |
| [Workgroup passes](../crates/graphics-compiler/src/coarsen_ffi/passes.rs) | At `7f620c4`, both compiler archives define 71 production names, down from 81. | Check imageblock ordering and the [prediction callback](rust-ffi.md#current-interfaces). |
| [Deferred Metal commands](../crates/graphics-metal/src/recording_ffi/commands.rs) | At `eb095d3`, Rust controls command ownership through completion. | Verify wait retries, release order and parallel replay on both signed slices. |
| [Queued GPU work](../crates/driver-gpu/README.md) | At `3e0a65b`, four aggregate operations replaced four earlier GPU calls. | Verify cache visibility, overlap, failures and the lifetime of paired jobs. |
| [Frame recorder](../crates/graphics-v3d/src/device/report.rs) | At `dfb7704`, one call replaced four private trace operations. | Verify trace order and concurrent presentation. |
| [Imageblock stores](issues/fixed/108-imageblock-snapshot.md) | At `549d74b`, Rust replaced the active C store list. | Compare missing slots, early exit and cleanup. |
| [Stage 1 patches](rust-host-tools.md#stage-1-source) | At `431ed28`, the production packer stopped decoding the property index. | Retain the no-argument comparison interface and compare both identity modes. |
| [Texture lowering and visibility](rust-migration.md#shared-renderer-and-fixed-programs) | `d265c71` and `b801a3c` moved nine compiler exports and the individual counter lookup out of production. | Verify the retained NIR and visibility comparisons. |
| [Fixed shaders](rust-host-tools.md#fixed-metal-programs) | At `65b540a`, production and installer source keys stopped using `link.py`. | Preserve the pin manifest and check the signed Metal build. |
| [Shared renderer](rust-ffi.md#current-interfaces) | `cb2c523`, `8452438` and `a7236b7` removed eight cross-component exports. The plug-in links one renderer archive. | Keep [standalone fixture links](issues/fixed/111-renderer-fixture-links.md) and recheck remaining AIR, transfer and job callbacks. |
| [Metal heaps](../crates/graphics-metal/src/heap.rs) and [libraries](../crates/graphics-metal/src/metallib.rs) | `63f7599`, `9d969cd` and `8cd2e6c` removed production use of `heap_cache.h`, the unsynchronized mapping cache and duplicate shader-name decisions. | Retain the header fixture. Check texture reuse and [concurrent first lookup](issues/fixed/114-library-publication.md). |
| [AIR and V3D](rust-migration.md#air-cache-and-metal-libraries) | From `225c8b7` through `dc9c740`, stage translation, block sampling, pass timing, prediction checks and cache operations use Rust calls. | The [compositor fixture](issues/fixed/113-compositor-capacity.md) retains its capacity query. Check remaining native callbacks and both signed slices. |
| [RTC and power button](rust-migration.md#rtc-power-button-and-graphics-queues) | `98c9293` and `0d3b850` reduced 25 exports to 12. Both builds use the same interface. | Verify alarms, startup and key events. |
| [VideoCore](../crates/platform-mailbox-channel/README.md) | `c5ff5ef` removes 13 Rust calls routed through C++ and replaces two FIFO exports with one exchange. | Check timeout recovery, clock ownership, display selection and RTC writes on the Pi. |
| [Activity LED](../crates/driver-power/src/led_ffi.rs) | `b9aeb5d9` replaces the native worker and SD callback with a shared Rust activity record. | Verify the configured trigger, polarity and heartbeat timing. |
| [Renderer](rust-migration.md#shared-mailbox-and-renderer-calls) | From `afc103f` through `d4ca4b8`, Rust took over vertex and compute dispatch, job teardown, uploads, counters, initialization, pools, coverage and job setup. | Keep the two shader capture fixtures linked. |
| [Compositor worker](../crates/graphics-compositor/src/stream_ffi/replay.rs) and [shader inputs](../crates/graphics-v3d/src/shader/nir.rs) | `4ff6d3b` drops two Objective-C query callbacks. `25e9c49` drops the native allocation callback. | Preserve the reference device and stream comparison callers. Verify presentation timing and shader output on hardware. |
| [Workers and compute resources](rust-migration.md#pipeline-workers-and-graphics-tracing) | `e59c18d`, `afc9ee5` and `0f26913` replace native list, dispatch and cache operations. | Preserve queue ownership and check partial allocation and cancellation. |
| [Shader and event callbacks](rust-ffi.md#cross-file-callbacks) | `7522e7b` removes two private half-precision exports. `5dbb52e` and `0a40c38` replace compositor and compiler calls through the C formatter. | Check Mesa output and verify trace order with a live renderer. |
| [Shared passes and damage](rust-migration.md#shared-jobs-and-render-pass-state) | `06ca2a7` removes registration from the device and drops the production damage selector. `7a12b7d` isolates the two comparison exports. | Retain attachment and damage comparisons. Verify WindowServer receipt ordering and partial updates on hardware. |
| [Late actions and bindings](../crates/graphics-compiler/src/pass_ffi/) | `112975a` and `02acd31` move late stores, barrier outcomes, draw uploads and split budgets to Rust. | Verify resolves after a discard, usage of earlier attachments and draws spanning several jobs. |
| [Shader cache and texture lowering](../crates/graphics-compiler/src/sampling_nir/lower.rs) | `f66d3e6` and `98693da` remove the production V3D writer switch and target query wrappers. At `cdeafd3` the compiler dropped seven more imports. | Keep the original TMU, sampler and texel fixtures. Trace remaining [Mesa visitors](rust-ffi.md#native-function-arguments) and verify shader bindings and stores. |
| [SMC and sensor reads](../crates/driver-sensors/README.md) | `d5f88ac` removes the native key table from production and the Rust fixture. | Keep the C++ comparison. Check live and cached readings on the Pi. |
| [Stage and pass handling](rust-migration.md#sensor-reads-and-shader-traversal) | Through `358342c`, Rust handles texture traversal, translated masks, invalidation, damage and visibility synchronization. | Verify remaining Mesa visitors, aliases and counter readback. |
| [Metal queue and compute passes](rust-migration.md#metal-scheduling-and-compute-passes) | `6a21f52` removes the park callback. `663e99d` and `11cd4b7` remove four compute and two V3D exports from production. | Keep dispatch, listener lifetimes, the prepared comparison and Mesa validation. Check [P115](issues/open/115-metal-event-delivery.md) separately. |
| [Compiler and Metal resources](rust-migration.md#all-original-c-paths-outside-production) | At `750e2e9` no original C path is a production source. The compiler switched to a crate adapter, 14 V3D wrappers left the renderer and Metal records resources and indirect arguments in Rust. | Check private comparison includes, worker starts, Mesa calls and both signed slices. |
| [Shader emitters and events](rust-migration.md#shader-callbacks-and-metal-event-handling) | Through `6a50233`, seven GPU tool emitters, two compositor callbacks and two V3D pass visitors no longer cross a native bridge. Four AIR exports left the renderer. | Recheck both GPU link configurations with the command decoder and preserve pending event behavior. |
| [CPU translation and EL1](rust-migration.md#cpu-translation-and-el1-without-c-adapters) | Four stream wrappers and seven EL1 calls left production. Direct unit suites replaced the mixed platform target and eight hosted exports. The original retirement count stays at 2/38. | Keep the C platform reference, EL1 layout checks and native arithmetic comparisons. Check live interrupts, register state and translated applications. |
| [Display timing and Metal sampling](rust-migration.md#display-timings-metal-sampling-and-iboot-checkpoints) | Removed `pectin_display_cvt_rb`, `pectin_scanout_timing` and `pectin_metal_decode_sampler`. Rust callers use the timing, overscan and sampler code directly. The source installer delegates xART field generation to Rust. | Keep the C and C++ comparisons and the toolchain-free prebuilt path. Verify HDR changes, IOAV records, sampling and detached volume updates. |
| [Display, Metal and radio](rust-migration.md#display-reconnection-metal-bindings-and-radio-dependencies) | Retired the scanout predicate, mip-only entry point, fragment remap table and two Wi-Fi archive dependencies in fixtures. Unoptimized Bluetooth builds use the common page and radio libraries directly. | Recheck timing and framebuffer changes, mapped firmware, shader records and resource lifetimes with both signed images. |
| [Metal replay and HDMI connections](rust-migration.md#metal-replay-and-hdmi-connection-handling) | Retired the recorder invoke, reset and release hooks and stream encode and commit callbacks. The HDMI handshake header is comparison-only. Polling consumes the settled check directly. | Keep the framework message loop, thread entry, per-port controller mapping and locks. Check [P128](issues/fixed/128-metal-recording-reentry.md) on the final image. |
| [PL011 and DDC probes](rust-migration.md#serial-sessions-and-display-probes) | Dropped the native queue and DDC wire headers from production and both installer keys. Six serial helper calls retired. | Keep the header workloads and verify interrupt-driven transfers and hot-plug on hardware. |
| [EDID discovery](../crates/driver-display/src/ddc/discovery.rs) | Retired the standalone validity query and the production include and installer input for [record pairing](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/drivers/display/record_pair.hpp). | Keep native controller maps, per-port allocation and timing. Verify cable changes on each display. |
| [Serial sessions, camera receivers and tiles](rust-migration.md#shared-serial-definitions-camera-receivers-and-metal-tiles) | Both serial drivers use the same Rust protocol definitions. Four PHY and channel calls became two receiver operations. Rust validates Metal tile creation and both dispatch paths. | Keep the native serial entry points, camera barriers and Metal descriptor reads. Check the two queue thresholds and render pass resumption on hardware. |
| [Camera capture, Bluetooth queues and compute limits](rust-migration.md#camera-capture-bluetooth-queues-and-compute-limits) | The camera uses PCIe directly. Four locked Bluetooth operations replace six exports. The renderer and both parity checks use the same compute properties. | Keep UART and CSI access, barriers, wakeups and Objective-C selectors. Check partial packets and DMA publication on hardware. |
| [Reflection, Bluetooth and camera streams](rust-migration.md#metal-reflection-bluetooth-startup-and-camera-streaming) | The renderer dropped both public AIR tree functions. The device dropped `pectin_metal_array_element`. Seven camera and three Bluetooth helpers gave way to five stream and two cold boot operations. | Keep C tree entry points on the standalone and comparison paths. Check object lifetimes, controller startup, DMA and USB completion on the final image. |
| [UVC, PL011 and driver bindings](rust-migration.md#camera-descriptors-serial-service-and-kernel-build-tools) | Both camera ports use the Rust template. The serial pump replaces the transmit predicate export. Both installer keys exclude the original power button generator. | Compare real tables, check interrupt delivery on port publication and stream from each camera. Retain the C++ references and Python symbol readers. |
| [Governor, radio and queue startup](rust-migration.md#governor-reports-radio-records-and-ethernet-startup) | Rust owns governor deadlines, radio option checks, boot records, DMA queue setup and missed starts. The separate restart decision export is gone. | Preserve logging before reset, pending checks after interface wake and firmware validation. Compare real 26B131 records and exercise stalled queues on the Pi. |
| [Ethernet, mailbox and WindowServer](rust-migration.md#firmware-ethernet-and-windowserver) | `126a1bf` and `1f9f7cc` removed three Ethernet and two mailbox fixture-only exports. The stream calls libdispatch and pthreads directly. WindowServer uses the compositor library for draw dependencies. | Preserve separate receive and transmit probe locks. Check the prebuilt verifier without a source build. |
| [Loop cleanup](../crates/graphics-air/src/air2nir/unroll.rs) and [render queue](../crates/graphics-v3d/src/iokit/compiler.rs) | `d6875c2` removed the native loop callback. `53b9fb2` removed six production queue exports. | Keep comparison hooks for the queue and mip workloads. Check timing, waits and post-sync behavior. |

### Changes after d970067

See [graphics layout and display inputs](rust-migration.md#graphics-layout-and-display-inputs) for host checks
and [current interfaces](rust-ffi.md#current-interfaces) for the remaining calls. Each operation still has
native consumers and a pending Pi workload. The retirement count is unchanged.

| Operation | Rust owner and changed dependency | Remaining consumer or check |
| --- | --- | --- |
| [V3D timing records](../crates/graphics-v3d/src/device/report.rs) | [Device operations](../crates/graphics-v3d/src/device_ffi.rs) format compute, shadow TFU and flush events directly. The ARM64 object dropped three calls to `mf_perf_trace`. | [The variadic formatter](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/crates/graphics-v3d/native/mfv3d_device_abi.c) still serves the compiler and compositor. Check live traces and counters under load. |
| [AIR inputs and outputs](../crates/graphics-air/src/air2nir/interface.rs) | [Rust](../crates/graphics-air/src/llvm/ir/interface.rs) reads the signature, assigns binding and varying slots and validates return records. Direct calls replace five exports for thread values, casts, sample shading, tile members and implicit imageblocks. | [`air2nir.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c) keeps the old decisions under `#if 0`. C still creates Mesa variables, records values and reports the first error. Verify linked stages, interpolation and tile shaders on the Pi. |
| [Compositor submission](../crates/graphics-compositor/src/flight.rs) | [Rust](../crates/graphics-compositor/src/flight_ffi.rs) checks picture history and writes [upload lengths](../crates/graphics-compositor/src/storage.rs) before encoding. Both ARM64 and Intel builds of `mfws.o` import 54 `pectin_*` names, down from 56. | [Recording](https://github.com/nikhil-pandey/pectin/blob/6c7d26588ef18f67694303b5bfefc2f0f904dc55/tests/graphics/recording_parity.c) and [ring](https://github.com/nikhil-pandey/pectin/blob/b7ba5dcbca54c9bb5bf7fb3261a636d1e081bab8/tests/graphics/rings_parity.c) comparisons still call `pectin_remember_picture` and `pectin_compact_used`. Check repeated frames, slot reuse and recovery under WindowServer. |
| [Metal texture pitch](../crates/graphics-metal/src/texture.rs) | [Texture creation](../graphics/metal/device.m) passes a pixel format in place of a pitch callback. Base images and mips use [shared UIF geometry](../crates/graphics-layout/src/lib.rs) for `Stencil8` and `Depth32Float_Stencil8`. | [Render passes](../crates/graphics-compiler/src/pass.rs) still query S8 size through the format table. Keep the [native pitch API](../graphics/compiler/mfcs.h) and Objective-C comparison. Check stencil mips and combined attachments on the Pi. |
| [Raw EDID](../crates/driver-display/src/modes/edid/blocks.rs) | Four [block operations](../crates/driver-display/native/edid_modes.hpp) replace five timing and preference exports and five descriptor, HDR and overscan exports. Rust validates blocks, parses base and extension data and completes the mode list. | [The mailbox](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) retains DDC reads, retries, per-port buffers, the C++ comparison and the separate `pectin_display_cvt_rb` call. Keep the [extension fixtures](rust-driver-audit.md#display-and-hdmi-audio). Check preferred modes and refresh rates on both ports after hot-plug. |

### Changes after 062db75

See [shader traversal and hosted fixtures](rust-migration.md#shader-traversal-and-hosted-fixtures)
for the integrated checks. At `062db75`, [`mfcs.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) restored `rp_copy_step`
under `#if 0` for upstream comparison. The callback is **dormant**. [Rust](../crates/graphics-compiler/src/shadow.rs)
still sequences shadow copies. The independent `shadow_acquire_step` callback remains active.

| Operation | Rust owner and changed dependency | Remaining consumer or check |
| --- | --- | --- |
| [V3D half-precision comparisons](../crates/graphics-v3d/src/shader/nir.rs) | Rust follows widened values through the NIR use lists. One native iterator, `pectin_half_next_use`, replaces `pectin_half_any_use`, `pectin_half_widened_use` and the Rust callback `pectin_half_use`. | [Mesa integration](../crates/graphics-v3d/native/mfv3d_shader_abi.c) still calls `pectin_half_convert` and `pectin_half_width` and owns instruction access and exact flag updates. Verify rounding, QuartzCore output and shader cache reuse on the Pi. |
| [Monitor identity](../crates/driver-display/src/tests.rs), [scanout](../crates/driver-display/src/scanout/tests.rs) and [HDR](../crates/driver-display/src/scanout/tests/hdr.rs) | Six more Rust tests and extended tint checks retired eight hosted exports for EDID identity, plane words, redraw state, color transforms and HDR and SDR pointers. The [display suite](../tests/drivers/run_display_properties.sh) runs all 18 Rust cases. | Keep the [hot-plug](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/drivers/hotplug_host_test.cpp), [scanout](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/drivers/scanout_host_test.cpp) and [HDR](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/tests/drivers/hdr_test.cpp) fixtures for reference calculations, records, callbacks and uploads. |
| [Audio formats](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/drivers/hdmi_formats_test.cpp) and [Ethernet](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/tests/drivers/ethernet_host_test.cpp) | Speaker layout checks use `pectin_audio_rates`. Mode checks keep carrier up and use `pectin_ethernet_link_change`. This retires `pectin_audio_has_speakers` and `pectin_ethernet_negotiated`. | Both C++ references retain the standalone calculations. The Rust path exercises production EDID parsing and link decisions. Verify audio output and cable events on the Pi. |
| [Clock reply parsing](../crates/driver-rtc/src/mailbox.rs) | The [fixture](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/drivers/rtc_rust.hpp) now sends ten GET cases through `pectin_rtc_sample` and six SET cases through `pectin_rtc_update`. This replaces `pectin_rtc_response`. | The C++ reference retains its null checks. [Rust](../crates/driver-rtc/src/tests.rs) checks absent frames directly. The callback models the two null inputs as failed transfers. |
| [IMX219 standby](../crates/driver-camera/src/tests.rs) | The direct Rust test replaced `pectin_camera_standby`. It checks address `0x10`, successful standby and interruption at each of 34 writes. | [The C++ sensor mock](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/drivers/cam_rp1_host_test.cpp) remains a reference. Verify live startup and recovery on the Pi. |
| [GPU address lookup](../crates/driver-gpu/src/tests.rs) | Direct Rust tests cover two indexed slots and invalid 64-bit ranges. The [native fixture](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/drivers/gpu_host_test.cpp) replaced `pectin_gpu_resolve` with production `pectin_gpu_endpoints`. Hosted and freestanding GPU archives now expose the same 20 names. | Keep the 24,000 native table mutation cycles, slot pointer comparisons and authorization checks. Live allocation, submission and completion remain open. |
| [Board identity fixture](https://github.com/nikhil-pandey/pectin/blob/d80e0da6c32e43a00eb50856c12c8e110236c158/tests/drivers/keystore_identity_test.cpp) | [Rust](../crates/kernel-keystore/src/sha256.rs) retains the three original known answers. Removed the hosted `pectin_keystore_sha256_init`, `pectin_keystore_sha256_update` and `pectin_keystore_sha256_final` exports. | The [six groups](../crates/kernel-keystore/src/identity/tests.rs) use Rust directly. The [adapter](../crates/kernel-keystore/native/identity.hpp) checks the output layout. Live board identity remains open. |

The [installer key](../tools/prepare/prepare.py) now excludes the standalone HDR test module. Both Intel
settings skip 117 paths, covering 83 native inputs, 31 Rust test files, two CPU comparison modules and one
GPU diagnostic. Shared test and production files still affect the key.

#### Remaining hosted driver helpers

**All 18 hosted helpers identified at `062db75` have lost their last callers.** At `ccd8cfe`, the
[camera tests](../crates/driver-camera/src/tests.rs) took over the last two. The original
[native camera workload](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/drivers/cam_rp1_host_test.cpp) still runs in the C++ reference build.
The Rust-linked fixture calls the [production probe](../crates/driver-camera/native/rp1.hpp) for a failed
transfer followed by a successful IMX219 identification. Its YUY2 checks still use the C++ color calculation.

| Retired export | Former branch sites | Direct Rust coverage |
| --- | ---: | --- |
| `pectin_camera_i2c_transfer` | 11 | Register addresses, commands, repeated starts, byte order, abort recovery and invalid inputs through a simulated controller. |
| `pectin_camera_nv12` | 2 | All luma and chroma bytes for six 16 × 8 patches against values from the [C++ BT.601 calculation](../drivers/camera/cam_rp1_regs.hpp), plus odd-height rejection. |

Count [direct branches](rust-ffi.md#reproduce-the-inventory) in release builds separately from runtime
executions. Neither helper ships in the freestanding camera object. The driver still needs the final Pi checks
for sensor controls, streaming and [frame ownership](issues/open/076-camera-frame-ownership.md).

### Changes after fb64a6e

See [storage, networking and graphics](rust-migration.md#storage-networking-and-graphics-after-fb64a6e)
for the host results. The earlier [dependency changes](#changes-after-3d268fa) describe the starting point.

| Operation | Rust owner and changed dependency | Remaining consumer or check |
| --- | --- | --- |
| [RTC frame exchange](../crates/driver-rtc/src/mailbox.rs) and [clock writes](../crates/driver-rtc/src/clock.rs) | `pectin_rtc_update` changes history only after a successful write. [Direct tests](../crates/driver-rtc/src/tests.rs) replaced `pectin_rtc_valid_reg`, `pectin_rtc_request` and `pectin_rtc_evaluate`. At `e0cfc4c`, [host tests](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/drivers/rtc_rust.hpp) still needed `pectin_rtc_response` for malformed and null frames. | [Mailbox callbacks](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) retain locked DMA, FIFO and interrupt handling, then log failures after unlocking. [The clock driver](https://github.com/nikhil-pandey/pectin/blob/d222ae2891e86ef7a13910bee47f2d0695843040/drivers/rtc/rtc_bcm2712.cpp) still owns IORTC synchronization and publication. Check persistence and corrections. |
| [NVMe revision](../crates/driver-nvme/src/identify.rs) and [deallocation](../crates/driver-nvme/src/trim.rs) | Rust splits discard requests at `UINT32_MAX`. Unmap skips empty extents and validates each one before adding ranges to a 64-entry batch. All 37 exports passed the kernel checks after [P089](issues/fixed/089-nvme-revision.md). | [The driver](../drivers/storage/nvme/nvme_bcm2712.cpp) checks each discard chunk, holds locks, copies DMA records and submits batches. Check the revision string, live discard and [polled completions](issues/open/073-nvme-polled-completions.md). |
| [SD card detection](../crates/driver-sdhci/src/card.rs) and [transfer retries](../crates/driver-sdhci/src/transfer.rs) | Rust checks GPIO and controller state, negotiates voltage and selects retuning, ADMA or PIO retries and [recovery limits](../crates/driver-sdhci/src/bus.rs). Recovery checks the full card ID and block count. | [The driver](../drivers/storage/sdhci/sdhci_bcm2712.cpp) retains the comparison, command execution, interrupts, cache and buffer ownership, resets and power changes. Verify insertion, removal and recovery with actual cards. |
| [Ethernet PHY](../crates/driver-ethernet/src/gem.rs) | Rust checks MDIO values, interprets PHY samples and selects link transitions. At `0e15e3b`, only the [host fixture](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/tests/drivers/ethernet_host_test.cpp) called `pectin_ethernet_negotiated` at eight sites. Both paths matched on 720,901 simulated polls. | [Native code](../drivers/ethernet/eth_rp1_macb.cpp) keeps the two status reads, optional register reads, lock, waits, MAC and TimeSync updates and link notifications. Verify cable removal, reconnection and transfers. |
| [Wi-Fi selection](../crates/driver-wifi/src/station.rs) and [station replies](../crates/driver-wifi/src/reports.rs) | Six exports select and copy scan results for personal networks, normalize country codes and build BSS and traffic records. After [P090](issues/fixed/090-wifi-copy.md), the full and synthetic drivers select 87 and 48 names respectively, covering all 88 freestanding exports together. | [The link driver](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/wifi/cyw43455_link.cpp) retains scan callbacks, authentication and key lifetimes. [The registry](../drivers/wifi/wifi_native_registry.cpp) keeps locks, timestamps, wakeups and publication. Verify scan, join and reconnect. |
| [Bluetooth firmware](../crates/driver-bluetooth/src/hcd.rs) and [command replies](../crates/driver-bluetooth/src/h4.rs) | Rust decodes HCD records, matches Command Complete events and builds the six-byte baud payload. Host comparisons matched 68,617 HCI exchanges, 65,541 baud cases and 20 synthetic uploads. | [Native code](https://github.com/nikhil-pandey/pectin/blob/e055d43d2b646c06758216031cec670494fa7287/drivers/bluetooth/bluetooth_cyw43455.cpp) keeps the short-header check, aligned reads, UART polling, reply copies, retries, delays and baud changes. Verify cold upload, pairing and reconnection with Wi-Fi active. |
| [AIR pointer phi stores](../crates/graphics-air/src/llvm/ir/flow.rs) | At `f9582e1`, [Rust](https://github.com/nikhil-pandey/pectin/blob/800585803f207126a06aea142f9aa0c46bccb38a/crates/graphics-air/src/nir/pointer.rs) calls [the lowering routine](../crates/graphics-air/src/air2nir/pointer/lower.rs) before the insertion point moves. [The lowering fixture](https://github.com/nikhil-pandey/pectin/blob/56068412b1ddce7e0dd77783f92b1f70c801d3d2/tests/graphics/test_air_lower.c) uses `mf_air_store_pointer_phi` through the same [test archive](../crates/graphics-air/BUILD.bazel) as the pointer query. | [Native code](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c) positions the builder, resolves incoming values and stores nonpointer inputs. Check translated shaders on the GPU. |
| [Draw capacity](../crates/graphics-compositor/src/draw_plan.rs) and [blur copies](../crates/graphics-compositor/src/drawing/render.rs) | Drawing and [scanout](../crates/graphics-compositor/src/scanout_ffi.rs) share a borrowed [job view](../crates/graphics-compositor/src/draw_plan_ffi.rs) in place of `draw_room`. Rust sequences allocation and transfer before cropping. The ARM64 compositor now imports 73 Rust names, down from 74. | [Parameter comparisons](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/tests/graphics/params_parity.c) still call `pectin_blur_crop`. [`mfws.c`](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/compositor/mfws.c) retains the dormant blur code, frame storage, `mf_job_has_room`, encoding and submission. Verify buffer reuse and blur under WindowServer. |
| [Metal argument and encoder records](../crates/graphics-metal/src/encoder.rs) | Nine [value-only calls](../crates/graphics-metal/src/encoder_ffi.rs) cover argument offsets and bounds, sampler IDs, texture IDs and counts, geometry and inline copies. ARM imports of `pectin_metal_*` rose from 23 to 32. Intel resolved all 32. | [Argument](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/metal/arguments.h) and [encoder](https://github.com/nikhil-pandey/pectin/tree/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/graphics/metal/encoder) comparisons remain. [Objective-C](../graphics/metal/device.m) retains selector and member traversal, pointers, copies, allocation, synchronization and object lifetimes. Check live bindings on the Pi. Intel execution remains open. |

**[Output publication](rust-host-tools.md#output-publication).** The audit found no caller to retire.
Keep the [installer](../tools/prepare/layout.py) scratch write after successful plan generation. Eight cases matched
across 32 runs with source and prebuilt installations. Keep [kernel image replacement](../kernel/image.py) in
the parent process. Seven handled failures preserved the original destination. Each image commits separately.

### Changes after 3d268fa

See [host integration](rust-migration.md#host-integration-after-3d268fa) for the revisions tested together.

| Operation | Rust owner and changed dependency | Remaining consumer or check |
| --- | --- | --- |
| [EL1 table indexing](../crates/kernel-el1/src/kept_sites.rs) and [scalar access](../crates/kernel-el1/src/scalar.rs) | [Rust memory handling](../crates/kernel-el1/src/memory.rs) retired `el1_kept_slot`, `el1_scalar_access` and the C resolver callback. Seven native bindings remain. The [host comparison](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/cpu/platform.c) uses `pectin_scalar_access` for 96 store/load pairs and 11 split failures in each direction. All four QEMU workloads passed. | [Root search](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/kernel/runtime/root_search.cpp) and [the binding size check](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/kernel-el1/native/el1_bindings.c) retain `kept_sites.h`. [Assembly](../kernel/translation/fast_path.S) keeps the same index. C comparisons retain `scalar.h`. Verify table startup, user faults, return and translated execution on the Pi. |
| [Camera](../crates/driver-camera/src/tests.rs) and [SDHCI](../crates/driver-sdhci/src/tests.rs) fixtures | Five direct Rust tests cover exposure and gain, D-PHY rates, USB strings, current limits and the checksum vector. Removed six camera and two SDHCI test exports used at 25 and seven sites respectively. All 12 targets passed in each host profile. | Native fixtures still check [BT.601](../drivers/camera/cam_rp1_regs.hpp) and [CRC-32](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/drivers/storage/sdhci/card_layout.hpp) independently. At `8c2e527`, 15 sites still used `pectin_camera_i2c_transfer`, `pectin_camera_standby` and `pectin_camera_nv12`. Camera and card checks stay open. |
| [NVMe](../crates/driver-nvme/src/tests.rs), [Wi-Fi](../crates/driver-wifi/src/tests.rs) and [mailbox](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/tests/drivers/mailbox_host_test.cpp) fixtures | Removed six hosted exports used at 22 direct sites. Rust checks queue creation, status decoding, CMD53 fields and channel width directly. The mailbox fixture exercises MHz saturation through `Policy::update`. All 26 targets passed per profile. | Keep native comparisons for startup, retries, CIS callbacks, transfers, channel records and the original clock assertion. No hardware dependency for test wiring. Live storage, radio and firmware checks remain open. |
| [HDMI stream setup](../crates/driver-audio/src/format.rs) | `pectin_audio_stream_words` selects the channel layout, MAI control, packet and clock recovery words. The ARM64 object checks covered all 25 imports. [The slot workload](https://github.com/nikhil-pandey/pectin/blob/8d64de05b2184b63e153554768d0a9f736dae17c/tests/drivers/hdmi_audio_slot_test.cpp) matched all 835,240 simulated write attempts. | The [audio format](../crates/driver-audio/native/format.hpp) and [packet](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/drivers/display/hdmi_packets.hpp) headers retain compile-time checks and comparisons. The [driver](../drivers/audio/hdmi_audio_bcm2712.cpp) owns clocks, waits and register writes. Verify playback through link and rate changes and teardown. |
| [Display notifications](../crates/driver-display/src/hotplug.rs) and [scanout](../crates/driver-display/src/scanout.rs) | Rust plans registrations, releases, HVS latching, address words, job matching and redraws. Five new kernel interfaces and two hosted restrictions leave 107 freestanding exports after [P088](issues/fixed/088-display-client.md). | At `6201eaf`, [the fixture](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/drivers/scanout_host_test.cpp) still needed `pectin_scanout_pointer_word` and `pectin_scanout_stale`. Native code retains [port rights](../drivers/display/display_hotplug.hpp), [locking, GPU waits and register access](../drivers/display/display_bcm2712.cpp). Verify live hot-plug, vblank and redraws. |
| [GPU address lookup](../crates/driver-gpu/src/memory.rs) and [submission](../crates/driver-gpu/src/submission.rs) | `pectin_gpu_endpoints` replaces `pectin_gpu_command_spans`, `pectin_gpu_lookup` and `pectin_gpu_contains` for direct and queued CL, TFU and CSD requests. The freestanding archive defines 20 GPU exports. A host comparison matched 6,069 direct and 35,836 queued decisions through cache synchronization with simulated hardware. | At `35e6f56`, [indexed lookup tests](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/drivers/gpu_host_test.cpp) still needed `pectin_gpu_resolve`. [Native code](../drivers/gpu/v3d71_hw.cpp) retains bounds reads, ownership checks, locking, pinning, rollback and cache handling. Verify live submissions and recovery. |
| [AIR pointer phi nodes](../crates/graphics-air/src/llvm/ir/flow.rs) | [Rust](../crates/graphics-air/src/air2nir/pointer.rs) orders pointer queries and selects offset, selector and Boolean locals. Only the [reflection fixture](https://github.com/nikhil-pandey/pectin/blob/800585803f207126a06aea142f9aa0c46bccb38a/tests/graphics/reflect/fixtures.c) imports `mf_air_query_pointer` through [the test archive](../crates/graphics-air/BUILD.bazel). | [`air2nir.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c) retains the original sequence, Mesa tables and graph storage. `pectin_air_record_pointer_phi` updates the native cache and emits loads. Verify translated shaders in live scenes. |
| [Texture shadow copies](../crates/graphics-compiler/src/shadow.rs) | Direct Rust queue and [receipt](../crates/graphics-compiler/src/resources/retirement.rs) calls replace the `rp_copy_step` dispatch. [Rust](../crates/graphics-compiler/src/shadow_ffi.rs) publishes only after successful fills. The [pass fixture](https://github.com/nikhil-pandey/pectin/blob/844f343917ed950db0ee229b1a8a35eac318ea21/tests/graphics/pass/parity.c) uses `pectin_retire_pass`. Removing `pectin_pass_receipt` reduced compiler `pectin_*` imports from 174 to 173. | [`mfcs.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) needs `pectin_shadow_finish` for synchronous failures and `pectin_pass_queues` for scheduling. Native code owns the lock, acquire loads, storage waits, submission and TFU transfer. Verify live reuse and retirement. |
| [Compositor upload allocation](../crates/graphics-compositor/src/drawing.rs) | Rust snapshots the slot after admission and replay. The [pool](../crates/graphics-compositor/src/storage_ffi.rs) calls [the wait routine](../crates/graphics-compositor/src/flight_ffi.rs) directly. Removed `upload_buffer` and `pectin_allocate_upload`. The 13 ARM64 native objects now import 74 Rust names, down from 75. All 27 targets passed in each profile. | [`mfws.c`](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/compositor/mfws.c) still owns the lock, buffer creation and release. Pooled job setup and blur need `wait_slot_locked` and `pectin_wait_slot`. Verify rotation and completion under WindowServer on the Pi. Intel execution remains open. |
| [Metal draw classification](../crates/graphics-metal/src/draw.rs) and [late stores](../crates/graphics-metal/src/attachment.rs) | The device defaults to Rust for WindowServer routing, fragment recognition, AIR eligibility and late color, depth and stencil decisions. With stub callbacks, both branches matched 10,752 late stores, 1,632 classifications and 2,506,752 routes across [102 rows](../tests/graphics/mfcs/qcrp_pi_constants.txt). | [`device.m`](../graphics/metal/device.m) retains the comparison, pass ownership, callbacks, stores and errors. [Image input](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/graphics/compositor/image_inputs.h) and [blend](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/graphics/compositor/fragment_blend.h) codes remain shared. All 34 Metal checks passed per signed bundle. Verify rendering, resolve and store behavior on the Pi. |
| [Installer write planning](../crates/tools-installer/src/plan.rs) | [Source installs](../tools/prepare/layout.py) use Rust to coalesce sparse APFS extents and order `writes.json`, including on runtime cache hits. Both implementations matched on 222 sparse cases and 42 write entries across six file-backed assemblies. | [Python](../tools/prepare/apfs.py) still discovers allocated ranges. The explicit `--runtime` path needs `prebuilt_write_plan` and `apfs.extents`. Keep [Swift](../tools/prepare/Sources/PectinSetup/) consent, range checks and transfers. Physical installation, readback, eject and Pi boot remain open. |
| [Installer source key](../tools/prepare/prepare.py) | With Intel support on and off, 26B131 excludes 116 exact paths. These cover 83 native inputs including `scalar.h`, 30 Rust test files, both EL1 and EL2 `host.rs` modules and the [GPU diagnostic](../crates/graphics-v3d/src/diagnostic.rs). | The key still includes mixed files with inline tests, both new EL1 modules, `kept_sites.h`, camera and SDHCI production headers and the Wi-Fi generator. Restore any excluded path when a production caller returns. |

### Changes from 9c4c52b through 53dfe21

See the [integrated checks](rust-migration.md#continuous-retirement-and-direct-rust-calls)
for the revisions tested together. Compare the [baseline imports](rust-ffi.md#driver-imports) and
[test consumers](rust-ffi.md#test-dependencies) with the rows below before acting on the older inventory.

**Kernel driver exports at `53dfe21`.** This change restricted the last 15
[comparison helpers](rust-ffi.md#hosted-helpers) outside both driver selections to host builds. They covered
nine camera operations, two SDHCI operations, two Wi-Fi operations, one audio check and one mailbox conversion.
Seven test executables called these helpers at 66 direct branch sites. The 27 freestanding archives defined
exactly the 493 names selected across the
[full and synthetic drivers](rust-migration.md#freestanding-driver-exports-and-uvc-payloads). Hosted archives
retained 520 names, including 27 used only by host workloads.

| Operation | Dependency removed or restricted | Remaining consumer or check |
| --- | --- | --- |
| [A76 instruction selection](../crates/kernel-a76/src/lib.rs) | [Host conversion](../crates/tools-cpu-translate/src/main.rs) and [EL1](../crates/kernel-el1/src/shim.rs) share a direct Rust call. Each mode matched 83,886,080 instruction encodings. | The platform comparison retains `a76.h`. The host adapter preserves stdio and EL1 retains native register and fault handling. |
| [Header I²C](../crates/driver-i2c/src/transaction.rs) | The transfer calls Rust timing directly. Removing the timing callback reduced the callback table from 48 to 40 bytes. [Ordered comparisons](rust-driver-audit.md#firmware-power-and-expansion) matched 4,786 transfers. | [Camera setup](../crates/driver-camera/native/rp1.hpp) still needs the timing export. Native callbacks retain controller I/O and locking. |
| [HEVC layout](../crates/hevc-videotoolbox/src/engine_kernel.rs) | The Rust engine uses [the layout library](../crates/hevc-layout/BUILD.bazel) directly. The ARM bundle no longer links a separate command archive. | The driver also calls Rust directly as of `2c8fd2e`. The C engine comparison links the original C layout. Keep ABI checks beside [direct Rust cases](../crates/hevc-layout/src/tests.rs). |
| [VideoToolbox provider](../crates/hevc-videotoolbox/src/provider_ffi.rs) | Direct Rust calls replaced nine `mhe_*` engine imports, six `mhs_*` software session imports and `sand_convert` in production. All 11 provider definitions remain. Nine VideoToolbox checks passed in each profile. | [Scripted provider tests](../crates/hevc-videotoolbox/src/provider_test.rs) still import all 16 names. Keep `mhp_install` and `mhp_note` for registration and logging. Verify both hardware and software sessions on the Pi. |
| [HEVC contexts](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/crates/hevc-decoder/src/contexts.rs) | The Rust workload emits the CABAC stream directly, replacing `pectin_test_contexts`. [Make](../Makefile) now checks the digest of the Rust output and runs Bazel pacing and layout comparisons. | [Parity](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/hevc/contexts_parity.sh) compares separate C and Rust processes byte for byte. The original C emitter, decoder layout assertions and CoreVideo SAND check remain in use. |
| [Power](../crates/driver-power/src/tests.rs), [RTC](../crates/driver-rtc/src/tests.rs) and [sensors](../crates/driver-sensors/src/fan/tests.rs) | Retired 16 test exports, covering 15 helper functions and the RTC constants array. Direct Rust cases and existing production interfaces cover these operations. Hosted exports fell from 70 to 54 across these crates. | Native workloads retain mailbox, polling, firmware tree, null argument and record layout checks. All 54 remaining names have driver callers. |
| [Display policy](../crates/driver-display/src/scanout/tests.rs) | Removed seven exports. Three [unconfirmed uses](rust-ffi.md#unconfirmed-uses) covered vertical timing, rectangle bounds and premultiplication. Four test exports covered channel blending, compositing, cursor spans and tint updates. | Direct Rust and native workloads retain the calculations. Five more exports are now host-only, covering HDR and SDR pointer conversion and three scanout helpers. |
| [Wi-Fi information elements](../crates/driver-wifi/src/station.rs) | Removed the unused `pectin_wifi_valid_ies` export and [scan wrapper](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/crates/driver-wifi/native/station_scan.hpp). All 35 native objects matched byte for byte. The full and synthetic driver builds retained their 81 and 46 Wi-Fi imports respectively. | Rust station parsing and [Apple network records](../crates/driver-wifi/src/apple.rs) still call `valid_ies`. The 16 release tests retained the same 75 names at 384 direct branch sites. |
| [EDID timing assembly](../crates/driver-display/src/modes/edid.rs) | Rust now merges ordered timings, applies VIC and preference rules and calculates reduced blanking and high rates. The host comparison matched 6,000 simulated mode lists across the two ports, 20 merge cases and 64 CVT reduced-blanking timings. | [The mailbox](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) still reads and validates blocks, walks descriptors and calls six [timing exports](../crates/driver-display/native/edid_modes.hpp). Check actual lists on both ports. |
| [V3D shader preparation](../crates/graphics-v3d/src/shader/nir/prepared_test.rs) | Four private cache and preparation exports moved out of the signed slices into `graphics-v3d:prepared_test`. | [The cache workload](https://github.com/nikhil-pandey/pectin/blob/2380d8a49de09b0d23792dacfe4c5f9d0801a72c/tests/graphics/test_prepared.c) links the test archive with the same native adapters. Keep [cache and signature checks](rust-native-audit.md#current-comparison-consumers). |
| [V3D shutdown](../crates/graphics-v3d/src/device_ffi.rs) | Device teardown now calls the [Rust cache owner](../crates/graphics-v3d/src/shader/sys.rs) directly. Together with the four test helpers this reduced the ARM64 archive’s `mf_*` and `pectin_*` definitions from 112 to 107. | [The Mesa stand-in](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/graphics/device_mesa.c) still provides `mf_shader_cache_free` for the test configuration without the shader module. Verify the final drain before compiler destruction. |
| [GPU diagnostic](../crates/tools-gpu-test/README.md) | [Direct V3D calls](../crates/graphics-v3d/src/diagnostic.rs) replaced six C imports for buffer lifetime, surface layout and texture transfer, plus the `pectin_gpu_map` and `pectin_gpu_submit_tfu` bridges. Both launchers matched before and after the change, including 11 CLIF files without AIR and 12 with it. All 13 checks passed in each profile. | [The build](../crates/tools-gpu-test/native/build.sh) links one Rust archive and four native V3D adapters. The [native probe](../crates/tools-gpu-test/native/gpu_test_abi.c) still uses `mf_bo_create` and `mf_bo_destroy`. Verify live submission, readback, counters and the watchdog on the Pi. |
| [Metal slice fixture](../crates/graphics-metal/src/slice/tests.rs) | A direct Rust test replaced three test exports. The [C++ bridge](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/metal/slice_rust.hpp) is dormant. Host-only test wiring has no Pi dependency. | [The SDK comparison](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/metal/test_slice.cpp) still checks 11 shared words against native bitfields. The packaged bundle has its own Pi workload. |
| [Installer source key](../tools/prepare/prepare.py) | The key excludes 82 native files, five Rust test sources and the [GPU diagnostic module](../crates/graphics-v3d/src/diagnostic.rs) by exact path. This covers the 34 original non-production C files previously hashed. Restore a file’s fingerprint if a production consumer returns. | Both Intel settings hash the traced runtime inputs, including `kernel-a76` and the [Wi-Fi linker script generator (P084)](issues/fixed/084-wifi-generator-key.md). Ordinary unit test sources within hashed crates remain covered. |

## Baseline at 9c4c52b

The following component tables record the **December 28, 2026 baseline**. They retain the old call paths so
the [changes above](#dependency-changes) can be checked independently. Links open current files. Use
`git show 9c4c52b:path/to/file` for the source at the time of the audit.

For macOS 27.2.1 (26B131), the [original C map](rust-migration.md#migration-order-and-file-map) recorded
**38 host-verified paths, 0 verified on the 8 GB Pi 5 and 0 retired**. The tables below account for all 38 once.
They classify the original C bodies, independently of the Rust code that now runs and the
[nine relocated adapters](rust-migration.md#phase-10-native-adapters).

| Original group | Active mixed files | Comparison only | Dormant | Paths |
| --- | ---: | ---: | ---: | ---: |
| HEVC | 0 | 16 | 0 | 16 |
| Graphics and GPU diagnostic | 3 | 12 | 0 | 15 |
| CPU and Rosetta | 0 | 4 | 3 | 7 |
| **Total** | **3** | **32** | **3** | **38** |

Here **dormant** means no build, test or tool selected the implementation at the baseline. A historical comparison,
a comment or a source fingerprint is insufficient evidence of execution. At that revision the installer’s
[`source_key`](../tools/prepare/prepare.py) hashed the entire `drivers`, `platform`, `kernel`, `graphics`,
`media` and `tools/rosetta` trees, including 34 of the 35 comparison or dormant C files. The standalone GPU
diagnostic is outside these trees. Check both [build routes](rust-host-tools.md#kernel-and-runtime) before
narrowing the key. Keep shared headers, generated inputs, loaded tools and active adapters covered.

## HEVC

At `9c4c52b` all 16 originals were **comparisons**. The [driver build](../kernel/interfaces/build.py) linked
`hevc-commands` for the native [service](../drivers/video/hevc_service.cpp). The [Metal build](../graphics/metal/build.py)
linked `hevc-commands`, `hevc-videotoolbox` and the required
[provider adapter](../crates/hevc-videotoolbox/native/provider_spi.c) into arm64 and derived arm64e.
The Intel slice omits the provider. The [engine](../crates/hevc-videotoolbox/src/engine.rs) now uses
[bitstream processing](../crates/hevc-bitstream/) and [layout](../crates/hevc-layout/) directly.
The comparison-only decoder crate and its ten exports left the workspace in `e74cdd40`.
The command archive and its three standalone C exports were removed in `7dae6379`.

Use [Bazel HEVC targets](../tests/hevc/BUILD.bazel) and [`make test-hevc`](../Makefile) together. The latter
checks the command digest and the Rust SAND workload. Each Pi check below needs the signed bundle and matching kernel.

| Original source | Rust owner | Remaining dependencies and comparison | Pi check |
| --- | --- | --- | --- |
| `media/hevc/src/pace.c` | Removed · `hevc-bitstream` | [Pacing traces](../crates/hevc-bitstream/src/pace/tests.rs) cover timestamps, drops and resets directly. | Compare frame decisions, drops and timing under load. |
| `drivers/video/hevc_layout.c` | Removed · `hevc-layout` | [Sizing](../crates/hevc-layout/src/outputs.rs) checks all eleven words and untouched outputs. The decoder fixture owns the layout assertions. | Open 8-bit and 10-bit sessions and verify frame allocations. |
| `drivers/video/hevc_regs.c` | Removed · `hevc-registers` | [Register expectations](../crates/hevc-bitstream/src/commands.rs) cover all four pictures and both phases. | Submit both phases and check completion. |
| `drivers/video/hevc_check.c` | Removed · `hevc-registers` | [Per-bit decisions](../crates/hevc-bitstream/src/commands.rs) cover the driver FIFO validator. | Check admission and failure handling before hardware submission. |
| `media/hevc/lib/check.c` | Removed · `hevc-registers` | The same Rust workload checks emitted commands against independent expected masks. | Verify the same FIFO across the user and kernel boundary. |
| `media/hevc/lib/params.c` | Removed · `hevc-bitstream` | [Decoder workload](../crates/hevc-bitstream/src/decoder_test.rs) checks parameter records and replacement. | Change bit depth with output queued. |
| `media/hevc/lib/slice.c` | Removed · `hevc-bitstream` | [Synthetic inputs](../crates/hevc-bitstream/src/decoder_test/samples.rs) retain all 12 sample arrays. The decoder checks truncation and picture boundaries. | Seek and resume across pictures. |
| `media/hevc/lib/emit.c` | Removed · `hevc-bitstream` | [CABAC](../crates/hevc-bitstream/src/decoder_test/contexts.rs) computes the expected words independently. Keep the command digest and [shared table](../crates/hevc-bitstream/src/cabac.rs). | Compare decoded output and job completion. |
| `media/hevc/lib/decoder.c` | Removed · `hevc-bitstream` | [State and FIFO](../crates/hevc-bitstream/src/decoder_test.rs) checks cover output order, flush, retry, error and overflow. | Drain, seek and restart playback. |
| `media/hevc/src/kept.c` | Removed · `hevc-videotoolbox` | [Replay workload](../crates/hevc-videotoolbox/src/ffi/tests.rs) checks parameter sets, release counts and retention limits. Software comparisons still require four C entries. | Release outstanding images during seek and teardown. |
| `media/hevc/src/sand.c` | Removed · `hevc-videotoolbox` | [SAND workload](../crates/hevc-videotoolbox/src/sand_test.rs) checks guarded rows and full frames. The timing tool still needs CoreVideo. | Compare converted 8-bit and 10-bit frames. |
| `media/hevc/src/software.c` | Removed · `hevc-videotoolbox` | [Software sessions](../crates/hevc-videotoolbox/src/software_test.rs) keep native symbol lookup, asynchronous callbacks and layout checks. | Exercise software decoding, callback timing and release. |
| `media/hevc/src/kern_v3d.c` | Removed · `hevc-videotoolbox` | [Rust replies](../crates/hevc-videotoolbox/src/kernel_test/iokit.rs) cover the kernel client. Keep native UAPI layout assertions. | Verify map, sync, submit, wait and close. |
| `media/hevc/src/engine.c` | Removed · `hevc-videotoolbox` | [Scripted session traces](../crates/hevc-videotoolbox/src/engine/tests.rs) check mapping counts, waits, submissions, releases and command bytes. | Exercise queue pressure and [format reentry](issues/open/050-hevc-format-reentry.md). |
| `media/hevc/src/provider.c` | Removed · `hevc-videotoolbox` | [Provider expectations](../crates/hevc-videotoolbox/src/provider_test.rs) and [framework probe](../crates/hevc-videotoolbox/src/provider_test/framework.rs) retain allocation, class and output checks. | Verify framework discovery, session creation and invalidation. |
| `media/hevc/plugin/hook.c` | Removed · `hevc-videotoolbox` | Keep independent registration names, pinned [SPI headers](../media/hevc/spi/HEADERS.sha), class records and logging adapter. | Check installation and first playback in a fresh process. |

## Graphics and diagnostics

At `750e2e9` the [graphics build](../graphics/build.sh) uses the crate adapters for all three former mixed files.
All 15 original graphics and diagnostic files were removed through `e221780c`. Check [Bazel](../tests/graphics/BUILD.bazel), the
[offline suite](../tests/graphics.sh) and the [signed plug-in](../tests/metal.sh). The shell suite compiles
some private implementations directly. A copied fragment in `tests/graphics/*reference.inc` is an independent
test input. Changing the original file alone cannot update it.

| Original source | Role and Rust owner | Remaining dependencies and comparison | Pi check |
| --- | --- | --- | --- |
| `graphics/v3d/mfv3d_offline.c` | Removed · `graphics-v3d` | [Direct workload](../crates/graphics-v3d/src/offline_ffi/tests.rs) checks table registration, mappings, counters and full job bytes. The native backend layout is still checked. | Host simulation only. Keep the live tool’s hardware checks separate. |
| `graphics/v3d/mfv3d_device.c` | Removed · `graphics-v3d` | [Rust workload](../crates/graphics-v3d/src/device_test.rs) retains the pinned Mesa probe, device layout, frame bytes and allocation checks. | Open the device and exercise allocation and recovery. |
| `graphics/v3d/mfv3d_job.c` | Removed · `graphics-v3d` | [Draw](../crates/graphics-v3d/src/device_test/draw.rs) and compute use Rust with checked Mesa packets. The [render cases](../crates/graphics-v3d/src/device_test/render.rs) replaced the job fragment. | Compare rendering, compute and GPU readback. |
| `graphics/v3d/mfv3d_shader.c` | Removed · `graphics-v3d` | [Fragment key expectations](../crates/graphics-v3d/src/shader/tests.rs) use independent byte offsets checked against Mesa. | Compare cold and warm shader runs. |
| `graphics/v3d/mfv3d_iokit.c` | Removed · `graphics-v3d` | [Scripted IOKit replies](../crates/graphics-v3d/src/iokit/sys/tests.rs) cover ordering, writers and failure handling. Native adapters retain clocks, locks and layout assertions. | Run concurrent queues, waits, errors and teardown. |
| `graphics/compiler/air_bc.c` | Removed · `graphics-air` | [Expression graphs](../crates/graphics-air/src/bc_test.rs) and [Mesa serialization](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tests/graphics/test_bc_nir.c) use the Rust reference. | Check block-compressed texture output. |
| `graphics/compiler/air_math.c` | Removed · `graphics-air` | [Reference](../crates/graphics-air/src/nir/math/reference.rs) builds a second NIR stream in Rust. Keep Mesa storage and serialization native. | Compare shader arithmetic results. |
| `graphics/compiler/air_reflect.c` | Removed · `graphics-air` | [Rust inspection](../crates/graphics-air/src/reflect/reference/inspection.rs) checks diagnostics and trees. Keep the assembled modules on the plug-in’s LLVM version. | Verify application argument bindings. |
| `graphics/compiler/air_stitch.c` | Removed · `graphics-air` | [Metadata and replies](../crates/graphics-air/src/stitch/ffi/tests.rs) use independent words and offsets. The [Apple capture reader](../crates/graphics-air/src/test_air_stitch.rs) is Rust. Keep the LLVM mock and Objective-C capture tool. | Run linked and specialized functions. |
| `graphics/compiler/air2nir.c` | Removed · `graphics-air` | The [translator](../crates/graphics-air/src/air2nir.rs) owns both paths. The [entry adapter](https://github.com/nikhil-pandey/pectin/blob/18b1e532f91c0fc2e38042fb37770782132b15b3/crates/graphics-air/native/air_entry_abi.c) still handles LLVM and Mesa records. | Compile real pipelines and compare scene output. |
| `graphics/compiler/mfcs_zstd_stubs.c` | Removed · `graphics-air` | [Direct checks](../crates/graphics-air/src/zstd_stubs/tests.rs) cover failure returns, unmodified data and wraparound. Static LLVM imports all eight native names. | Check shader compilation and cache reload. |
| `graphics/compiler/mfcs.c` | Removed · `graphics-compiler` | [Compiler adapter](../crates/graphics-compiler/native/compiler_abi.c) builds into `libair2nir.a`. Retain private includes such as [TMU](https://github.com/nikhil-pandey/pectin/blob/4f584496719239d68bc6c4fa3ec7067112b216d2/tests/graphics/test_tmu_nir.c) and separate parity fragments. Review locks, callbacks, upload lifetimes and failure receipts. | Exercise concurrent draws, compute and retries. |
| `graphics/compositor/stream.c` | Removed · `graphics-compositor` | [Producer workload](../crates/graphics-compositor/src/stream_ffi/tests.rs) runs with native locks and platform scheduling. Keep nightly TSan and ASan checks. | Check worker priority, wakes, shutdown and WindowServer responsiveness. |
| `graphics/compositor/mfws.c` | Removed · `graphics-compositor` | Color and failure workloads call Rust directly. The [adapter](../crates/graphics-compositor/native/compositor_abi.c) still supplies Mesa primitives. | Exercise scaling, damage, multiple displays and recovery. |
| `tools/graphics/gpu_test/gpu_test.c` | Removed · `tools-gpu-test` | Compare the independent [Rust reference](../crates/tools-gpu-test/src/reference.rs) with the production logs and CLIF dumps. The [tool build](../crates/tools-gpu-test/native/build.sh) needs [command_decoder.c](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/graphics/command_decoder.c), native signal recovery and Mesa records. | Run without `--offline` and check readback, counters and watchdog. |

See the [native compiler map](rust-native-audit.md#shader-translation-and-compilation) for individual decisions
and the [adapter audit](rust-native-audit.md#native-code-inside-crates) for permitted boundaries. Check the six
Metal sources, generated AIR arrays and shared shader headers separately when a compiler caller changes.

## CPU and Rosetta

At `9c4c52b` the [kernel builder](../kernel/build.py), [EL1 linker](../kernel/translation/el1.py),
[packer](../kernel/pack.py) and [Rosetta adapter](../tools/rosetta/adapt.py) use Rust. All seven CPU and Rosetta originals have since
been removed. The [CPU targets](../tests/cpu/BUILD.bazel) still need independent arithmetic and assembly
oracles. Inspect the [host comparisons](rust-migration.md#cpu-and-hook-verification-evidence) and the linked
image before the final hardware pass. The [QEMU harness](../tests/cpu/run.py) supplies synthetic entries and callbacks.

| Original source | Role and Rust owner | Remaining dependencies and comparison | Pi check |
| --- | --- | --- | --- |
| `kernel/translation/host.c` | Removed · `tools-cpu-translate` | The [converter](../crates/tools-cpu-translate/src/main.rs) calls libc directly. Check stream errors and translated image digests. | Host tool only. Verify boot and execution of the resulting image separately. |
| `kernel/translation/controller.c` | Removed · `kernel-el1` | Check the controller bindings, dispatch bytes and interrupt ownership against the live image. | Trace live IRQ and FIQ routing, acknowledgement and return. |
| `kernel/translation/el1_shim.c` | Removed · `kernel-el1` | [Emulation](https://github.com/nikhil-pandey/pectin/blob/6c7d26588ef18f67694303b5bfefc2f0f904dc55/tests/cpu/emulation.c) and [device memory](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/tests/cpu/device_memory.c) link the Rust shim. Keep the shared slot layout and exception frames. | Run native instructions, user faults and exception returns. |
| `kernel/translation/float_path.c` | Removed · `kernel-el1` | The same CPU cases use the Rust entry. Keep the independent arithmetic probes, frames and floating-point assembly. | Compare scalar and complex results and translated instructions. |
| `kernel/translation/unaligned.c` | Removed · `kernel-el1` | The emulation workload wraps the Rust swap. The assembly recovery interval and race checks remain. | Check unaligned atomics, permissions and fault recovery. |
| `kernel/shim/el2.c` | Removed · `kernel-el2` | The Rust archive links with `cpu.S` and `resident.ld`. The separate entry workload still supplies mock handlers. | Check secondary CPUs, power calls and restart. |
| `tools/rosetta/hook.c` | Removed · `rosetta-hook` | [History and borrowing](../crates/rosetta-hook/src/tests.rs) now run in Rust. Keep the native ARM64 execution and mark checks, assembly hook and link layout. | Launch Intel apps on a separately qualified [Rosetta installation](rosetta.md). |

## Drivers and platform

These C++ groups **overlap** the [driver and Metal map](rust-migration.md#driver-and-metal-source-map).
They add no paths to the original 38. At the baseline each row has active callers. The native effects listed
below are required by those callers. The C++ copies of replaced policies remain comparisons where selected
by the [driver tests](../tests/drivers/BUILD.bazel), [native scripts](../tests/drivers.sh) or
[Wi-Fi tests](../tests/wifi/BUILD.bazel). Check `PECTIN_CPP_REFERENCE`, each `PECTIN_RUST_*` branch and
constant evaluation separately. Tests can use a different source list from the installed driver.

### Startup and storage

| Active caller and Rust owner | Next dependency to resolve and required adapter | Host comparison | Pi check |
| --- | --- | --- | --- |
| [Stage 1](../kernel/shim/), `platform-firmware`, `platform-rp1` and `driver-usb` | Trace `console.cpp` and `usb_bridge.cpp` without driver defines. `firmware_tree.hpp` reaches `wifi_board_fdt.hpp`, and `rp1_endpoint.hpp` discovers the bridge before the MMU. Preserve register returns, alignment and PCIe barriers. | Check console selection, stage link, USB tree and bridge windows. | Compare quiet and serial boots with USB root. |
| [Board and RP1](../platform/bcm2712/), `platform-bcm2712`, `platform-firmware`, `platform-rp1` | Follow tree data into power, sensors, HEVC, header routing, PCIe discovery and MSI. Keep mapping, interrupt relay and registry publication native. | Product name, RP1, platform and header tree fixtures. Compare raw firmware reply parsing. | Compare model, RAM, revision, DMA windows and interrupts. |
| [Mailbox](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp), `platform-mailbox` | Separate fixed property requests from generic multi-tag scans. Trace display, clock and HEVC users. Keep mailbox lock, read order and mapped buffers. | Mailbox and display property cases, raw versions and memory replies. | Capture complete firmware replies and compare published values. |
| [Root search and KPI](../kernel/runtime/), `kernel-runtime` and `kernel-iokit` | Check root discovery, process matching and add-on dispatch. Preserve object lifetimes, virtual methods, page mapping and native accelerator callbacks. | Startup with both slot states, identity and KPI workloads. Keep [slot metadata](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/kernel/translation/kept_sites.h) shared with EL1. | Confirm selected root, mapped device access and add-on scanout where available. |
| [NVRAM](https://github.com/nikhil-pandey/pectin/tree/d222ae2891e86ef7a13910bee47f2d0695843040/drivers/nvram) and [journal](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/kernel/runtime/nvstore_ean.cpp), `driver-nvram` and `kernel-keystore` | Verify the initial bank, board identity, partition selection and journal edits together. The native caller owns disk I/O, locks and publication after commit. | Compare bank bounds, keystore identity, corrupt copies, interrupted updates and reload. | Check registration, reads, persistence and [failed sync](issues/open/065-nvram-sync-status.md). |
| [USB](https://github.com/nikhil-pandey/pectin/tree/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb), `driver-usb` | Check bridge reads, writes and BAR routing with both Stage 1 and the Apple driver. Keep atomic byte access, interrupt routing, cache maintenance and DMA maps. | USB controller and bridge pairs, startup and Apple import tests. | Verify both handoffs, input and storage across cold boot and restart. |
| [Boot and block I/O](../drivers/storage/), `driver-storage` | Trace `boot_device.cpp` through UUID parsing, header targets, GPT selection and raw block requests. Preserve tree borrows, list allocation and IOKit completion. | Boot device, header tree, partition, media, block and request workloads. Compare installer GPT separately. | Boot USB, SD and NVMe. Confirm root, raw reads and sustained transfers. |
| [NVMe](../drivers/storage/nvme/), `driver-nvme` | Compare discard chunking, retries and queue advancement. The native owner reads volatile completions and handles DMA, reset and doorbells. | NVMe command, queue, page and SMART cases. | Check health, I/O and [completion ownership](issues/open/073-nvme-polled-completions.md). |
| [SDHCI](../drivers/storage/sdhci/), `driver-sdhci` | Compare attempts, retuning and card transitions. Keep rail changes, ADMA, interrupts and the native 512-byte reconstruction copy until register checks pass. | SDHCI bus, command and layout cases. | Check boot, sustained reads and card removal on a non-root card. |

### Peripherals and networking

| Active caller and Rust owner | Next dependency to resolve and required adapter | Host comparison | Pi check |
| --- | --- | --- | --- |
| [Fan and SMC](https://github.com/nikhil-pandey/pectin/tree/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/drivers/sensors), `driver-sensors` and `platform-firmware` | Rust owns [fan startup and reporting](../crates/driver-sensors/README.md) and shares page and clock logic directly. Rust also owns the SMC key directory and thermal reply encoding. Keep tachometer reads, PWM writes, SMC publication and update serialization. | Fan policy and tree cases, including invalid temperatures. | Compare firmware curve, actual duty, RPM and manual release. |
| [Power](https://github.com/nikhil-pandey/pectin/tree/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/power), `driver-power` | Trace LED and button timing, clock residency and rail sampling through the mailbox. Preserve timers, HID events and clock requests. | Governor, PMIC, button and LED tree cases. | Check load and cooldown, 14 rails, LED and button events. |
| [Clock](https://github.com/nikhil-pandey/pectin/tree/d222ae2891e86ef7a13910bee47f2d0695843040/drivers/rtc), `driver-rtc` | Compare write limiting and calendar conversion. Preserve mailbox serialization, IORTC callbacks and history updates after accepted writes. | RTC pair and direct cases, including null arguments through the ABI. | Check correction, alarms and persistence with and without a backup cell. |
| [GPIO and bus handlers](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/gpio/header.cpp), `driver-gpio`, `driver-i2c`, `driver-spi` | Separate edge counts and request decisions from locks, wakeups and interrupt acknowledgement. `transaction.hpp` and `ssi.hpp` are comparisons. Controller callbacks remain live in the header driver. | Header, RP1 and tree cases. Trace shared I²C timing into camera setup. | Check GPIO17 edges and timeout, I²C1 NACK and SPI0 exchange. |
| [UART](https://github.com/nikhil-pandey/pectin/blob/9c0f78a468312015225a284bb85b750f0f8e721e/drivers/serial/pl011.cpp), `driver-serial` | Check queue wrap, flow control and event delivery. Keep FIFO access, masking and locks native. | Header and direct queue cases. | Run UART0 loopback and check interrupts. |
| [Ethernet](../drivers/ethernet/), `driver-ethernet` | Review DMA and mbuf effects after the [Rust ring port](../crates/driver-ethernet/README.md). Preserve native mbuf retirement, mappings and packet delivery. | Ethernet host and interface pairs. | Check link recovery, bidirectional transfers and SSH. |
| [Bluetooth](https://github.com/nikhil-pandey/pectin/tree/e055d43d2b646c06758216031cec670494fa7287/drivers/bluetooth) and [radio data](https://github.com/nikhil-pandey/pectin/blob/a5d53521405a3f4f5d28b64721807b3ec88dda46/platform/bcm2712/radio_boot_data.hpp), `driver-bluetooth` and `driver-wifi` | Trace both firmware readers, HCD records, H4 responses and baud changes. Keep aligned device loads, UART timing and native registration. | Bluetooth host and port pairs plus SDIO descriptor cases. | Verify cold upload, pairing and reconnect with Wi-Fi active. |
| [Wi-Fi](../drivers/wifi/), `driver-wifi` | Trace SDIO, firmware, station selection, scan, join, registry records and Skywalk retry. Preserve private framework layouts, DAT1, packet and key lifetimes. | Run both driver configurations and [Wi-Fi suite](../tests/wifi.sh). The [WCL verifier](../tests/wifi/verify_wifi_native_wcl.py) also feeds the [linker generator](../kernel/interfaces/gen_wifi_native_boot.py). | Verify first association, reconnect, concurrent transmit, retry and roaming. |

### Display, GPU and media

| Active caller and Rust owner | Next dependency to resolve and required adapter | Host comparison | Pi check |
| --- | --- | --- | --- |
| [Display modes](../drivers/display/), `driver-display` and `platform-mailbox` | Compare complete EDID lists in `vc_mailbox.cpp` before switching selection. Preserve DDC retries, preferred mode, VIC order and the strict 300 mHz merge threshold. | EDID extension, hot-plug, monitor, HDR and property cases cover only parts of the list. | Compare both ports through hot-plug and refresh changes. |
| [Scanout and HDMI](../drivers/display/display_bcm2712.cpp), `driver-display` | Check swaps, notifications, HVS, cursor, tint and register sequences. Keep clock and swap locks, constant evaluation, port ownership, waits and fences. | Scanout and KMS ordering and forced-rejection cases. | Check dual displays, cursor, missed flips, HDR and concurrent tint queries. |
| [GPU service](../drivers/gpu/), `driver-gpu` | Trace buffer maps, counters, handle deduplication and recovery through V3D and Metal. Keep pinning, cache maintenance, MMIO and interrupt completion native. | GPU host and service workloads plus V3D queue checks. | Verify allocations, submissions, fences and recovery. |
| [HDMI audio](../drivers/audio/), `driver-audio` | Follow CTS rounding, channel masks and recovery into display packet generation. Preserve compile-time PCM checks, stream callbacks, clocks and DMA ownership. | Format, slot, loan and volume pairs. | Check playback through display and format changes and teardown. |
| [Camera](../drivers/camera/), `driver-camera` | Compare UVC descriptors, sensor byte order and frame selection. Preserve USB completion, CSI interrupts and DMA lifetimes. | Camera host fixtures and control requests. | Trace [CAM0 slot reuse](issues/open/076-camera-frame-ownership.md) during format changes and restart. |
| [HEVC service](../drivers/video/), `driver-hevc` and `hevc-registers` | Check window order, table counts and offsets in both layout passes. Preserve native descriptor traversal, table publication, clocks, IRQs and engine isolation. | Identity and [HEVC comparisons](#hevc). | Verify submitted jobs, error handling, seek and teardown. |

The [driver audit](rust-driver-audit.md#reproducing-and-updating-the-inventory) also identifies two **dormant**
units, `kernel/runtime/freeze_probe.cpp` and `drivers/wifi/wifi_native_scan_worker.cpp`. The latter’s header and
`wifi_native_scan_events.cpp` have active consumers. Keep the debug station in scope for the alternate Wi-Fi
build. Use the [crate header audit](rust-native-audit.md#c-headers-in-crates) when tracing wrapper bodies.

## Metal

The [device map](../crates/graphics-metal/README.md#device-source-map) and
[header audit](rust-native-audit.md#metal-headers) divide this work between `graphics-metal`, the compiler,
V3D and the compositor. Check each architecture independently. The two host tools produce inputs to the
signed bundle. Keep their host verification separate from execution of those inputs on the Pi.

| Native group and role at the baseline | Dependency and existing comparison | Remaining check |
| --- | --- | --- |
| [Fixed compiler and recipes](../crates/graphics-metal/README.md#build-tools) · C++ removed | Rust owns the fixed recipes and [NIR construction](../crates/graphics-metal/src/nir.rs). `fixed.c` supplies Mesa inline addresses and packed fields. | Compare all 29 pinned programs and the signed bundle. |
| [Slice converter](../crates/graphics-metal/src/slice.rs) · C++ removed | The [Rust workload](../crates/graphics-metal/src/slice/tests.rs) uses 11 recorded SDK words. Recheck native bitfield definitions when changing SDKs. | Verify the universal bundle and each signed slice on macOS. |
| [LLVM cleanup](../graphics/compiler/air2nir_passes.cpp) · required adapter | The AIR build needs C++ for typed pass registration and flag handling. Preserve the restricted pass list and infinity checks. | Compare serialized shaders and actual application results. |
| [Device and encoders](../graphics/metal/device.m) · active adapter | Rust handles texture layout, argument writes, ID publication and transfers. Objective-C retains objects, controls mappings, invokes selectors and holds the lock through lookup and retain. | Check views, blits, mips, resolves and [layer ranges](issues/open/083-metal-attachment-layers.md) on V3D. |
| [Renderer](../graphics/metal/renderer/) and [compositor glue](../graphics/compositor/mfws_glue.inc) · active | Trace grid and damage selectors through both callers. Compare the 255 and 256 budgets, `stage_damage.inc`, packet bytes and failure order. Preserve Mesa packing and surface ownership. | Check real swaps, damage, synchronization and display changes under WindowServer. |

## Verification and sign-off

Apply the [port checklist](rust-migration.md#verification-checklist-for-each-port) to each operation. Remove source after
its last consumer moves. Keep each independent check and identify which verification remains open.

1. **Trace consumers.** Record the source and revision, Rust owner, selected build flags, last native caller and
   comparison workloads. Check direct includes, generated fragments, callback tables, assembly, shared layouts,
   host tools and installer imports. For example, trace the engine as well as the pacing targets.

   ```sh
   git grep -n -E 'pace_reference|pace_comparison_reference|pace\.c|pace\.h' -- media tests Makefile
   bazelisk query 'rdeps(//tests/hevc:all, //media/hevc/src:pace_reference)'
   ```

2. **Verify the replacement.** Compare unchanged inputs, returned bytes, errors, event ordering and lifetimes.
   Run the affected Bazel suites in default, release and native sanitizer profiles, plus the corresponding
   [Make workloads](../Makefile). For a full host pass use the [CI configurations](../.github/workflows/ci.yml).
   Native ASan and UBSan coverage does not extend to uninstrumented Rust. Preserve independent ABI assertions
   and existing C ThreadSanitizer coverage. See the
   [separate Rust ASan run](rust-migration.md#rust-addresssanitizer-on-linux-arm64).

   ```sh
   bazelisk test --config=ci --nocache_test_results //crates/...
   bazelisk test --config=ci --config=release --nocache_test_results //crates/...
   bazelisk test --config=ci --config=sanitize --nocache_test_results //crates/...
   ```

3. **Check the actual artifact.** Compare the [native imports and exports](rust-ffi.md) in each relevant object,
   archive and final link. Check indirect uses and test-only features even when a direct branch is absent.
   Recheck [safety contracts](rust-migration.md#rust-safety), architecture, layout, panic behavior, linker
   limits and [reserved registers](issues/open/082-reserved-register.md). For drivers, check both the
   synthetic build and the full 26B131 link. For CPU changes include `make test-cpu` and the translated digest.
4. **Disconnect obsolete dependencies.** After parity, drop unneeded build inputs, selectors, imports and exports.
   Keep explicit comparisons isolated and record their consumers. Recheck the installer key with a production
   input change and a comparison-only change, with Intel support on and off. Check the independent prebuilt
   [installation path](rust-host-tools.md#installer-and-drive-safety). Preserve credits and run `make test-notices`.
   [Rebuild and verify](runtime.md#build-and-verify) the kernel and signed bundle together. Record skipped slices.
5. **Record host results with each port.** Leave hardware-dependent retirement pending. At the end of the
   migration, follow the [Pi evidence guide](../tests/pi/README.md#limits-and-recording-results).
   Require the corresponding 8 GB Pi 5 result for each hardware-dependent operation before disconnecting a
   hardware workaround or runtime fallback. For an entirely host-side operation, document why Pi verification
   is **N/A** and leave dependent hardware checks open. Record blocking issues and the next check explicitly.
6. **Mark Retired** only after the old operation has no production, build-tool or supported installer caller,
   retained comparisons and required adapters have named consumers, obsolete dependencies are disconnected and
   applicable checks have passed review. Split a mixed row if its operations advance separately. Update the
   [roadmap](rust-migration.md#migration-roadmap), [system checklist](rust-migration.md#system-checklist),
   file maps, evidence and [issue links](issues/README.md#updating-the-tracker) in the same change. Preserve the
   original row, source revision and history even after sign-off.
