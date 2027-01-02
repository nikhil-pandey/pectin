# Rust and native interfaces

[Current interfaces](#current-interfaces) · [Driver imports](#driver-imports) · [Hosted helpers](#hosted-helpers) · [Metal bundle](#metal-bundle) ·
[Call paths](#call-paths-to-review) · [Test dependencies](#test-dependencies) · [Reproduction](#reproduce-the-inventory)

## Current interfaces

**January 2, 2027 · [Sensors, clocks and Metal fixtures](rust-migration.md#sensors-clocks-and-metal-fixtures).**
At `3e51b0ea` eight archives exposed 232 hosted and 398 freestanding names. Each synthetic profile
selected 331 names and retained 328 functions at 750 branch sites. Four of 49 callback roots had possible
paths back through native code, one in audio and three in GPU operations. Dynamic verification remains open.

Both feature selections covered 181 units on Linux ARM64, 187 on Darwin ARM64 and 181 on Intel Darwin.
The workspace-wide scan matched `IOConnectUnmapMemory64` in six ARM64 users and five Intel users with
an interposer in a different test binary. Grouping that fixture separately left zero direct calls through
Rust C exports in all six scans. At `24efdd51` the [fixed renderer build](../tests/graphics.sh) replaced the
unused export with a check that rejects either a definition or an import of the symbol. The indirect
scan's `software_ffi::mock::YES` is a data symbol in the HEVC fixture.

**January 2, 2027 · [USB and HID](rust-migration.md#usb-hid-radio-and-render-passes).**
At `7b1258d1` eight archives exposed 232 hosted and 429 freestanding names. Both synthetic profiles
selected 352 names and retained 349 functions at 773 branch sites. Five of 53 callback roots had potential
native paths back into Rust. Those paths require runtime verification.

The six LLVM scans at `81345eac` exposed two direct calls to C exports in the fixed Metal fixture,
`pectin_test_method` and `pectin_test_map`. At `be735a47` both became ordinary Rust functions in the
[resource fixture](../crates/graphics-metal/src/fixed_test/resources.rs).

**January 2, 2027 · [Startup and radio](rust-migration.md#startup-storage-radio-and-rendering).**
At `a5fffc73` the ten archives selected by the driver build exposed 252 hosted and 430 freestanding names.
Both synthetic links selected 373 names and retained 372 functions at 842 branch sites. The static callback
walk identified nine possible native paths back into Rust among 62 roots. These paths still require runtime
verification. The [owner checks](../kernel/interfaces/build.py) inspect each startup dependency separately.
The full Wi-Fi export set is checked independently of the debug link. The [firmware tree](../crates/platform-firmware/src/lib.rs)
now borrows a slice without an unsafe adapter. Startup, NVRAM and EAN use Rust methods. XNU retains its
eight redirected EAN operations. Native NVMe and SD notify the service after startup disk publication.

At `a5fffc73` the default and all-feature LLVM scans each covered 181 Linux ARM64, 181 Darwin x86-64 and
187 Darwin ARM64 units across 55 packages. None of the six scans found a direct Rust call through a C export,
including when grouped by target. The indirect reference to `software_ffi::mock::YES` names four bytes of data.
Each Darwin profile linked 74 Mach-O executables per architecture. Dynamic callbacks remain unverified.

**January 2, 2027 · [Storage and serial](rust-migration.md#storage-providers-and-serial-publication).**
At `7fc1ac74` the 16 archive targets exposed 347 hosted and 468 kernel names. Both synthetic configurations
selected 422 names and retained 420 functions at 994 branch sites. Ten of 64 literal callback roots could
reenter Rust through native services. The later `6384fd56` port removes the native station event callback.

The default and all-feature scans each covered 55 packages and 179 Linux ARM64, 179 Intel Darwin and 184
ARM64 Darwin units. Each Darwin build linked 74 executables. Name matching returned zero pairs on the
first two platforms and 158 on ARM64 Darwin. All 158 paired XNU imports with separately built fixture
doubles. Splitting the scan by fixture eliminated the matches. Disassembly of boot media, EAN and both
startup fixtures showed native callers of the doubles. Four additional indirect matches on Linux pass
the address of `image_uuid` to `dladdr`. The VideoToolbox mock still supplies the four-byte `YES` value.
Live callback verification remains open.

**January 2, 2027 · [Shared startup](rust-migration.md#shared-startup-and-storage).**
At `5b434c1a` the 17 driver archives exposed 362 hosted and 470 freestanding names. Nine owners build
into the freestanding runtime only. Each owner still has its imports checked independently. Both synthetic
links compiled 26 native sources and selected 424 functions at 1,009 branch sites. Eight of 60 literal
callback roots had a possible native path back into Rust. Live callback behavior remains unverified.

At `7e46ede7` each default and all-feature LLVM scan covered 55 packages, with 179 units on Linux ARM64,
179 on Intel Darwin and 184 on ARM64 Darwin. Each Darwin set linked 74 executables. Matching names across
separate executables produced 9, 9 and 163 pairs respectively. All involved XNU imports sharing names with
fixture doubles. Separating each fixture from the other link targets left no matching direct Rust call
to a Rust C export. ARM64 disassembly of both startup fixtures, EAN and boot media also showed only
native callers of the XNU doubles. The indirect scan still pairs the VideoToolbox mock with its `YES` data.
This does not resolve dynamically installed function pointers.

**January 2, 2027 · [Darwin and radio fixtures](rust-migration.md#darwin-storage-startup-and-radio-fixtures).**
At `764e1c99` the hosted and kernel archives shared 460 names with 501 in the kernel after
`pectin_startup_zero_sites` joined the startup interface. Each synthetic configuration built 28
native sources and selected 456 names at 1,020 branch sites. Nine of 67 literal callback roots
still had paths to Rust through native services. Boot media calls the Rust SDHCI inspector directly.
The EAN fixture uses the Rust simulator and shared board cache. Only the native service receives
the C++ keystore reference. The startup slot and Wi-Fi class boundaries remain under review.

**January 2, 2027 · [Board identity and networking](rust-migration.md#board-identity-networking-and-compositor-storage).**
At `90a38f77` both synthetic links compiled 28 native sources and selected 455 names at
1,019 branch sites. The hosted and kernel archives shared 459 names. Seven RP1 operations
brought the kernel total to 500. Nine of 67 literal callback roots could reach Rust again
through a native call, including the IOKit wait and mapping paths.

At `7d20ba5a` both synthetic driver configurations built 29 native sources. The archives shared
462 names with 496 in the kernel. Both links selected 451 functions and two registration wrappers
at 996 branch sites. Nine of 70 literal callback roots could reach the logger. The WPA2 station
uses four kernel operations and no hosted exports. The separate Wi-Fi object passed its 42-import
check with 91 exports. The board cache replaced `pectin_keystore_derive_keys` with one initialization
operation and removed the mailbox frame, serial and revision exports.

At `7d20ba5a` the default and all-features LLVM scans covered 55 packages and 177 Linux ARM64,
177 Intel Darwin and 178 ARM64 Darwin units per configuration. Neither found a direct Rust call
through C linkage. The only indirect match was four-byte `mock::YES` data. Both Darwin targets
linked 74 executables in each configuration. Live callback execution remains unverified.

**January 2, 2027 · [Firmware joins and display publication](rust-migration.md#firmware-joins-and-display-publication).**
At `79e240bf` the 26 archive pairs shared 465 names with 492 in the kernel. Both synthetic links
selected 451 functions plus the two registration wrappers at 995 branch sites. The callback counts
were unchanged. The Metal compiler calls the compositor's Rust damage descriptor directly.

At `c348f3db` the two synthetic driver links built 31 native sources. The 26 archive pairs shared 462
names with 489 in the kernel, including 23 additional Wi-Fi operations. The links selected 448
functions and two registration wrappers at 992 branch sites. Seven of 63 literal callback roots could
reach the logger. The full Wi-Fi object exported 87 names and passed its 42-import check. Two WCL
plan operations replaced four exports and removed the native join worker's rank and beacon callbacks.
This is a static count. Dynamic invocation, the full registry and signed kernel remain open.

**January 2, 2027 · [SDIO2, DAT1 and monitor access](rust-migration.md#sdio2-display-and-shader-operations).**
At `db5d1616` both driver modes built 32 native sources and selected 449 functions at 1,026 branch sites.
At `23577acf` both built 31 native sources. The 26 archive pairs share 465 names out of 494 in the kernel.
The extra entries are the Darwin logger, two audio operations, process identity and 25 Wi-Fi operations.
Both links select 452 functions, no data and two registration wrappers at 1,017 branch sites. Seven
of 67 literal callback roots can reach the logger. The separate full Wi-Fi object has 92 exports
and 42 imports. These cover ten boot imports, three time and sleep operations, twelve interrupt and
lock operations, fifteen Skywalk imports and two WCL imports.

At `3d660477` neither LLVM configuration found direct Rust calls through C exports in 55 packages.
The fourteen Mesa operand candidates were gone on all three targets. The remaining indirect match
was `mock::YES` data. Live callback registration and invocation remain unverified.

**January 2, 2027 · [WCL and HDMI admission](rust-migration.md#wcl-modeset-admission-and-mesa-source-order).**
At `84cc68d8` both synthetic configurations compiled 34 native sources. Across 26 archive pairs the
477 hosted entries are a subset of the 490 kernel entries. The three new kernel-only names deliver Wi-Fi
station, quality and scan messages. Each synthetic link selects 451 functions and no data with 1,033
branch sites. Eight of 68 literal callback roots reach only the logger. The standalone Wi-Fi object has
85 exports and 27 imports, including `kpi_IO80211Controller_postMessage` and `native_CommandGate_runAction`.
Its ARM64 build passed the reserved-register, FP/SIMD and runtime dependency checks. Dynamic checks remain open.

**January 2, 2027 · [Radio handoff and HDMI modes](rust-migration.md#radio-handoff-hdmi-modes-and-render-jobs).**
At `51663b3b` both synthetic configurations built 34 native sources. The 26 archive pairs share 488 names.
The kernel adds ten entries, including three Wi-Fi boot operations, three Skywalk operations, the Darwin
logger, the process identity hook and two audio interrupt operations. Both links select 452 functions,
no data and two registration wrappers with 1,040 branch sites. Eight of 68 literal callback roots reach
only the logger. The [Wi-Fi object](../crates/driver-wifi/src/boot_ffi.rs) uses the kernel IOKit mapping
directly, removing the two native radio reader callbacks. The standalone check covers 92 exports and
the exact union of ten boot and fifteen Skywalk imports. Dynamic verification remains open.

**January 2, 2027 · [Bluetooth registration and Skywalk](rust-migration.md#bluetooth-registration-skywalk-and-compiler-ownership).**
At `f44f76ea` both synthetic configurations built 34 native sources. The 26 archive pairs share 500
names. The kernel adds the Darwin logger, two audio interrupt operations, `pectin_hv_vmm_present_hook`
and the receive, assemble and finish entries for Skywalk. Synthetic links omit the native Wi-Fi worker.
A separate full Wi-Fi object checks all 15 Skywalk imports. Both modes select 461 functions, no data
and two registration wrappers, with 1,055 branch sites. Eight of 71 literal callback roots reach
only the logger.

At `ab472389` default and all-feature LLVM scans found zero direct calls through C exports across
55 packages. Each configuration covered 177 Linux ARM64, 177 Intel Darwin and 178 ARM64 Darwin units.
The indirect candidate was the four-byte `mock::YES` value. Each of the four Darwin configurations
linked 74 executables without undefined symbols. Dynamic callback checks remain open.

**January 2, 2027 · [UART, HDMI and Mesa passes](rust-migration.md#uart-hdmi-and-mesa-passes).**
At `7b7c7614` the 26 archive pairs share 523 names. The three kernel additions remain the Darwin
logger and the two HDMI audio interrupt entries. Both modes built 36 native sources, selecting 481
project functions, no data and two registration wrappers with 1,081 branch sites. Eight of 68 literal
callback roots can reach the logger alone. Rust UART methods are installed in IOSerialFamily slots.
Boot I/O and logging no longer cross the native controller table. The hosted SDIO fixture no
longer links the Bluetooth kernel imports. Dynamic callback execution remains deferred.

**January 2, 2027 · [RTC, NVRAM and HDMI](rust-migration.md#rtc-nvram-hdmi-and-graphics-storage).**
At `3877f66b` both synthetic builds compiled 36 native sources. The 26 archive pairs share 522 names.
The kernel adds `pectin_darwin_iolog_tramp`, `pectin_audio_acknowledge` and `pectin_audio_set_wrap_callback`.
The two audio entries belong to the DMA interrupt path. Both modes selected 480 project functions, no data
and two registration wrappers, with 1,099 branch sites. Eight of 70 literal callback roots reach the logger
alone. The Rust RTC and NVRAM registration paths share class construction without calling the C exports.
The remaining journal calls reach the [native storage owner](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/kernel/runtime/nvstore_ean.cpp).

The six scans at `d5565395` found zero direct Rust calls through C exports across 55 packages. Each feature
configuration covered 177 Linux ARM64, 177 Intel Darwin and 178 ARM64 Darwin units. The indirect candidate
was the four-byte `mock::YES` flag. Each Darwin configuration linked 74 executables without unresolved
symbols. Dynamic callback checks are still open.

**January 2, 2027 · [Reporters and USB storage](rust-migration.md#gpu-and-cpu-reporting-storage-and-render-tickets).**
At `e6bd98c5` the 26 pairs shared 525 names. The kernel adds the log trampoline and HDMI IRQ entry.
Both synthetic modes built 38 native sources and selected 482 project functions, no data, two registration
wrappers and 1,098 branch sites. Eight of 71 literal callback roots reach only the logger. The cooling
worker now calls the [GPU reporter](../crates/driver-gpu/src/report.rs) directly.

In the optimized scan, `pectin_storage_usb_open` shares a record with six storage operations. The
[caller](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/kernel/runtime/nvstore_ean.cpp) assigns the read, write and sync callbacks after the opener
returns. The [opener](../crates/driver-storage/src/apple_block.rs) populates only the common disk fields.
ARM64 disassembly shows no indirect branch there. As with the recovery record and SD property queries,
sharing storage does not establish a call path.

At `685a80a8` both feature configurations covered 55 packages in 177 Linux ARM64, 177 Intel Darwin and
178 ARM64 Darwin units. All six LLVM scans found zero direct Rust calls through C exports. The sole
indirect reference was the four-byte `mock::YES` flag. All four Darwin configurations linked 74
executables each without unresolved symbols. Dynamic callbacks remain unverified.

**January 2, 2027 · [RP1 fan and render completion](rust-migration.md#fan-worker-hdmi-and-render-completion).**
At `f6a49c39` the 26 pairs shared 528 names. The kernel adds two assembly entries. The 40 native sources
selected 485 project functions, no data exports and two registration wrappers, with 1,108 and 1,109 branch
sites. Eight of 71 callback roots merit review. Seven still reach only the log trampoline.
The [fan worker](../crates/driver-sensors/src/fan_driver.rs) schedules native
[GPU reporting](../drivers/gpu/v3d_service.cpp) on alternate polls. The linker shows paths through that
callback to service lookup, utilization, scanout snapshots, mailbox telemetry and client usage. Its
scheduling was asynchronous. The shared Rust reporter at `df5a033a` superseded this path.

At `a1c1ed4c` the default and all-feature LLVM scans each covered 55 packages, with 177 Linux ARM64,
177 Intel Darwin and 178 ARM64 Darwin units. All six found zero direct Rust calls through C exports.
Each Darwin configuration linked 74 executables with no undefined symbols. The single indirect candidate
was the four-byte `mock::YES` data flag. No callbacks were executed.

**January 2, 2027 · [ACT, Ethernet and SDK checks](rust-migration.md#activity-led-ethernet-and-sdk-checks).**
At `b9aeb5d9` the 26 paired archives shared 527 names. The freestanding logger and HDMI IRQ entry brought
the kernel set to 529. The 41 native driver sources selected 484 project functions, no data exports and
two further registration wrappers. The two links contained 1,101 and 1,102 branch sites. The ACT worker
is an IOKit thread entry. The SD archive now reads the same activity record without a native callback.
The Ethernet capabilities moved behind the media request entry. Seven of 67 literal callback roots still
reach only the assembly logger. The three SDHCI and four storage associations below remain false positives.

At `1eafeb7a` all six default and all-feature LLVM scans found zero direct Rust calls through C exports
across 55 packages and 177 Linux ARM64, 177 Intel Darwin or 178 ARM64 Darwin units per configuration.
The single indirect candidate was still the four-byte `mock::YES` flag. Each Darwin configuration linked
74 executables without undefined symbols. Runtime callbacks remain unverified.

**January 2, 2027 · [GPU services and compiler ownership](rust-migration.md#gpu-services-and-compiler-ownership).**
At `f23cd53f` 26 archive pairs shared 529 project names. The kernel set adds the assembly logger and
`pectin_audio_acknowledge`. Both synthetic links selected 485 functions and one data symbol plus the two
registration wrappers. There were 1,103 and 1,104 branch sites with diagnostics off and on respectively.
The nine XNU imports in the GPU object were present in the preceding native service object in both builds.
The [driver linker](../kernel/interfaces/build.py) requires their exact set. Registering a client now calls
[Rust accounting](../crates/driver-gpu/src/performance.rs) directly. The GPU and IOKit archives share the
ordinary Rust table copy.

Seven of 70 literal callback roots reach the assembly logger, which branches to XNU. The unoptimized
aggregate scan associated SDHCI ejection with three identity readers. The [eject path](../drivers/storage/sdhci/sdhci_bcm2712.cpp)
passes false and returns before those reads. The four optimized recovery associations below were rechecked
in both new images. Each recovery routine still had eight local branches, one return and no calls.

At `47f6b16a` all six default and all-feature LLVM scans across 55 packages found zero direct Rust calls
through C exports. They covered 177 Linux ARM64, 177 Intel Darwin and 178 ARM64 Darwin units per feature set.
The only indirect candidate was the four-byte `mock::YES` flag. All four Darwin configurations linked 74
executables each without undefined symbols. Dynamic callback verification remains open.

**January 2, 2027 · [Block services and compiler captures](rust-migration.md#block-services-and-compiler-captures).**
At `b785e3d1` 26 hosted and kernel archive pairs shared 526 project names. Only the freestanding set
adds the assembly logger. Both synthetic links selected 481 functions and one data symbol with 1,065
branch sites, plus the two registration wrappers outside the prefix count. The seven literal returns
from 58 callback roots all end at the logger, which calls XNU directly.

All four additional optimized storage associations were false positives in both links. The
[caller](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/kernel/runtime/nvstore_ean.cpp) passes two generation numbers from offset 120 of its
state. The aggregate scan also followed unrelated fields of the enclosing object. The
[recovery entry](../crates/kernel-keystore/src/ffi.rs) accepts only metadata, generations and a
floor. Its 264 linked bytes had eight local branches, one return and no calls or indirect branches.
This resolves those candidates for the inspected images. Runtime callback coverage remains open.

At `843bd325` six default and all-feature scans over 55 packages found zero direct Rust calls through
C exports. Each covered 177 Linux ARM64, 177 Intel Darwin or 178 ARM64 Darwin units. The sole indirect
candidate was the four-byte `mock::YES` flag. All four Darwin builds linked 74 executables each with
no undefined symbols. Later changes have focused checks.

**January 2, 2027 · [Driver interfaces and graphics workloads](rust-migration.md#driver-interfaces-and-graphics-workloads).**
At `10c7539f` the 26 archive pairs shared 526 `pectin_*` or `hfe_*` definitions. Only the freestanding
archive adds `pectin_darwin_iolog_tramp`. Both synthetic links selected 481 functions and one data symbol
with 1,070 branch sites. The two `kpi_OSMetaClass_*ModLoad` registration wrappers are outside those
prefix counts. The [driver review](rust-driver-audit.md#registration-and-device-access) records the six imports.

Of 58 callback roots, seven literal return paths reach the [ARM64 log trampoline](../crates/kernel-iokit/src/registration.rs).
It copies variadic words to the Darwin stack and calls XNU IOLog directly. The three NVMe allocation
returns observed at `30146a4f` are gone. The optimized analysis still associates `pectin_keystore_recovery`
with `pectin_nvme_raw`, `pectin_nvme_synchronize`, `pectin_sdhci_issue` and `pectin_storage_raw_range`.
Static reachability does not establish that a particular callback runs. Dynamic verification remains open.

At `30146a4f` the default and all-feature scans each covered 55 packages, 177 Linux ARM64 units,
177 Intel Darwin units and 178 ARM64 Darwin units. All six reported zero direct calls through C exports.
The one indirect candidate was [the four-byte mock flag](../crates/hevc-videotoolbox/src/software_test/framework.rs).
Both Darwin architectures linked 74 executables per feature selection with no undefined symbols.

**January 2, 2027 · [Storage, GPU and graphics comparisons](rust-migration.md#storage-gpu-and-graphics-comparisons).**
At `d8825ee2` the 26 hosted and kernel archive pairs agreed on 511 names. Both synthetic links selected
465 functions and one data symbol with 678 branch sites. No literal reentry appeared from 47 callback roots.
Four optimized storage associations remain for review. Across 55 packages the default and all-feature scans each
covered 177 Linux ARM64 units, 177 Intel Darwin units and 178 ARM64 Darwin units. All six found zero
direct Rust calls through C exports. The sole indirect candidate was the four-byte `mock::YES` data symbol.
Each Darwin architecture and feature selection linked 74 executables without undefined symbols.

Through `4b020a27` the dispatch, pass and render suites dropped 16, 41 and 45 comparison exports respectively.
[Render cases](../crates/graphics-compiler/src/render/parity.rs) use Rust callbacks, including the shader queries.
[Window draws](../crates/graphics-compositor/src/drawing_ffi/window.rs) use direct Rust reference calls.
Some native draws still use the test bridge. At `77bd9176` the GPU driver imports 25 Rust symbols. Its
mapping flush callback enters the native MMU implementation. Dynamic callback review remains open.

**January 2, 2027 · [Display notifications and compositor comparisons](rust-migration.md#display-notifications-and-compositor-comparisons).**
At `4c522761` all 26 hosted and kernel archives agreed on 505 names. Both synthetic links selected 459
functions and one data symbol with 671 branch sites. No literal reentry appeared from 49 callback roots.
The four storage metadata associations remain. Default and all-feature LLVM scans each covered 55 packages,
174 Linux ARM64 units, 174 Intel Darwin units and 175 ARM64 Darwin units. All six found zero direct Rust
calls through C exports. The sole indirect candidate was the four-byte `mock::YES` data symbol.
Each Darwin architecture and feature selection linked 74 executables without undefined symbols.
Dynamic callbacks remain open.

The compositor no longer exports `mfws_init_backend` or uses the `standalone` feature. Native clients still
call tile copy and clear queries, while Rust tests call the internal operations directly. The split client
observes submissions before command reuse. Later ports removed 15 shadow exports and six variant helpers,
including the compiler comparison's texture slot query. The Metal encoder retains its own inline ID helper.

**January 2, 2027 · [Display updates and shared graphics jobs](rust-migration.md#display-updates-and-shared-graphics-jobs).**
At `098e3756` all 26 hosted and kernel archives agreed on 504 names. Both synthetic driver links selected
458 functions and one data symbol with 662 branch sites. No literal reentry appeared from 49 callback roots.
Four optimized storage metadata associations remain. Default and all-feature LLVM scans covered 55 packages
in 166 Linux ARM64, 166 Intel Darwin and 167 ARM64 Darwin units per scan, including the mip, texture and
shared-job workloads. No direct pairs appeared. The only indirect match was `mock::YES`, a data symbol.
All four Darwin sets linked 74 executables each with no undefined symbols. Dynamic callbacks remain open.

The shared-job comparison removed `mfws_submit_others`, `mfws_submit_before` and `pectin_test_copy_shadows`.
Both pass workloads call Rust completion code on the same native storage. Four simulated IOKit functions
are internal Rust calls. The compositor dropped its `compiler-test` feature. Only the standalone client
requires the backend installation export. The texture ports removed the AIR block decoder and eight TMU
comparison exports. The attribute and flush ports subsequently retired their isolated native query entries.

**January 2, 2027 · [Interrupts, scanout and rendering workloads](rust-migration.md#interrupts-scanout-and-rendering-workloads).**
At `c908691f` all 26 hosted and kernel archives agreed on 504 names. Each synthetic link selected 458
functions and one data symbol, with 664 branches and 47 callback roots. Static tracing found no literal
reentry. Four optimized metadata associations still need review. Default and all-feature LLVM scans
covered 55 packages in 161 Linux ARM64, 161 Intel Darwin and 162 ARM64 Darwin units each. No direct pairs
appeared. The sole indirect match was `mock::YES`, a data symbol. All four Darwin sets linked 74
executables each with no undefined symbols. Stored callback behavior remains unverified.

The render comparisons retired the prepared and stage wrappers, pitch helpers, `mf_air_to_nir`,
`mf_compute_run`, six shader wrappers and the split export. At `4f584496` the comparison also retired
`mfrp_set_shared_jobs`, `mfws_call`, `mfws_call_shared` and the step trampoline. Compiler cleanup and
submission now share the renderer's Rust path. This does not cover other callbacks in native job tables.

**January 2, 2027 · [Shared GPIO and compiler workloads](rust-migration.md#shared-gpio-and-compiler-workloads).**
At `f399247a` all 26 hosted and kernel archives agreed on 497 names. Both synthetic links selected 451
functions and one data symbol with 642 branch sites. Static tracing from 46 callback roots found no
literal reentry. Four storage associations remain in [keystore metadata](#driver-callback-tables).
The SD driver gained `pectin_sdhci_power_off`. NVMe replaced four report entries with `pectin_nvme_identify`
and `pectin_nvme_sample`. The shared bank has no C exports.

The configuration workload dropped seven compiler entries and both AIR cache exports. The prepared shader
workload now passes Rust closures to `Nir::stored`. It no longer exports `pectin_prepare_render`,
`pectin_prepare_kernel`, `pectin_prepare_stored` or `pectin_shader_is_entry`. The SIMD comparison also
dropped its script callback interface. Stored function pointers still require separate review.

**January 2, 2027 · [Driver transfers and graphics workloads](rust-migration.md#driver-transfers-and-graphics-workloads).**
At `d9e3ec39` each Linux ARM64 and Intel Darwin LLVM scan covered 149 units. ARM64 Darwin covered 150.
All six scans covered 55 packages and found zero direct Rust calls through C exports. The indirect candidate
`mock::YES` remains four bytes of data. A last-component match on `run` paired private test entry points
with different Rust functions in the unroll and render modules. Each Darwin configuration linked 74 executables
with no unresolved symbols. Stored callback verification remains open.

The tint loop now calls Objective-C once per requested conversion. Its shared 40-byte record and the
`pectin_tint_begin` and `pectin_tint_next` entries are gone. Later ports removed `mf_air_to_nir_linked`,
`mf_air_reflect`, `mf_air_reflection_free` and `pectin_metal_fixed_vertices`. At `9a339f87` both synthetic
drivers selected 452 functions and one data symbol. There were 645 branch sites, 47 callback roots and
no literal reentry paths. Wi-Fi registry metadata still associates four storage callbacks.

**January 2, 2027 · [Original C source removal](rust-migration.md#original-c-source-removal).**
At `181c0545` all 26 hosted and freestanding archives agreed on 498 names. Each synthetic link used 452
functions and one data symbol with 646 branch sites. Static tracing found no literal Rust reentry from
47 callback roots. Wi-Fi metadata still associates four storage callbacks with the registry. GPIO retains
two synchronous native MMIO accessors. Dynamic callback tracing remains open.

At `19b4ae67` all six LLVM scans covered 55 packages, 143 units on Linux ARM64 and Intel Darwin and 144 on
ARM64 Darwin. No direct Rust calls through C exports were found. The named indirect candidate `mock::YES`
was four bytes of data. Each Darwin configuration linked 74 executables with no undefined symbols. Later
changes dropped `pectin_in_flight_limit` and `pectin_grid` from test builds and replaced the two individual
board settings queries with `pectin_rp1_board_settings`. At `f0c38987` AIR dropped 16 comparison wrappers.

**January 2, 2027 · [HDMI and shader comparisons](rust-migration.md#hdmi-and-shader-comparisons).**
At `3df2a8e0` the default and all-feature LLVM scans covered 55 packages. Adding AIR math, color and texture
access brought the number of units to 141 on Linux ARM64 and Intel Darwin, 142 on ARM64 Darwin.
All six scans found zero direct Rust calls through C exports. The only named indirect candidate remained
`mock::YES`, four bytes of data. Stored callbacks still require tracing. Each Darwin configuration linked
74 executables with no undefined symbols.

The display comparison dropped `pectin_scanout_tone` and the compute comparison dropped `mf_compute_run`.
AIR math retired the three loop helpers and `mf_air_round_half`. The color workload dropped 16 comparison
exports including `mfws_cprog_ok`. At `948b6424` the draw fixture also dropped `mf_job_draw_new_bos` and
`pectin_v3d_texture_state`. Mesa packers, serialization and private descriptor access remain native.

**January 2, 2027 · [Device and reflection workloads](rust-migration.md#device-and-reflection-workloads).**
At `11621787`, six LLVM scans covered 55 packages with default and all features, including the V3D device,
Metal device and combined AIR fixtures. Each configuration covered 138 units on Linux ARM64 and Intel Darwin,
139 on ARM64 Darwin. No direct Rust calls used C exports. Each indirect scan identified the same four-byte
`mock::YES` data item in `software_ffi::give`. Stored callbacks remain open. Each Darwin configuration linked
74 executables with no undefined symbols. The separate Pi probes were compiled to IR only.

The same checkpoint linked the renderer for ARM64 and Intel Darwin in both diagnostics modes.
The archive and loose-object links agreed on their external names. Dynamic lookup still supplied platform,
LLVM and Mesa dependencies. Native clients referenced 299 of 321 Rust exports with diagnostics off and
301 with diagnostics on. The ten native graphics units had five direct candidate paths via the replay
and tint threads. Including function addresses in tables identified 31 paths in each mode, ten to compiler
workers, two through replay and 19 through tint. Inspect actual registrations before retiring any of them.

The [HEVC provider](../crates/hevc-videotoolbox/src/provider_test.rs) checks addresses before using typed
calls. The [AIR fixture](../crates/graphics-air/src/reflect/reference/inspection.rs) retains one native entry
for assembled shaders. The [Metal diagnostic interface](../crates/graphics-metal/native/diagnostics.h) adds
seven direct calls from Objective-C. Drawing dropped 11 comparison exports and the standalone V3D backend
dropped `mf_perf_set_tracing` and `mf_perf_trace_take`. All 26 hosted V3D definitions were preserved.

Subsequent focused builds removed `pectin_record_fetch` at `b19981a9`. NIR and texture comparisons retain
`pectin_base_copy` and `pectin_raster_reads`. At `4ccae234` the [failure workload](../crates/graphics-compositor/src/drawing_ffi/failure_test.rs)
calls Rust directly. At `820cc334` the fragment key workload dropped `pectin_test_fragment_key`.
At `3d3f516f` the prepared and compiler archives dropped `mf_pipeline_compile_fs_targets` and
`mf_shader_cache_write_behind` respectively. Their production interfaces stayed unchanged.

**January 2, 2027 · [CPU probes and graphics comparisons](rust-migration.md#cpu-probes-and-graphics-comparisons).**
At `7fe014b1` all six LLVM scans covered 55 packages. Both default and all-feature scans checked 135 units on
Linux ARM64 and Intel Darwin and 136 on ARM64 Darwin. The extra units include the BC recorder, provider,
software framework, Rosetta probe, compositor and platform-specific workloads. Zero direct calls used a
Rust C export. Each indirect scan found one named argument from `software_ffi::give`. Its target
[`mock::YES`](../crates/hevc-videotoolbox/src/software_test/framework.rs) is four bytes of global data for a
simulated CoreFoundation Boolean. No named function was passed there. Dynamic registration and calls through
stored tables still need runtime tracing. Each Darwin configuration linked 74 executables without undefined
symbols, with the IOKit probes compiled separately to IR.

[Software decoder tests](../crates/hevc-videotoolbox/src/software_ffi.rs) preserve nine function and three
global lookups. The mock checks the resulting addresses and uses Rust signatures for calls, completions and
block disposal. Production retains the framework ABI. Rosetta dispatches from the Rust signal handler to the
emulator without an exported callback. The BC reference is a comparison-only entry for the C Mesa harness.
The [scanout port](../crates/graphics-compositor/src/scanout/tests.rs) at `8d8e538c` brought the compositor
comparison archive to 93 exports, down from 131 at `df9f083f`. The two remaining standalone C comparisons
are geometry and drawing. Both synthetic driver links at `7fe014b1` used 453 of the 499 shared names.

**January 2, 2027 · [Stage 1 and native workloads](rust-migration.md#stage-1-and-native-workloads).**
At `6c7d2658` both feature selections covered 55 packages and 133 LLVM units each on Linux ARM64 and Darwin
Intel, 134 on Darwin ARM64. All six scans found zero direct Rust calls through Rust C exports and zero named
Rust candidates at the inspected indirect calls. The probe, provider and compositor are included. The Darwin
builds linked 74 executables per architecture and feature selection without undefined symbols. SDK-dependent
Pi probes were checked separately as IR. Function tables, framework registration and dynamic lookup still
need runtime tracing.

The hosted and freestanding driver archives each define the same 499 names after `pectin_camera_layout` left.
Both synthetic links select 452 functions and one datum. Stage 1 calls two Rust entry points from assembly.
The header and USB users share Rust discovery without a new C export. The hosted Rosetta probe calls EL1
directly. The emulation fixture at `f49c352f` supplies Rust functions directly for its simulated memory faults.
Ten compositor clients moved by `df9f083f`, reducing the comparison archive from 169 to 131 exports.

**January 2, 2027 · [Mailbox and graphics workloads](rust-migration.md#mailbox-and-graphics-workloads).**
At `d3a24cc5` the default and all-feature LLVM scans covered all 55 packages. Each Linux ARM64 and Darwin Intel
pass covered 129 units and each Darwin ARM64 pass covered 130. The extra units include the standalone AIR
checker, the Pi diagnostics and the ARM64-only Mac instruction comparison. No direct calls through a Rust
C export or named Rust functions passed to the checked indirect calls were found. The Darwin scan compiled the
Pi probes to IR separately because the SDK lacks user-space IOKit. The 74 other executables per architecture
and feature setting linked with no undefined Mach-O symbols.

The [simulated FIFO](../crates/platform-mailbox-channel/src/channel/simulation.rs) illustrates the limit of
these scans. A function pointer stored in a table can reach Rust without a direct call site. At `32f79cd8`
the power and mailbox workloads moved to static Rust dispatch. The C table remains a native driver interface.
Dynamic registration and dispatch still need runtime verification.

**January 2, 2027 · [Driver and decoder workloads](rust-migration.md#driver-and-decoder-workloads).**
At `64ee9148` the new power workloads called `pectin_dvfs_format` and `pectin_pmic_sample` via their C ABI.
At `d70ea55f` the [residency check](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/crates/driver-power/src/dvfs_ffi.rs) calls the table formatter
and the [rail check](../crates/driver-power/src/pmic_ffi.rs) shares a private Rust operation with the
native entry. The six Linux ARM64, Darwin ARM64 and Darwin Intel scans then covered 127 units in 55 packages
each, finding no direct calls through C exports or named functions passed to the checked indirect calls.
Dynamic registration and live callback dispatch remain open.

The [software](../crates/hevc-videotoolbox/src/software_test.rs) and [kernel](../crates/hevc-videotoolbox/src/kernel_test.rs)
workloads removed 20 comparison exports. SAND no longer needs the standalone `sand_convert` archive.
The decoder’s ten comparison exports left with its archive at `e74cdd40`. The production provider still
uses framework callbacks. The compositor dropped the three stream comparison exports and the damage
workload’s `pectin_damage_region`. The native lock adapter remains.

**January 2, 2027 · Linux ARM64 through `93653ac9`.** Each of the six default and all-feature
[LLVM scans](#checking-direct-calls-in-llvm-ir) covered 125 units from 55 packages. Linux ARM64, Darwin
ARM64 and Darwin Intel yielded no direct Rust calls through C exports and no named Rust function passed
to an indirect call in the checked patterns. Runtime registration and dispatch still need verification.

The HEVC [command workload](../crates/hevc-bitstream/src/commands.rs) calls the emitter, register planner
and FIFO validator without the `hfe_sizes`, `hfe_registers` or `hfe_check_fifo` exports. The
[engine workload](../crates/hevc-videotoolbox/src/engine/tests.rs) uses Rust calls for its scripted callbacks
and IOKit replies. The remaining provider comparison supplies its own engine symbols. The
[production imports](../crates/hevc-videotoolbox/src/platform.rs) remain native.

### Driver and firmware interfaces

At `b7ba5dcb` both sets of 26 archives supply **500 names**. The two synthetic links each select 452 functions
and one data symbol with 646 direct branches. The former `pectin_mailbox_single` entry is replaced by
[`pectin_mailbox_property` and `pectin_mailbox_edid`](../crates/platform-mailbox/src/ffi.rs). They accept
different outputs and both have native callers. The normal link had 47 callback roots and no detected return
to a Rust export. The optimized native scan still reports the four metadata associations below.

At `520eb57e` all 26 hosted and 26 freestanding archives agree on 499 names. Both synthetic links select
452 names, including one data symbol, and contain 644 direct branches. Static inspection of the normal
link found no route from the 47 detected callbacks back to a Rust export. Live dispatch is unverified.
Moving [HDMI formats](../crates/driver-audio/src/format/tests.rs) removed `pectin_audio_fitting_rates`,
`pectin_audio_packets_per_second` and `pectin_audio_fits_link`. The USB callbacks now pass scalar PCI
fields to Rust, which owns the configuration storage. The public Apple hook signatures are unchanged.

At `7dae6379` the 26 hosted archives and 26 freestanding archives each supply **502 names**.
The volume workload calls [Rust](../crates/driver-audio/src/volume/tests.rs) directly. Only the native
slider needs `pectin_audio_gain`. Clipping uses the ramp and sample conversion internally, so
`pectin_audio_approach` and `pectin_audio_to_pcm` are gone.
Each synthetic link selects **452** of them, with 642 direct branches to 451 functions and one data
symbol. Both diagnostic settings agree. The synthetic driver excludes native Wi-Fi. The earlier
separate Wi-Fi object checks still apply to the unchanged worker.

| Owner | Change since `0eccb923` |
| --- | --- |
| [HDMI](../crates/driver-display/src/link_ffi.rs) | `pectin_display_phy` takes a plan for startup or no plan for shutdown. The four [native callbacks](https://github.com/nikhil-pandey/pectin/blob/4f471a1f5e98ead59c5d0035261435e8eb3f17f2/drivers/display/hdmi_kms_bcm2712.cpp) write, read, delay and sleep under the HDMI lock. |
| [Power](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/crates/driver-power/src/dvfs_ffi.rs) | `pectin_dvfs_{start,arm_reply,check_v3d}` replace `pectin_dvfs_{params,build,accepted,exact}`. Host comparisons use the production operations. |
| [Mailbox](../crates/platform-mailbox/src/ffi.rs) | Display settings, MAC and serial operations replace `pectin_mailbox_frame`. The generic command export introduced at `57773330` was removed at `c13c7478`. |
| [Board](../crates/platform-bcm2712/src/ffi.rs) | `pectin_board_{register,version,config,product}` replace `pectin_board_{read_mr,version_line,decode_soc_name,format_product_name}`. Board and PMIC call [Mailbox::command](../crates/platform-mailbox-channel/src/channel.rs) through Rust dependencies. |
| [Storage](../crates/driver-sdhci/src/ffi/card.rs) and [audio](../crates/driver-audio/src/ffi.rs) | Added `pectin_sdhci_hotplug` and `pectin_audio_{progress,watchdog_ms}`. The [NVMe wait](../crates/driver-nvme/src/queue.rs) is shared inside Rust. |
| [Wi-Fi](../crates/driver-wifi/native/worker.hpp) | Five native worker operations cover join selection, failed attempts, wake intervals, scan matching and channels. These account for the difference between the archive and synthetic link deltas. |

The address scan of the standard link found no route back to a Rust export from its 47 detected
callbacks. Across 47 native units in each mode,
the unoptimized scan found no candidate pair. The optimized scan retained the four
[keystore metadata associations](#driver-callback-tables). Full Wi-Fi linkage is still pending.

### Renderer interfaces

At `d3a24cc5` the renderer archives supply 314 project names, with 294 selected in all four inspection
links. Each restricted link exports the device class alone. Both architectures resolve 191
`pectin_metal_*` imports. The [native rasterizer](../graphics/metal/device.m) calls Rust for source-over
classification and three fragment operations. The [compositor workloads](../crates/graphics-compositor/src/unit.rs)
at `3af8a84c` remove 18 comparison-only entries across picture, rings, schedule and submission.

At `7dae6379` the two production archives supply **309 project names**. Renderer objects use **289**
on ARM64 and Intel, with diagnostics off and on. The same 20 [workload and DRM names](#earlier-checks-through-45229764)
remain outside these links. All 193 Metal device names have native callers. The device now calls
`pectin_encode`, `pectin_{publish,find,retire}_texture` and `pectin_metal_copy_rows`. The old
`pectin_metal_texture_id` call is internal to the Rust table. Neither Rust
archive imports a project symbol from the other. Each restricted inspection link exports only
`_OBJC_CLASS_$_PectinV3DDevice`.

| Operation | Native boundary | Direct Rust calls |
| --- | --- | --- |
| [Pixel access](../crates/graphics-metal/native/pixels.h) and [bitmaps](../crates/graphics-metal/native/bitmap.h) | Single rows and borrowed mappings | Texture choice and desktop composition share bounds, coverage, decoding and filtering. The sampling call no longer takes a C-computed texel width. |
| [Compact triangles](../crates/graphics-metal/native/raster.h) | Color and depth capacities, input ranges and clear components | Per-triangle projection, lighting, interpolation and writes stay inside the device. |
| [Draws](../crates/graphics-metal/native/fixed_draw.h), [geometry](../crates/graphics-metal/native/fixed_geometry.h), [compute](../crates/graphics-metal/native/fixed_compute.h) and [textures](../crates/graphics-metal/native/fixed_texture.h) | Mesa packing, resident tables, buffer mappings and IOKit | Geometry and sampling share the stream allocator. Draws and compute share the uniform writer. |
| [Desktop](https://github.com/nikhil-pandey/pectin/blob/7b1258d1c8cbdf720d1805259dc0bf467732acce/crates/graphics-metal/native/desktop_pass.h) and [fixed passes](../crates/graphics-metal/native/fixed_pass.h) | Live pass state, command streams and batch submission | Desktop checks target identity in Rust. Metal and V3D both call [Grid::new](../crates/graphics-layout/src/lib.rs) directly. |

The [device comparison archive](../crates/graphics-metal/BUILD.bazel) supplies three additional names,
`pectin_metal_fixed_vertices`, `pectin_metal_fixed_uniforms` and `pectin_same_storage`. The other 15
single-operation entries no longer have fixture clients. The compiler and compositor comparisons
dropped `mfcs_pipeline_most_threads`, `mfcs_pipeline_imageblock_pixel_bytes`, `mfrp_format_resolves`
and `mf_thread_start` after the old renderer callers were removed.
`pectin_grid` moved out of production and remains in the V3D comparison backend. The 30 possible
callback paths and two unresolved selector names (`endEncoding` and `rvCommit`) still need live review.

At `4f36c752` the two production graphics archives supplied 262 project names. Native objects used
242, including 145 `pectin_metal_*` names after four [display](../crates/graphics-metal/native/display.h)
and seven [IOSurface](../crates/graphics-metal/native/texture.h) operations moved to Rust.

At `070139b0` the archives supplied 273 names, with 253 used by the renderer and 156 under `pectin_metal_*`.
The eleven new calls cover [sampling and ranking](../crates/graphics-metal/native/texture_choice.h),
[colors, quads and placement](../crates/graphics-metal/native/layer.h) and
[desktop selection and uniforms](../crates/graphics-metal/native/desktop.h). The screen, fill and
noise predicates have direct Rust callers within the device. Only native callers use the C exports.
The set of 30 callback paths is unchanged across the desktop port. No project import
from one Rust archive resolved to another. The four restricted inspection links each exported only
`_OBJC_CLASS_$_PectinV3DDevice`.

Both diagnostic modes now have 30 possible callback paths across ten native units. The two additions
start at [`pectin_tint_start`](../crates/graphics-compositor/src/stream_ffi/startup.rs), which passes the
native [`rv_tint_main`](../graphics/metal/device.m) entry to `pthread_create`. Its draw path reaches
`rv_direct_target`. Back-buffer selection calls `pectin_metal_display_back` and display refresh calls
`pectin_metal_display_refresh`. Both are native callers of Rust operations. The earlier 28 paths remain
in the graph. The compiler adapter has 665 definitions, 33 references and no direct callback return pairs.

### Earlier checks through `45229764`

**December 30, 2026 · Linux ARM64 through `45229764`.** The [driver inventory](#earlier-checks-through-f5e6d7f3)
remains at 494 names in both archive sets and 447 selected by both synthetic links.

The two Darwin graphics archives now supply 251 project names. Native renderer objects import 231 in
all four configurations. Seven workloads still import 19 others and Mesa consumes the DRM operation.
No project import in one Rust archive depended on a second Rust archive. Only the Metal device class was
public in each restricted renderer inspection link.

| Owner | Interface change |
| --- | --- |
| [V3D](../crates/graphics-v3d/src/abi.rs) | The native objects dropped `pectin_v3d_{info_size,has_draw_index,cle_readahead,qpus,compute_info,draw_program,spill,local_size,xr_scale}`. The Rust clear operation uses a Rust function pointer. Mesa still supplies the inline RGB9E5 packer. |
| [Compiler](../crates/graphics-compiler/src/compiler_ffi/metadata.rs) | Six production `mfcs_pipeline_*` operations now read AIR metadata directly. The old `pectin_cs_{properties,pipeline_layout,tile_plan}` entries are absent. The mutable sampling override and Mesa static shared size remain native. |
| [Compiler comparisons](https://github.com/nikhil-pandey/pectin/blob/62521ff77bd96b33aedcd7d79df3092923829600/tests/graphics/test_mfcs.c) | `mfcs_pipeline_{max_threads,most_threads,tg_buffer_mask,tg_buffer_size,imageblock_pixel_bytes,tile_rt_mask}` are confined to comparisons. Compiled reference device and compute objects together import all six. |
| [Metal](../crates/graphics-metal/src/recording_ffi/resources/mirrors.rs) | The device imports 134 `pectin_metal_*` names. Batch registration replaces the single mirror operation. Rust handles upload, writeback and fragment configuration. Native code owns mapping locks, waits and releases. |

Six default and all-feature scans covered 127 units and 56 packages each on Linux ARM64, Darwin ARM64
and Darwin Intel. None found a direct Rust call through a C export or a named Rust function supplied to an
indirect call in the checked patterns. Each Darwin architecture and feature selection also linked 74
Mach-O executables with `NOUNDEFS`. The separate renderer inspection links permit external dynamic lookup.

The [native scan](#tracing-indirect-calls-in-local-builds) counted 664 compiler definitions, 33 references
and zero direct callback return pairs in that adapter. Both modes still have 28 possible paths across
ten units. At `fb070438` a closer review of the 296 native call sites per mode found that four table
references cannot enqueue a job. Cancellation, pipeline release, the unsampled query and the pipeline
worker itself do not reach the enqueue operation. The other paths reach three pipeline, three vertex,
two replay and sixteen tint worker entries through pthread creation. The same path counts remain at `45229764`.

The [built-in V3D tables](../crates/graphics-v3d/src/abi.rs) identify their implementations by table
address and use ordinary Rust function pointers. The copied table in the compute workload is a native
override. System initialization and Mesa callbacks still cross the native interface. Runtime registration,
Objective-C message dispatch and third-party calls can reach paths that static review cannot resolve.

### Earlier checks through `f5e6d7f3`

**December 30, 2026 · Linux ARM64 through `f5e6d7f3`.** The 26 driver archives agree on 494 exported
names for hosted and freestanding builds. Both synthetic links select 446 functions and one datum at 636
direct branch sites. The [camera driver](../crates/driver-camera/README.md) uses `pectin_camera_stream_on`
and `pectin_camera_control` in place of the stream, exposure and gain entries. Configuration now returns
the mode and layout. The layout-only entry remains available to the comparison. CSI and UVC select 16
of the 17 camera exports. Rebuild the native sensor and receiver callers with Rust.

Forty-six linked callback addresses per driver image yielded no return to a Rust export. Across 47
native translation units the unoptimized scan found no candidates. The optimized scan still associates
four storage operations with [keystore metadata](#driver-callback-tables). Complete Wi-Fi coverage
requires the full driver link.

The [production renderer](rust-migration.md#camera-controls-and-renderer-builds) includes 244 project
names across the two graphics archives. Both architectures and both diagnostic modes import 224 from
native renderer objects. The remaining 20 have identifiable consumers.

- Seven [native workloads](../tests/graphics.sh) import 19 of them. The `bits`, `grid`, `targets`,
  `address_space`, `read`, `opencl` and `air2nir_fc` inspection links resolved every project name
  on both architectures. They exercise AIR translation and V3D offline, surface, pipeline and job calls.
- The [Mesa compatibility header](../third_party/mesa/compat/include/xf86drm.h) calls `pectin_drm_ioctl`.
  Device setup also supplies that function to Mesa by address.

The hosted [V3D archive](../crates/graphics-v3d/README.md#native-consumers) dropped
`mf_bo_destroy`, `mf_compute_run`, `mf_iokit_open`, `mf_iokit_close`, `mf_job_begin_depth_only`,
`mf_job_set_zs` and `mf_pipeline_compile_3d`. The [compositor](../crates/graphics-compositor/README.md)
formerly kept `mfws_init_backend` for standalone and compiler fixtures. The compiler previously exposed
`pectin_pack_constants` and `pectin_pipeline_ensure` to comparisons. Rust tests now call both operations and
the depth and stencil pitch queries directly.

The Metal device imports 131 `pectin_metal_*` names in each configuration. The raw range query moved
to comparisons. The argument resource operation replaces the sampler query. The other new entries handle
compute bytes, draw defaults, render area and direct draws. Reflection uses nine callbacks, down from
eleven. The four restricted bundle inspection links each export only `_OBJC_CLASS_$_PectinV3DDevice`.
No Rust archive relied on a project symbol supplied by another Rust archive.

Fresh default and all-feature LLVM scans on Linux ARM64 and both Darwin architectures covered 127 units
in 56 packages apiece. They found no direct Rust calls through C exports and no named Rust function passed
to an indirect call in the checked patterns. The six ARM64 and one Intel private name matches still come
from the VideoToolbox fixture. Mesa now receives the [debug printer](../crates/graphics-v3d/src/shader/mesa/report.rs)
directly through `v3d_compile`. It uses the calling convention Mesa requires.

The unoptimized native scan counted 108 AIR entry, 676 compiler and 170 compositor definitions.
Tracing across ten native units per mode found 28 possible return paths. Ten involve compiler worker
startup, two start replay and sixteen start tint. The [selector scan](#objective-c-message-dispatch)
found 23 project overrides among 62 names. Outside worker startup, `arrayLength` and `type` refer to
framework reflection objects. Dynamic message dispatch, runtime callback registration and the full
kernel link remain outside this static evidence.

### Earlier checks through `12d33d03`

**December 30, 2026 · Linux ARM64 through `12d33d03`.** The 26 hosted and freestanding driver archives
agree on 495 names. Diagnostics off and on each select 448 functions and one datum, with 651 direct branch
sites. The 46 linked callback addresses in each image yielded no path back to a Rust export. In 47 native
units the unoptimized scan found no candidates. The optimized scan still sees four storage operations
in [shared keystore metadata](#driver-callback-tables). The recovery operation borrows the record as data.
The full Wi-Fi link remains outside the synthetic build.

| Link change | New native calls into Rust | No longer selected by either synthetic link |
| --- | --- | --- |
| USB | `pectin_usb_dma_{transfer,pages,capacity}` | — |
| HEVC | `pectin_hevc_{request,enqueue,begin,finish,completion}` | — |
| Header | `pectin_gpio_inventory` | `pectin_spi_divisor` |
| HDMI | `pectin_audio_{offered_rates,plan,dma_route,next_format,clip_frame}` | `pectin_audio_{word_length,stream_words,approach,to_pcm,fits_link,packets_per_second,fitting_rates}` |
| GPU | `pectin_gpu_{register_client,remove_client,account_time,collect_usage,queue_reply}` | — |
| Scanout | `pectin_scanout_{request,framebuffer_reply,acquired,direct,direct_reply,tint_reply}` | — |

The [HEVC service](../drivers/video/hevc_service.cpp) reads a 20-byte picture record from
`pectin_hevc_accept`. Under its lock it lends a 584-byte progress record to the
[session operations](../crates/driver-hevc/src/session.rs). The service drops each borrow before
waiting, publishing work or accessing DMA. [USB DMA plans](../crates/driver-usb/src/dma.rs) accept
values only. The native caller owns the descriptor and page translation.

Both archive sets dropped the divisor and the two audio word helpers. Native comparison consumers still
use the five other audio operations and the tone query. The existing I²C and SPI calls now return the
transfer status, actual clock and byte count together. Rebuild the native callers alongside the archives.

The [Rust GPU diagnostic](../crates/graphics-v3d/src/diagnostic/device.rs) now calls device, IOKit, offline,
buffer and validation routines through Rust. The [command decoder](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/graphics/command_decoder.c)
borrows the ASTC block table. The Rust launcher's two ARM64 inspection links no longer select
`mf_{device_init,device_finish,offline_init,iokit_open,iokit_close,bo_create,bo_destroy,format_block,validate_submit}`.
The retained C launcher selects all nine. The signal handler and probe stay in the same C frame.

The Metal device and compiler both use the [shared depth and stencil transforms](../crates/graphics-layout/src/binding.rs).
Production dropped the two `mfcs_bind_*_plane` imports. The comparison archive keeps them. Texture binding
now performs its attachment mip lookup in Rust after native mapping. The private texture view grew from
136 to 152 bytes. Both architectures check the optional 72-byte attachment record. Resource registration
now takes the optional mirror set and WindowServer flag. Recompile both sides of this private interface.

The [Metal blit interface](../crates/graphics-metal/native/blit.h) now plans host transfers, rows, TFU
jobs and copy and fill batches in Rust. The device no longer imports `pectin_metal_{blit_span,buffer_plan}`.
The separately callable block conversion and row plan remain in the comparison archive.
[Render format selection](../crates/graphics-layout/src/image.rs) is shared directly by the compiler
and device. The [comparison archive](https://github.com/nikhil-pandey/pectin/blob/583797198e49aa8956b33f2308d93560c0e7cd47/crates/graphics-compiler/src/pass_ffi/comparison.rs) formerly owned
`mfrp_format_resolves`, `mfrp_zs_pitch` and `mfrp_s8_pitch`. The combined vertex transform and glass
calls dropped `pectin_metal_vertex_mvp` and `pectin_metal_glass_complement`.

[Compute creation](../crates/graphics-compiler/src/compiler_ffi/creation.rs) and the
[variant cache](../crates/graphics-compiler/src/compiler_ffi/cache.rs) now call the Rust compiler
directly. Rust manages [pipeline references](../crates/graphics-compiler/src/render_ffi/lifetime.rs)
and [translation results](../crates/graphics-compiler/src/render_ffi/translation.rs). Native callbacks
still supply private Mesa fields, allocations, locks, worker wakeups and diagnostic output.
The fixed shader tool dropped `pectin_fixed_{uniform,release,finish}`.
Its [adapter](../crates/graphics-metal/native/fixed.c) retains the host entry point,
`pectin_fixed_compile` and `pectin_fixed_layout`.

The locked `mfrp_can_join` path reads both stage flags after publication and calls
[`pectin_render_can_join`](../crates/graphics-compiler/src/render_ffi.rs) once. The previous nested
write query is gone. The production adapter no longer selects `rp_translate_step` or
`rp_draw_trace_texture`. Native compute binding writes the accepted sampler and surface. Render
binding copies the completed prefix. [Rust](../crates/graphics-compiler/src/pass_ffi/draw.rs) reports
the failing buffer or texture without passing a null binding to a native diagnostic callback.

The [shader cache](../crates/graphics-v3d/src/shader/sys.rs) takes a 24-byte record of borrowed lock,
condition and queue handles from `pectin_shader_sync_create`. Darwin dropped
`pectin_shader_{lock,unlock,wait,notify,async,drain}`. Only the Linux fixtures need the two dispatch
macros. The [file policy](../crates/graphics-v3d/src/shader/files.rs) and load command walk replace
`pectin_shader_{directory,open,write,user_cache,uuid}`. Rebuild the adapter with Rust. It now supplies
the mapped commands, SDK flags, directory creation and file status. The directory iterator also writes
the no-follow mode. Only the CLI links dropped `access`, as they omit cache directory creation.

On Darwin the [stream](../crates/graphics-compositor/src/stream_ffi.rs) calls the system directly for
timing, priority, locks, condition waits and semaphore operations. Fifteen native wrappers left production.
The [adapter](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/crates/graphics-compositor/native/stream_abi.c) exports `pectin_stream_locks`, a 32-byte
record of four borrowed addresses. Linux retains projections for its inline functions and macros.

Default and all-feature LLVM scans on Linux ARM64 and both Darwin architectures each covered 125 units
in 56 packages. None found a direct Rust call through a C export or a named Rust callback passed to an
indirect call. The [VideoToolbox fixture](../crates/hevc-videotoolbox/src/provider_test.rs) accounts for
six private function name matches per ARM64 scan and one per Intel scan. The provider is ARM64 only.
Both Darwin targets pass named functions to `dispatch_once_f`, `dispatch_async_f` and `dispatch_sync_f`.
Only ARM64 also registers the image callback with dyld. The two
[AIR pointer routines](../crates/graphics-air/src/air2nir/pointer.rs) passed as function values
use the Rust calling convention.

The [engine](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/hevc/engine_parity.c) and [software](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/hevc/software_parity.c) fixtures
deliberately reenter the implementation from native callbacks. Keep those comparisons independent.

On ARM64 the AIR, compiler and compositor adapters contained 108, 699 and 170 native definitions
respectively in unoptimized LLVM output. Following directly visible calls and table addresses supplied
to Rust yielded no return pairs. The ARM64 and Intel Darwin Rust archives had no unresolved project
import supplied by another Rust archive. The four renderer inspection links resolved all project
names. The Metal device imported 128 `pectin_metal_*` names in each configuration. External library
symbols still use dynamic lookup in these links. These checks cannot resolve every callback at runtime.

Across the four links, native renderer objects import 223 of 252 project names defined in the two
graphics archives. The 29 others also appear in offline workloads, diagnostics or retained sources.
These include the [AIR translator](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/graphics/test_opencl.c), [offline device](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/graphics/test_grid.c),
[GPU launcher](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tools/graphics/gpu_test/gpu_test.c) and [compositor](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/graphics/test_mfws.c).
[Mesa](../crates/graphics-v3d/src/device_ffi.rs) also receives the DRM callback by address.
Keep archive membership separate from the bundle's only public definition, the Metal device class.

In both diagnostics modes the [Metal device](../graphics/metal/device.m) produced five candidate paths.
Two lead from `pectin_stream_start_replay` through `rv_ahead_worker` to replay initialization and iteration.
Three lead from `pectin_tint_start` through `rv_tint_main` to device lookup and tint iteration.
[Startup](../crates/graphics-compositor/src/stream_ffi/startup.rs) passes native thread entries to
`pthread_create`. Those entries own Objective-C messaging and autorelease pools on separate threads.
The static edges describe OS thread launches. Verify dynamic receiver dispatch, failure and teardown separately.

Following function addresses through globals and across all ten native graphics units identified
30 candidate pairs in each mode. Twelve pass through the
[compiler worker launcher](../crates/graphics-compiler/native/compiler_abi.c). Two use the replay entry
and 16 use the tint entry. All pass through thread startup. A table can
include a worker that a particular operation never starts. The count covers reachable names only.

Each standard profile used 94 Rust archive inputs across 88 native comparison links. The nightly
build used 91 across 85. All had a matching import from another input to the link.

### Earlier checks through `bea2754e`

**December 30, 2026 · Linux ARM64 through `bea2754e`.** The [CPU links](rust-migration.md#cpu-translation-and-el1-without-c-adapters)
dropped 11 native wrappers from production and eight hosted Rust exports from the comparison builds.
All original C and C++ implementations remain in place.

| Removed from the link | Names | Current caller |
| --- | --- | --- |
| Host streams | `a76_read`, `a76_write`, `a76_input_error`, `a76_flush` | [Rust](../crates/tools-cpu-translate/src/ffi.rs) calls libc on Linux and macOS. |
| EL1 instruction handling | `el1_unused_flagm`, `el1_vector_op`, `el1_sha512_result`, `el1_lane_result` | [EL1](../crates/kernel-el1/src/shim.rs) uses the Rust scanner and vector operations. |
| EL1 interrupt handling | `el1_gic_shared`, `el1_gic_local`, `el1_redeliver` | [Hardware access](../crates/kernel-el1/src/hardware.rs) uses the Rust GIC operations. |
| Hosted EL1 | `pectin_a76_instruction`, `pectin_claim_locally`, `pectin_owner_of`, `pectin_extend_load`, `pectin_scalar_access` | [EL1 unit suite](../crates/kernel-el1/BUILD.bazel) |
| Hosted EL2 | `pectin_power_request`, `pectin_wake_result`, `pectin_should_report` | [EL2 unit suite](../crates/kernel-el2/BUILD.bazel) |

The [C platform reference](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/cpu/platform.c) still builds. Seven [hosted EL1 functions](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/crates/kernel-el1/src/host.rs)
serve the arithmetic and floating-point comparisons. No hosted EL2 exports remain. The [V3D fixture](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tests/graphics/job_parity.c)
uses `mf_job_touches` and `mf_job_cover`. Neither name appears in the production hosted archives.

Default and all-feature scans each covered 119 LLVM units from 56 packages. The empty Cargo converter
harness accounts for the change from 120. Neither scan found a direct Rust call through a C export or
a named Rust callback passed to an indirect call. The six private name matches per scan still belong to
the VideoToolbox fixture. Dynamic dispatch needs separate verification.

The 26 hosted and freestanding driver archives agreed on all 473 names. Each synthetic link selected
432 functions and one datum. Inspection of 636 branches and 45 callback addresses found no confirmed
return to Rust through the driver. The 47 native units had four optimized matches from shared keystore
and storage metadata and none without optimization. Full Wi-Fi requires the private inputs.

In fresh output directories each standard profile selected 94 Rust archive dependencies across 88
native links. The nightly sanitizer build selected 91 across 85 links. Every selected archive supplied
at least one name imported by another input. The old CPU platform link accounted for one link and two
dependencies in each previous build. Reused output directories can still contain its link parameters.

**December 30, 2026 · Linux ARM64 through `d9f2aec1`.** All 26 hosted and freestanding driver archives
agree on 473 names. Each synthetic link selects 432 functions and one datum. The inspection of 636
branches and 45 callback addresses found no confirmed return to Rust through a native driver. In the
47 native units, the four optimized keystore matches still share metadata with storage operations.
The unoptimized scan found none. The synthetic links omit the full Wi-Fi integration.

- The [display adapter](../crates/driver-display/src/monitor_ffi.rs) now asks for boot and runtime timings,
  selection, HDR capability, framebuffer admission and IOAV publication. Those operations call the Rust
  timing and overscan helpers directly. The mailbox and scanout wrappers no longer require
  `pectin_display_cvt_rb` or `pectin_scanout_timing`.
- [Metal sampling](../crates/graphics-metal/src/sampling_ffi.rs) adds mirror planning, binding and color
  mip selection. Two [sampler binding operations](../crates/graphics-metal/src/encoder_ffi.rs) replace
  `pectin_metal_decode_sampler`. The 12 native objects import 206 of the 237 renderer and device names
  on ARM64 and Intel with diagnostics on and off. The 23 selector matches, 30 possible paths through
  thread creation and other static callback paths were unchanged from `c19d85db`.

Default and all-feature LLVM scans each covered 120 units in 56 packages. Neither identified a direct
Rust call through a C export or a named Rust callback passed to an indirect call. The six private name
matches still belong to the VideoToolbox fixture. Runtime dispatch needs separate verification.
Across 89 native links in each standard profile, other input objects imported symbols from all 96 Rust
archive dependencies. The nightly build covered 93 dependencies in 86 links.

**December 30, 2026 · Linux ARM64 through `c19d85db`.** The 26 hosted and freestanding driver archives
agree on 469 names. Both synthetic links selected 428 functions and one datum. The review of 636 branches
and 45 callback addresses found no confirmed driver path back to Rust. The 47 C++ units still produce
four shared metadata matches in the optimized scan. The unoptimized scan found no pairs. The complete
Wi-Fi link requires the 26B131 inputs.

- [Display](../crates/driver-display/src/modes/reconnect.rs) replaces `pectin_display_needs_scanout` with
  timing search, EDID comparison, scanout planning and mode table publication. KMS calls happen between
  Rust calls. The three scanout assertions now also compile in Rust.
- [Bluetooth](../crates/driver-bluetooth/src/ffi/boot.rs) uses the IOKit Rust mapper with XNU's `ml_io_map`.
  Both the page calculation and firmware checksum use direct Rust dependencies.
- [Metal](../crates/graphics-metal/src/recording_ffi/resources.rs) adds three buffer operations.
  `pectin_metal_bind_texture` replaces `pectin_metal_bind_mips`. The 12 native objects directly import
  202 of the 233 renderer and device names on both Darwin architectures in both diagnostic modes.
  The new buffer callback retains the object synchronously. The same 23 selector names match methods
  on Pectin classes. The 30 possible thread creation paths are unchanged. The [fragment pass](https://github.com/nikhil-pandey/pectin/blob/8d64de05b2184b63e153554768d0a9f736dae17c/crates/graphics-compiler/native/fragment_pass.h)
  shares its Mesa traversal without adding callbacks to the 72-byte table.

Each feature scan covered 120 units across 56 packages. Neither found a direct call to a Rust export
or a named Rust callback passed into an indirect call. The six private matches in each set still name
the separate VideoToolbox fixture callbacks. These scans cannot rule out dynamic dispatch at runtime.

At `3854e084` two fixture links named the Wi-Fi archive without an apparent direct import. Unoptimized
builds with Clang and GCC exposed a real dependency from Bluetooth. The [header fixture](../tests/wifi/BUILD.bazel)
had none. After both changes, every one of the 96 Rust archive dependencies across 89 Bazel test links
had an import from another input object in each standard profile. The nightly scan found the same for
93 archive dependencies across 86 links. This compares object symbols before dead stripping.

**December 30, 2026 · Linux ARM64 through `3854e084`.** [The two replay loops](#objective-c-message-dispatch)
send encoder messages and release command objects between Rust calls. The renderer provides 129 names
and the Metal device 101 per architecture. Twelve native objects directly import 199 of the 230 names
in each mode. The expanded graph identifies 30 possible pairs at thread creation. The two new ones
lead from the stream launcher through the detached thread entry to worker initialization and advancement.

The 26 hosted and freestanding driver archives agree on 465 names. Both synthetic links select
424 functions and one datum. Inspection covered 633 direct branches and 44 callback addresses, with
no identified driver route back to Rust. The [sink handshake](../crates/driver-display/src/link/sink.rs)
returns before each DDC transfer. Scheduling and connector observation replace the standalone settled
query. Both feature scans covered 120 units from 56 packages. Neither found a direct Rust export pair or
a named Rust callback passed to an indirect call. Six private name matches in each remain the separate
VideoToolbox test callbacks. These checks cannot exclude every dynamic call.

**December 30, 2026 · Linux ARM64 through `1d7d279c`.** Six serial helpers retired and eleven PL011
operations gained native callers. The hosted and freestanding sets both supply 463 names. Both synthetic
links select 422 functions and one datum. No driver return to Rust was found among 624 direct branches
and 44 callback addresses. [Metal replay](issues/fixed/128-metal-recording-reentry.md) is a separate
case. The application encoder and WindowServer consumer can message another Rust-backed object before
returning. Follow the Objective-C selectors and final releases as well as the function pointers.

At `58a274d8` the driver sets match on 458 names. Each synthetic link selects 417 functions and one datum
with 619 direct branches and 44 callback addresses. Neither feature scan found a direct Rust export pair.
The [DDC adapter](../crates/driver-display/src/edid_ffi.rs) adds discovery and later extension reads.
The Rust owner calls the checksum and parsing functions directly, retiring `pectin_display_edid_valid`.

**December 30, 2026 · Linux ARM64 through `59b3f021`.** [The serial and camera ports](rust-migration.md#shared-serial-definitions-camera-receivers-and-metal-tiles)
leave 457 matching names across both driver archive sets. The two synthetic links at `a99b21e` each
selected 416 functions and one datum. Review of 620 branches and 43 callback addresses found no confirmed
path back into Rust. Four startup and shutdown calls became two in the camera driver. Bluetooth replaced
discard and BlueTool recognition with eight native session operations. All 15 Bluetooth exports have
native callers. The [shared serial library](../crates/driver-serial-stream/) exports no C interface.

The renderer exports 127 names and the Metal device exports 101 per Darwin architecture. Native objects
directly import 197 of those 228 names. The three new calls cover tile preflight, dispatch and pipeline
layout. Descriptor callbacks read framework properties. The texture callback copies selected fields.
In both feature sets the 120 units from 56 packages showed no direct Rust export pair. The private call
scan still found the six VideoToolbox test name matches. The native scan still identified 28 possible
worker routes. Check new callback targets separately from direct calls.

**December 30, 2026 · Linux ARM64 through `357648e`.** [Camera and Bluetooth](rust-migration.md#camera-capture-bluetooth-queues-and-compute-limits)
leave 453 matching names across all 26 hosted and freestanding driver archives. Both synthetic links
selected 412 functions and one datum. The 615 direct branches and 43 callback addresses showed no confirmed
route from Rust through native code back to Rust. The source scan still flags four shared metadata matches.

Six H4 helpers gave way to pump, enqueue, dequeue and discard. The [port borrow](../crates/driver-bluetooth/src/ffi/port.rs)
ends before any unlock or sleep. The camera's layout and advance calls replace stride and buffer setup.
[Compute properties](../crates/graphics-compiler/src/compiler_ffi.rs) replace `pectin_cs_thread_limit`.
The renderer and device still export 124 and 101 names. Twelve native objects directly import 194 of them.
Both Rust feature scans covered 118 units in 55 packages. No direct export pair or named Rust callback
argument to an indirect call was found. The 28 possible worker routes and six private name matches in
each configuration still require the distinctions documented below.

**December 30, 2026 · Linux ARM64 through `af67017`.** [Camera and Bluetooth](rust-migration.md#metal-reflection-bluetooth-startup-and-camera-streaming)
leave 455 matching hosted and freestanding names. The two synthetic drivers selected 414 functions and one
datum. The linked scan found 617 direct branches and 43 callback addresses with no confirmed return to Rust.
The private UVC effects record now occupies 24 bytes. Rebuild the native fixture and adapter together.

At `66683d3`, each renderer defines 124 names and each Metal device defines 101. Across both architectures
and both diagnostic modes the twelve native objects directly import 194 of those 225 names.
`pectin_air_metal_reflect` replaces the tree constructor and destructor in production. The [Metal reader](../crates/graphics-air/src/reflect/objects.rs)
uses ordinary Rust functions for both operations. The separate C wrappers remain on the standalone and
comparison paths. Neither feature scan found a direct Rust call to either wrapper.

**December 30, 2026 · Linux ARM64 through `d43c94f`.** [The serial pump](rust-migration.md#camera-descriptors-serial-service-and-kernel-build-tools)
replaces `pectin_serial_transmitting` with `pectin_serial_pump`. Both sets of 26 driver archives exported
the same 458 names. Both synthetic links selected 417 functions and one datum with 622 direct branches.
The linked scan of 43 callback addresses found no return to Rust.

Both feature scans covered 118 units across 55 packages. Neither identified a direct call to a Rust
export from Rust or a named Rust callback argument to an indirect call. For private functions, compare
demangled, non-generic direct targets with the crate and final name of each named C ABI function.
All six matches in each build were Rust functions in [provider](../crates/hevc-videotoolbox/src/provider_ffi.rs)
and [software session](../crates/hevc-videotoolbox/src/software_ffi.rs) code sharing names with the
[scripted callbacks](../crates/hevc-videotoolbox/src/provider_test.rs). The module paths distinguish them.
Macro-generated names, generic calls and indirect tables still require separate review.

**December 30, 2026 · Linux ARM64 through `4d547ee`.** [Reporting and queue startup](rust-migration.md#governor-reports-radio-records-and-ethernet-startup)
leave 458 matching names across 26 hosted and freestanding archives. Each synthetic link selects
417 functions and one datum. The 621 direct branches and 43 callback addresses showed no linked driver
return into Rust. Four apparent keystore routes still share metadata in the native source scan.
The native worker supplies the time and logger to the governor. `pectin_ethernet_recover` replaces
`pectin_ethernet_restart` after the reclamation borrow ends.

**December 30, 2026 · Linux ARM64 through `c9a3b77`.** The [firmware and Ethernet changes](rust-migration.md#firmware-ethernet-and-windowserver)
leave 455 matching exports across 26 driver archives. Both links selected 414 functions and one datum.
The 617 direct branches and 42 callback addresses showed no linked driver route back into Rust. The
47-unit source scan still overcounts the four keystore candidates from shared metadata.
The renderer and Metal device define 125 and 101 names. Twelve native objects directly import 195 of
226 names in each Darwin configuration. Neither Rust feature build showed a direct export pair.

**December 30, 2026 · Linux ARM64 through `6a50233`.** The [renderer and device](rust-migration.md#shader-callbacks-and-metal-event-handling)
define 123 and 96 names. Each 12-object build imports 185 of the 219 names directly. The other 34
include table entries, standalone APIs and functions used by fixtures. The [GPU decoder](issues/fixed/119-gpu-block-link.md)
needs a separate link. Inspect address use before changing any export.

**December 30, 2026 · Linux ARM64 through `750e2e9`.** The [shared renderer and device](rust-migration.md#all-original-c-paths-outside-production)
define 127 and 93 project symbols per architecture. The native compiler imports 35 and the Metal device
imports 102 `pectin_*` functions. The 12-object links directly import 182 of 220 names. Check comparison
archives, operation tables and callbacks before retiring any other exports.

**December 30, 2026 · Linux ARM64 through `90a13a6`.** The [renderer and device](rust-migration.md#metal-scheduling-and-compute-passes)
archives define 148 and 87 project names per Darwin architecture. The native compiler imports 42 and
the Metal device imports 96 `pectin_*` functions. Each of the 12-object builds directly imports 183 of
235 graphics names. [Indirect calls](#native-function-arguments) need a separate review.

**December 30, 2026 · Linux ARM64 through `358342c`.** The [driver and shader builds](rust-migration.md#sensor-reads-and-shader-traversal)
selected 455 matching driver names and 415 names in each synthetic link with 628 direct branches.
`pectin_smc_temperature_valid` is gone. No additional native return into Rust appeared in the 47-unit
driver scan or the review of 41 linked callback addresses. Each renderer slice defines 153 project names.
The compiler imports 46 `pectin_*` functions, the Metal device 92. Both direct Rust scans covered 116 units
with zero pairs. The [expanded graph](#native-function-arguments) still includes Mesa visitors.

**December 30, 2026 · Linux ARM64 through `cdeafd3`.** Each renderer archive defines 158 project
names and the Metal device archive defines 83. The native compiler imports 48 `pectin_*` names.
The device imports 92. The [expanded check](#native-function-arguments) found 33 possible NIR pairs,
down from 61. The direct scans still report zero. The difference comes from pointers to native
visitors passed into Mesa.

**December 30, 2026 · Linux ARM64 through `52f6c4d`.** Both driver sets expose 456 names. Both synthetic
links select 415 functions and one data symbol with 630 direct branches. The [fan driver](../crates/driver-sensors/)
replaced `pectin_fan_{emergency,pwm_ticks,range_ready}` with `pectin_fan_{start,worker_failed,publish}`.
It no longer imports `pectin_iokit_covering`. The Rust controller calls the page library directly before
passing ranges to the native mapper. The 47-unit driver scan still flags only the four keystore candidates
discussed [below](#driver-callback-tables).

**December 30, 2026 · Linux ARM64 through `02acd31`.** The [two renderer slices](rust-migration.md#shared-jobs-and-render-pass-state)
each define 165 project names. The compiler imports 56 `pectin_*` functions and the Metal device imports
92. Both 116-unit direct Rust scans and both [cross-file checks](#cross-file-callbacks) found zero pairs.
Keep auditing platform calls, registered callbacks and new changes to the native interfaces.

**December 30, 2026 · Linux ARM64 through `0a40c38`.** Each Darwin renderer defines 167 project
names. The native compiler imports 56 `pectin_*` functions and the Metal device imports 93 in
either diagnostic mode. Both 116-unit direct Rust scans found zero pairs. The [cross-file review](#cross-file-callbacks)
still finds paths through callback registration. The driver counts below are unchanged.

**December 30, 2026 · Linux ARM64 through `25e9c49`.** The 26 hosted and freestanding driver
archives agree on 456 project names. Both synthetic links selected 415 functions and one data
symbol, with 632 direct branches. The [shared channel](../crates/platform-mailbox-channel/) closes
all 13 confirmed [mailbox routes](#driver-callback-tables). The SD activity hook writes the levels
computed at LED startup without calling Rust again.

| Compiler change | Renderer names per Darwin architecture | Callback roots | Possible pairs |
| --- | ---: | ---: | ---: |
| Vertex stages and release · `afc103f` | 172 | 16 | 53 |
| Job and buffer teardown · `d9ca68e` | 172 | 7 | 24 |
| Pool checkout and uploads · `7c2d458` | 172 | 7 | 17 |
| Compute and visibility through `c5ff5ef` | 174 | 5 | 13 |
| Backend setup through `4175e94` | 172 | 4 | 9 |
| Pool reservation and coverage through `572f1ee` | 171 | 4 | 8 |
| Command stream · `4ff6d3b` | 172 | 4 | 8 |
| Render job setup and split targets · `d4ca4b8` | 170 | 0 | 0 |
| Shader input cursor · `25e9c49` | 170 | 0 | 0 |

At `d4ca4b8`, render job setup and depth attachments closed the last eight compiler candidates.
The [Metal worker](../crates/graphics-compositor/src/stream_ffi/replay.rs) also stopped routing
lookahead and waiter reads through Objective-C. Both direct LLVM scans at `25e9c49` found zero
pairs in 116 units from 54 packages. The compiler counts above come from a separate native scan.

Also inspect Rust function addresses passed to native callees. The [input cursor](../crates/graphics-v3d/native/mfv3d_shader_abi.c)
replaced the `pectin_nir_inputs` callback to `add_input` at `25e9c49`. Distinguish dispatch and pthread
entry points, the dyld image callback and static mutex addresses. A direct argument scan misses callbacks
inside structures and those supplied to Mesa by C. Review the half-precision passes separately.

**December 29, 2026 · Linux ARM64 through `0d3b850`.** The 26 hosted and freestanding driver
archives match on 457 names. After [RTC](../crates/driver-rtc/README.md) went from 12 to six exports
and the [power button](../crates/driver-power/README.md) from 13 to six, each synthetic link selected
416 functions and one data symbol, with 635 direct branches to those functions. That revision still used
[callbacks through firmware](#driver-callback-tables).

At `d6875c2`, the AIR unroll pass stopped calling Rust from a native options wrapper.
At `53b9fb2`, the [compiler queue](../crates/graphics-v3d/src/iokit/compiler.rs) replaced six
production IOKit forwarding entries with direct calls. The ARM64 and Intel renderer archives each
defined 179 project names. Both direct scans found zero pairs in 114 units at `0d3b850`.
The compiler callback scan at `53b9fb2` found 17 roots with 80 possible pairs. The separate
[Metal device](../graphics/metal/device.m) scan found `mf_stream_start` passing `rv_ahead_run`,
which calls `mf_stream_next` and `mf_stream_awaited` from `rv_ahead_shown` in either diagnostic mode.

**December 29, 2026 · Linux ARM64 through `dc9c740`.** The [renderer](../graphics/build.sh) now links
the Rust compiler, AIR, compositor and V3D once. The separate `libair2nir.a` contains the native pipeline,
LLVM and Mesa objects. Both Darwin architectures had the same renderer name counts. The callback scan
follows candidate edges in the host compiler translation unit with inlining disabled.

| Change | Renderer names | Callback roots | Possible pairs |
| --- | ---: | ---: | ---: |
| `225c8b7` · Direct AIR stage and block calls, including the former standalone AIR archive | 191 | 17 | 145 |
| `d3cae50` · Render job completion and compute counters | 189 | 17 | 131 |
| `62d703a` · Predicted fragment inputs and draw tracing | 187 | 17 | 127 |
| `dc9c740` · Stage pair and fragment cache access | 185 | 17 | 119 |

At the last revision the native compiler imported 56 `pectin_*` names in either diagnostic mode.
The [Metal device](../graphics/metal/device.m) imported 92 `pectin_*` symbols in each mode, including
83 Metal functions. [Heap placement](../crates/graphics-metal/native/heap.h) added eight and
[shader library selection](../crates/graphics-metal/native/metallib.h) added four. Production and the
[compositor comparison](issues/fixed/113-compositor-capacity.md) have distinct V3D entry points.

Neither Darwin slice had a project import supplied by another Rust archive. The default and all-feature
direct scans each found zero matches in 114 units from 53 packages. They cannot resolve dispatch tables
or calls from a Rust closure through an external library. Review job, buffer and pipeline ownership,
IOKit and the Mesa unroll callback independently of the aggregate counts.

**December 29, 2026 · Linux ARM64 through `7352d68`.** At `d265c71` production compiler names fell from
71 to 62. At `b801a3c` the visibility target replaced the standalone counter lookup. With the compositor
and V3D backend the two archives defined 189 project names per slice. At `cb2c523`
[fragment compilation](../crates/graphics-compiler/src/render_ffi/variants/lender.rs) started calling
V3D directly with a Rust closure. The shared renderer defines 186 names at that revision. The production
archive no longer exports `pectin_start_vertex`, `mf_pipeline_compile_fs_targets_cb` or
`mf_pipeline_vs_compatible`. The prepared fixture still uses the callback entry.

The [draw](../crates/graphics-compiler/src/pass_ffi/draw/state.rs) and
[counter](../crates/graphics-compiler/src/shadow_ffi/transfer.rs) changes reduced this to 181 names.
At `7352d68` the native compiler imported 56 `pectin_*` names in both modes, excluding the host-only lookup
shim. The callback scan found 18 roots with 156 possible pairs, down from 19 and 179 at `65b540a`.
These include calls through native storage and backend tables. Both fresh direct scans found zero matches
in 114 units across 53 packages. The matching Rust LLVM tools confirmed the Darwin project symbol sets.
See [P111](issues/fixed/111-renderer-fixture-links.md) for comparison archive ownership.

**December 29, 2026 · Linux ARM64 through `431ed28`.** At `dfb7704`, one
[frame recorder](../crates/graphics-v3d/src/device_ffi.rs) replaced the four private snapshot, polling,
recording and formatting exports. Both Darwin slices had 80 `pectin_*` device imports in either diagnostic
mode, including 71 Metal names. The two compiler diagnostic modes each imported 63 `pectin_*` names when
excluding the host-only `dladdr` shim. At `431ed28` the Rust archives had no duplicate or cross-archive
project names. Both direct scans remained clear. The compiler still had 19 roots and 179 candidate pairs.

**December 29, 2026 · Linux ARM64 at `3e0a65b`.** The 26 driver archives match on 470 names. Both links
select 429 functions and one data symbol with 657 direct branches to those functions. Each includes
22 GPU names. Cache plans, overlap, paired retirement and result snapshots replace the old cache sync,
disjoint job, retire and result calls. Of 47 driver units scanned at two optimization levels, only
[keystore metadata](#driver-callback-tables) yielded possible returns. The 35 linked address loads
showed no driver policy re-entry.

Neither Darwin architecture showed a project symbol imported from another Rust archive or defined in
two archives. Both [direct scans](#checking-direct-calls-in-llvm-ir) found zero calls in 114 units across
53 packages. Each slice has 71 compiler names and 71 Metal device names. [Deferred commands](../crates/graphics-metal/src/recording_ffi/commands.rs)
retain native observers, object messages and locking.

The compiler had 20 roots with 181 possible callback pairs at `7f620c4` and 19 with 179 pairs at
`3e0a65b`. AIR and compositor entries had none in either scan. At `5ef1f12`, V3D received
[`pectin_start_vertex`](../crates/graphics-compiler/src/render_ffi/variants/lender.rs) directly.
At that point the function pointer still used the C ABI between Rust components. A pointer passed by native code
does not show up as a Rust archive import. Track it separately from same-crate helper calls.

**December 29, 2026 · Linux ARM64 through `90ad1bd`.** All 26 driver archives matched between hosted and
freestanding builds at `7362b7c`. The two synthetic links select 430 of 470 names. [NVMe](../crates/driver-nvme/README.md)
now exports 20 names after combining polled requests, host memory offers, shutdown and admin operations.
The 47-unit callback scans and 35 linked address loads found no driver policy re-entry after excluding
the [keystore metadata](#driver-callback-tables).

At `99eef0a`, `mf_air_to_nir` called the exported `mf_air_to_nir_linked` within Rust. At `62f2b36`, both
[entry points](../crates/graphics-air/src/llvm/translate.rs) began using the private Rust translator.
Default and all-feature scans at `62f2b36`, `8c618a4` and `90ad1bd` each found zero direct matches in
114 units across 53 packages. The compositor kept all 24 public `mfws_*` names. Rust supplies 19, the
[adapter](../crates/graphics-compositor/native/compositor_abi.c) supplies five and imports four `pectin_*` names.

With the [graphics scan](#tracing-indirect-calls-in-local-builds), the two new adapters had no candidate
returns to Rust. In `mfcs.c` the counts fell from 22 roots and 220 pairs at `62f2b36` to 20 and 204 at
`d0e4610`, then 20 and 192 at `8c618a4` and `90ad1bd`. These are potential paths through callbacks and
tables, including required backend calls. The ARM64 and Intel production compiler archives each define
81 project names at `90ad1bd`.

**December 29, 2026 · Linux ARM64 through `077932b`.** The 26 hosted and freestanding driver archives
define the same 486 project names. Both synthetic links select 445 functions and one data symbol, with
682 direct branches to those functions. [NVMe](../crates/driver-nvme/README.md) has 36 names, storage seven
and SDHCI nine. The [driver table review](#driver-callback-tables) found no remaining storage callback
that invokes Rust policy through C++. Both [direct scans](#checking-direct-calls-in-llvm-ir) found zero
matching calls in 114 units across 53 packages. Neither check proves the absence of arbitrary indirect calls.

The [pass changes](../crates/graphics-compiler/src/pass_ffi/start.rs) at `50ca185` reduced production compiler
exports from 118 to 96. The comparison archive still defines 214. The native object imported 87 and 90
`pectin_*` names with diagnostics off and on, excluding the host-only lookup shim. At `c5806f2`, both Darwin
architectures imported 63 `pectin_metal_*` names in each mode. [Initial raster and fragment reads](../crates/graphics-metal/native/window.h)
and [sample selection](../crates/graphics-metal/native/sampling.h) combine formerly separate queries.
The signed bundle still needs verification.

**December 29, 2026 · Linux ARM64 · `d62631b`.** The 26 driver archives agree on 487 project names.
At `460c128`, [SD request submission](../crates/driver-sdhci/src/ffi/io.rs) replaced `pectin_sdhci_adma`
with `pectin_sdhci_issue`. At `d62631b`, [inspection](../crates/driver-sdhci/src/ffi/inspect.rs) replaced
`pectin_storage_inspect` and `pectin_sdhci_retry` with `pectin_sdhci_inspect`. The repair assertions
[now call Rust](../crates/driver-block/src/gpt/tests.rs). SDHCI supplies nine names and storage eight.

**December 29, 2026 · Linux ARM64 · `cf2a955`.** The 26 hosted and freestanding driver archives
agree on 488 names. SDHCI supplies nine. At `cf1ce10`, `pectin_sdhci_identify` replaced the capacity,
version, command and two power operations. At `cf2a955`, `pectin_sdhci_initialize` replaced identify,
internal clock and negotiation. [Recovery](../crates/driver-sdhci/src/ffi/retry.rs) goes directly to
[initialization](../crates/driver-sdhci/src/start.rs), including verification reads on a speed reduction.

**December 29, 2026 · Linux ARM64 · `274b010`.** The 26 hosted and freestanding driver
archives agree on 494 names, including 15 from SDHCI. Both [transfer engines](../crates/driver-sdhci/src/engine.rs)
use the command and descriptor code directly. The standalone scatter path calls `pectin_sdhci_adma`.
Neither `pectin_sdhci_transfer` nor `pectin_sdhci_describe` remains in the archives.

**December 29, 2026 · Linux ARM64 · `60e328f`.** All three builds of the 26 driver archives
agree on 495 names. At `2a32b02`, SD tuning replaced `pectin_sdhci_start` with `pectin_sdhci_tune`.
At `60e328f`, [recovery](../crates/driver-sdhci/src/ffi/retry.rs) replaced that intermediate entry
and the `attempts`, `record`, `too_fast`, `slower` and `recover` operations with `pectin_sdhci_retry`.
The [counter checks](../crates/driver-sdhci/src/tests.rs) call Rust directly.

**December 29, 2026 · Linux ARM64 · `326e738`.** The 26 hosted Bazel, freestanding Bazel and
freestanding Cargo driver archives agree on 500 project names. The new standalone entry
[`pectin_nvme_admin`](../crates/driver-nvme/src/ffi/admin.rs) shares queue code with startup.
The [controller](../crates/driver-nvme/src/controller.rs) submits directly in Rust.

**December 29, 2026 · Linux ARM64 · `48fbc1f`.** The 26 driver archives agree on 499 project names
across hosted Bazel, freestanding Bazel and freestanding Cargo. At `4c656cf`, SD negotiation stopped
calling `pectin_sdhci_host_control`. At `48fbc1f`, NVMe startup stopped calling `pectin_nvme_settled`.
Neither name appears in the hosted or freestanding sets. See [driver callback tables](#driver-callback-tables).

**December 29, 2026 · Linux ARM64 · `a10e5d7`.** All 26 driver archives have the same 501 project names
in hosted Bazel, bare-metal Bazel and bare-metal Cargo builds.
At `1fe7d57`, [storage requests](../crates/driver-block/src/block.rs)
retired `pectin_storage_buffered`. NVMe still checks top-level mapping eligibility with `pectin_storage_direct`.
At `a10e5d7`, [NVMe trim](../crates/driver-nvme/src/trim.rs) retired `pectin_nvme_deallocate`.
Queue startup and trim use [PCIe DMA conversion](../crates/platform-pcie/src/lib.rs) directly.

**December 29, 2026 · Linux ARM64 · `a49035a`.** The 26 hosted driver archives and 26 freestanding
archives define the same 503 project names. At `647777a`, [card inspection](../crates/driver-sdhci/src/ffi/inspect.rs)
replaced `pectin_sdhci_backup`, `pectin_sdhci_reconstruct`, `pectin_storage_table`, `pectin_storage_prefix`
and `pectin_storage_root_entry` with `pectin_storage_inspect`. Neither former partition helper remains
as a hosted-only export.

At `a49035a`, all 26 bare-metal Cargo archives matched their Bazel counterparts by named project
exports. The selected Rust objects had no unresolved symbols. [RP1](../crates/platform-rp1/src/msi.rs)
uses the safe [page library](../crates/kernel-io-pages/src/lib.rs) directly. Other native consumers
still use `pectin_iokit_covering`.

At `ced038d`, both sets defined 507 names. At `160a214`, [the GPU driver](../crates/driver-gpu/README.md)
added `pectin_gpu_cache_sync` and `pectin_gpu_utilization`. Each has one direct native caller. GPU functions
selected by the synthetic link rose from 20 to 22.

At `2c8fd2e`, both sets defined 505 names. [Rust HEVC admission](../crates/driver-hevc/src/submission.rs)
takes the session layout and prepares both register lists. The driver uses `pectin_hevc_accept` in place of
`pectin_hevc_prepare`. Only [host comparisons](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/hevc-commands/README.md) use `hfe_sizes`,
`hfe_registers` and `hfe_check_fifo` from the separate Rust command archive.

At `21171d7`, both sets defined 508 distinct project names.
[HEVC mapping](../crates/driver-hevc/src/address.rs) replaced
`pectin_hevc_window` with `pectin_hevc_next`. Four new [audio operations](../crates/driver-audio/src/ffi.rs)
serve the native stream interface, covering format, changes, buffer bounds and speaker channels.

At `21171d7`, the [Metal device](../crates/graphics-metal/README.md) imported all 36 Metal symbols on both
Darwin targets. Only the [transfer comparison](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/graphics-metal/src/transfer_ffi/comparison.rs)
adds `pectin_metal_block_range`. The AIR, compiler, combined compositor, Metal and ARM64 provider
archives showed no C imports satisfied by another Rust archive. This check cannot resolve indirect calls.

### Camera and bus timing

At `2e7bbfa`, the 27 hosted and freestanding driver archives each defined the same **504** distinct `pectin_*`
and `hfe_*` names. The [camera](../crates/driver-camera/README.md)
defines 22 and [header I²C](https://github.com/nikhil-pandey/pectin/blob/e41c679f664c777546f410b1e15c24f3cb9585fd/crates/driver-i2c/src/ffi.rs) defines one. The
[two fixture-only exports](rust-retirement.md#remaining-hosted-driver-helpers) and the production timing
export have no consumers. [Both drivers](../crates/driver-i2c-timing/README.md) call Rust directly.

| Local synthetic build | Selected names | Linked functions | Linked data | Direct branch sites |
| --- | ---: | ---: | ---: | ---: |
| Before shared timing | 465 | 464 | 1 | 733 |
| After shared timing | 464 | 463 | 1 | 731 |
| After HEVC mapping and audio changes at `21171d7` | 468 | 467 | 1 | 737 |
| After direct register planning at `2c8fd2e` | 465 | 464 | 1 | 734 |
| After GPU cache and counter changes at `e9f2aea` | 467 | 466 | 1 | 736 |
| After SD inspection at `3a24ab7` | 463 | 462 | 1 | 732 |
| After card discovery at `a9051bd` | 463 | 462 | 1 | 730 |
| After storage requests at `1fe7d57` | 462 | 461 | 1 | 727 |
| After direct NVMe command generation at `a10e5d7` | 461 | 460 | 1 | 723 |
| After SD bus control at `4c656cf`, checked at `82e4070` | 460 | 459 | 1 | 722 |
| After NVMe startup at `48fbc1f` | 459 | 458 | 1 | 719 |
| After NVMe admin at `7891679`, checked at `326e738` | 460 | 459 | 1 | 716 |
| After SD tuning at `2a32b02`, checked at `038f707` | 460 | 459 | 1 | 714 |
| After SD retries at `60e328f` | 455 | 454 | 1 | 708 |
| After verification reads at `687344d`, checked at `5e98037` | 455 | 454 | 1 | 710 |
| After SD transfer engines at `274b010` | 454 | 453 | 1 | 708 |
| After SD identification at `cf1ce10` and texture binding at `28024b1` | 450 | 449 | 1 | 697 |
| After SD initialization at `cf2a955` and shared block requests at `3c38ea7` | 448 | 447 | 1 | 696 |
| After SD submission at `460c128` | 448 | 447 | 1 | 693 |
| After SD inspection at `d62631b` | 447 | 446 | 1 | 692 |
| After NVMe requests at `077932b` | 446 | 445 | 1 | 682 |
| After polled, host memory and admin work at `7362b7c` | 430 | 429 | 1 | 658 |

Shared timing removed only `pectin_i2c_timing` from the selection. Both former calls came from `cam_rp1_csi.o`.
The full driver needs a fresh 26B131 link. Compare branch counts only within the same toolchain and configuration.

At `2aa1434`, the [compositor](../crates/graphics-compositor/README.md) archive went from 182 to 71 project names.
Two internal C entry points, `pectin_wait_dependencies` and `pectin_publish_recording`, became ordinary
Rust calls. `pectin_attach_scanout` validates before reading the full layouts. The comparison archive alone
supplies 97 intermediate operations for the parity fixtures and 13 for the color shader workload.
In the Linux ARM64 native object, `mfws.o` imports 52 `pectin_*` names, down from 54.
These are archive definitions and object imports. The [previous bundle](#arm64-metal-bundle) counts
resolved links across the entire plug-in.

### Provider and graphics at `2aa1434`

An ARM64 Darwin cross-build of the [provider](../crates/hevc-videotoolbox/README.md) exposes nine `mhp_*`
entry points and imports six `mhp_*` symbols from its native adapter. The former ten `mhk_*`, ten `kept_*`
and two extra `mhp_*` exports are absent. The scripted native clients use a separate test build.
The framework callbacks still use the platform ABI. Verify the signed slice separately.

| Linux ARM64 release archive | Production names | Additional comparison names | Native object imports of `pectin_*` before → after |
| --- | ---: | ---: | --- |
| [Compiler](../crates/graphics-compiler/README.md) | 201 | 23 | `mfcs.o` 174 → 167 |
| [Compositor](../crates/graphics-compositor/README.md) | 71 | 110 | `mfws.o` 54 → 52 |

Count distinct defined `mf*` and `pectin_*` symbols in the Bazel release archives, excluding object labels.
The object columns compare the same Linux compile with the sources at `34a6d31`. They exclude indirect calls.
For example, [V3D](../crates/graphics-v3d/src/abi.rs) identifies its two static backend tables by address
and calls ordinary Rust functions for them. Native callers can copy the table and override just one function.
Those copies must keep the supplied function pointers. Symbol counts alone cannot distinguish these routes.

### Compiler calls at `9af5dbc`

The Rust [compute and render paths](../crates/graphics-compiler/src/texture_ffi.rs) decode inline samplers
directly, leaving only Mesa's half-float conversion in the callback. The
[render path](../crates/graphics-compiler/src/render/templates.rs) passes a color plan to the native
allocation context. The production archive dropped `pectin_sampler_inline` and `pectin_render_colors`.
The comparison archive supplied the former and kept `pectin_test_render_colors` until the Rust render port.
Production defines 199 names on Linux ARM64 and both Darwin targets. The Linux comparison archive defines
223. Native `mfcs.o` imports 165 `pectin_*` names, down from 167.

At `6878705`, the [dispatcher](../crates/graphics-compiler/src/compiler_ffi.rs) began calling the locked
sequence and box scheduler directly. Only the comparison archive exposes `pectin_cs_dispatch_locked`,
`pectin_cs_run` and `pectin_cs_finish`. The production and comparison archives define 196 and 223 names,
respectively. Native `mfcs.o` imports 163 `pectin_*` names.

At `c9dd03b`, the [compute resource projection](../crates/graphics-compiler/src/tmu_ffi.rs)
replaced both `pectin_compute_params` and `pectin_cs_texture` in production and comparison builds.
The archives define 194 and 221 names. The native object imports 161 `pectin_*` names.

At `ed15bce`, [draw encoding](../crates/graphics-compiler/src/pass_ffi/draw.rs) replaced seven
C entry points with `pectin_render_encode`. The retired comparisons used `pectin_bind_vertices`,
`pectin_render_draw_batch` and `pectin_render_param_bytes`. Neither archive needs `pectin_bind_stage`,
`pectin_pass_upload`, `pectin_render_params` or `pectin_render_trace_bindings`. Production defines 188
names, the comparison build defines 218 and `mfcs.o` imports 155 `pectin_*` names.

At `938a480`, [render state](../crates/graphics-compiler/src/pass_ffi/draw/state.rs) dropped another
eight exports. The compiler no longer needs `pectin_fixed_layout` or `pectin_render_texture_log`.
Only comparisons use the partial clip, depth and stencil, raster, stencil face, color target and viewport
entry points. The [mip cache fixture](https://github.com/nikhil-pandey/pectin/blob/4f584496719239d68bc6c4fa3ec7067112b216d2/tests/graphics/test_mip_cache.c) includes the private clip
helper and now selects that archive. The production and comparison totals are 180 and 216. The native
object imports 147 `pectin_*` names.

At `b3f657a`, [texture transfers](../crates/graphics-compiler/src/shadow_ffi/transfer.rs) left
118 compiler exports in production and 214 in comparisons. Native imports fell to 93 with
diagnostics off and 96 with them on. The same 24 roots reached 233 candidate pairs, including 58
ending in a `pectin_*` name through 34 distinct final calls. The production compositor and V3D
backend no longer export `mf_surface_init_miptree_level`, `mf_tfu_raster_to_uif` or `mf_miptree_layout`.
The compositor comparison includes the TFU operation for blur. The prepared archive also includes
mip layout. Only job parity needs all three.

At `28024b1`, render and compute began calling [acquisition](../crates/graphics-compiler/src/shadow_ffi/acquisition.rs)
directly. Job lookup and budget moved to [comparisons](https://github.com/nikhil-pandey/pectin/blob/4c52276124de0854527a9916c30c45bd882a2e2b/crates/graphics-compiler/src/shadow_ffi/comparison.rs).
Draw texture selection, shadow selection and reservation also left production. Production exposes 120
names and comparison exposes 215. The native compiler imports 95 `pectin_*` operations with diagnostics
off and 98 with them on. Of 250 possible pairs from 24 roots, 66 end in a `pectin_*` name through 36
distinct final calls. Following additional stored pointers and aliases found no further pairs in the
three mixed graphics files at `cf2a955`.

At `ed5d2c5`, [compute dispatch](../crates/graphics-compiler/src/compiler_ffi/cache.rs) took over
variant lookup, storage spans and timing. Production and comparison expose 125 and 217 names.
The native compiler imports 100 `pectin_*` functions with diagnostics off and 103 with them on.
The mixed scan at `274b010` found 25 roots and 260 possible pairs. Of these, 73 end in `pectin_*`
with 41 distinct final native calls. The [variant fixture](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/graphics/test_variant_nir.c)
calls private helpers through the comparison archive.

At `038f707`, [vertex selection](../crates/graphics-compiler/src/render_ffi/variants/lender.rs)
retired `pectin_vs_lender`. Production and comparison expose 132 and 216 names. The native object
imports 104 `pectin_*` functions with diagnostics off and 107 with them on. The mixed scan found
26 roots, 272 possible pairs, 80 ending in `pectin_*` and 46 distinct final native calls to those
functions. The native V3D fragment compiler still reports input slots to `pectin_start_vertex`.

At `326ed9a`, [variant selection](../crates/graphics-compiler/src/render_ffi/variants.rs) brought
production exports to 133 and comparison exports to 217. The compiler object imports 105 `pectin_*`
names with diagnostics off and 108 with them on. Polls borrow only the lookup operations. The
[clip](https://github.com/nikhil-pandey/pectin/blob/2380d8a49de09b0d23792dacfe4c5f9d0801a72c/tests/graphics/test_clip.c), [argument buffer](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/graphics/test_argument_buffer.c)
and [configuration](https://github.com/nikhil-pandey/pectin/blob/2380d8a49de09b0d23792dacfe4c5f9d0801a72c/tests/graphics/test_config.c) probes select the comparison archive.

The compiler scan at `326e738` found 27 roots and 273 possible pairs, up from 251 pairs as more
callers share operation tables. Of these, 84 end in `pectin_*`. Counting each final native caller
and Rust destination once gives 47 edges, down from 64. No possible route starts at
`pectin_pipeline_ready`. Confirm actual calls before removing shared entries.

At `70203b4`, [pipeline lifetimes](../crates/graphics-compiler/src/render_ffi/lifetime.rs) moved
behind `pectin_pipeline_ready` and `pectin_pipeline_release` and existing creation and cancellation
entries. Eight exports left production, including reference counting, worker assignment, queue push
and drain. The compiler defines 152 production and 219 comparison names. The native object imports
120 `pectin_*` functions with diagnostics off and 123 with them on. The mixed scan found 30 callback
roots with 251 pairs, of which 88 end in `pectin_*` functions. The others include V3D operations.

At `a723d2e`, [buffer reuse and pass release](../crates/graphics-compiler/src/shadow_ffi/storage.rs)
removed six production exports. Only the comparison archive exposes `pectin_bo_take`, `pectin_bo_give`
and `pectin_shadow_invalidate`. Neither archive exports `pectin_shadow_detach`, `pectin_shadow_unpin`
or `pectin_shadow_store_mip`. The new calls are `pectin_cache_invalidate` and `pectin_release_pass`.
The production and comparison archives define 158 and 220 names. The native object imports 126
`pectin_*` names with diagnostics off and 129 with them on.

At `01ea78f`, [pending passes](../crates/graphics-compiler/src/pass_ffi/pending.rs) moved seven
standalone operations behind `pectin_pending_drain`, `pectin_pending_idle` and `pectin_pending_wait`.
The compiler defines 162 production names and 218 with comparisons. The native object imports 130
`pectin_*` functions with diagnostics off and 133 with them on. The open pass fixture uses the comparison
archive to reach the old individual operations.

At `669d62f`, [pass completion](../crates/graphics-compiler/src/pass_ffi/finish.rs) replaced 16
production exports with `pectin_complete_pass` and `pectin_complete_barrier`. Draw splits use the
controller directly. The compiler defines 166 production and 215 comparison names. With diagnostics
off, `mfcs.o` imports 134 `pectin_*` names. Turning diagnostics on adds the three performance helpers.
The shared jobs and depth/stencil fixtures now select the comparison archive for private operations.

At `29260ee`, [paired arithmetic](../crates/graphics-air/src/air2nir/call.rs) stopped calling
`store_math_result` to look up the destination and call `mf_air_store` again. The latter still handles
ordinary stores. At `a9051bd`, AIR defines 53 production and 73 comparison names.

### AIR and the GPU diagnostic at `a9ca482`

The [AIR archive](../crates/graphics-air/BUILD.bazel) has 55 production symbols. Eighteen additional names
serve the pointer, lowering, math and reflection workloads. The native translator imports 36 `mf_air*`
and `pectin_air*` names. Specialization, constructor checks and math control flow use direct Rust calls.
The [GPU device adapter](../crates/tools-gpu-test/native/gpu_test_abi.c) went from 25 to nine
`pectin_gpu_*` definitions. It still provides startup, signal recovery, device access, tiling and the native
decoder. [Job storage](../crates/graphics-v3d/src/diagnostic/render.rs) stays stationary across encoding.

At `36beeee`, the separately cross-compiled Darwin Rust archives had no named C imports matched by a Rust
archive export on either architecture. This check covers AIR, compiler, V3D, compositor, Metal device and
the ARM64 provider. It cannot detect private calls inside one archive or resolve callback tables. The
[scripted HEVC imports](../crates/hevc-videotoolbox/src/provider_test.rs) bind to the native fixture.
The [AIR builder](../crates/graphics-air/src/nir.rs) names its native functions by macro expansion.

At `e9f2aea`, [AIR interface binding](../crates/graphics-air/src/llvm/ir/interface.rs) started computing
integer width and device stores directly. Only the comparison archive exposes `mf_air_uses_int64` and
`mf_air_stores_device_memory`. The AIR production archive defines 53 names, the comparison archive
defines 73 and `air2nir.o` imports 34 from Rust.

At `e2e2877`, [global resolution](../crates/graphics-air/src/air2nir/constants.rs) replaced four
calls with `mf_air_global`. Only comparisons need `mf_air_global_is_fixed_table`. At `7dbceb6`,
the production and comparison archives defined 50 and 71 names respectively. The native object
imported 31. The count includes the `mf*` and `pectin_*` families.

At `3c7466d`, [operand resolution](../crates/graphics-air/src/air2nir/values.rs) replaced the separate
global and numeric constant exports with `mf_air_get` and `mf_air_getd`. The counts stayed at 50, 71 and
31 respectively. Texture, imageblock, arithmetic, memory and OpenCL query emission use the resolver
directly. Only scripted comparisons use the old operand callbacks.

At `0c05c51`, [control flow](../crates/graphics-air/src/llvm/ir/flow.rs) began using the value
resolver for branch conditions and phi inputs. At `d8f74af`,
[instruction dispatch](../crates/graphics-air/src/air2nir/emit.rs)
removed ten native imports and confined 16 standalone helpers to the comparison archive. The production,
comparison and import counts became 34, 71 and 21. The [unordered comparison](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/graphics/test_unordered.c)
still exercises the same floating-point builder through the comparison archive.

At `6ef7242`, [memory and address lowering](../crates/graphics-air/src/air2nir/emit/memory.rs)
removed `mf_air_gep_offset`, `mf_air_load`, `mf_air_resource_slot` and `mf_air_store` from both archives.
Only comparisons require `mf_air_type_shape` and `mf_air_opaque_use`. The totals became 28 production,
67 comparison and 15 native imports.

At `ea2d29c`, [call dispatch](../crates/graphics-air/src/air2nir/emit/calls.rs) removed nine
native imports. The Rust resolver supplies operands to the texture, imageblock, OpenCL, memory and
arithmetic implementations. At `036b129`, [entry translation](../crates/graphics-air/src/llvm/ir/entry.rs)
removed five more. Only `mf_air_translate` remains in `air2nir.o`. These counts include the `mf*` and
`pectin_*` families of functions defined by the Rust archive.

| Revision | Production definitions | Comparison definitions | Native translator imports |
| --- | ---: | ---: | ---: |
| `ea2d29c` | 19 | 61 | 6 |
| `036b129` | 14 | 57 | 1 |
| `d45e1ed` | 9 | 56 | 1 |

At `d45e1ed`, only the [comparison build](../crates/graphics-air/README.md#checking-changes)
needs `mf_air_block_uniform`, `mf_air_simd_call`, `mf_air_sqrt_feeds_compare` and `mf_air_unroll`.
The unused `mf_air_lower_int64` wrapper left both archives. The native unroll adapter still lends
stack-local Mesa options to the [Rust pass](../crates/graphics-air/src/nir/passes.rs) and restores the
original option pointer on return.

At `685e7ff`, [linking](../crates/graphics-air/src/llvm/translate/link.rs) moved behind the existing
translation entry. LLVM still consumes each source module. The nine production and 56 comparison
definitions stayed unchanged.

At `bed5201` and `e0c0164`, the Rust translator took over
[binding publication](../crates/graphics-air/src/air2nir/interface/bindings.rs)
and [instruction policy](../crates/graphics-air/src/air2nir/emit.rs). Rebuild the C adapter and Rust
archive together. The private entry record shrank from 288 bytes to 80. The metadata record remains
704 bytes. The native object still imports only `mf_air_translate` from Rust.

### Combined compositor and V3D

At `aed206d`, the [Metal build](../graphics/build.sh) started packing a single Rust archive into
`libmfv3d.a`. Its [compositor](../crates/graphics-compositor/README.md) embeds V3D through a Rust library.
At `41fabb1`, [submission](../crates/graphics-compositor/src/flight.rs) owns the encoded descriptor
after releasing the recording. The comparison callers alone provide scripted capacity and clock operations.

| Revision | Release definitions across both components | Imports in `mfws.o` |
| --- | ---: | ---: |
| `2aa1434`, two archives | 176 | 93 |
| `aed206d`, shared backend | 170 | 78 |
| `41fabb1`, Rust submission | 167 | 75 |
| `21171d7`, upload reuse and recovery | 165 | 72 |
| `95d3cf0`, draw admission and pool selection | 158 | 65 |
| `5fd91ac`, recording and cleanup | 154 | 58 |
| `2e85b38`, target switching and blur | 150 | 53 |
| `26f7c84`, draw and scanout pipeline lookup | 145 | 48 |
| `f6c6511`, mapped vertices and parameters | 142 | 45 |
| `3a24ab7`, pooled surfaces, copies and TFU | 138 | 38 |
| `cf01bba`, device setup and stream allocation | 138 | 33 |
| `a9051bd`, pipeline compilation | 133 | 27 |
| `7dbceb6`, recovery, clears and timed flushes | 129 | 23 |

Both columns count `mf*` and `pectin_*` names. At `7dbceb6`, the set contains 127 functions
and the two backend tables. It matched across Linux ARM64 and both Darwin targets.
Direct waits, cache maintenance and counters retired six definitions. Moving the descriptor into Rust retired `mf_job_render_px`, `mf_perf_record_job`
and `pectin_finish_batch` from production. Through `3a24ab7` the comparison archive defined 280 names.

At `95d3cf0`, production dropped `pectin_begin_pooled`, `pectin_raster_plan`,
`pectin_render_draw`, `pectin_same_target`, `pectin_stages`, `pectin_validate_target` and `mf_job_call`.
The [compositor unit](../crates/graphics-compositor/src/unit.rs) now covers stage and validation directly.

At `5fd91ac`, production dropped `pectin_draw_record`, `pectin_hash_draw`, `pectin_cover` and `pectin_ws_failed_job`.
At `2e85b38`, `pectin_submit_before` became the native entry point for independent work. Target switching,
read tracking, footprints, blur sources and blur measurement use ordinary Rust calls. Their five standalone
entry points remain in the comparison archive.

At `26f7c84`, production dropped `pectin_cached_pipeline`, `pectin_copy_trim`, `pectin_texture_keys`,
`pectin_video_texels` and `pectin_ws_off`. Diagnostic builds import one additional name. The Objective-C
device still needs `mfws_cprog_ok`. Comparison builds retain the scripted cache and switch readers.

At `f6c6511`, `pectin_vertices`, `pectin_write_params` and `pectin_blur_reach` left production.
At `3a24ab7`, `mf_job_begin_pooled_mrt`, `mf_job_copy`, `mf_job_copy_only` and `pectin_wrap_target`
followed. The compiler still needs the public raster, UIF and transfer entry points. The compositor
uses [ordinary Rust calls](../crates/graphics-v3d/src/compositor.rs) and honors backend overrides.

At `cf01bba`, [device setup](../crates/graphics-compositor/src/runtime_ffi.rs) replaced
`pectin_ws_force_backend` with `pectin_ws_install_backend` in production. Both are available in the
281-name comparison archive. The compiler still uses the public device and buffer entry points.

At `a9051bd`, [cache misses](../crates/graphics-compositor/src/pipeline_ffi.rs) started calling
[V3D compilation](../crates/graphics-v3d/src/shader/ffi.rs) directly. The two named shader emitters
remain comparison-only. Production passes scoped emitters to Mesa adapters. The three private
`mf_pipeline_compile_` variants for unsigned, two-plane and multiple targets left both archives.
The comparison archive now defines 279 names including the comparison lookup.

At `7dbceb6`, [session operations](../crates/graphics-compositor/src/runtime_ffi.rs) put the recovery
recheck, clear decisions and draw submission under Rust control. Native code retains its mutex and
captures the profiling return address. Both diagnostic settings import 23 project names. The comparison
archive defines 280 names.

At `f264b6e`, the [compositor entry points](../crates/graphics-compositor/src/entry_ffi.rs)
took over lock acquisition and the startup guards. Statistics supply the status label. Only comparisons
call `pectin_ws_dead` separately. The combined archive defined 128 production and 280 comparison names.
At `3635872`, [color program packing](../crates/graphics-compositor/src/color.rs) added
`pectin_ws_color_program`, bringing the counts to 129 and 281. The native reference device still
requires `mfws_cprog_ok`. The production device uses the new call and four new
[Metal entries](../crates/graphics-metal/src/window_ffi.rs). Both settings of the production compositor
object import 20 Rust symbols. The Metal device has 40 `pectin_metal_*` imports.

At `e00e009`, [generic fragments](../crates/graphics-metal/src/fragment.rs) added
`pectin_metal_window_generic` to the device. Each architecture now imports 41 `pectin_metal_*` symbols.
Only [fixture builds](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/crates/graphics-metal/src/draw_ffi/comparison.rs) expose the image, fragment
and blend grammar separately.

At `d11b3e3`, [surface queries](../crates/graphics-metal/native/surface.h) replaced the format
lookup with three operations, bringing the count to 43. At `00a5ce1`,
the [copy interface](../crates/graphics-metal/native/copy.h)
added three more. ARM64 and Intel each imported 46 Metal functions with and without diagnostics.

At `4d2a62c`, the Metal device imported 66 operations including [blur](../crates/graphics-metal/native/blur.h).
The [integral fixture](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/graphics/test_integral.c) uses the production table builder. The half
check runs [in Rust](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/crates/graphics-metal/src/integral/tests.rs) without a comparison export.
At `9f76064`, [raster setup](../crates/graphics-metal/native/window.h) brought the count to 67.
At `d543941`, [vertex inputs](../crates/graphics-metal/native/projection.h) replaced source lookup and
geometry selection with one call. Geometry is available separately only to the comparison fixture.

At `a5020c2`, [fragment slot 1](../crates/graphics-metal/native/uniform.h) added field selection,
stage reads and color setup. Both Metal architectures use 58 imports with either diagnostic setting.

At `057a8de`, [vertex projection](../crates/graphics-metal/native/projection.h) added four calls.
The [single-record and point diameter entries](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/graphics-metal/src/vertex_ffi/comparison.rs)
are comparison-only. Both device architectures import 55 Metal operations with either diagnostic setting.
The [geometry fixture](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/graphics/test_geometry.c) links the comparison archive.

At `288b9aa`, [mip selection](../crates/graphics-metal/native/sampling.h) added five calls.
Both Metal targets consume 53 Rust functions in both diagnostic configurations. The platform
`log2f` import moved from Objective-C to the Rust archive.

At `326e738`, [kernel classification and planning](../crates/graphics-metal/native/kernel.h)
added two device calls. Both architectures imported 48 Metal functions in both diagnostic modes.
The production compositor render table shrank to 56 bytes. Only the geometry comparison supplies
a scale callback. The compositor still defines 132 production and 284 comparison names.

At `82e4070`, the [color adapter](../crates/graphics-compositor/src/color_ffi.rs) added `pectin_ws_tint`,
`pectin_ws_display_colors` and `mfws_ycc_matrix`. Both Metal architectures import all three in both
diagnostic modes. The combined compositor defines 132 production and 284 comparison names.

The [HEVC engine](../crates/hevc-videotoolbox/src/engine.rs) now consumes the shared bitstream and layout
libraries directly. The kernel kept three `hfe_*` calls until `2c8fd2e`. At `577ec4d`, the synthetic driver still
selected 464 names and had 731 direct branches. The [reserved register check](issues/fixed/095-hevc-layout-copy.md)
also passed for the linked HEVC code.

## Previous Apple silicon build

**December 28, 2026 · `991e124` · macOS 27.2.1 (26B131) target.**

The [integration record](rust-migration.md#graphics-layout-and-display-inputs) and
[dependency changes](rust-retirement.md#dependency-changes) track each move. Counts from the Apple silicon
build products describe static dependencies. They cannot establish runtime frequency, exercise a callback
or provide 8 GB Pi 5 sign-off.

### Drivers and hosted tests

The [full and synthetic links](rust-migration.md#current-driver-interfaces) select all **505** names
defined by the 27 freestanding archives. In both configurations the [mailbox](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp)
was the only caller of ten former display imports. Four [block operations](../crates/driver-display/native/edid_modes.hpp)
replace them, bringing the display archive from 107 names to 101.

| AArch64 build | Selected names | Final functions | Final data | Direct branch sites |
| --- | ---: | ---: | ---: | ---: |
| Full 26B131 with native Wi-Fi | 504 | 501 | 1 | 812 |
| Local synthetic driver | 465 | 464 | 1 | 735 |

The corresponding hosted archives define **507** names. The 47 release driver and Wi-Fi executables
branch directly to **395**. The EDID, HDR and scanout fixtures call `pectin_display_edid_extension`
at 5, 6 and 11 sites respectively. The [Rust test](../crates/driver-display/src/tests.rs) checks
the raw DisplayID timing fields that the final monitor record omits.

The two [hosted driver helpers](rust-retirement.md#remaining-hosted-driver-helpers) had 13 direct
branch sites in the camera fixture. Eleven exercised native I²C callbacks and recovery. Two compared NV12
buffers with independent C++ calculations.

### ARM64 Metal bundle

All names below resolve in `device.arm64`. Each column counts distinct names across 13 native objects
and six Rust archives. The [previous build](rust-migration.md#shader-traversal-and-hosted-fixtures)
had 422 native imports from Rust and 370 in the opposite direction.

| Rust archive | Native imports from Rust | Rust imports from native | Change since `d970067` |
| --- | ---: | ---: | --- |
| graphics-air | 42 | 262 | [AIR translation](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c) drops five imports. Rust calls `pectin_air_input_value` for a planned input. |
| graphics-compiler | 176 | 0 | [Pass layout](../crates/graphics-compiler/src/pass.rs) shares stencil pitch with Metal. The native pass implementation retains `pectin_pass_pitch`. |
| graphics-compositor | 71 | 15 | [Batch closure](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/compositor/mfws.c) drops `pectin_remember_picture` and `pectin_compact_used`. [Recording](https://github.com/nikhil-pandey/pectin/blob/6c7d26588ef18f67694303b5bfefc2f0f904dc55/tests/graphics/recording_parity.c) and [ring](https://github.com/nikhil-pandey/pectin/blob/b7ba5dcbca54c9bb5bf7fb3261a636d1e081bab8/tests/graphics/rings_parity.c) comparisons retain them. |
| graphics-v3d | 85 | 87 | [Device timing](../crates/graphics-v3d/src/device_ffi.rs) drops `mf_perf_trace`. The native compiler and compositor still call it. |
| graphics-metal device | 32 | 0 | [Texture allocation](../graphics/metal/device.m) replaces `pectin_metal_image` and `pectin_metal_mip_chain` with `pectin_metal_texture_image` and `pectin_metal_texture_mips`. |
| hevc-videotoolbox | 9 | 6 | [Provider registration](../crates/hevc-videotoolbox/native/provider_spi.c) is unchanged. |
| **Total** | **415** | **370** | |

The Metal device object also stopped importing `mfrp_zs_pitch` and `mfrp_s8_pitch`. Both endpoints of
that former call were native, so the totals above do not change for those two names. The
[depth and stencil workload](https://github.com/nikhil-pandey/pectin/blob/800585803f207126a06aea142f9aa0c46bccb38a/tests/graphics/test_depth_stencil.c) still calls both. The
[shared Rust layout](../crates/graphics-layout/src/lib.rs) computes the Metal pitch directly. Pass
comparisons can still supply their own size callback.

Follow the [Phase 22 work order](rust-retirement.md#work-order). Record each build's last caller, what moved to
Rust, the new import and export sets and the tests that still exercise the interface. Remove the original C or
C++ after its last caller moves, including test-only wrappers. Track [hardware verification and final
retirement](rust-retirement.md#verification-and-sign-off) separately.

## Baseline at 9c4c52b

**December 28, 2026 · macOS 27.2.1 (26B131) target.** This revision records the
[integrated build at `f9007ad`](rust-migration.md#validation-at-f9007ad) with documentation changes only.
The following tables describe that baseline, including work since completed. Links open the current sources.
Use `git show 9c4c52b:path/to/file` to review an earlier caller.

## Driver imports

The [driver builder](../kernel/interfaces/build.py) selects the intersection of native undefined names and Rust
archive definitions for each configuration. It makes one relocatable object per archive, retaining just the
selected globals. The [driver and platform units](rust-retirement.md#drivers-and-platform) overlap those objects.

| AArch64 build | Native objects | Rust objects | Selected names | Final functions | Final data | Direct branch sites |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Full driver with native Wi-Fi | 56 | 27 | 486 | 483 | 1 | 795 |
| Local synthetic driver | 47 | 27 | 451 | 450 | 1 | 722 |

- Both retain `pectin_ethernet_capabilities`. The full link drops `pectin_wifi_pack_sae_tx` and
  `pectin_wifi_wcl_channel` after the native objects requested them. The release Wi-Fi tests contain a direct
  branch to each. Preserve both callers when changing the [station](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/crates/driver-wifi/native/station.hpp)
  and [scan](https://github.com/nikhil-pandey/pectin/blob/873a302e276faf3eb7f3113f8415e2f6d4eadbe4/drivers/wifi/wifi_native_wcl_scan.cpp) interfaces.
- Only `driver-wifi` changes its selected set. The full driver requests 81 names and the synthetic one 46.
  They share 45. Only the synthetic driver requests `pectin_wifi_dhcp_frame`. The builder also inspects
  `driver_wifi_abi.o` with all 85 Wi-Fi archive names and excludes that object from the link.
- The union of the two drivers is **487** distinct names. The 27 freestanding archives define **516**.
  The corresponding hosted archives define **538**, including all 516. That leaves 29 available to freestanding
  builds but unselected by either driver and 22 available only to hosted builds.

The table counts unique `pectin_*` and `hfe_*` names per crate before final linking. **Tests** counts names
targeted by direct branches in 47 release executables from the driver and Wi-Fi suites. It excludes data,
indirect calls, other suites and the standalone scripts. A zero does not establish a coverage gap.

| Crate | Full | Synthetic | Freestanding archive | Hosted archive | Tests |
| --- | ---: | ---: | ---: | ---: | ---: |
| hevc-commands | 3 | 3 | 3 | 3 | 0 |
| driver-audio | 24 | 24 | 25 | 25 | 25 |
| driver-bluetooth | 9 | 9 | 9 | 9 | 9 |
| driver-camera | 22 | 22 | 31 | 31 | 24 |
| driver-display | 98 | 98 | 106 | 111 | 95 |
| driver-ethernet | 20 | 20 | 20 | 20 | 17 |
| driver-gpio | 8 | 8 | 8 | 8 | 6 |
| driver-gpu | 22 | 22 | 22 | 22 | 22 |
| driver-hevc | 9 | 9 | 9 | 9 | 0 |
| driver-i2c | 2 | 2 | 2 | 2 | 2 |
| driver-nvme | 34 | 34 | 34 | 37 | 36 |
| driver-nvram | 1 | 1 | 1 | 1 | 0 |
| driver-power | 27 | 27 | 28 | 34 | 28 |
| driver-rtc | 15 | 15 | 16 | 17 | 16 |
| driver-sdhci | 19 | 19 | 21 | 21 | 15 |
| driver-sensors | 12 | 12 | 15 | 19 | 12 |
| driver-serial | 7 | 7 | 7 | 7 | 6 |
| driver-spi | 2 | 2 | 2 | 2 | 2 |
| driver-storage | 12 | 12 | 12 | 12 | 6 |
| driver-usb | 8 | 8 | 8 | 8 | 7 |
| driver-wifi | 81 | 46 | 85 | 85 | 75 |
| kernel-iokit | 1 | 1 | 1 | 1 | 1 |
| kernel-keystore | 14 | 14 | 14 | 17 | 16 |
| kernel-runtime | 6 | 6 | 6 | 6 | 6 |
| platform-bcm2712 | 6 | 6 | 6 | 6 | 3 |
| platform-mailbox | 10 | 10 | 11 | 11 | 8 |
| platform-rp1 | 14 | 14 | 14 | 14 | 6 |
| **Total** | **486** | **451** | **516** | **538** | **443** |

## Hosted helpers

Of the 51 names outside both driver selections, **46 functions** have 346 direct branch sites in the release
executables and **one data array** supplies RTC protocol constants. The remaining four have source references
but no confirmed use in that sample. Preserve native ABI assertions, error checks and caller behavior when
moving repeated algorithm checks into [direct Rust workloads](rust-migration.md#which-tests-use-ffi).

All names below start with `pectin_`. The middle column lists the **22** already gated at the baseline by
`#[cfg(not(target_os = "none"))]`. The last column lists **25** that also appeared in the freestanding
archives. Check other consumers before restricting a symbol to tests. Keep the safe functions used by larger
production operations.

| [Driver](../tests/drivers/BUILD.bazel) or [Wi-Fi](../tests/wifi/BUILD.bazel) test | Hosted only | Also in freestanding archive |
| --- | --- | --- |
| `audio_formats_rust` | — | `audio_has_speakers` |
| `camera_host_rust` | — | `camera_{bt601,clamp_exposure,dphy_range,gain_register,i2c_transfer,nv12,register_gain,standby,string}` |
| `hdr_rust` | — | `display_{hdr_pointer,sdr_pointer}`, `scanout_{after,apply,light_tone}` |
| `hotplug_host_rust`, `scanout_host_rust` | `display_same_id`, `scanout_{channel,over,set,span}` | — |
| `nvme_rust` | `nvme_{create,decode_status,request_pair}` | — |
| `cpu_dvfs_rust` | `dvfs_{append,cap,collapse}`, `pmic_{microwatts,paired,read}` | `dvfs_load` |
| `rtc_rust` | [`rtc_protocol` data](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/drivers/rtc_rust.hpp) | `rtc_voltage` |
| `partition_rust`, `sdhci_rust` | — | `sdhci_{checksum,limit}` |
| `fan_rust` | `fan_{filter,sample,slew,trips_update}` | `smc_{attributes,find_key,target_rpm}` |
| `native_wcl_rust`, `sdio_rust` | — | `wifi_{wide_channel_flag,extended}` |
| `keystore_identity_rust` | `keystore_sha256_{final,init,update}` | — |
| `mailbox_rust` | — | `mailbox_mhz` |

### Unconfirmed uses

Trace each inline caller with the implementation flags enabled. Recheck the standalone workloads and both
driver links before disconnecting an export. Keep compile-time checks and their runtime equivalents distinct.

| Symbol | Source still naming it | What to verify |
| --- | --- | --- |
| `pectin_display_fits_vertical` | [Board timing](https://github.com/nikhil-pandey/pectin/blob/a5d53521405a3f4f5d28b64721807b3ec88dda46/drivers/display/board_timing.hpp) | The runtime branch of a `constexpr` wrapper can disappear when [Rust mode selection](../crates/driver-display/src/modes.rs) checks the full request. Check DTD rejection. |
| `pectin_scanout_fits` | [`Rect::fits`](../drivers/display/scanout.hpp) | Check all native rectangle callers against the [Rust bounds check](../crates/driver-display/src/scanout.rs). |
| `pectin_scanout_premultiply` | [Cursor](../drivers/display/cursor.hpp) | The [fixture](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/drivers/scanout_host_test.cpp) uses constant assertions. The live Rust branch calls `pectin_scanout_cursor_pixel`. Compare alpha and tint together. |
| `pectin_wifi_valid_ies` | [Scan wrapper](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/crates/driver-wifi/native/station_scan.hpp) | Trace scan and join selectors. Keep the Rust validation used by [station parsing](../crates/driver-wifi/src/station.rs) and [Apple records](../crates/driver-wifi/src/apple.rs). |

## Metal bundle

The [graphics build](../graphics/build.sh) and [Metal link](../graphics/metal/build.py) use a separate ABI.
These are distinct names requested across first-party object boundaries in the ARM64 bundle. All matched
local symbols in `device.arm64`. The counts include function addresses and data. They exclude SDK, LLVM and
Mesa definitions, Rust internal symbols, standalone tools and calls through pointers supplied by a caller.

| Rust archive | Native imports from Rust | Rust imports from native | First-party native objects |
| --- | ---: | ---: | --- |
| graphics-air | 49 | 260 | `device.arm64`, `mfcs`, `air2nir`, cleanup passes and AIR math and NIR builders |
| graphics-compiler | 177 | 0 | `mfcs`, `device.arm64` |
| graphics-compositor | 75 | 15 | `mfws`, `device.arm64`, `stream_abi` |
| graphics-v3d | 86 | 89 | `mfcs`, `mfws`, `device.arm64`, V3D device, job, shader and IOKit adapters |
| graphics-metal device | 17 | 0 | `device.arm64` |
| hevc-videotoolbox | 9 | 6 | `hevc_provider_spi.arm64` |
| hevc-commands | 0 | 0 | Rust imports `hfe_sizes` across archives |
| **Total** | **413** | **370** | |

The baseline V3D archive defined 112 names beginning with `mf_` or `pectin_`. Native bundle inputs requested
84 of those plus `mfcs_perf_add_sync` and `mfcs_perf_scanout`, giving the 86 above. The other 28 need a
consumer check. For example, [the shader preparation test](https://github.com/nikhil-pandey/pectin/blob/2380d8a49de09b0d23792dacfe4c5f9d0801a72c/tests/graphics/test_prepared.c) calls
`pectin_prepare_{render,kernel,stored}` and `pectin_shader_is_entry`.
The [GPU diagnostic](../crates/tools-gpu-test/native/gpu_test_abi.c) uses `mf_device_finish`, which calls
`mf_shader_cache_free` inside Rust. Moving the four preparation helpers
to a test archive changes the archive count without changing those 86 imports. The finished ARM64 bundle
exports only `_OBJC_CLASS_$_PectinV3DDevice` to its clients.

The [provider adapter](../crates/hevc-videotoolbox/native/provider_spi.c) takes the addresses
of eight Rust class callbacks and invokes `mhp_start` from its constructor. Rust imports the class table,
four constant objects or arrays and `mhp_image_name`. Preserve those layouts, the log callback, Core Foundation
ownership and registration order. The Intel slice omits the provider. Check it separately from ARM64 and
the derived ARM64e slice. The [Intel check](rust-migration.md#workloads-and-native-boundaries) resolved 17
Metal imports in a relocatable link. It did not execute an application.

## Call paths to review

### Rust callers of Rust symbols

These paths used C linkage even when both endpoints were Rust at the baseline. A native comparison can provide a different
implementation of the same symbol. Check the **actual link** and each test configuration before changing it.

| Retirement unit | Route at `9c4c52b` | Change to check and remaining consumer |
| --- | --- | --- |
| [HEVC layout](rust-retirement.md#hevc) | [Engine](../crates/hevc-videotoolbox/src/engine_kernel.rs) → `hfe_sizes` → [commands](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/hevc-commands/src/ffi.rs). The engine repeats the 44-byte output layout. | The engine and driver now use the [shared layout](../crates/hevc-layout/) directly. The [layout checks](../crates/hevc-registers/src/abi.rs) and [driver boundary](../crates/driver-hevc/native/service.hpp) keep the shared ABI. |
| [HEVC provider](rust-retirement.md#hevc) | [Provider](../crates/hevc-videotoolbox/src/provider_ffi.rs) declares nine [`mhe_*`](../crates/hevc-videotoolbox/src/engine_ffi.rs), six [`mhs_*`](../crates/hevc-videotoolbox/src/software_ffi.rs) and [`sand_convert`](../crates/hevc-videotoolbox/src/sand_ffi.rs) in the same crate. | Use typed internal calls where possible. Keep the callback signatures for copied clients, nested frame delivery and teardown. [Provider parity](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/tests/hevc/provider_parity.c) supplies scripted symbols in [a separate target](../crates/hevc-videotoolbox/BUILD.bazel). |
| [V3D teardown](rust-retirement.md#graphics-and-diagnostics) | [Device finish](../crates/graphics-v3d/src/device_ffi.rs) calls the [Rust cache owner](../crates/graphics-v3d/src/shader/sys.rs) directly. | Keep the drain before compiler destruction. The separate Mesa stand-in was removed at `e252e021`. |
| [GPU diagnostic](rust-retirement.md#graphics-and-diagnostics) | [Device harness](../crates/tools-gpu-test/src/ffi/device.rs) imports `mf_bo_{create,destroy}`, `mf_surface_init_{raster,uif}`, `mf_surface_uif_size_fmt` and `mf_tfu_raster_to_uif` from Rust V3D. | Share the Rust operations behind the diagnostic. Keep the public V3D ABI for Metal, the compiler and native fixtures. Check offline command dumps and live device readback separately. |

One earlier false match was `pectin_fixed_layout`. [The fixed shader tool](../crates/graphics-metal/src/nir/compiler.rs)
links [its own C implementation](../crates/graphics-metal/native/fixed.c). The plug-in dropped the
unrelated function of that name. Its [vertex slot interface](../graphics/compiler/mfcs_pass.h) still
uses the structure tag.

### Rust through native code and back

Each row identifies a real path through a function pointer or native body. The right column distinguishes
decisions that can move together from native side effects the current caller must still perform.

| Unit | Path at `9c4c52b` | Action and constraint |
| --- | --- | --- |
| [Header I²C](rust-retirement.md#drivers-and-platform) | [Rust transfer](../crates/driver-i2c/src/transaction.rs) → [timing callback](https://github.com/nikhil-pandey/pectin/blob/e41c679f664c777546f410b1e15c24f3cb9585fd/crates/driver-i2c/native/transaction.hpp) → [`compute_dw_i2c_timing`](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/drivers/i2c/designware.hpp) → [`pectin_i2c_timing`](https://github.com/nikhil-pandey/pectin/blob/e41c679f664c777546f410b1e15c24f3cb9585fd/crates/driver-i2c/src/ffi.rs) | Call `timing::compute` in Rust. Check both callback layouts and header transactions. [Camera initialization](../crates/driver-camera/native/rp1.hpp) independently requests standard and fast timings. Keep that ABI while it does. |
| [Clock and mailbox](rust-retirement.md#drivers-and-platform) | [Rust controller](../crates/driver-rtc/src/controller.rs) → [clock](../crates/driver-rtc/src/clock.rs) → [shared channel](../crates/platform-mailbox-channel/src/channel.rs) | At `2012a447` all six RTC policy exports were removed. Keep the lock, DMA copies, interrupt wait and failure logging in order. Commit clock history only after a successful write. |
| [GPU submission](rust-retirement.md#drivers-and-platform) | `pectin_gpu_command_spans` → [locked endpoint lookup](../drivers/gpu/v3d71_hw.cpp) → [`pectin_gpu_lookup` and `pectin_gpu_contains`](../crates/driver-gpu/native/memory.hpp) | Keep containment separate from authorization. Compare direct and queued submissions, implicit endpoints, pin counts and rejection paths before combining lookups. |
| [EL1](rust-retirement.md#cpu-and-rosetta) | [Rust memory access](../crates/kernel-el1/src/memory.rs) → [`el1_scalar_access`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/kernel-el1/native/el1_bindings.c) → [`scalar_access`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/scalar.h) → Rust `resolve` | Compare split accesses and faults. Resolve both parts before writing. Keep address translation, interrupt masking and fault recovery inside their hardware boundaries. |
| [AIR](rust-retirement.md#graphics-and-diagnostics) | [Block walk](../crates/graphics-air/src/llvm/ir/flow.rs) → [`pectin_air_emit_instruction` and `pointer_query`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c) → [`mf_air_query_pointer`](../crates/graphics-air/src/llvm/pointer.rs) | Group pointer-phi decisions and compare serialized NIR before optimization. Preserve Mesa hash lifetimes, LLVM handles and builder position. |
| [Shadow copies](rust-retirement.md#graphics-and-diagnostics) | [`pectin_copy_shadows`](../crates/graphics-compiler/src/shadow_ffi.rs) → [`rp_copy_step`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) → `pectin_pass_receipt` or `pectin_shadow_finish` | Move copied state and decision order together. Keep lock ownership, storage waits and queue mutations explicit. Replay [shadow](https://github.com/nikhil-pandey/pectin/tree/4c52276124de0854527a9916c30c45bd882a2e2b/tests/graphics/shadow) and [pass](https://github.com/nikhil-pandey/pectin/tree/844f343917ed950db0ee229b1a8a35eac318ea21/tests/graphics/pass) parity. |
| [Compositor](rust-retirement.md#graphics-and-diagnostics) | [Upload allocation](../crates/graphics-compositor/src/storage_ffi.rs) → [`wait_slot_locked`](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/compositor/mfws.c) → [`pectin_wait_slot`](../crates/graphics-compositor/src/flight_ffi.rs). The native operations table also points to [Rust V3D waits and sync](../crates/graphics-v3d/src/iokit/ffi.rs). | Trace held buffers and queue borrows through failure callbacks. Keep initialized lock storage in [the stream adapter](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/crates/graphics-compositor/native/stream_abi.c). Rust manages the semaphore and launches the native worker. |
| [V3D shader and tracing](rust-retirement.md#graphics-and-diagnostics) | [`pectin_half_use`](../crates/graphics-v3d/src/shader/nir.rs) → [`pectin_half_any_use`](../crates/graphics-v3d/native/mfv3d_shader_abi.c) → `pectin_half_use`. [Device tracing](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/crates/graphics-v3d/native/mfv3d_device_abi.c) calls back to `mf_perf_tracing` and `pectin_v3d_trace_append`. | Keep private NIR iteration and variadic formatting native. Check traversal depth, instruction order and bounded trace length before changing either callback. |
| [Metal texture pitch](rust-retirement.md#metal) | [Rust image layout](../crates/graphics-metal/src/texture.rs) → [device-selected](../graphics/metal/device.m) `mfrp_zs_pitch` or `mfrp_s8_pitch` → [`pectin_pass_pitch`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) → [Rust stencil pitch](../crates/graphics-compiler/src/pass.rs) → V3D `mf_surface_uif_size_fmt` via `rp_formats` | Share the pitch calculation across Rust owners. Compare single and combined planes, tiny mips, 4× samples and both architectures. Keep selector dispatch and texture ownership in Objective-C. |
| [GPU diagnostic](rust-retirement.md#graphics-and-diagnostics) | [Rust harness](../crates/tools-gpu-test/src/ffi/device.rs) → [`pectin_gpu_begin`, `pectin_gpu_draw`](../crates/tools-gpu-test/native/gpu_test_abi.c) → Rust `mf_job_*` | Job validation is direct at `ddd41393`. Separate draw defaults from native record construction. Preserve signal recovery and the independent [command decoder](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/graphics/command_decoder.c). |

The I²C row shows the baseline. The [updated header transaction](../crates/driver-i2c/src/transaction.rs)
computes timing directly. The header object now requests only `pectin_i2c_transfer` from that crate.
At `2dd6628`, the [camera master](../crates/driver-camera/src/i2c.rs) also started calling the
[shared library](../crates/driver-i2c-timing/src/lib.rs) directly, removing the final two timing calls in C++.

The GPU submission row also describes the baseline. The [current submission](../crates/driver-gpu/src/submission.rs)
resolves the range through the [Rust memory index](../crates/driver-gpu/src/memory.rs). Native callbacks
read the buffer bounds and check ownership under the lock. Range containment alone cannot grant access.

### Objective-C message dispatch

[Recorded invocations](issues/fixed/128-metal-recording-reentry.md) can enter another Rust-backed
method without a visible call between Rust symbols. In both diagnostic modes, inspect unoptimized
Objective-C LLVM IR. Follow callback arguments and tables through native functions to selector loads
and Objective-C retain and release operations. Resolve each selector reference to its method name.
Compare names with the device's implementation list, then check the actual receiver and dispatch site.
Review invocation forwarding and destructors separately. Table membership alone overcounts callers.

| Revision | Observed route through the native object | Where the messages run |
| --- | --- | --- |
| `59b3f021` | Recorder operations reach `invokeWithTarget:`. The queued runner can also create and end an encoder. The stream table reaches `endEncoding` and `rvCommit`. | While Rust is replaying a recording or processing a stream record. |
| `f7a7db80` | The [command runner](../crates/graphics-metal/src/recording_ffi/commands.rs) asks for an atomic event value. A [cursor](../crates/graphics-metal/src/recording.rs) supplies batches and reset counts. | Application and parallel encoders execute between calls. WindowServer still supplies a commit callback. |
| `c0288bd8` through `3854e084` | The [stream worker](../crates/graphics-compositor/src/stream_ffi/replay.rs) returns a record and receives its result on the next call. | The native pthread entry owns the autorelease pool and sends the messages after Rust returns. The launcher passes that entry to the OS. |

The current ARM64 build after `3b4a9627` found the same 23 matching names in each mode. Six roots
reached 62 distinct selector and lifetime names. After excluding the replay and tint thread launches,
only [array length](../graphics/metal/device.m) and [binding type](../graphics/metal/reflection.h)
matched methods on Pectin objects. Both callbacks read framework reflection objects. This comparison
cannot see changes to a receiver at runtime.

At `3854e084` the name comparison found 23 matching selectors in each mode. After separating the
WindowServer thread entry, the remaining names were `arrayLength` on a framework array type and `type`
on a framework binding. Neither receiver is a Pectin command encoder. Capture still uses Foundation
argument accessors and retains. The other release sites operate on a framework binding or run on the
separate tint thread. Inspect the receiver type again if a selector or callback table changes.

### Tracing indirect calls in local builds

Direct symbol checks miss calls made through function pointers. The following locations came from
tracing the Linux ARM64 build at `3a24ab7` and then checking the source. They are a work list.
A callback that performs I/O can itself enter Rust for a separate device operation.

| Caller | Native step | Destination or next check |
| --- | --- | --- |
| Fan, LED, two HEVC calls and four RP1 calls | [Tree view](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/crates/platform-firmware/native/tree.hpp) | At this revision eight discovery calls passed a native lookup that returned to `pectin_wifi_fdt_property`. Share the bounded parser and distinguish absent from present empty properties. |
| [Card inspection](../crates/driver-block/src/gpt/card.rs) | [Controller transfer](../drivers/storage/sdhci/sdhci_bcm2712.cpp) | At `d62631b`, the SD driver began calling retry directly. The one-sector header copy stays native for x18. Preserve the lock, DMA completion and read-back. |
| [SDIO CIS and core discovery](../crates/driver-wifi/src/ffi.rs) | [Backplane reads](https://github.com/nikhil-pandey/pectin/blob/e15c9aa18fd58b4158e490924fdbc2975833e8a3/crates/driver-wifi/native/backplane.hpp) | Trace the CMD52 and CMD53 decisions in `pectin_wifi_direct` and `pectin_wifi_transfer`. Keep the bus transactions ordered. |
| [MSI preparation](../crates/platform-rp1/src/msi.rs) | [Native map](https://github.com/nikhil-pandey/pectin/blob/800585803f207126a06aea142f9aa0c46bccb38a/platform/bcm2712/rp1_msi.cpp) | The mapping invokes `pectin_iokit_covering`. Preserve the first failure and the lifetime of each region. |
| [Compute dispatch](../crates/graphics-compiler/src/compiler_ffi.rs) | [Parameter and view callbacks](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) | Trace `pectin_compute_params` and `pectin_cs_texture` through the locked operation. |
| [AIR](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c) | Instruction emission and value lookup | Check constant tables, inline samplers, pointer offsets and stores. Preserve LLVM operand order and NIR builder state. |

For the driver, disassemble the synthetic ELF and follow function addresses loaded into argument registers
before direct calls to selected Rust symbols. Check each branch from those callbacks against the Rust objects.
For graphics, emit LLVM IR for the three production units with diagnostics off, inlining disabled and `-O0`.
Through `8c618a4` these are `air_entry_abi.c`, `mfcs.c` and `compositor_abi.c`. Before the adapter changes,
the first and last were `air2nir.c` and `mfws.c`.
Follow callback arguments and operation tables back to symbols in the Rust archives. These checks can miss
runtime-selected pointers and can include unused table entries. Confirm each route against its callers.

At `f9ad0b0`, the [firmware reader](../crates/platform-firmware/src/fdt.rs) replaced the first row's
eight return paths. In the synthetic ELF at `cf01bba`, the only remaining direct caller of
`pectin_wifi_fdt_property` is the native Wi-Fi adapter. The synthetic link omits some live Wi-Fi callers.
At `c9dd03b`, the compute row's two calls disappeared from the native object. Compute compilation, shadow
acquisition and backend submission still need review.

At `93af4d5`, [SDIO discovery](../crates/driver-wifi/src/sdio.rs) began constructing CMD52 and CMD53
arguments directly in Rust. The two callbacks now issue complete commands. The synthetic scan at
`a9051bd` found 43 address loads and five possible paths back into Rust, down from 45 and seven.
The remaining roots are RP1 preparation, NVMe unmap, storage inspection, buffered I/O and request issue.

At `a49035a`, the driver scan still found 43 address loads. Four roots remained after RP1 mapping
moved into Rust. They involve storage and NVMe. At `7dbceb6`, a scan of the three mixed graphics
objects found the following possible paths through native code. Counts can include unused table entries.

| Native file | Roots with possible re-entry | Candidate pairs |
| --- | ---: | ---: |
| `air2nir.c` | 6 | 24 |
| `mfcs.c` | 36 | 350 |
| `mfws.c` | 0 | 0 |

The compositor's two scoped Mesa builder callbacks still cross the native boundary. The scan does not
resolve every function pointer. For the compiler, start with draw steps, pass completion and submission.

At `a10e5d7`, the driver scan found 35 address loads and only the SD inspection route. NVMe startup
and trim no longer need the board callback for bus addresses. Other NVMe operations still use it.

At `1fe7d57`, the driver scan found two possible routes from 36 address loads. The SD inspection
callback performs [controller I/O](../crates/driver-storage/README.md#inspecting-sd-startup-media).
The other route reached the NVMe trim and address helpers. The scan can miss callback tables, including
the new scatter operations. At `3c7466d`, all six AIR roots above had lost their argument callbacks.

A separate check found **three same-crate calls through C calling conventions** at `3c7466d`.
The compositor's clear operation used `pectin_hardware_clear` and `pectin_submit_draw` internally.
Selective flush called `pectin_order_flush_for`. These calls need ordinary Rust helpers even where the
compiler inlines them. To reproduce, set `RUSTFLAGS=--emit=mir` on a locked offline Cargo workspace check
with `--all-targets`. Compare direct call destinations in the generated MIR with the crate's
`extern "C" fn` declarations. Check module paths and conditional compilation before counting a match.
Inspect function pointer conversions separately. A named callback can be required by a native library.

At `9051c75`, the [frame](../crates/graphics-compositor/src/drawing_ffi/frame.rs) and
[flush](../crates/graphics-compositor/src/order_ffi.rs) callers used ordinary Rust functions.
Only the comparison build exports the hardware clear and selective ordering wrappers. Native draw
callers still need `pectin_submit_draw`. In both the default and all-feature checks, 110 MIR files
covered 52 packages. The 22 remaining matches by short name were distinct functions, including
the provider test callbacks and the similarly named Rust provider operations. Each run also found
45 distinct named C function pointer conversions across six crates. Those require separate tracing.

At `d8f74af`, both MIR runs still covered 110 files and found 45 distinct named conversions.
The native callback scan found 34 possible roots and 333 pairs in `mfcs.c`. Draw encoding accounted
for 35 pairs, down from 43. Check pass completion, shadow copies and submission under the compiler lock.
Neither `air2nir.c` nor `mfws.c` had a reachable pair in this scan. Both still have native calls.
The synthetic driver link again yielded 35 address loads and the one SD inspection route.

At `938a480`, the compiler had 34 possible roots and 324 pairs, with 26 pairs under
`pectin_render_encode`. The other two mixed files had no candidates. The draw path still calls native
code for storage, locks and submission. The compositor lost five callbacks at `211aa1c`. Its
[parked job view](../crates/graphics-v3d/src/compositor.rs) uses a Rust library call.

#### Checking direct calls in LLVM IR

At `d8f74af` and `938a480`, locked offline Cargo builds emitted 110 LLVM IR units across 52 packages in
each of two configurations, default and all features. These builds needed a separate
[stdio adapter](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/tools-cpu-translate/native/host_abi.c). From `15eaedfa` the CPU converter uses
[libc directly](../crates/tools-cpu-translate/src/ffi.rs).

Build the workspace libraries, binaries and tests with `--emit=llvm-ir -Ccodegen-units=1 -Copt-level=0`.
Include the Metal device and its unit target separately. Collect unmangled function definitions in the
project units and match them against named `call` and `invoke` destinations, including same-unit calls.
Verify each match in the linked product. Indirect calls and target-specific code need separate review.

At `d8f74af`, both matches in each build were the Metal tool's
[layout call](../crates/graphics-metal/src/nir/compiler.rs). The tool links
[its C helper](../crates/graphics-metal/native/fixed.c) under the same name as a separate compiler function.
At `938a480` the compiler export was gone. Neither configuration had a matching direct call. The MIR
scan still reported 45 named C function pointer conversions.

At `d45e1ed`, the same 110 units in both configurations still had no matching direct calls.
The `mfcs.c` scan found 30 possible roots and 307 pairs, down from 34 and 324. The draw path now
reaches the entire completion table, even when it uses only the split actions. Check actual callers
before counting paths as active. The two other mixed units again had no candidates.

At `e00e009`, both LLVM scans of 110 Rust units across 52 packages again found no direct calls to
Rust-defined C symbols. The mixed object scan found 29 possible roots with 295 pairs for `mfcs.c`
and none in `air2nir.c` or `mfws.c`. The first figure includes callback table entries that need
individual review. Queue ownership and pipeline lifetimes still cross the native boundary.

At `e0c0164`, both direct call scans again found zero pairs across 110 units in 52 packages.
The mixed compiler scan found 31 possible roots and 253 pairs after the buffer release change.
The new cache and release entries reach V3D destructors. Neither of the other mixed units had a pair.

#### Cross-file callbacks

The per-file search cannot see a formatter or callback implementation in another object. Join the
unoptimized call graphs of the three AIR adapters, four V3D adapters, compositor, compiler and Metal device.
Include global initializers. Trace the two arguments of `mfrp_set_shared_jobs` to their stored pointers
and the surface marker from `mfrp_track_output` to `rp_mark_output`. Repeat with diagnostics off and on.
Each row counts distinct Rust entry and destination pairs in each build. A shared table can expose a
callback to an entry that never invokes it. Inspect the selected field before treating a pair as a call.

| Through | Entry points | Possible pairs | What changed |
| --- | ---: | ---: | --- |
| `7522e7b`, `e59c18d` | 15 | 39 | The half-width and conversion hooks now enter Rust directly from Mesa. Worker registration still uses pthreads. |
| `5dbb52e`, `0f26913` | 13 | 35 | Compositor events no longer call the C variadic formatter. |
| `0a40c38` | 13 | 29 | Compiler tracing also calls the Rust recorder directly. |
| `b794df3` through `02acd31` | 0 | 0 | Shared submission, receipt retirement and damage tracking use Rust calls. |

At `06ca2a7`, production stopped registering `mfws_call_shared`, `mfws_submit` and `rv_sd_region`.
The [compiler](../crates/graphics-compiler/src/pass_ffi/pending.rs) shares the same damage table and
OS lock as the [device](../graphics/metal/device.m). At `7a12b7d`, `mfws_call` became a compiler
comparison entry, and `pectin_damage_region` a compositor comparison entry. Keep the four remaining
device damage imports for native break, draw, take and eligibility requests.

At `0a40c38`, 13 candidates led to `mfws_submit`, three to `mfws_call` and 13 to
`pectin_damage_region`. Follow the [registration](../graphics/metal/device.m),
[pass completion](../crates/graphics-compiler/src/pass_ffi/finish.rs) and
[retirement](../crates/graphics-compiler/src/pass_ffi/pending.rs) together.
The scan does not resolve arbitrary indirect dispatch or Objective-C selectors.

#### Native function arguments

Extend the [ten-unit graph](#cross-file-callbacks) to follow global symbols passed as arguments to
native functions. For example, `cs_cache_step` invokes a Mesa pass that calls `lower_instr`. The
previous check followed the call to Mesa but missed the supplied visitor. Repeat with both diagnostic
settings and count each Rust entry and destination once. Both settings gave the same results.

| Revision | NIR pass candidates | Worker starts | Event wakeups | Total |
| --- | ---: | ---: | ---: | ---: |
| `52f6c4d`, `c9d20ca` | 61 | 22 | 3 | 86 |
| `cdeafd3` | 33 | 22 | 3 | 58 |
| `a430ec7` through `869e997` | 42 | 24 | 3 | 69 |
| `358342c` | 32 | 24 | 3 | 59 |
| `6a21f52` | 32 | 24 | 0 | 56 |
| `90a13a6` | 28 | 24 | 0 | 52 |
| `b754899` through `182380a` | 0 | 24 | 0 | 24 |
| `892e35f` through `c9a3b77` | 0 | 28 | 0 | 28 |

At `182380a` the stream calls `dispatch_once_f` and `pthread_create` directly. At `892e35f` the
[tint worker](../crates/graphics-compositor/src/stream_ffi/tint.rs) accounts for 16 possible pairs.
The shorter graph finds three of them from the thread entry, for device transfer, wait initialization
and the next wait. The wider graph adds draw and handoff operations. Eight pipeline and four vertex
pairs complete the 28. The OS starts a worker on a separate thread. No synchronous Rust visitor is
needed during these launches.

At `a430ec7`, `pectin_pipeline_unsampled` gained the variant operation table. The new query may trigger
translation and prediction, exposing nine candidate NIR pairs and two worker pairs. At `479a9c7` the
[texture traversal](../crates/graphics-compiler/src/nir_ffi.rs) removed ten candidate NIR pairs.
The visibility backend at `358342c` required a separate check of the device operation table.
At `6a21f52` the [command runner](../crates/graphics-metal/src/recording_ffi/commands.rs) began
returning a wait request to the caller. This removed the three paths back through `rv_q_wake`.
After `663e99d` the NIR pairs covered four
possible callers of seven helpers for fragment values and configuration, XR, point coordinates and
base vertex.

The [texture port](../crates/graphics-compiler/src/sampling_nir/lower.rs) combines decisions once
split across scalar exports. At `51fc9fe` the [fragment instruction cursor](../crates/graphics-compiler/src/render_ffi/variants/instructions.rs)
removed the last 28 candidates in this particular graph. The 24 worker starts comprise 12 tint, eight
pipeline and four vertex pairs.

Also inspect the arguments of indirect calls in Rust IR. Count a pair when an indirect call or invoke
receives a named Rust function pointer. In each of the default and all-feature builds, 116 units across
54 packages contained six such pairs at `b754899`. At `9dd5442` the workgroup walk, uses, operands and
TMU scan moved to explicit records. At `750e2e9` two pairs remained in compositor shader construction.
Separately check named native calls, including V3D half-width and widening passes. Direct calls across
exported Rust symbols had zero matches in both profiles. None of these scans resolves arbitrary tables.

At `87bb0ca` the [compositor](../crates/graphics-compositor/src/pipeline_ffi.rs) stopped passing the
two emitters through its native operation table. At `fffc36e` neither V3D conversion pass supplied a
Rust visitor. Inspect non-call uses too. Collect addresses of defined project functions in LLVM IR
stores and globals, demangle names and match each use to its caller and native consumer. Review
operation tables separately from instructions that store a function address.

| Direct function address stores in 116 units | GPU emitters | VideoToolbox | Total in each feature build |
| --- | ---: | ---: | ---: |
| `5dd277d` | 7 | 4 | 11 |
| `6a50233` | 0 | 4 | 4 |

The [GPU tool](../crates/tools-gpu-test/src/ffi/nir.rs) selected five fragment and two compute emitters
through temporary values. At `6a50233` the only remaining stores in this scan are the two provider factories,
software completion and memory release. Check the actual framework registration separately.
Worker starts, dispatch callbacks and pointer tables require their own inventory.

In both builds at `4d547ee`, the [device initializer](../crates/graphics-v3d/src/device_ffi.rs) passes
`pectin_drm_ioctl` to Mesa's `v3d_get_device_info`. Mesa owns the synchronous probe and expects a DRM
callback with no context argument. The probe lock protects the device pointer until Mesa returns.
The [built-in tables](../crates/graphics-v3d/src/abi.rs) select ordinary Rust functions by table identity.
Preserve the ABI for external clients that copy a table and supply different operations.
The [HEVC engine](../crates/hevc-videotoolbox/src/engine_ffi.rs) passes `work` to `pthread_create`.
These native consumers are visible in function address uses outside the four stores.

- At `cdeafd3` the tint worker accounts for 12 pairs. The pipeline and vertex workers account for seven and three.
  These paths start a separate thread. A table reference alone does not prove the caller launches it.
- The [Metal event callback](../graphics/metal/device.m) can request another queue scan. On a running
  queue, `rv_q_run` sets the kick flag and returns before executing another command.
- A native import count excludes callbacks provided by address. At `cdeafd3`, 184 of the 241 graphics
  names had direct imports from the 12 native objects in both architectures and diagnostic modes.
  Check comparison, standalone, external library and address-only consumers before dropping any export.

#### Driver callback tables

**December 30, 2026 · `c5ff5ef` and `572f1ee`.** Both driver archives now call the
[channel](../crates/platform-mailbox-channel/src/channel.rs) as a Rust library. `pectin_mailbox_exchange`
replaces the two exported FIFO functions. The 47 translation units contain no candidate return to
Rust at `-O0`. The optimized scan still associates four disk operations with keystore metadata.
The keystore borrows data only. At `572f1ee`, a separate check of 34 linked callback addresses
found no return to Rust. The [SD callback](https://github.com/nikhil-pandey/pectin/blob/18b1e532f91c0fc2e38042fb37770782132b15b3/drivers/power/act_led.cpp) acquires the published
levels and writes the selected value through the GPIO lock. These checks cannot rule out every
indirect call.

**December 29, 2026 · `0d3b850`.** Include structures passed by value. Trace `insertvalue`,
`extractvalue`, aggregate loads and `memcpy` back to each initializer across translation units. The
earlier pointer scan missed [the RTC mailbox](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) passed as two
pointers in one argument. The 35 address loads in the linked driver also miss those edges.

| Source at this revision | Native step | Rust destination |
| --- | --- | --- |
| RTC `sample`, `inspect`, `charge`, `begin`, `store` | `rtc_mailbox` sender → `call_property_locked` | `pectin_mailbox_drain` and `pectin_mailbox_send` |
| `pectin_mailbox_single` | `display_word` sender → property transport and reply validation | Both FIFO calls and `pectin_mailbox_frame` |

Both scans identified the ten RTC pairs. With production optimization the 47 driver units also exposed
the three display pairs and the four unrelated keystore metadata addresses described below. Other
senders can hide a function pointer behind a second pointer. Inspect caller arguments before claiming
complete coverage.

At `e00e009`, a second pass over the 47 C++ units in the synthetic build accounted for tables the
address-load scan can miss. Emit LLVM IR with the [driver flags](../kernel/interfaces/build.py) and
again at `-O0`. Follow function addresses from arguments, constant tables and stores to local records.
Trace the native functions they name to the first Rust export on each path. Check the actual parameter
types, field selection and control flow before treating a candidate as a call. This scan can miss
indirect calls and can combine mutually exclusive paths.

The ordinary optimization flags gave 767 call sites for 460 Rust functions. Of 39 candidate callback
interfaces, five appeared to reach Rust again. Exclude `pectin_keystore_recovery`. It borrows metadata
pages and generations, and the [caller](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/kernel/runtime/nvstore_ean.cpp) passes a field of a larger
record containing unrelated disk operations. Both builds identify these four other routes.

| Entry | Candidate destinations | First operation to check |
| --- | ---: | --- |
| `pectin_nvme_start` | 7 | [Status polling and queue preparation](../drivers/storage/nvme/nvme_bcm2712.cpp) |
| `pectin_sdhci_negotiate` | 18 | [Host control and clock selection](../drivers/storage/sdhci/sdhci_bcm2712.cpp) |
| `pectin_storage_inspect` | 17 | [Synchronous card reads and recovery](../crates/driver-storage/README.md#inspecting-sd-startup-media) |
| `pectin_storage_issue` | 32 | [SD and NVMe transfers](../crates/driver-storage/native/storage.hpp) |

At `48fbc1f`, the same table scan found 71 possible pairs across those four routes. The controller's
startup path now has five, all through command submission. SD negotiation has 17. The clock calculation
is direct during negotiation. The controller still calls `pectin_sdhci_internal_clock` when recovery
initializes the card at 400 kHz. The two storage routes still have 17 and 32 pairs. Trace the candidate
through its actual owner before changing a controller. Both LLVM direct call scans again found zero
pairs in 110 units across 52 Rust packages.

At `326e738`, both modes found 66 candidates after the same metadata exclusion. Neither
`pectin_nvme_start` nor `pectin_nvme_admin` returned to Rust through a native operation.
Negotiation and inspection still have 17 candidates each and block submission has 32. The
linked image alone shows 35 address loads and only the inspection route. Check the tables too.
The direct LLVM scans of default and all-feature builds found zero pairs across 110 units.

At `038f707`, all 17 possible negotiation returns used a single card verification callback. At
`60e328f`, both driver modes showed 29 pairs after the metadata exclusion. Negotiation and inspection
each reach `pectin_sdhci_retry`. That entry has 11 candidates through transfers or reinitialization.
Block submission still has 16 through SD and NVMe. These counts stop at the first Rust function.
Consolidating operations can move an edge to a new caller even as the total falls.

At `057a8de` and `5e98037`, the driver scan found 39 pairs after the same metadata exclusion.
Negotiation now uses retry in Rust. Both entries receive the same operations table, so both now
reach the same 11 candidates. At `274b010`, two transfer helpers left each set. Both configurations
reported 35 pairs. Negotiation and retry each have nine destinations through `init_card_locked`.
Inspection has one and block submission has 16. The direct scans still found zero pairs.

At `cf1ce10` and `28024b1`, both modes had 27 possible pairs after excluding the same metadata.
At `cf2a955`, all ten pairs from SD negotiation and retry disappeared. Of the remaining 17,
one starts at `pectin_storage_inspect` and 16 at `pectin_storage_issue`. Following only the 35 address
loads in the linked object found the inspection route alone. Keep checking the callback tables too.

At `460c128`, the same table scan found 16 pairs. At `d62631b`, the inspection route was gone and
only 15 remained after excluding the keystore metadata. All 15 start at `pectin_storage_issue` and
end in NVMe. The 35 address loads alone yielded no candidates. Manually follow the trim submission
path as well. A scan that misses a registered callback cannot establish its absence.

The two direct scans at `d62631b` included 112 Cargo units from 53 packages plus the Metal device
and its test binary, which have a separate Bazel crate root. Neither scan found a Rust call through
a C symbol defined by Rust.

At `077932b`, the 47 native units built at `-O0` and with production optimizations no longer refer to
`pectin_storage_issue`. [Requests](../crates/driver-nvme/src/ffi/request.rs) enter NVMe directly.
[Interrupts and waits](../crates/driver-nvme/src/ffi/io.rs) share the drain operation. The optimized scan
found four candidate pairs from [keystore recovery](../crates/kernel-keystore/src/ffi.rs) only. Its parameters
are two metadata pages, two generation numbers and a floor. [The caller](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/kernel/runtime/nvstore_ean.cpp)
passes a field beside the disk operations. None of the four functions is passed to recovery.
The unoptimized scan and the separate scan of 35 address loads in the linked image found no candidates.

### Boundaries that still have native consumers

- **Hardware.** The Rust driver objects have no unresolved functions. Callbacks still carry
  [controller writes and completion waits](../crates/driver-nvme/native/nvme.hpp),
  [SDHCI recovery](../crates/driver-sdhci/native/command.hpp),
  [storage transfers](../crates/driver-storage/native/storage.hpp) and
  [DDC access](../crates/driver-display/src/edid_ffi.rs).
  Check buffer initialization, lock scope, callback lifetime and failure order at both ends. For example,
  moving an NVMe retry decision leaves volatile completion reads, barriers and doorbells with the controller.
- **CPU.** At the baseline `platform.elf` retains ten [EL1 C functions](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/kernel-el1/native/el1_bindings.c).
  Three cover GIC operations, three cover vector operations and four cover A76 classification, kept slots,
  flag sites and scalar access. The [host translator](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/tools-cpu-translate/native/host_abi.c)
  used a different classification mode and four stdio helpers. Preserve
  [assembly entry and fault intervals](rust-native-audit.md#assembly), EL2 secondary entry, the Rosetta
  continuation and live floating-point registers. Check both images and QEMU.
- **Graphics.** Keep [LLVM passes and generated Mesa builders](rust-native-audit.md#shader-translation-and-compilation),
  the [fixed shader compiler](../crates/graphics-metal/native/fixed.c) and the
  [Metal device](../graphics/metal/device.m) tied to the SDK interfaces they use. Trace Objective-C selectors,
  blocks, resource lifetimes and submissions separately from portable rendering decisions. Recheck both the
  shader records and the signed bundle after a link change.

## Test dependencies

At the baseline each of the three [host profiles](rust-migration.md#validation-at-f9007ad) passed 271 targets.
The **164 external targets** comprised 58 matched native and Rust pairs, 46 parity targets and two single
checks. The release [`texture_access`](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/tests/graphics/test_texture_access.c) binary contains
`pectin_base_copy`, `pectin_raster_reads` and `pectin_record_fetch`. [`gpu_service`](https://github.com/nikhil-pandey/pectin/blob/52fa48dac0846fc685eb860e32ca7a2225597fbc/tests/drivers/gpu_service_test.cpp)
checks a native class. The other targets were 44 Clippy, 44 rustfmt and 19 unit targets containing 95 Rust tests.
Sanitizers covered native callers. Rust instrumentation remained open.

| Consumer at `9c4c52b` | What the test actually needs |
| --- | --- |
| [CPU programs](../tests/cpu/BUILD.bazel) | [Ten hosted EL1 exports](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/crates/kernel-el1/src/host.rs) cover three IRQ and load decisions, three flag and rounding helpers and four floating-point helpers. [Three hosted EL2 exports](../crates/kernel-el2/) cover power, wake and reporting. The CPU and Rosetta comparisons use these C entry points. The live images have separate entry paths. |
| [HEVC tests](../tests/hevc/BUILD.bazel) | The [decoder library](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/crates/hevc-decoder/BUILD.bazel) excludes ten decoder exports and `pace_{seen,took,wants}`. The native tests use the static library and the separate `contexts` target exposes `pectin_test_contexts`. The direct [pacing case](../crates/hevc-bitstream/src/pace/tests.rs) omits the extra 4,096 pictures in the comparison. Keep that workload and the scripted provider and session targets accounted for. |
| [V3D fixtures](../crates/graphics-v3d/BUILD.bazel) and [AIR fixtures](../crates/graphics-air/BUILD.bazel) | Trace `backend_test`, `iokit_test`, `reflect_test` and `bc_test` separately. The [queue](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/graphics/test_queue.c) reads `pectin_v3d_writer_count` only in the test build. Retain the private state check, NIR comparisons and the native stream ThreadSanitizer run. |
| [Metal packaging](rust-retirement.md#metal) | At the baseline `slice_rust` called `pectin_test_metal_{page,segment,slice}` through a test-only archive. The production `prepare-slice` executable used safe Rust directly. Moving fixture assertions to Rust can retire all three exports independently of the Objective-C device interface. |
| [Driver workloads](#hosted-helpers) | The [power cases](../crates/driver-power/src/tests.rs) exercise Rust directly. At `2425270` the [RTC formatter](../crates/driver-rtc/src/tests.rs) and [firmware simulation](../crates/driver-rtc/src/tests/firmware.rs) also use ordinary Rust calls. The native fixture checks the ABI. |

## Reproduce the inventory

Use products from **one revision** with matching toolchain, architecture and profile. To reproduce these
tables, run the builds on `9c4c52b`. For a later port, use the matching revision throughout. Keep the two driver
directories separate and snapshot the paths from each build before another configuration changes the Bazel
symlinks. Use the [local 26B131 build](runtime.md#build-and-verify) for full objects and the ARM64 Metal
bundle. Follow the [CI configuration](../.github/workflows/ci.yml) for the synthetic build and the Apple
silicon test profiles. Keep private inputs and outputs local.

```sh
git diff --stat f9007ad 9c4c52b
git grep -n 'extern "C" {' 9c4c52b -- 'crates/*/src/*.rs'
git grep -n 'extern "C" fn(' 9c4c52b -- 'crates/*/src/*.rs'
bazelisk test --config=ci --config=release --nocache_test_results //crates/...
python3 kernel/interfaces/build.py --compile-only --synthetic-kpi --build-dir build/ffi-synthetic
```

1. **Collect driver sets.** Use the `crates` tuple in `build_rust_objects`. Replace hyphens with underscores
   to find the 27 object stems and the corresponding `libpectin_<stem>.a` files. For each configuration,
   take the other `.o` files as callers, excluding `driver_wifi_abi.o`. Read imports with `llvm-nm -ju`
   and definitions with `llvm-nm -jg --defined-only`. Match whole names against `^(pectin|hfe)_[A-Za-z0-9_]+$`.
   This excludes archive member headings. Deduplicate the names. Check that each archive's intersection with
   caller imports equals the matching relocatable object's global definitions.
2. **Inspect linked code.** Intersect each selected set with `llvm-nm` output on `pi5_kext.elf` and
   `pi5_kext_SYNTHETIC_DO_NOT_DEPLOY.elf` respectively. Count `T` and `R` separately. In
   `llvm-objdump -d --no-show-raw-insn`, count only `b` and `bl` with an exact symbolic destination in the
   selected set. Exclude offsets, conditional branches and indirect calls. Look at each calling object again
   when more than one caller imports a name.
3. **Inspect Mach-O archives.** Strip one leading underscore on Mach-O names. To avoid processing unrelated
   Rust toolchain bitcode, list members with `ar -t` and inspect each `pectin*.o` member with
   `ar -p "$archive" "$member" | llvm-nm -jg --defined-only -`. Use `-ju` for imports. Union each archive's
   definitions and subtract them from its imports. For hosted driver exports, use the same whole-name filter
   as in step 1. Compare with the freestanding archives and subtract the union of both driver selections.
4. **Check tests.** Select the 45 passing `_rust` targets in `//tests/drivers` and `//tests/wifi` from the
   release log. For the three script targets, inspect their five binaries instead. These are
   `hdmi_kms_host_rust{,_forced}`, `nvstore_host_rust` and `startup_host_rust{,_addon}`.
   Intersect exact branch destinations from step 2 with the hosted definitions. Count distinct names once
   across executables and count branch sites separately. Check data references and callback registration in
   source. Search [the standalone suites](../Makefile) and included fragments before concluding a name is unused.
5. **Check the ARM64 plug-in.** Use the eleven native objects in `build/graphics/out/obj` plus
   `device.arm64.o` and `hevc_provider_spi.arm64.o` in `build/graphics/PectinMetal`. Select only the seven
   Rust archives in the [bundle table](#metal-bundle). Use ordinary C identifiers matching
   `^[A-Za-z][A-Za-z0-9_]*$` after removing the Mach-O prefix. Intersect native imports with each Rust
   definition set, then Rust imports with native definitions. Check both sets against
   `llvm-nm -j --defined-only build/graphics/PectinMetal/device.arm64`. Omit `-g` for the final image because
   the linker hides internal symbols. Follow registration tables, callbacks and same-crate declarations in
   source even if the linker resolved them within an object.
