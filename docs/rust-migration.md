# Pectin Rust migration

[Progress](#whats-migrated) · [Next work](#next-work) · [End state](#recommended-end-state) ·
[Roadmap](#migration-roadmap) · [System checklist](#system-checklist) · [C map](#migration-order-and-file-map) ·
[Driver and Metal map](#driver-and-metal-source-map) · [Phase 22](rust-retirement.md) ·
[FFI inventory](rust-ffi.md) · [Latest evidence](#darwin-storage-startup-and-radio-fixtures)

## Non-negotiable rules

1. **Bazel owns every new crate.** Add its Bazel build and applicable test targets in the same change. Cargo provides
   workspace metadata, dependency resolution and editor support. A Cargo-only build does not qualify a port.
2. **Keep `crates/` flat.** Put each first-party Rust package in `crates/<subsystem>-<component>/`. Nest modules
   inside the crate. Move functionality as it is ported. Create no empty crates or nested workspaces.
3. **Preserve behavior.** Scope each port to the implementation in its file map and the wiring needed to consume it.
   Preserve native interfaces and keep source moves separate from language changes. Defer features, performance
   work, unrelated cleanup and redesigns.
4. **Fix only proven bugs that must be resolved to complete a correct port.** Isolate the fix from the translation.
   Record defects and suspected regressions in the [issue tracker](issues/README.md) as soon as you find them,
   including findings deferred beyond the port. Include the evidence and next check. Never silently change a
   test expectation, hash or ABI.
5. **Preserve the tests and run them against Rust.** Keep existing fixtures, inputs, assertions and hardware probes.
   Change only the wiring needed to exercise the replacement. Preserve implementation-specific checks in Rust when
   the original test cannot reach them through the public interface. Preserve the independent checks when moving a comparison.
6. **Maximize legitimate cache reuse.** Pin toolchains, declare precise inputs, keep actions deterministic and share
   eligible results through BuildBuddy. **No PR gate may populate a shared cache**, including same-repository PRs,
   retries and merge checks on untrusted revisions. Only trusted post-merge builds may publish shared results.
7. **Give each component one home.** Follow the [repository layout](#repository-layout) for new development.
   Use Rust for new application logic, including tools and diagnostics. Use Bazel for build steps. Keep native
   configuration formats and isolate any code that requires another language at the verified interface.
8. **Keep the checkout self-contained.** Preserve attribution and packaged notices. Keep private references, credentials,
   Apple media, firmware, local inputs and lab data out of Git and shared build services.
9. **Use safe Rust by default.** Keep algorithms, parsers, state machines and policy free of `unsafe`. Only a verified
   interface requirement can justify an exception. Follow the [Rust safety rules](#rust-safety) before adding one.
10. **Remove superseded C and C++ with each port.** Apply [Phase 22](rust-retirement.md) to every consumer,
    including tests. Move existing workloads to Rust, retaining independent expectations and verified ABI checks.
    Remove obsolete implementations, comparison branches, fixtures, headers, exports and dependencies together.
    Keep provenance, licensing and the last source revision in the file map. Record hardware evidence separately.
11. **Run all Pi hardware checks last.** Complete the entire code migration, host checks and production integration
    first. Record pending workloads as you port each component. Keep hardware-dependent sign-off open until the
    [final Pi pass](../tests/pi/README.md#reference-board-verification-matrix).

## Scope and status

### What's migrated

The production build uses Rust across the original C map, driver policies, part of the Metal device and the
boot image builder. Source builds use Rust for GPT, BOOT files, xART fields, write planning
and fresh runtime receipts.
**C and C++ still ship.** The maps track specific operations in mixed files. Phases 1–21 describe the porting order.
**Phase 22 runs continuously** as consumers move. Neither the file count nor the phase count measures engineering effort.

**January 2, 2027 · [through `3e51b0ea`](#sensors-clocks-and-metal-fixtures) · macOS 27.2.1 (26B131) target**

| Measure | Current evidence |
| --- | --- |
| Rust integration | [38/38 original C paths](#migration-order-and-file-map) have Rust implementations wired and host verified. |
| Host deprecation | [38/38 original C files](#baseline-and-counting-rules) have no production source consumers. All 38 have been deleted, including the comparison copies. |
| Final retirement | [2/38 retired](#host-comparisons-and-retired-dependencies). The host translator and V3D simulator need no Pi. The other 36 await the final hardware pass. |
| Native adapter moves | 9/9 relocated. Three remain from this set. EL1, AIR primitives, the V3D job, device and IOKit adapters and the compositor stream adapter have moved to Rust. |
| C++ and Objective-C | [Driver and Metal policies](#driver-and-metal-source-map) ship through Phase 20. Further portable work remains in mixed files. No reference Pi sign-off or retirement recorded for these groups. |
| Rust workspace | 55 packages and 1,434 Rust files, including tests |
| Local builds | At `3e51b0ea` [Linux ARM64](#sensors-clocks-and-metal-fixtures) built 361 targets per profile, 341 with nightly Rust ASan and 39 freestanding. Both synthetic configurations linked. |
| Tests | Last executed [Linux ARM64 suite](#sd-requests-blur-and-texture-transfers) at `d62631b` covered 269 targets. The [previous Mac run](#integrated-checks-and-open-gates) covered 281 targets per profile. |
| Driver interfaces | At `3e51b0ea` eight archives exposed [232 hosted and 398 freestanding names](rust-ffi.md#current-interfaces). Both synthetic links retained 328 functions. Native Wi-Fi still needs the kernelcache. |
| Hardware | 0/36 verified on the reference Pi. Earlier login and SSH ran on a 4 GB Pi 5. The [8 GB Pi 5 workloads](../tests/pi/README.md#reference-board-verification-matrix) follow all code migration and host checks. |

For the original C map, integration is **100%**, exclusion from source builds is **100%** and final retirement
is **5.3%**. These percentages share a denominator of 38. They exclude the C++ driver, Objective-C and host
tool maps, where one operation can span several files. Keep the [direct call scan](rust-ffi.md#checking-direct-calls-in-llvm-ir)
separate from the [callback review](rust-ffi.md#tracing-indirect-calls-in-local-builds). A clean symbol scan
can still miss Rust calls through a native function table.

Update this snapshot, both diagrams and the [integration record](#integration-and-test-record) for each change.
Keep the older results with their revisions. Count each overlapping file once within its original map.

| Phase | Host-verified scope | Next check or remaining work |
| --- | --- | --- |
| 0 | Bazel and Cargo workspace, lint, host profiles and freestanding builds | Run the synthetic driver job on hosted ARM64 and qualify Rust instrumentation on macOS |
| 1–4 | HEVC pacing, commands, decode and the ARM64 VideoToolbox provider with direct Rust sizing, FIFO validation, register plans and session calls | Live provider callbacks, playback, seek and teardown on the Pi |
| 5–8 | V3D shader traversal, timing, cache files and teardown, stream synchronization and scheduling, AIR translation and shader lifetime, visible functions, bindings, phi storage, control flow and resource operands, compute variants, timing, shared texture binding and transfers, render state, bounds, uploads, pass creation and admission, buffer reuse, pipeline lifetimes, variant selection and vertex reuse, sampler and attachment plans, deferred copies, compositor entries and setup, client textures, draws, mapped writes, pipeline compilation, clears, flush timing, blur, pooled targets and recovery, GPU diagnostic lifetime and transfers, shader operands, imageblock guards, pipeline creation, translation and variant publication | Remaining [compiler and compositor logic](rust-native-audit.md), GPU and WindowServer workloads |
| 9 | Host and EL1 A76 instruction selection, EL1 and EL2, kept slots, scalar transfers, FlagM liveness, integer vectors, rounding, floating-point operands, GIC setup and IRQ ownership and Rosetta hook | Live exception paths and translated applications |
| 10 | [Nine native files moved](#phase-10-native-adapters) into five crates | Check remaining consumers of headers and fragments |
| 11–12 | Fan startup, PWM polling and registry reports, sensors, shared RTC, display, board and PMIC mailbox channel, calendar writes, battery reports, button sampling and HID events, governor startup, clock replies, load and rail sampling, LED, identity, RP1 mappings, shared tree reader and firmware replies | [Firmware and power](rust-driver-audit.md#firmware-power-and-expansion), interrupts and register ownership |
| 13–15 | GPIO events and inventory, header bus admission and transfer results, target discovery, PL011 FIFO service, NVRAM, journals, kernel runtime, USB transfer limits and DMA pages, Ethernet PHY and queue operations and Bluetooth startup and serial queues | Device loopbacks, persistence, USB boot, cable changes and pairing |
| 16 | IMX219 mode selection, sensor control, CSI completion, capture sizing, [UVC control and bulk copies](issues/fixed/087-camera-copy.md), HDMI formats, clock readback, stream plans, DMA routing, ring progress, watchdog and PCM clipping, both HEVC address mapping passes, request shapes, reference tracking and session progress | [DMA ownership](issues/open/076-camera-frame-ownership.md), streaming, rate changes and live decode submission |
| 17 | Boot selection, GPT inspection and recovery, scatter and buffered I/O, NVMe initialization, administration, host memory, polling, requests, completion waits, shutdown and trim, SD hotplug, initialization, tuning, recovery, partition reads, raw and mapped I/O | SD, USB and NVMe boot, sustained I/O and [completion ownership](issues/open/073-nvme-polled-completions.md) |
| 18 | EDID discovery, mode lists, boot and runtime timing selection, HDR admission, IOAV records, polling, retraining order, framebuffer reuse, HDMI sink retries and PHY programming, notification clients, scanout latching and redraws, GPU buffer lookup, job validation, cache spans, overlap, paired completion, client accounting, queue replies, direct scanout and recovery decisions | Register sequences, hot-plug, fences and recovery on hardware |
| 19 | Wi-Fi, SDIO discovery and backplane reads, scan matching, join retries, worker scheduling, personal network selection, station records and Skywalk scheduling | Concurrent transmit and retry, firmware startup and reconnect |
| 20 | Inline data, direct draws, render areas, device limits, pipeline admission, blit batches, shared resolve formats, fixed shader keys, uniform IDs, compilation, layout and pin verification, renderer linking and arm64e packaging, heap placement, shader library lookup, buffer, texture and sampler bindings, mirrors, mip selection, layout and transfers, shared stencil pitch, attachments, draw routing, deferred commands, event waits, IOSurface holds, plane layouts, Y′CbCr sampling, display mappings, desktop layers, CPU pixels, blits and triangles, fixed draws, geometry, textures, pass batches and compute, sampler IDs, projection, point and line expansion, WindowServer raster bounds, uniforms, blur and glass, fragment inputs and texture bindings, surface validation, copies, display colors and compute kernels | [Command encoding and resource ownership](../crates/graphics-metal/README.md#device-source-map) |
| 21 | Renderer archives, GPU diagnostic assembly, runtime source keys, download plans, fresh receipt generation, offline Metal, boot logo and CABAC tools, host instruction conversion and direct libc streams, power button bindings, radio and boot records, memory reservations, Stage 1 generation and patch planning, image layout, Apple tree, CHRP v2 bank, GPT, per-drive settings, xART role and checksum, ordered writes and prebuilt ARM input checks | [Publication and packaging](rust-host-tools.md#next-independent-steps) |
| 22 | [Retired dependencies](rust-retirement.md#dependency-changes) in drivers, tools, tests and signed bundles. Removed [all 18 hosted driver helpers](rust-retirement.md#remaining-hosted-driver-helpers) and [ten display helpers](#current-driver-interfaces). | Trace [remaining calls](rust-ffi.md#call-paths-to-review) with each port. Record hardware sign-off separately. |

### Source and test inventory

The January 2 removal pass starts at `8b9bac3b`. At `93653ac9`, 47 translation units and 31 headers or
fragments had left the tree. The C and C++ columns include native adapters. The fragment count combines
`.h`, `.hpp` and `.inc` without assuming that every included file is executable code.

| Revision and scope | C | C++ | Headers and fragments | Objective-C | Rust |
| --- | ---: | ---: | ---: | ---: | ---: |
| `8b9bac3b` · all paths | 199 | 116 | 596 | 73 | 772 |
| `93653ac9` · outside `tests/` | 36 | 62 | 460 | 1 | 785 |
| `93653ac9` · under `tests/` | 124 | 46 | 105 | 72 | 0 |
| `93653ac9` · all paths | 160 | 108 | 565 | 73 | 785 |
| `520eb57e` · outside `tests/` | 26 | 62 | 441 | 1 | 806 |
| `520eb57e` · under `tests/` | 115 | 37 | 103 | 71 | 0 |
| `520eb57e` · all paths | 141 | 99 | 544 | 72 | 806 |
| `3af8a84c` · outside `tests/` | 26 | 62 | 421 | 1 | 842 |
| `3af8a84c` · under `tests/` | 98 | 32 | 96 | 71 | 0 |
| `3af8a84c` · all paths | 124 | 94 | 517 | 72 | 842 |
| `df9f083f` · outside `tests/` | 24 | 60 | 408 | 1 | 885 |
| `df9f083f` · under `tests/` | 82 | 29 | 85 | 71 | 0 |
| `df9f083f` · all paths | 106 | 89 | 493 | 72 | 885 |
| `7fe014b1` · outside `tests/` | 23 | 60 | 391 | 1 | 900 |
| `7fe014b1` · under `tests/` | 72 | 29 | 80 | 71 | 0 |
| `7fe014b1` · all paths | 95 | 89 | 471 | 72 | 900 |
| `8d8e538c` · outside `tests/` | 23 | 60 | 391 | 1 | 902 |
| `8d8e538c` · under `tests/` | 71 | 29 | 79 | 71 | 0 |
| `8d8e538c` · all paths | 94 | 89 | 470 | 72 | 902 |
| `820cc334` · outside `tests/` | 20 | 60 | 386 | 1 | 921 |
| `820cc334` · under `tests/` | 58 | 29 | 70 | 71 | 0 |
| `820cc334` · all paths | 78 | 89 | 456 | 72 | 921 |
| `948b6424` · outside `tests/` | 17 | 60 | 362 | 1 | 941 |
| `948b6424` · under `tests/` | 56 | 29 | 69 | 71 | 0 |
| `948b6424` · all paths | 73 | 89 | 431 | 72 | 941 |
| `f0c38987` · outside `tests/` | 15 | 60 | 354 | 1 | 974 |
| `f0c38987` · under `tests/` | 47 | 28 | 61 | 71 | 0 |
| `f0c38987` · all paths | 62 | 88 | 415 | 72 | 974 |
| `b86840be` · outside `tests/` | 15 | 60 | 353 | 1 | 998 |
| `b86840be` · under `tests/` | 34 | 26 | 61 | 71 | 0 |
| `b86840be` · all paths | 49 | 86 | 414 | 72 | 998 |
| `80058580` · outside `tests/` | 15 | 59 | 352 | 1 | 1,016 |
| `80058580` · under `tests/` | 29 | 26 | 51 | 71 | 0 |
| `80058580` · all paths | 44 | 85 | 403 | 72 | 1,016 |
| `4f584496` · outside `tests/` | 15 | 57 | 348 | 1 | 1,035 |
| `4f584496` · under `tests/` | 23 | 25 | 46 | 71 | 0 |
| `4f584496` · all paths | 38 | 82 | 394 | 72 | 1,035 |
| `48ec8343` · outside `tests/` | 15 | 57 | 347 | 1 | 1,066 |
| `48ec8343` · under `tests/` | 16 | 25 | 40 | 71 | 0 |
| `48ec8343` · all paths | 31 | 82 | 387 | 72 | 1,066 |
| `844f3439` · outside `tests/` | 15 | 57 | 343 | 1 | 1,095 |
| `844f3439` · under `tests/` | 11 | 22 | 35 | 71 | 0 |
| `844f3439` · all paths | 26 | 79 | 378 | 72 | 1,095 |
| `9d15ab38` · outside `tests/` | 15 | 57 | 340 | 1 | 1,148 |
| `9d15ab38` · under `tests/` | 7 | 20 | 29 | 71 | 0 |
| `9d15ab38` · all paths | 22 | 77 | 369 | 72 | 1,148 |
| `10c7539f` · outside `tests/` | 16 | 55 | 336 | 1 | 1,195 |
| `10c7539f` · under `tests/` | 4 | 18 | 29 | 71 | 0 |
| `10c7539f` · all paths | 20 | 73 | 365 | 72 | 1,195 |
| `9325baf2` · outside `tests/` | 16 | 55 | 333 | 1 | 1,213 |
| `9325baf2` · under `tests/` | 3 | 17 | 28 | 71 | 0 |
| `9325baf2` · all paths | 19 | 72 | 361 | 72 | 1,213 |
| `b836665d` · outside `tests/` | 13 | 55 | 330 | 1 | 1,229 |
| `b836665d` · under `tests/` | 3 | 15 | 28 | 71 | 0 |
| `b836665d` · all paths | 16 | 70 | 358 | 72 | 1,229 |
| `b9aeb5d9` · outside `tests/` | 12 | 54 | 328 | 1 | 1,237 |
| `b9aeb5d9` · under `tests/` | 0 | 14 | 28 | 71 | 0 |
| `b9aeb5d9` · all paths | 12 | 68 | 356 | 72 | 1,237 |
| `ebfacc23` · outside `tests/` | 12 | 53 | 321 | 1 | 1,242 |
| `ebfacc23` · under `tests/` | 0 | 13 | 28 | 71 | 0 |
| `ebfacc23` · all paths | 12 | 66 | 349 | 72 | 1,242 |
| `f6a49c39` · outside `tests/` | 12 | 53 | 318 | 1 | 1,243 |
| `f6a49c39` · under `tests/` | 0 | 13 | 28 | 71 | 0 |
| `f6a49c39` · all paths | 12 | 66 | 346 | 72 | 1,243 |
| `3d5dd8f7` · outside `tests/` | 12 | 51 | 315 | 1 | 1,250 |
| `3d5dd8f7` · under `tests/` | 0 | 13 | 28 | 71 | 0 |
| `3d5dd8f7` · all paths | 12 | 64 | 343 | 72 | 1,250 |
| `99165f7d` · outside `tests/` | 12 | 49 | 309 | 1 | 1,257 |
| `99165f7d` · under `tests/` | 0 | 13 | 28 | 71 | 0 |
| `99165f7d` · all paths | 12 | 62 | 337 | 72 | 1,257 |
| `7b7c7614` · outside `tests/` | 12 | 49 | 294 | 1 | 1,264 |
| `7b7c7614` · under `tests/` | 0 | 11 | 23 | 71 | 0 |
| `7b7c7614` · all paths | 12 | 60 | 317 | 72 | 1,264 |
| `f44f76ea` · outside `tests/` | 12 | 45 | 284 | 1 | 1,276 |
| `f44f76ea` · under `tests/` | 0 | 10 | 23 | 71 | 0 |
| `f44f76ea` · all paths | 12 | 55 | 307 | 72 | 1,276 |
| `1f10978b` · outside `tests/` | 12 | 45 | 274 | 1 | 1,288 |
| `1f10978b` · under `tests/` | 0 | 9 | 23 | 71 | 0 |
| `1f10978b` · all paths | 12 | 54 | 297 | 72 | 1,288 |
| `84cc68d8` · outside `tests/` | 12 | 40 | 265 | 1 | 1,294 |
| `84cc68d8` · under `tests/` | 0 | 7 | 21 | 71 | 0 |
| `84cc68d8` · all paths | 12 | 47 | 286 | 72 | 1,294 |
| `6e7a21cc` · outside `tests/` | 12 | 37 | 256 | 1 | 1,306 |
| `6e7a21cc` · under `tests/` | 0 | 6 | 20 | 71 | 0 |
| `6e7a21cc` · all paths | 12 | 43 | 276 | 72 | 1,306 |
| `6583b29e` · outside `tests/` | 12 | 36 | 251 | 1 | 1,313 |
| `6583b29e` · under `tests/` | 0 | 6 | 20 | 71 | 0 |
| `6583b29e` · all paths | 12 | 42 | 271 | 72 | 1,313 |
| `90a38f77` · outside `tests/` | 12 | 32 | 233 | 1 | 1,327 |
| `90a38f77` · under `tests/` | 0 | 4 | 17 | 71 | 0 |
| `90a38f77` · all paths | 12 | 36 | 250 | 72 | 1,327 |
| `764e1c99` · outside `tests/` | 12 | 32 | 233 | 1 | 1,345 |
| `764e1c99` · under `tests/` | 0 | 1 | 16 | 71 | 0 |
| `764e1c99` · all paths | 12 | 33 | 249 | 72 | 1,345 |
| `9c0f78a4` · outside `tests/` | 9 | 29 | 227 | 1 | 1,364 |
| `9c0f78a4` · under `tests/` | 0 | 1 | 16 | 71 | 0 |
| `9c0f78a4` · all paths | 9 | 30 | 243 | 72 | 1,364 |
| `e41c679f` · outside `tests/` | 9 | 28 | 225 | 1 | 1,379 |
| `e41c679f` · under `tests/` | 0 | 1 | 16 | 71 | 0 |
| `e41c679f` · all paths | 9 | 29 | 241 | 72 | 1,379 |
| `29bbbd5f` · outside `tests/` | 9 | 28 | 223 | 1 | 1,379 |
| `29bbbd5f` · under `tests/` | 0 | 1 | 16 | 71 | 0 |
| `29bbbd5f` · all paths | 9 | 29 | 239 | 72 | 1,379 |
| `a5fffc73` · outside `tests/` | 9 | 22 | 199 | 1 | 1,400 |
| `a5fffc73` · under `tests/` | 0 | 0 | 15 | 71 | 1 |
| `a5fffc73` · all paths | 9 | 22 | 214 | 72 | 1,401 |
| `7b1258d1` · outside `tests/` | 9 | 18 | 185 | 1 | 1,418 |
| `7b1258d1` · under `tests/` | 0 | 0 | 15 | 71 | 1 |
| `7b1258d1` · all paths | 9 | 18 | 200 | 72 | 1,419 |
| `3e51b0ea` · outside `tests/` | 9 | 16 | 173 | 1 | 1,433 |
| `3e51b0ea` · under `tests/` | 0 | 0 | 15 | 71 | 1 |
| `3e51b0ea` · all paths | 9 | 16 | 188 | 72 | 1,434 |

Through `3e51b0ea` the five extensions fell by 155,762 lines relative to `8b9bac3b`.

Through `7b1258d1` the five extensions fell by 154,036 lines relative to `8b9bac3b`.

Through `a5fffc73` the five extensions fell by 151,567 lines relative to `8b9bac3b`.
No C or C++ translation units remain under `tests/`. The header count there includes test inputs and
platform declarations. The inventory also includes test code under `crates/`.

Through `29bbbd5f` the five extensions fell by 146,825 lines relative to `8b9bac3b`.

Through `e41c679f` the tree lost 277 C and C++ files and 355 headers and fragments relative to `8b9bac3b`.
The five extensions fell by 146,653 lines. The Wi-Fi fixture still owns the last C++ test translation unit.

Through `9c0f78a4` the tree lost 276 C and C++ files and 353 headers and fragments relative to `8b9bac3b`.
The five extensions fell by 145,178 lines. The remaining Objective-C files include the Metal device and
71 workloads. The counts exclude code inside upstream archives.

Through `764e1c99` the tree lost 270 C and C++ files and 347 headers and fragments relative to `8b9bac3b`.
The five extensions fell by 143,691 lines. The [Wi-Fi class fixture](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/tests/wifi/test_wifi_link.cpp)
is the last C++ translation unit under `tests/`. Its [seven scenarios](../crates/driver-wifi/src/link_host.rs)
are in Rust.

Through `90a38f77` the tree lost 267 C and C++ files and 346 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 142,237 lines. Four C++ fixtures remain under `tests/`.

Through `6583b29e` the tree lost 261 C and C++ files and 325 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 139,267 lines. Six C++ fixtures remain under `tests/`.

Through `6e7a21cc` the tree lost 260 C and C++ files and 320 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 137,979 lines. Six C++ fixtures remain under `tests/`.

Through `84cc68d8` the tree lost 256 C and C++ files and 310 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 135,715 lines. Seven C++ fixtures remain under `tests/`.

Through `1f10978b` the tree lost 249 C and C++ files and 299 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 133,586 lines. Nine C++ fixtures remain under `tests/`.

Through `f44f76ea` the tree lost 248 C and C++ files and 289 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 131,486 lines. Ten C++ fixtures remain under `tests/`.

Through `7b7c7614` the tree lost 243 C and C++ files and 279 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 129,231 lines. The remaining 11 C++ fixtures are in scope.

Through `99165f7d` the tree lost 241 C and C++ files and 259 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 126,016 lines. The 13 C++ fixtures are included in the remaining work.

Through `3d5dd8f7` the tree lost 239 C and C++ files and 253 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 124,496 lines. The 13 C++ test sources are still in scope.

Through `f6a49c39` the tree lost 237 C and C++ files and 250 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 122,949 lines. Thirteen C++ fixtures remain under `tests/`.
The counts exclude generated SDK assertions and external Mesa inputs.

Through `b9aeb5d9` the tree lost 235 C and C++ files and 240 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 121,628 lines. All 14 remaining C and C++ files under `tests/` are C++.
The counts exclude generated SDK assertions and external Mesa inputs.

Through `b836665d` the tree lost 229 C and C++ files and 238 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 120,526 lines. Of the 86 remaining C and C++ files, 18 are under `tests/`.

Through `9325baf2` the tree lost 224 C and C++ files and 235 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 119,226 lines. Of the 91 remaining C and C++ files, 20 are under `tests/`.

Through `10c7539f` the tree lost 222 C and C++ files and 231 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 117,467 lines. Of the 93 remaining C and C++ files, 22 are under `tests/`.

Through `9d15ab38` the tree lost 216 C and C++ files and 227 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 110,972 lines. Of the 99 remaining C and C++ files, 27 are under `tests/`.

Through `844f3439` the tree lost 210 C and C++ files and 218 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 101,953 lines. Of the 105 remaining C and C++ files, 33 are under `tests/`.

Through `48ec8343` the tree lost 202 C and C++ files and 209 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 97,634 lines. Of the 113 remaining C and C++ files, 41 are under `tests/`.

Through `4f584496` the tree lost 195 C and C++ files and 202 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 93,155 lines. Of the 120 remaining C and C++ files, 48 are under `tests/`.

Through `80058580` the tree lost 186 C and C++ files and 193 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 90,183 lines. Of 129 remaining C and C++ files, 55 are under `tests/`.

Through `b86840be` the tree lost 180 C and C++ files and 182 headers and fragments relative to `8b9bac3b`.
These five extensions fell by 86,712 lines. Of 135 remaining C and C++ files, 60 are under `tests/`.

Through `f0c38987`, the tree has 165 fewer C and C++ files and 181 fewer headers and fragments than at
`8b9bac3b`. These five extensions fell by 84,444 lines. Of 150 remaining C and C++ files, 75 are under `tests/`.

Through `948b6424`, 153 fewer C and C++ files and 165 fewer headers and fragments remain than at
`8b9bac3b`. Those five extensions fell by 72,320 lines. Of 162 remaining C and C++ files, 85 are under `tests/`.

At `820cc334` the tree contained 148 fewer C and C++ files and 140 fewer headers and fragments than at
`8b9bac3b`. These five extensions fell by 63,073 lines. Of 167 remaining C and C++ files, 87 live under `tests/`.

Through `8d8e538c` the tree lost 132 C and C++ files, 126 headers and fragments and 56,758 lines across
these five extensions since `8b9bac3b`. Of the remaining 183 C and C++ files, 100 live under `tests/`.

At `7fe014b1` the tree had 131 fewer C and C++ files and 125 fewer headers and fragments than at `8b9bac3b`.
These five extensions fell by 56,318 lines. Of the 184 remaining translation units, 101 live in `tests/`.

From `8b9bac3b` through `df9f083f`, C and C++ fell from 315 to 195 files. Headers and fragments fell by 103.
These five extensions account for a net reduction of 51,957 lines. Objective-C is counted separately.

Between `8b9bac3b` and `3af8a84c`, the C and C++ count fell by 97 and the header and fragment count
fell by 79. [Pi diagnostics](../crates/tools-pi/README.md) added one dependency-free package.

At `520eb57e`, 75 fewer C and C++ translation units remain than at `8b9bac3b`. The header and
fragment count fell by 52. The additional HEVC comparison archive also left the workspace.

The first package left when the last C test client of `hevc-commands` moved. Its workloads live
in [bitstream](../crates/hevc-bitstream/src/commands.rs) and [layout](../crates/hevc-layout/src/outputs.rs).

At `78de17a`, 41 packages contained 452 tracked Rust files. At `9c4c52b`, 44 packages contained 516.
The [shared A76 library](../crates/kernel-a76/) brought the workspace to 45 packages.
[Graphics layout](../crates/graphics-layout/) brought it to 46. [Shared I²C timing](../crates/driver-i2c-timing/) brought it to 47.
[HEVC layout](../crates/hevc-layout/) and [bitstream processing](../crates/hevc-bitstream/) brought it to 49.
[HEVC register planning](../crates/hevc-registers/) brought it to 50.
At `54424b2`, [IOSerialFamily definitions](../crates/driver-serial-stream/) became the 56th package. Both
Bluetooth and PL011 link the library without a native entry point.
The two native audits cover **540 files**, including headers and fragments. They identified 2,346 selected
definition sites in [drivers, platform and kernel](rust-driver-audit.md)
and 1,653 in [graphics, media, tools and crate adapters](rust-native-audit.md). These include wrappers, inline
helpers and templates. The audits identify another 554 and 558 comparison sites respectively. Treat them as a
dated inventory. Update the relevant group when a caller moves and record deltas in the [integration record](#integration-and-test-record).

| Sources at [`991e124`](#graphics-layout-and-display-inputs) | Outside `tests/` | Under `tests/` | Long-term ownership |
| --- | ---: | ---: | --- |
| Rust | 538 | 0 | Portable implementations and crate-local tests |
| C / C++ | 52 / 64 | 144 / 52 | Framework, compiler and IOKit adapters, native ABI checks and retained upstream sources |
| Objective-C | 1 | 72 | Metal selectors, object lifetimes, blocks and client integration |
| Assembly | 8 | 3 | [Exception entry, register contracts, exact instruction layout and independent probes](rust-native-audit.md#assembly) |
| Python / shell (`.sh`) | 33 / 9 | 14 / 33 | Move build and installer decisions to Rust, retain required launchers and independent verifiers |
| Swift | 10 | 0 | Native Mac UI and Apple framework interaction where useful |
| Metal | 6 | 9 | GPU programs and shader fixtures for Apple's toolchain |

Count paths with `git ls-tree -r --name-only REV` by suffix and top-level directory. Crate-local tests, package
manifests and references can appear outside `tests/`. Count extensionless scripts separately. Keep Bazel rules,
linker scripts, LLVM inputs and native configuration in the formats their consumers require.

### Next work

- [x] [Remove superseded implementations and move their test workloads to Rust](#native-source-removal-and-direct-rust-workloads).
      Count remaining test sources separately from production callers.
- [x] [Move the decoder, contexts, kernel client, software and SAND workloads](#driver-and-decoder-workloads)
      into Rust and remove their original C implementations.
- [x] Port HDMI packet restoration, CPU power, LED, USB, block and board identity checks.
- [x] [Move the Apple Silicon, AIR, display, mailbox and expansion header workloads](#mailbox-and-graphics-workloads).
- [x] Port the four Pi command-line probes. Defer execution to the hardware pass.
- [x] Move Metal fragment, layer and heap checks and the compositor picture and scheduling workloads.
- [x] Replace the HEVC provider and plug-in hook comparisons with independent expectations and native SPI probes.
- [x] [Link the Stage 1 Rust helpers](#stage-1-and-native-workloads) and move the four freestanding CPU workloads.
- [x] Move Bluetooth H4, Ethernet queue, RP1 endpoint, camera, SD bus and ten more compositor workloads into Rust.
- [x] [Remove the final CPU C fixtures](#cpu-probes-and-graphics-comparisons) and port NVMe, SDIO and GPU comparisons.
- [x] Remove duplicate HEVC layouts, generate the CABAC table in Rust and move the software framework mock.
- [x] Port the BC1–5 expression recorder, draw records, compositor order, pool and scanout comparisons.
- [x] [Port AIR reflection, V3D device and shader keys](#device-and-reflection-workloads) and retire their C originals.
- [x] Move the HEVC provider mock, Metal logging, drawing, texture access and failure injection workloads to Rust.
- [x] Check NVMe firmware window reuse and display hot-plug transitions in Rust.
- [x] Move scanout, KMS and V3D compute and draw comparisons to Rust. Retire the display selector.
- [x] Port the AIR arithmetic reference, compositor color driver and vertex reference.
- [x] Remove the last two original C sources. Keep the offline GPU reference separate from the shipping tool.
- [x] Move V3D job, color shader, AIR unroll, compiler pool, fixed drawing and Metal resource comparisons into Rust.
- [x] Port startup, board settings, GPIO pin operations and audio register expectations.
- [x] Move Ethernet DMA ownership, camera tables and camera wire checks into Rust.
- [x] Port the two-connection tint workload, fixed Pi scene, packet fields and compressed texture checks.
- [x] Migrate unordered comparisons, AIR modules, pipeline targets and argument buffer checks.
- [x] Share the always-on GPIO bank between ACT and SD power, and issue NVMe report commands from Rust.
- [x] Port register interference, byte-dot scheduling, prepared shader repair, clip and compiler configuration.
- [x] Move the AIR flow, pointer, specialization, imageblock, arithmetic and SIMD comparisons into Rust.
- [x] Route RP1 vectors and service HEVC phase interrupts in Rust.
- [x] Move scanout allocation, rollback and text console ownership to Rust.
- [x] Finish AIR reflection and port the shader survey, partial groups, depth, stencil and seven V3D job cases.
- [x] Remove the comparison hooks for compositor job joins and submissions.
- [x] Port tint waits, cursor copies, display color requests, copy history and flip timing.
- [x] Move texture lowering, mip transfers, shader attributes and deferred imageblock checks into Rust.
- [x] Replace the native shared job client and simulated IOKit queue with Rust.
- [x] Replace the C++ framebuffer, hot-plug and process identity comparisons.
- [x] Move split passes, imageblock hoisting, compute variants and texture and shadow parity into Rust.
- [x] Port the compositor command line, backend selection, clear, mip and scanout checks.
- [ ] Finish the compositor draw vectors, CPU reference, upload cases and hardware workload code.
- [x] Replace SDHCI and NVMe native comparisons and move the GPU page table and address index into Rust.
- [x] Port the [compute, coarsening, pass and render suites](#storage-gpu-and-graphics-comparisons) and the
      compositor pixel reference. Remove the superseded comparison exports.
- [x] Port the complete WindowServer workload, GPU submission cases and nested storage descriptor fixture.
- [x] Share DMA and physical segment access across the Rust storage drivers. Check both synthetic links.
- [x] Move the compiler capture client, NVMe service fixture and both block service tables to Rust.
- [x] Replace HDMI generation checks, packet transactions and DMA sequencing with Rust.
- [x] Move IOKit table and MMIO cases, GPU service creation and the HDMI event and ring sweeps to Rust.
- [x] Move Metal and AIR builders, V3D RGB9E5 packing, compiler startup and variant teardown to Rust.
- [x] Retire all tracked C test sources while preserving Mesa packet and HEVC SDK comparisons.
- [x] Move Ethernet packed records, HDMI clipping, ACT LED startup and SD activity to Rust.
- [x] Port AIR graph and interface operations plus compute creation and dispatch.
- [x] Port the platform polling and pin cases, RP1 fan worker, compositor builder and render completion.
- [x] Move periodic GPU reporting out of the native callback reached from the fan worker.
- [x] Move the CPU IOReport provider and Apple USB block operations to Rust.
- [x] Retire the native sampler and TMU helpers and move ticket ownership into Rust.
- [x] Port the NVRAM and RTC controllers and share the XNU class registration sequence.
- [x] Port the HDMI lock, reconnect and interrupt callback publication, resource scan and shadow pool.
- [x] Port the [HDMI slot and UART worker fixtures](#uart-hdmi-and-mesa-passes), including interrupt
  and polling coverage. Remove their standalone C++ targets, mock headers and unneeded exports.
- [x] Move [BLTH registration, Skywalk packets and AIR stage ownership](#bluetooth-registration-skywalk-and-compiler-ownership)
  into Rust. Remove the native controller, packet fixture and obsolete compiler tables.
- [x] Move [Wi-Fi boot validation, SDIO records and HDMI mode changes](#radio-handoff-hdmi-modes-and-render-jobs)
  to Rust. Share the generation, mapping and scanout operations across drivers.
- [x] Read the shader graph, schedule render work and poll draw readiness in Rust.
- [x] Port [WCL and HDMI admission](#wcl-modeset-admission-and-mesa-source-order) workloads and remove their native targets.
- [x] Remove the separate HDMI register adapter and native instruction visitor entry points at `89c628d3` and `3d660477`.
- [x] Replace the SDIO2 host, register simulator and DAT1 handler. Move DDC, HVS admission, attribute and
      render operations to [Rust](#sdio2-display-and-shader-operations).
- [x] Move [radio image transfer, WCL selection and HVS publication](#firmware-joins-and-display-publication)
      into Rust. Share shader traversal and output damage across their callers.
- [x] Port [WPA2, identity and en0 registration](#board-identity-networking-and-compositor-storage).
- [x] Move [Darwin storage and startup fixtures and the Wi-Fi workload](#darwin-storage-startup-and-radio-fixtures) to Rust.
- [x] Share [startup, system information, journal transactions and graphics locks](#shared-startup-and-storage).
- [x] Port Wi-Fi transfers, command polling, station setup and receive delivery.
- [x] Port [EAN disk discovery, the serial service and header IRQ routing](#storage-providers-and-serial-publication).
- [x] Move Wi-Fi scans, DAT1 waits, firmware events, metrics, key installation and disconnect into Rust.
- [ ] Replace the remaining Wi-Fi class boundary after the controller and its owners move.
      Port EAN service publication and the remaining expansion header callers.
- [x] Move I²C and SPI interrupts and transfers into the [GPIO owner](../crates/driver-gpio/src/bus.rs).
- [ ] Port the remaining native graphics and driver fixtures. Keep independent expected values, failure
      injection and the live platform interfaces while moving the callers.

- [x] Map active native definitions, comparison copies, [assembly](rust-native-audit.md#assembly) and
      [host tools](rust-host-tools.md#source-map) at `78de17a`. Keep function-level decisions beside each map.
- [x] Start direct Rust coverage with existing pacing, clock, fan, USB bridge, storage and boot record workloads.
- [x] Move whole USB configuration operations and startup property collection across the native boundary.
- [x] Move the first Metal device operation and the first image record into their owning crates.
- [x] Share supertile selection between Metal and V3D. Move UART queue decisions and radio boot data handling.
- [x] Limit the camera and Wi-Fi buffer views to their calls. Add the synthetic ARM64 driver job.
- [x] Inspect all freestanding Wi-Fi and radio exports separately from the synthetic driver link.
- [x] Port Skywalk scheduling and run existing transmit order, NVMe and SDHCI cases directly in Rust.
- [x] Run existing display, scanout and GPU decisions directly in Rust while keeping native fixtures.
- [x] Move expansion header target handling and journal read, swap and erase decisions into Rust.
- [x] Switch compositor damage, Metal descriptor validation and texture view planning to Rust.
- [x] Move aligned image layout, payload transfer generation, tree edits and the Stage 1 property index into Rust.
      See [the source map and verification limits](#graphics-drivers-and-boot-image).
- [x] Render per-drive settings in Rust for source-based installations and verify the toolchain-free
      `--runtime` path. Compare both CHRP v2 properties against the Python bank.
- [x] Run journal, header, EDID and tint cases directly in Rust. Remove an unused RP1 entry point,
      restrict five display exports to hosted builds and retain the native callers.
- [x] Move Metal transfer plans, firmware reply parsing, CPU load and rail sampling, EL1 flag and rounding
      decisions, scalar extension and IRQ ownership. See [evidence](#installer-firmware-cpu-and-metal-transfers).
- [x] Check sanitizer coverage in native workloads and Rust archives. Track the
      [x18 compiler warning](issues/open/082-reserved-register.md) alongside object inspection.
- [x] Compare both GPT copies at fixed UUIDs and validate interrupted image writes. Preserve consent, parent
      cancellation and independent verification. See [host checks](rust-host-tools.md#partition-layout).
- [x] Move fan startup, shared temperature hysteresis, polling and registry reports into Rust.
- [x] Port GPIO event counts and collection. Run the governor and rail workloads directly in Rust.
- [x] Keep four comparison-only fan exports out of the kernel.
- [x] Move scalar and complex floating-point operand selection and compare both CPU implementations.
- [x] Compare Metal attachment selection, initial store and resolve actions, sample counts and render bounds.
      See [the file map and run evidence](#partition-maps-render-attachments-and-driver-events).
- [x] Trace both driver links, the ARM64 bundle and hosted fixtures at `9c4c52b` in the [FFI inventory](rust-ffi.md).
      Separate comparison-only dependencies from production and check installer fingerprints with Intel on and off.
- [x] Share A76 classification, call I²C timing and HEVC sizing directly, and let the V3D device call the Rust
      cache owner. Check [remaining native callers and test fixtures](#continuous-retirement-and-direct-rust-calls).
- [x] Move EDID mode list assembly and preference decisions into Rust. Then move
      [block validation and parsing](#monitor-identification-blocks). Keep device I/O
      in the [mailbox driver](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp).
- [x] Trace the four [unconfirmed uses](rust-ffi.md#unconfirmed-uses) in display and Wi-Fi. Drop their wrappers
      and preserve the Rust calculations used inside production operations.
- [x] Retire the original host converter and V3D simulator after [host verification](rust-retirement.md#dependency-changes).
      Keep both C sources in place. Check the resulting kernel and live IOKit backend separately on the Pi.
- [x] Replace [provider and GPU diagnostic calls](rust-ffi.md#rust-callers-of-rust-symbols) with direct Rust calls.
      Preserve scripted session callbacks, native device records and independent command decoding.
- [x] Restrict the [last 15 test helpers](#freestanding-driver-exports-and-uvc-payloads) in freestanding driver
      archives to hosted builds. Verify the UVC payload copies and inspect both complete driver links.
- [x] Move [EL1 kept slots and scalar access](#host-integration-after-3d268fa) to Rust. Keep the table size
      assertion and compare split accesses, including failures before the first write.
- [x] Run camera and SDHCI calculations directly in Rust. Retain native argument, layout and callback checks
      and independent C++ calculations for the image and partition workloads.
- [x] Call the upload pool and slot waits directly from the compositor. Preserve the owner during replay.
- [x] Group AIR pointer queries and move deferred copy receipts and cache updates into Rust.
- [x] Compare HDMI stream setup and GPU job validation. Keep buffer authorization and hardware access native.
- [x] Plan display notifications and scanout latching in Rust. Keep send rights and register access native.
- [x] Retire redundant NVMe, Wi-Fi and mailbox test calls. Keep controller and firmware comparisons.
- [x] Compare Metal draw classification and late store actions against the native renderer.
- [x] Compare sparse extents and ordered writes for source and prebuilt installations using regular files.
- [x] Consume pending AIR pointer stores directly in Rust. Retain [query and store comparisons](#storage-networking-and-graphics-after-fb64a6e).
- [x] Share draw capacity checks with scanout. Keep blur allocation, fill order and crop updates together.
- [x] Move the RTC exchange and write history into Rust. Keep the synchronous transport and logging native.
- [x] Compare Ethernet link decisions and Bluetooth startup records against the original drivers.
- [x] Compare NVMe discard and unmap batches, SD card setup, transfer retries and recovery limits.
- [x] Compare Wi-Fi record selection, copying and reporting. Keep ranking callbacks and publication native.
- [x] Check Metal argument records, sampler and texture identifiers, geometry and inline copy plans.
- [x] Check [publication and cancellation](rust-host-tools.md#output-publication) separately from serialization.
      Keep the parent responsible for publishing completed output.
- [x] Move the [V3D half-precision use walk](#shader-traversal-and-hosted-fixtures) into Rust. Preserve
      the order of Mesa source operands, including repeated uses in the same instruction.
- [x] Run the three existing identity vectors directly in one Rust test. Keep the native board fixtures.
- [x] Move monitor identity, scanout, color, GPU address and camera standby comparisons into Rust. Use production entry
      points for HDMI speaker layouts, Ethernet negotiation and RTC replies.
- [x] Format [V3D compute, transfer and flush events](#graphics-layout-and-display-inputs) in Rust. Preserve
      the native variadic interface for the compiler and compositor.
- [x] Move [picture comparisons and upload lengths](#compositor-batch-closure) into the Rust path that
      closes a batch. Preserve failure reporting, receipts and recording cleanup.
- [x] Plan [AIR inputs and outputs](#air-inputs-and-outputs) in signature order and share
      [stencil layout](#metal-stencil-pitch) across Metal, render passes and V3D.
- [x] Retire the [last two camera helpers](rust-retirement.md#remaining-hosted-driver-helpers). Preserve I²C
      callback failures, recovery and independent pixel comparisons. Share timing with the header driver.
- [x] Move scanout pairing and clear planning into the compositor operations. Isolate the
      [comparison archive](../crates/graphics-compositor/README.md#comparison-sources) from the plug-in.
- [x] Use direct Rust calls for the [HEVC client, shadow acquisition and built-in V3D backends](#provider-compiler-and-v3d-calls).
- [x] Give the [compositor and V3D](#shared-hevc-libraries-and-compositor-submissions) a single backend per slice.
      Verify the HEVC provider and both standalone archives with their own panic handling.
- [x] Compare [HEVC mapping, HDMI streams and Metal defaults](#hevc-mapping-hdmi-streams-and-metal-defaults).
- [x] Remove the [HEVC command archive from the driver](#hevc-driver-and-compositor-draw-calls).
      Call the compositor stages, pool and V3D job attachment directly from Rust.
- [x] Compare [draw recording and target scheduling](#compositor-targets-gpu-cache-policy-and-boot-reservations),
      AIR entry analysis, GPU cache policy and boot reservations.
- [x] Share [pipeline lookup](#pipeline-lookup-and-stage-1-generation) across draws and scanout. Remove two
      compiler callbacks into Rust and assemble the Stage 1 source from validated transfers.
- [x] Run the [Rust AddressSanitizer build](#rust-addresssanitizer-on-linux-arm64) separately from pinned builds.
- [x] Keep [SD inspection, compute boxes and compositor writes](#sd-inspection-and-graphics-dispatch) in Rust.
      Compare repair decisions and read-back, failure timing, pooled surfaces, scanout and blur transfers.
- [x] Remove the [eight firmware lookup callbacks](#shared-firmware-reader-and-graphics-setup).
      Prepare compute resources and initialize the compositor through direct Rust calls.
- [x] Compare [SDIO commands, paired AIR results and compositor pipelines](#sdio-discovery-rtc-and-shader-compilation).
      Run the eight RTC unit cases without a C calling convention.
- [x] Share [I/O page calculations](#rp1-mappings-air-globals-and-compositor-locking) between RP1 and IOKit.
      Compare AIR global resolution and compositor recovery, clears and flush timing.
- [x] Compare [block requests, NVMe trim, AIR values and client textures](#storage-requests-and-shader-operands).
      Trace the callback through the SD controller separately from partition classification.
- [x] Compare [AIR branches, instructions, draw uploads and scanout selection](#air-instruction-dispatch-and-draw-encoding).
      Trace both successful and failed allocations through the render pass.
- [x] Verify [AIR memory and return values, render state and parked jobs](#air-memory-and-render-state).
      Recheck startup overlap under [P020](issues/open/020-compositor-initialization.md) on the final Pi pass.
- [x] Route [shader entries, render completion and WindowServer stages](#shader-entries-and-windowserver-draws)
      through Rust. Check shader outputs with both compiler archives and the production compositor ABI.
- [x] Share [pass admission and retirement](#pending-passes-visible-functions-and-fragments) across render
      and compute. Check linked AIR declarations and replay the three generic fragment fixtures through Rust.
- [x] Compare [AIR bindings, cache release and WindowServer copies](#air-bindings-buffer-reuse-and-display-copies).
      Check both diagnostic modes and trace [driver callback tables](rust-ffi.md#driver-callback-tables).
- [x] Check [SD clocks, NVMe startup, pipelines and colors](#controller-startup-and-pipeline-ownership).
      Compare both synthetic diagnostic modes and review the remaining storage callbacks.
- [x] Check [NVMe, variant and kernel replays](#admin-queues-pipeline-variants-and-windowserver-kernels).
      Check copy instructions, failed worker launches and floating-point edge cases.
- [x] Compare [SD recovery, texture filtering and vertex reuse](#card-recovery-texture-filtering-and-vertex-reuse).
      Keep the SD failure counter and speed-step checks in Rust.
- [x] Verify [SD transfers, projection and compute dispatch](#sd-transfers-vertex-projection-and-compute-dispatch).
      Check [rejected vertex diagnostics](issues/fixed/101-vertex-diagnostics.md) independently.
- [x] Check [SD initialization, fragment uniforms and shared texture binding](#sd-initialization-fragment-uniforms-and-shared-texture-binding).
      Trace recovery through reinitialization, and pin lifetimes through partial dispatch failures.
- [x] Check [SD requests, blur and texture transfers](#sd-requests-blur-and-texture-transfers).
      Track [nested speed verification during writes](issues/open/103-sd-recovery-buffer.md) separately.
- [x] Build [NVMe requests, render passes and WindowServer bindings](#nvme-requests-render-passes-and-windowserver-bindings).
      Inspect both synthetic links and trace driver callbacks separately from direct calls.
- [x] Switch [AIR and the compositor](#air-and-compositor-production-switches) to their crate adapters.
      Rebuild the compiler and both driver modes. Check direct Rust calls and retain the original sources.
- [x] Build [workgroups, deferred commands and GPU retirement](#workgroups-deferred-commands-and-gpu-retirement).
      Inspect the compiler and V3D archives together. Track the prediction callback across both.
- [x] Build [Stage 1 patch planning and frame recording](#stage-1-patch-planning-and-frame-recording).
      Link the 11 shader and pass fixtures against the comparison compiler.
- [x] Share the [Rust renderer and fixed program build](#shared-renderer-and-fixed-programs).
      Verify prediction, draw and timing exports and the retained standalone comparison links.
- [x] Integrate [AIR and shader caching](#air-cache-and-metal-libraries) into the Rust renderer. Check the
      standalone compositor query, Metal heap placement and shader library imports on both architectures.
- [x] Build the [clock, power key and graphics queues](#rtc-power-button-and-graphics-queues).
      Follow callbacks inside register-sized structures as well as through ordinary pointers.
- [x] Close [RTC and display mailbox callbacks](rust-ffi.md#driver-callback-tables). Verify all 47 native units.
- [x] Build [direct V3D calls](#shared-mailbox-and-renderer-calls) for vertex and compute stages, uploads,
      counters, job cleanup and initialization. Preserve the comparison capture hooks.
- [x] Verify activity LED startup and SD callback ownership. Build direct pool, coverage and job setup calls.
- [x] Move lookahead and waiter reads into the Rust consumer. Remove both
      WindowServer query callbacks and the fragment input allocation callback.
- [x] Build [pipeline workers, compute bindings and direct graphics tracing](#pipeline-workers-and-graphics-tracing).
      Inspect callbacks across native translation units with both diagnostic settings.
- [x] Eliminate stored callback routes for compositor job sharing and surface damage.
- [x] Check [late store actions, barriers and draw bindings](#shared-jobs-and-render-pass-state) and
      limit the retained shared-job and damage hooks to their comparison archives.
- [x] Combine texture reads, stores and size queries in Rust. Trace [Mesa visitor arguments](rust-ffi.md#native-function-arguments)
      and compare the symbols used by the two graphics archives with native object imports.
- [x] Port [SMC and HID sensor reads](#sensor-reads-and-shader-traversal). Check the key directory,
      cached data and separate mailbox and NVMe calls in the synthetic driver.
- [x] Drive compute, vertex and fragment texture traversal in Rust. Preserve Mesa validation and
      check [the remaining visitor calls](rust-ffi.md#native-function-arguments).
- [x] Move [Metal FIFO decisions and compute passes](#metal-scheduling-and-compute-passes) into Rust.
      Keep prompt wakeups outside the borrow of the command list and preserve failure order in shader passes.
- [x] Switch the [compiler build](../graphics/build.sh) to the crate adapter and verify the 38 original source paths.
- [x] Integrate [firmware and Ethernet](#firmware-ethernet-and-windowserver), lock the worker probes and compare hosted and freestanding exports.
- [x] Build [CPU translation and EL1 without C adapters](#cpu-translation-and-el1-without-c-adapters).
      Move the platform assertions into the Rust suites and check the full 16 KiB reservation with cache code.
- [x] Build [display timings, Metal sampling and iBoot checkpoints](#display-timings-metal-sampling-and-iboot-checkpoints).
      Trace the remaining adapter calls and cross-link the host tools for both Darwin architectures.
- [x] Review [display reconnection, Metal bindings and radio dependencies](#display-reconnection-metal-bindings-and-radio-dependencies).
      Check the unoptimized fixture links before removing either Wi-Fi archive dependency.
- [x] Review [Metal replay and HDMI connection handling](#metal-replay-and-hdmi-connection-handling).
      Follow recorded selectors and final releases through their actual native callers.
- [x] Move [PL011 sessions and display probes](#serial-sessions-and-display-probes) into Rust.
      Verify both freestanding links and the input lists for the installer.
- [x] Review [shared serial definitions, camera receivers and Metal tiles](#shared-serial-definitions-camera-receivers-and-metal-tiles).
      Check both diagnostic modes, the ARM64 target list and the separate graphics comparison archives.
- [x] Build [camera capture, Bluetooth queues and compute limits](#camera-capture-bluetooth-queues-and-compute-limits)
      with the native comparisons. Share PCIe DMA conversion directly with the camera driver.
- [x] Integrate [Metal reflection, Bluetooth startup and camera streaming](#metal-reflection-bluetooth-startup-and-camera-streaming).
      Compare all driver exports, freestanding instructions and production renderer imports.
- [x] Build [UVC descriptors, serial service and driver bindings](#camera-descriptors-serial-service-and-kernel-build-tools)
      in Rust. Compare both synthetic power button links and preserve native device ownership.
- [x] Move [CPU reporting, radio records and Ethernet startup](#governor-reports-radio-records-and-ethernet-startup)
      into Rust. Check the linked ARM64 symbols in both diagnostic modes.
- [x] Close the [shader callback routes](#shader-callbacks-and-metal-event-handling) in the compositor,
      V3D half passes and GPU diagnostic. Include the command decoder in the diagnostic link.
- [x] Route [GPU diagnostics, attachment binding and driver requests](#driver-requests-shader-bindings-and-offline-tools)
      through Rust. Compile the retained C++ branches and compare the two synthetic driver links.
- [x] Move V3D cache file checks, publication, dispatch, stream waits and worker priority into Rust.
      Compare Darwin system imports and trace the [Metal worker entries](rust-ffi.md#current-interfaces).
- [x] Check the VideoToolbox dependency split on ARM64 and Intel and repeat both Rust call scans for
      Linux ARM64 and both Darwin targets.
- [x] Compile [USB DMA and HEVC session handling](#driver-requests-shader-bindings-and-offline-tools) with
      both native references. Inspect both synthetic links and the shared Metal resolve policy.
- [x] Call depth and stencil pitch operations directly from the [Rust comparisons](../crates/graphics-compiler/src/pass/parity.rs).
      Trace [worker callbacks](rust-ffi.md#current-interfaces) and check both diagnostic modes.
- [x] Move fixed shader stage decisions, Metal link and merge steps and [runtime source keys](rust-host-tools.md#runtime-source-key)
      into Rust. Compare input lists for ARM and Intel builds.
- [x] Build [camera controls, shader reporting and direct Metal draws](#camera-controls-and-renderer-builds).
      Trace native renderer imports and cross-link the seven workloads that use the production archive.
- [x] Compile [both graphics build commands](rust-host-tools.md#renderer-archives-and-gpu-diagnostic).
      Inspect the diagnostic link with both V3D decoder revisions.
- [x] Cross-link [V3D device and program records, pipeline queries and Metal mirror transfers](#device-records-compiler-queries-and-mirror-transfers).
      Compare XR rounding instructions on both architectures and check reference-only metadata queries.
- [x] Build [firmware, driver, AIR and IOSurface operations](#firmware-commands-driver-workers-and-iosurface-textures).
      Check both driver links, separate Wi-Fi objects, installer inputs and both renderer architectures.
- [x] Link the [desktop layer, draw and resource fixtures](#desktop-layer-selection-and-placement) against
      both the original and Rust planners. Keep the separate V3D grid link independent of the Metal archive.
- [x] Build [HDMI PHY sequencing, installer receipts, CPU drawing and fixed render passes](#hdmi-transmitter-installer-receipts-and-fixed-metal-rendering).
      Check both renderer architectures, the fixed scene probe link and the comparison-only grid entry.
- [ ] Compare runtime key bytes, all 29 shader pins and the complete renderer bundle on macOS.
- [ ] Compare the three offline tools against the original artwork, local Metal archives and HM-16.22 header.
- [ ] Reduce remaining native compiler and Metal operations. Verify the complete signed bundle on macOS.
- [ ] **Run the [Phase 22 work order](rust-retirement.md#work-order) with every port.** Check both driver links,
      comparison targets, packaging, installer fingerprints and notices. Remove code after the last caller moves.
- [ ] Trace the [remaining callback paths](rust-ffi.md#rust-through-native-code-and-back) through their native
      owners. Keep failure and ownership checks on each route.
- [ ] Recheck both GPU launchers with UBSan on the [Mesa decoder](issues/open/086-mesa-packet-shift.md)
      after the upstream shift is corrected. Compare the logs and command dumps.
- [x] Verify [prebuilt ARM installation inputs](rust-host-tools.md#prebuilt-runtime-verification) through
      the Swift CLI without Rust or Bazel. Keep the Swift bounds checks independent of the producer.
- [ ] Check an Intel-enabled prebuilt runtime. Leave physical installation for the final hardware pass.
- [ ] Trace [render command encoding](../crates/graphics-metal/README.md#device-source-map). Investigate
      [P083](issues/open/083-metal-attachment-layers.md) separately.
- [ ] Verify the hosted ARM64 synthetic link on the tested revision. Extend sanitizer checks to macOS and
      concurrency workloads. Preserve the pinned builds and native checks.

### Final Pi verification

Only start these checks after completing all code migration and host validation. Use the
[verification matrix](../tests/pi/README.md#reference-board-verification-matrix) for the full workload list.

- [ ] Boot the integrated image on the 8 GB Pi 5. Check root selection, USB input, graphical login and restart.
- [ ] Check [EL1 kept slots and scalar access](rust-driver-audit.md#early-boot-and-cpu-support), live exceptions
      and boot of the translated kernel. Retain assembly for register state and faultable access.
- [ ] Compare [reported modes](rust-driver-audit.md#display-and-hdmi-audio) on both HDMI ports across hot-plug
      and refresh changes. Check GPU blits and rendering. Capture raw firmware replies, rail values, fan telemetry
      and GPIO loopbacks.
- [ ] Complete the [remaining subsystem checks](#remaining-native-work-and-hardware-gates). Record evidence and
      review hardware-dependent retirement for each operation separately.

### Recommended end state

- [ ] Every first-party portable operation has a safe Rust owner. Each native adapter in production has a documented
      platform, hardware or toolchain requirement and a named consumer.
- [ ] Rust components call each other directly. Native interfaces carry bounded values or documented borrows.
      Every unsafe operation has a reviewed lifetime, synchronization, initialization and failure contract.
- [ ] Algorithms run directly in Rust tests. Independent native ABI, framework and hardware workloads still exercise
      real production callers. Bazel builds, lints and tests every crate on its supported targets.
- [ ] The installer, manual build and runtime verifier agree on source inputs, image layout, signatures and notices.
- [ ] Each hardware-dependent port has evidence on the reference board. No production path selects a deprecated
      implementation or silently falls back to it. Superseded C and C++ have left the tree.
      The [retirement record](rust-retirement.md) names each remaining native dependency and its caller.

### Baseline and counting rules

The baseline is revision `2aef36e` for macOS 27.2.1 (26B131). It has 36 tracked `.c` files outside `tests/` and
64 C test files. The map accounts for all 36 source paths, including a duplicate pair. Headers and included fragments
can also contain C logic. Audit their consumers individually instead of treating the file extension as the migration unit.

Upstream `03ea77b` added two EL1 paths. Production callers now use reviewed Rust implementations for
**all 38 source paths** in the [file map](#migration-order-and-file-map). All nine porting phases passed host
checks on Linux ARM64 and [Apple silicon](#apple-silicon-host-verification). Each path counts once, including
mixed implementations that still call LLVM, Mesa or shared C headers.

**Host deprecation** counts original files with no production consumers. The [graphics build](../graphics/build.sh)
selects [AIR](../crates/graphics-air/native/air_math_abi.c), [compiler](../crates/graphics-compiler/native/compiler_abi.c)
and [compositor](../crates/graphics-compositor/native/compositor_abi.c) adapters. All 38 originals are gone. The
[installer](../crates/tools-installer/src/source_key.rs) excludes comparison-only sources under its runtime
roots. The [dependency ledger](rust-retirement.md#dependency-changes) records their replacements.

**Two of 38 paths are retired.** [`host.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/host.c) converted a stream on the build host.
[`mfv3d_offline.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/v3d/mfv3d_offline.c) recorded simulated jobs without using a GPU. Neither
operation needs a Pi. The remaining 36 paths await reference board sign-off, including live CPU and GPU work.
Track [dependency changes](rust-retirement.md) separately from final retirement of each original path.
For hardware verification, start with the
[Pi 5 bring-up guide](../tests/pi/README.md), then run the [relevant workloads](issues/README.md#hardware-checks)
for each component. The [build and CI work](#migration-record) in phase 0 is still in progress.

The [4 GB Pi 5 trial](issues/fixed/059-usb-capability-read.md) reached graphical login and SSH after the USB fix.
That establishes a boot result for one board. Run hardware-dependent workloads on the 8 GB reference Pi before
signing off those operations. The driver build includes host-verified Rust code for
[fan control](#phase-11-fan-control-pilot), the [real-time clock](#phase-11-real-time-clock),
[power management](#phase-11-power-management), [board identity](#phase-12-board-identity), the
[expansion header](#phase-13-expansion-header), [NVRAM and kernel runtime](#phase-14-nvram-and-kernel-runtime)
and [USB, Ethernet and Bluetooth](#phase-15-usb-ethernet-and-bluetooth).
The [C++ file map](#driver-and-metal-source-map) also covers the additional board policies, media,
storage, display, GPU, Wi-Fi and Metal build tools ported from `fa7c578`.
Track hardware checks for these components separately from the 38 C paths. The groups below overlap earlier
source files, so adding the rows would double count work. The 8 GB Pi checks for these groups remain pending.

## Migration roadmap

Read each branch from top to bottom. Green marks Rust selected in production after host checks. Blue marks native
files moved to their owning crates. Purple marks continuous work. Amber marks pending validation.
Apply [Phase 22](rust-retirement.md) to each branch as it advances. Each operation needs its own evidence.
The [system checklist](#system-checklist) shows the individual components and their connections.

```mermaid
flowchart TD
    Pectin[Pectin Rust migration] --> Deprecate["22 · Continuous deprecation<br/>Trace consumers with every port"]
    Deprecate --> Inventory["22 · Check actual imports, tests and installer inputs"]
    Inventory --> Cleanup["Move test workloads to Rust<br/>Remove obsolete dependencies and code"]
    Pectin --> C["1–9 · C implementations<br/>38 of 38 wired and host verified"]
    Inventory --> HostReview["22 · 38 originals outside production<br/>38 originals removed including comparisons"]
    HostReview --> Workloads["Direct Rust workloads for HEVC, CPU, graphics and drivers"]
    Workloads --> Mixed["Reduce portable work in crate adapters<br/>Verify the signed Metal bundle"]
    Mixed --> Code
    Pectin --> Synthetic["0 · ARM64 link and full Wi-Fi object checked locally<br/>Hosted run pending"]
    C --> Sizing["1–4 · Shared HEVC layout, bitstream and registers,<br/>ARM64 VideoToolbox provider"]
    Sizing --> Sessions["4 · Direct session, sample and kernel client calls"]
    Sessions --> Code
    C --> Grid["5 · V3D and Metal supertile selection"]
    Grid --> Cache["5 · Shared Rust renderer, shader reports,<br/>cache files, job admission and teardown"]
    Cache --> HalfUses["5 · Rust half-precision traversal and width table"]
    HalfUses --> V3dTiming["5 · Device and program records, XR clear rounding,<br/>job setup, queue submission and retirement"]
    V3dTiming --> Code
    C --> AirPointers["6 · Metal binding reflection, AIR pointer queries, temporary selection and paired stores"]
    AirPointers --> PhiStore["6 · AIR branches, phi variables and incoming stores"]
    PhiStore --> StageBindings["6 · AIR graph lifetime, input and output bindings, phi storage and control flow"]
    StageBindings --> PipelinePlans["6 · AIR metadata, sampler, resource and TMU operands,<br/>dispatch, draw checks, pass cleanup and workers"]
    PipelinePlans --> Code
    C --> ShadowCopy["6 · Shadow acquisition, deferred copies and receipts<br/>Original callbacks dormant"]
    ShadowCopy --> Code
    C --> Diagnostic["5 and 8 · Direct V3D device and buffer lifetimes,<br/>diagnostic shaders, jobs and transfers"]
    Diagnostic --> Code
    C --> CpuOps["9 · FlagM liveness, integer vectors, rounding,<br/>load extension and GIC setup and redelivery"]
    CpuOps --> FloatOperands["9 · Scalar and complex operands"]
    FloatOperands --> Access["9 · Kept slots and scalar memory access"]
    Access --> Code
    C --> A76["9 · Shared A76 instruction selection<br/>Host converter calls libc directly"]
    A76 --> Code
    A76 --> HostOnly["9 · Original host.c retired<br/>Pi check inapplicable"]
    C --> Simulator["5 · Original V3D simulator retired<br/>Pi check inapplicable"]
    Simulator --> Retire
    HostOnly --> Retire
    Finish --> Retire["Original C map · Final retirement<br/>2 of 38 recorded"]

    Pectin --> Tools["Tool resources moved<br/>Lab, CPU translator and GPU diagnostic"]
    Tools --> Native["10 · Native adapters moved<br/>9 files across 5 crates"]
    Native --> Resources["Remaining shared headers<br/>and component resources"]

    Pectin --> Fan["11 · Rust fan policy<br/>Host verified and linked"]
    Fan --> FanPoll["11 · Startup, polling and telemetry"]
    FanPoll --> Code
    Fan --> RTC["11 · RTC policy and direct Rust firmware tests"]
    RTC --> ClockWrites["11 · RTC frame exchange and write history"]
    ClockWrites --> Channel["11–12 · Decoder clocks, RTC, display, board queries and PMIC share the Rust channel"]
    Channel --> Code
    RTC --> Power["11 · CPU frequency, power rails<br/>and button policy linked"]
    Power --> Samples["11 · Governor startup, rate replies, load, residency and rail reports"]
    Samples --> Code
    Power --> Identity["12 · Board identity<br/>Model, processor and chip revision"]
    Identity --> Replies["12 · Memory and version replies, shared firmware reader"]
    Replies --> Code
    Identity --> Header["13 · Expansion header<br/>GPIO, UART FIFO service, I²C and SPI"]
    Header --> UartQueue["13 and 15 · Shared serial events, PL011 sessions and queues"]
    Header --> Edges["13 · GPIO edge counts and collection"]
    Edges --> Code
    UartQueue --> Code
    Header --> Targets["13 and 17 · GPIO inventory, I²C and SPI discovery,<br/>firmware limits and transfer results"]
    Header --> I2cTiming["13 and 16 · Shared Rust timing for both I²C controllers"]
    I2cTiming --> Code
    Targets --> Code
    Header --> KernelPolicy["14 · NVRAM, keystore metadata,<br/>shared I/O pages and startup"]
    KernelPolicy --> JournalEdits["14 · Journal reads, swaps and erasures"]
    JournalEdits --> Code
    KernelPolicy --> Connectivity["15 · USB handoff, routing and DMA pages,<br/>Ethernet policy and Bluetooth H4"]
    Connectivity --> PhyEvents["15 · Ethernet MDIO, startup, transmission, recovery and link transitions"]
    PhyEvents --> Code
    Connectivity --> HciBoot["15 · Bluetooth startup, firmware upload, H4 transfers, port sessions and wakeups"]
    HciBoot --> Code
    Connectivity --> Board["11–15 · Sensors, ACT startup and blinking, RP1, mailbox,<br/>header, storage and network policies"]
    Board --> Media["16 · Camera, HDMI audio and HEVC session progress"]
    Media --> I2cTiming
    Media --> UvcPayload["16 · Sensor probes, modes and CSI shutdown,<br/>UVC streams, frame conversion and controls"]
    UvcPayload --> Code
    Media --> AudioWords["16 · HDMI stream planning, clock recovery,<br/>DMA routing, PCM clipping, ring progress and watchdog"]
    AudioWords --> Code
    Media --> Disks["17 · SD inspection, NVMe completion waits, host memory, administration and shutdown"]
    Disks --> Deallocate["17 · NVMe revision, discard and unmap"]
    Deallocate --> Code
    Disks --> CardRecovery["17 · Card hotplug, power and transfer retries"]
    CardRecovery --> Code
    Disks --> Drivers["18 · Display and GPU policies"]
    Drivers --> RawEdid["18 · DDC clocks, hot-plug probes and stable EDID records"]
    RawEdid --> EdidModes["18 · EDID mode lists and preferred timing"]
    EdidModes --> Notify["18 · Boot and runtime timings, HDR, IOAV records,<br/>polling, sink retries, PHY programming and scanout reuse"]
    Notify --> Code
    Drivers --> GpuEndpoints["18 · GPU endpoints, paired jobs, client time,<br/>queue replies and scanout requests"]
    GpuEndpoints --> Code
    Drivers --> Radio["19 · SDIO discovery, Wi-Fi and macOS network records"]
    Radio --> RadioBoot["15 and 19 · Radio boot data and firmware checks"]
    RadioBoot --> Code
    Radio --> Skywalk["19 · Packet ring cursors and transmit priorities"]
    Skywalk --> Code
    Radio --> StationReports["19 · Scan matching, join retries, worker scheduling and station reports"]
    StationReports --> Code
    Radio --> MetalTools["20 · Shader keys, inline bytes, direct draws,<br/>renderer archives, pin verification and links"]
    MetalTools --> OfflineTools["21 · Runtime inputs, downloads, receipt generation, offline Metal and GPU build,<br/>boot logo encoder and HEVC table generator"]
    OfflineTools --> Code
    class OfflineTools integrated
    MetalTools --> MetalTexture["20 · Heap placement, shader libraries, display mappings,<br/>IOSurface planes and Y′CbCr sampling"]
    MetalTexture --> SharedPitch["5, 6 and 20 · Shared plane binding, stencil pitch and UIF geometry"]
    SharedPitch --> Views["20 · Device capabilities, pipeline checks and texture views"]
    Views --> Blits["20 · Transfer plans and mip selection"]
    Blits --> AttachmentPlan["20 · Render-pass attachments and bounds"]
    AttachmentPlan --> Draws["20 · Draw classification, late stores, desktop layers and quad inputs"]
    Draws --> FixedPass["20 · CPU pixels and rasterization, fixed shaders,<br/>geometry, textures, compute and pass batches"]
    class FixedPass integrated
    Draws --> EncoderPlan["20 · Compute and tile launches, reflection,<br/>bindings, mirror writeback, samplers, replay batches and tint waits"]
    EncoderPlan --> Metal["20 · Remaining command encoder work"]
    C --> Damage["7 · Compositor surface damage"]
    Damage --> UploadWait["7 · Direct upload allocation and slot waits"]
    UploadWait --> DrawRoom["7 · Stream slots, scheduling, synchronization,<br/>client textures and blur copies"]
    DrawRoom --> CloseBatch["7 · Parked jobs, picture comparison and upload lengths"]
    CloseBatch --> PairClear["7 · Entry locks, scanout pairs, held clears and timed flushes"]
    PairClear --> CompositorJobs["5 and 7 · One V3D backend per slice<br/>Direct Rust job sharing and surface damage"]
    CompositorJobs --> Code
    Resources --> BootArgs["21 · Boot argument record and serial slot"]
    Resources --> ButtonBuild["21 · Power button addresses and vtable slots"]
    ButtonBuild --> Code
    BootArgs --> ImageLayout["21 · IM4P extraction, radio records, boot reservations and Stage 1 source"]
    ImageLayout --> DeviceTree["21 · Apple tree, Stage 1 patch locations and identity fields"]
    DeviceTree --> Bank["21 · Initial CHRP v2 bank"]
    Bank --> Code
    Resources --> Settings["21 · Per-drive boot settings for source builds"]
    Settings --> DriveMap["21 · GPT and xART role fields for source builds"]
    DriveMap --> WriteOrder["21 · Sparse extents and ordered writes"]
    WriteOrder --> Publish["21 · Parent publication and cancellation checked"]
    Publish --> Host["21 · Packaging and remaining host tools"]
    Resources --> Prebuilt["21 · Prebuilt ARM inputs checked without Bazel"]
    Prebuilt --> Host
    Pectin --> Audit["Native source and test inventory"]
    Audit --> Checks["Direct Rust workloads and smaller driver interfaces"]
    Checks --> Fixtures["22 · Direct CABAC and Metal slice fixtures<br/>V3D preparation helpers isolated"]
    Fixtures --> DriverExports["22 · 455 hosted and freestanding driver names"]
    DriverExports --> DirectCases["22 · Camera, storage, radio and mailbox workloads<br/>14 hosted exports removed"]
    DirectCases --> HostCases["22 · Direct identity, display, camera and GPU tests<br/>No extra hosted driver exports"]
    HostCases --> Comparisons["22 · Isolate 110 compositor comparison exports"]
    Comparisons --> WorkloadPorts["22 · HEVC decoder, SAND, AIR stitching,<br/>USB, power and HDMI checks in Rust"]
    WorkloadPorts --> Probes["22 · Apple Silicon, AIR, EDID, RP1 and Pi probes"]
    Probes --> MailboxTests["22 · Shared Rust FIFO simulation<br/>Direct power and display checks"]
    MailboxTests --> CompositorTests["22 · Metal and compositor checks<br/>18 comparison exports removed"]
    CompositorTests --> ProviderChecks["22 · All 16 HEVC originals removed<br/>Direct Rust CPU and compositor workloads"]
    ProviderChecks --> BootChecks["22 · Stage 1 Rust console and PCIe<br/>Shared DWC3 and board discovery"]
    BootChecks --> CpuChecks["22 · CPU fixtures use Rust and assembly<br/>NVMe, SDIO and GPU workloads"]
    CpuChecks --> BcChecks["22 · HEVC layouts, CABAC and software mock<br/>BC1–5, draw records, order and pools"]
    BcChecks --> ScanoutChecks["22 · PCIe limits and DMA<br/>Scanout recovery and damage"]
    ScanoutChecks --> TraceChecks["22 · BAR7 and hot-plug policy<br/>Metal logging and HEVC provider mocks"]
    TraceChecks --> DeviceChecks["22 · AIR reflection, device and shader keys<br/>Drawing, failure and texture access checks"]
    DeviceChecks --> DisplayChecks["22 · Rust scanout and KMS cases<br/>Retire C++ display selector"]
    DisplayChecks --> DrawChecks["22 · Compute, draw and AIR math<br/>Color workload and vertex shader"]
    DrawChecks --> JobChecks["22 · Render jobs and GPU reference<br/>Compiler and fixed renderer fixtures"]
    JobChecks --> BoardChecks["22 · Startup, board, audio and GPIO<br/>All 38 original sources removed"]
    BoardChecks --> DescriptorChecks["22 · DMA descriptors and camera transfers<br/>Tint waits and Pi scene"]
    DescriptorChecks --> ModuleChecks["22 · AIR and offline pipeline inputs<br/>Argument buffers and LLVM analysis"]
    ModuleChecks --> BankChecks["22 · SD power and ACT bank<br/>NVMe report commands"]
    BankChecks --> ShaderChecks["22 · AIR references and compiler settings<br/>Byte dots, intervals and shader cache"]
    ShaderChecks --> IRQChecks["22 · RP1 routes and HEVC interrupts<br/>Scanout storage and text console"]
    IRQChecks --> PassChecks["22 · AIR survey, partial groups and stencil<br/>V3D command lists and shared jobs"]
    PassChecks --> DisplayChecks["22 · Tint, cursor and color requests<br/>Presentation counters"]
    DisplayChecks --> QueueChecks["22 · Texture, mip and attribute workloads<br/>Shared jobs and imageblock stores"]
    QueueChecks --> FrameChecks["22 · Framebuffer, notifications and process identity<br/>Boot selection"]
    FrameChecks --> WindowChecks["22 · Split passes, variants and shadows<br/>Compositor setup and scanout checks"]
    WindowChecks --> StorageChecks["22 · SDHCI, NVMe and GPU mapping checks<br/>Render, dispatch, passes and pixel reference"]
    StorageChecks --> DriverInterfaces["22 · Registration, DMA, fan and HEVC bus<br/>GPU jobs and nested descriptors"]
    DriverInterfaces --> WindowWorkload["22 · Window workload and decoder<br/>Sampler, shadow and render checks"]
    WindowWorkload --> StorageMedia["22 · NVMe and SD reports, HDMI DMA<br/>Compiler captures and compositor callbacks"]
    StorageMedia --> ServiceCases["22 · GPU classes, IOKit MMIO and HDMI IRQ<br/>Metal, AIR and compiler ownership"]
    ServiceCases --> ActivityCases["22 · ACT and SD activity, Ethernet and HDMI<br/>HEVC layouts, Mesa packets and compute"]
    ActivityCases --> CoolingCases["22 · RP1 cooling, platform waits and HDMI sessions<br/>AIR arithmetic, compositor and render completion"]
    CoolingCases --> Reports["22 · CPU and GPU reports, USB block I/O and HDMI DMA<br/>Mesa textures and render tickets"]
    Reports --> ClockService["22 · RTC and NVRAM services, HDMI callbacks<br/>Mesa resource scan and shadow cache"]
    ClockService --> Uart["22 · UART worker, HDMI completion and HVS<br/>Fragment and compute passes"]
    Uart --> Packets["22 · Bluetooth service, HDMI clocks and Skywalk<br/>Render storage and AIR stages"]
    Packets --> Handoff["22 · Wi-Fi firmware, HDMI modes and SDIO cases<br/>Render variants and shader graph traversal"]
    Handoff --> Events["22 · WCL delivery and HDMI modesets<br/>Mesa source order and render jobs"]
    Events --> DirectRegisters[22 · HDMI MMIO and shared Rust NIR traversal]
    DirectRegisters --> CardHost["22 · SDIO2, DAT1, DDC and HVS<br/>NIR variables, attributes and render operations"]
    CardHost --> RadioImage["22 · CYW43455 upload, WCL ranking and HVS publication<br/>AIR traversal, Metal damage and color probes"]
    RadioImage --> BoardCache["22 · Board identity, en0, RP1, WPA2 and EDID<br/>AIR operations and compositor storage"]
    BoardCache --> DarwinHost["22 · Boot media, startup slots, file-backed EAN and radio scripts<br/>V3D passes and QPU reads"]
    DarwinHost --> SharedStartup["22 · Direct Rust startup, board publication, EAN transactions<br/>Wi-Fi command and delivery, graphics locks and tracing"]
    SharedStartup --> Providers["22 · EAN discovery, USB transfers, GPIO, PL011, I²C and SPI<br/>Wi-Fi events, Mesa unpacking and tiling"]
    Providers --> BootMedia["22 · Startup media, EAN, GPIO, radio and mailbox transfers<br/>Rust draw encoding, compiler state and hosted fixtures"]
    BootMedia --> HidUsb["22 · USB, HID, mailbox startup and Wi-Fi transmission<br/>Metal passes, textures, commands and geometry"]
    HidUsb --> Sensors["22 · Sensor services, DVFS, Wi-Fi startup and Metal storage"]
    Sensors --> Coverage["Remaining workloads and FFI review"]
    Cleanup --> SourceKey["21–22 · Runtime source key<br/>Exclude comparisons and isolated tests"]
    SourceKey --> Host
    Coverage --> Code
    Metal --> Code
    Host --> Code

    Synthetic --> Code["All code migrated and integrated<br/>Host checks complete"]
    Code --> FinalPi["Final hardware pass · 8 GB Pi 5<br/>Boot, USB, root selection, login and restart"]
    FinalPi --> Pi["1–9 · Live CPU, GPU and playback checks pending"]
    Pi --> Finish
    FinalPi --> FanPi["Pi 5 fan check pending<br/>Automatic control and RPM"]
    FanPi --> Finish
    FinalPi --> RtcPi["Pi 5 clock check pending<br/>Restart, battery and alarms"]
    RtcPi --> Finish
    FinalPi --> PowerPi["Pi 5 power checks pending<br/>Clocks, readings and key events"]
    PowerPi --> Finish
    FinalPi --> IdentityPi["Pi 5 identity check pending<br/>System Information and About This Mac"]
    IdentityPi --> Finish
    FinalPi --> HeaderPi["Pi 5 header checks pending<br/>Pin access, UART loopback and bus transfers"]
    HeaderPi --> Finish
    FinalPi --> KernelPi["Pi 5 checks pending<br/>Root disk, persistence, I/O and scanout"]
    KernelPi --> Finish
    FinalPi --> ConnectivityPi["Pi 5 checks pending<br/>USB boot and input, Ethernet and pairing"]
    ConnectivityPi --> Finish
    FinalPi --> DriverPi["11–20 · Pi 5 component checks pending"]
    DriverPi --> Finish
    FinalPi --> BootPi["21 · Reference boot and serial checks pending"]
    BootPi --> Finish
    Finish["Review each hardware-dependent operation<br/>for final retirement"]

    classDef integrated fill:#238636,color:#fff
    classDef moved fill:#1f6feb,color:#fff
    classDef pending fill:#ffe2a8,color:#382600
    classDef ongoing fill:#8250df,color:#fff
    class Deprecate,Inventory,Cleanup,Mixed ongoing
    class HostReview integrated
    class Sizing,Sessions,Cache,Diagnostic,A76,HostOnly,Simulator,I2cTiming,EdidModes,RawEdid integrated
    class Fixtures,DriverExports,UvcPayload,HalfUses,HostCases,V3dTiming integrated
    class Access,Draws,UploadWait,WriteOrder integrated
    class AirPointers,PhiStore,StageBindings,ShadowCopy,AudioWords,GpuEndpoints,Notify,DirectCases integrated
    class ClockWrites,Channel,PhyEvents,HciBoot,Deallocate,CardRecovery integrated
    class StationReports,EncoderPlan,DrawRoom,CloseBatch,PairClear,CompositorJobs,Comparisons integrated
    class C,Fan,RTC,Power,Identity,Header,KernelPolicy,Connectivity integrated
    class Board,Media,Disks,Drivers,Radio,MetalTools,MetalTexture,BootArgs,ButtonBuild integrated
    class Grid,UartQueue,RadioBoot,Skywalk integrated
    class Damage,Views,Targets,JournalEdits,ImageLayout,DeviceTree,SharedPitch,PipelinePlans integrated
    class CpuOps,Samples,Replies,Blits,Bank,Settings integrated
    class FloatOperands,FanPoll,Edges,AttachmentPlan,DriveMap integrated
    class Code,FinalPi,Finish,DriverPi,BootPi,Synthetic,Retire pending
    class Tools,Native moved
    class Pi,FanPi,RtcPi,PowerPi,IdentityPi,HeaderPi,KernelPi,ConnectivityPi pending
```

Update this roadmap, the detailed diagram and the relevant file map in the same change as each milestone.
Split a node when only part of it advances. Record the source revision, host checks and target evidence below.
Count each port once. Moving an adapter, passing a reference test or reaching login never advances a port's
hardware or retirement count.

## Rust safety

Start with safe types, checked conversions, slices and explicit ownership. A pointer in the original C code, a
borrow-checker error or a hoped-for speedup does not justify `unsafe`. Prefer an existing sound interface when one
is available. Do not add a dependency just to hide an unsafe operation.

### Enforce the boundary

- Use `#![forbid(unsafe_code)]` at the root of every crate that can be entirely safe. This prevents local overrides.
- If a crate must cross a native or hardware boundary, use `#![deny(unsafe_code)]` at its root. Allow the lint only
  on the smallest necessary item or dedicated leaf module, with a reason. Never disable it across the crate or
  workspace. Keep the safe implementation in separate modules with no exception.
- Require `#![deny(unsafe_op_in_unsafe_fn)]` and `#![deny(clippy::undocumented_unsafe_blocks)]` for first-party Rust.
  Apply the same policy to tests and both build paths. Use explicit blocks around individual unsafe operations,
  including inside unsafe functions. Include the lint checks in Bazel validation as crates land.
- Keep raw bindings, pointer conversion, register access and assembly local to their boundary. Pass ordinary Rust
  values, constrained handles or lifetime-bound borrows to the rest of the crate. Do not expose raw bindings through
  a general-purpose public module. Extract a separate binding crate only when the compilation boundary warrants it.

### Review each exception

1. Identify the external contract and explain why safe Rust cannot express the operation. Cite the relevant header,
   ABI, hardware specification or verified caller. Cover unsafe attributes, foreign declarations and trait
   implementations as well as blocks.
2. Write a local `// SAFETY:` comment explaining why each operation is sound. For an unsafe function, document the
   caller's obligations under `# Safety`. For an unsafe `Send` or `Sync` implementation, justify thread access,
   synchronization and destruction explicitly.
3. Check what can be checked before crossing the boundary. Account for validity, length, alignment, initialization,
   aliasing, lifetimes and ownership as applicable. For interrupts and DMA, establish who may access memory and
   when completion, cache maintenance and ordering make reuse safe.
4. A safe wrapper must be sound for every call that safe Rust permits. If an obligation can only be met by the
   foreign caller, keep that entry point unsafe and carry the obligation there. Never let a panic unwind across
   the native boundary. Review the exception when callers or layouts change and remove it when no longer needed.

For the pacing pilot, keep `hevc-bitstream/src/pace.rs` entirely safe. The C-facing adapter owns the contract for
`struct pace *` and limits the mutable borrow to the call. A null check alone cannot establish pointer validity or
exclusive access. The pacing algorithm takes a normal mutable reference and has no knowledge of raw pointers.
Run the existing C workload through this adapter so verification covers the boundary as well as the algorithm.

## Phase 0 — Build foundation

Start with infrastructure only. Keep the existing [Makefile](../Makefile), installer and production build operational.
Do not Bazelize the C++ tree. Introduce the first real package with the pacing port. Until a Rust target exists,
report only the infrastructure checks that ran. An empty target pattern is not a successful Rust test run.

| File | Responsibility |
| --- | --- |
| `.bazelversion`, `MODULE.bazel`, `MODULE.bazel.lock` | Pin Bazel, Bzlmod dependencies, Rust rules and toolchains. |
| `BUILD.bazel`, `REPO.bazel` | Export shared build inputs and keep local output trees out of package discovery. |
| `.bazelrc` | Configure local caching, BuildBuddy, lint, CI and release profiles. Allow ignored `user.bazelrc` overrides. |
| `Cargo.toml`, `Cargo.lock` | One virtual workspace with `crates/*` members, shared metadata, lints and dependency versions. |
| `rust-toolchain.toml`, `rustfmt.toml` | Match Bazel's Rust version and formatting policy. |
| `.gitignore` | Exclude Bazel symlinks, Cargo output and local configuration. Commit both lockfiles. |
| `.github/workflows/ci.yml` | Preserve native checks and add Bazel checks for supported Rust targets. |

The pilot pins Bazel 10.0.0rc5 and Rust 1.100.0. The [lab CLI](../crates/tools-lab/Cargo.toml) uses
[rules_rs](https://github.com/hermeticbuild/rules_rs) with `crate.from_cargo` for Cargo dependencies. Keep crate
versions and features in Cargo manifests. Declare local target dependencies and non-Rust inputs explicitly in Bazel.
Keep the lockfiles fixed in CI. Pin compatible versions when implementing the foundation.

### Cache and CI policy

| Context | Read shared cache | Write shared cache | Build events |
| --- | --- | --- | --- |
| Local development | Opt in with read-only access | Never | Opt in for eligible targets |
| PR and pre-merge checks | Only if safe without exposing secrets | Never | No authenticated uploads from untrusted code |
| Trusted push to `main` | Yes | Eligible public-source actions only | Authenticated BuildBuddy results |
| Private inputs, signing and physical lab work | No | Never | Local only |

- Use a bounded local disk cache. Give PR jobs an isolated writable cache that is discarded with the job. Disable
  shared cache saves in CI actions and wrappers, including post-job saves. Never share a writable runner cache with PRs.
- For PRs, disable remote execution and set `--remote_upload_local_results=false`. Enforce read-only access on the
  service as well. A PR can change build flags. Give it no write-capable credentials. Run without remote access when
  reads would require exposing a secret. Never check out untrusted code in a privileged workflow.
- Use [BuildBuddy authentication](https://www.buildbuddy.io/docs/guide-auth/) separately for the remote cache and
  Build Event Service. Keep credentials in ignored local settings or trusted CI secrets. Keep anonymous reporting off.
  Restrict remote use to builds whose inputs, command lines, logs and outputs are suitable for sharing.
- Split actions at meaningful dependency boundaries. Avoid whole-repository globs, absolute checkout paths, timestamps,
  incidental environment variables and per-commit stamping in reusable actions. Keep build outputs in declared locations.
  Share flags between equivalent jobs. Keep architecture, SDK, profile and ABI differences in the action inputs.
- Confirm reuse with a cold build, an unchanged repeat and a one-crate edit. Inspect cache hits and rebuilt dependents
  in BuildBuddy. Check that a PR produces zero shared writes. Never reuse cached results as evidence of a fresh Pi run.

For local public-source builds, put both lines below in the ignored `user.bazelrc` with a read-only
BuildBuddy key. Keep the file private. The profile requires this configuration and enables authenticated
build events as well as cache reads. Use `bazel test --config=buildbuddy //crates/...` to opt in. Avoid
printing rc contents or enabling `--announce_rc` when credentials are present.

```text
build:buildbuddy-auth --remote_header=x-buildbuddy-api-key=READ_ONLY_KEY
build:buildbuddy-auth --bes_header=x-buildbuddy-api-key=READ_ONLY_KEY
```

To enable trusted publishing, first create the `buildbuddy` GitHub environment and restrict deployments to
the `main` branch. Store `BUILDBUDDY_API_KEY` with cache write access only in that environment. Set the
repository variable `BUILDBUDDY_ENABLED` to `true` last. The protected push job replaces the ordinary Rust
matrix for those pushes. It fails if the credential is missing and removes the temporary rc file on exit.
PRs and manual runs use the ordinary matrix without the environment or a remote endpoint. Native jobs never
select this profile. Leave publishing disabled until the environment restriction is in place.

Start with Linux x86-64, Linux ARM64 and macOS ARM64 for portable crates. Select compatible platforms explicitly for
Apple frameworks, host tools and freestanding targets. Run rustfmt and Clippy through Bazel alongside existing host
checks. Keep the native suites visible until their coverage is accounted for. Add the existing QEMU CPU checks when
the cross-toolchain is available. Keep hardware and signing jobs isolated from PR code.

Once the packages exist, use these commands for development, CI and release builds.

```sh
bazel build //crates/...
bazel test //crates/hevc-decoder:tests
bazel test --config=ci //...
bazel build --config=release //crates/...
```

`//...` covers Bazel targets only. It does not imply that the full runtime or the Pi has been tested.

## Repository layout

This is the target tree for tracked files at the repository root. Keep new components under `crates/`.
Before adding a root entry, identify the repository-wide need and update this tree in the same change.

```text
Pectin/
  .agents/              Repository skills
  .github/              CI and repository automation
  assets/               Project artwork and shared documentation images
  config/               Shared Raspberry Pi firmware profiles and boot arguments
  crates/               First-party components and their private resources
  docs/                 Guides, architecture, migration records and issues
  drivers/              Retained upstream driver sources and interfaces
  graphics/             Retained upstream graphics sources and interfaces
  kernel/               Retained upstream kernel sources and interfaces
  media/                Retained upstream media sources and interfaces
  platform/             Retained upstream platform sources and interfaces
  tests/                System tests, cross-component fixtures and hardware probes
  third_party/          Dependency recipes, patches, compatibility headers and licenses
  tools/                Retained upstream tools and interfaces

  README.md             Project overview and getting started
  AGENTS.md             Repository working agreements
  ACKNOWLEDGMENTS.md    Credits and provenance
  LICENSE               Project license
  .gitignore            Local inputs and build outputs
  .bazelrc
  .bazelversion
  BUILD.bazel
  MODULE.bazel
  MODULE.bazel.lock
  REPO.bazel
  Cargo.toml
  Cargo.lock
  rust-toolchain.toml
  rustfmt.toml
  Makefile              Shared build and test entry points
  pectin-prepare        Public installer entry point
```

Keep the existing `make` and `./pectin-prepare` commands working as their implementations move. Keep private inputs,
generated output and local settings in ignored paths such as `inputs/`, `build/`, `target/`, `bazel-*` and `user.bazelrc`.

### Component ownership

Put implementation, component tests, documentation and resources together. For example, the
[lab tool](../crates/tools-lab/README.md) owns its recovery image builder and firmware settings. Only profiles
shared by normal Pectin installations belong in [config/](../config/). The [GPU diagnostic](../crates/tools-gpu-test/README.md)
owns its native adapters. Its comparison against the original implementation belongs in [tests/](../tests/).

| New work | Destination under `crates/` |
| --- | --- |
| Startup, CPU compatibility, kernel ABI and runtime | `kernel-*` |
| Board support and shared hardware interfaces | `platform-*` |
| Kernel drivers | `driver-*` |
| Metal, shader compilation, compositing and GPU submission | `graphics-*` |
| HEVC commands, decoding and VideoToolbox | `hevc-*` |
| Intel application compatibility | `rosetta-*` |
| Installer, build tools, diagnostics and lab utilities | `tools-*` |

Extend the existing owner first. Give a new standalone tool a [tools index](tools.md) entry and a README covering
its host, inputs, effects and required privileges. Create subdirectories such as `native/` or `recovery/` only when
the component has files to put there.

Group crates by responsibility and lifetime. The prefix identifies the subsystem within one flat workspace.
Use a crate for a distinct responsibility, dependency boundary or compilation environment. Use snake_case modules
under `src/` for related implementation details. A source file, test case or migration phase alone does not warrant
a new crate. Extract shared code only when concrete consumers need it. Give it a domain name and an owner.

| Convention | Current pacing library |
| --- | --- |
| Directory and Bazel package | `crates/hevc-bitstream/` |
| Cargo package and Rust import | `pectin-hevc-bitstream` and `pectin_hevc_bitstream` |
| Bazel library and test targets | `//crates/hevc-bitstream` and `//crates/hevc-bitstream:tests` |
| First module | `src/pace.rs`, declared by `src/lib.rs` |

Each package owns its `BUILD.bazel`, `Cargo.toml` and `src/`. Libraries start at `src/lib.rs` and executable tools
at `src/main.rs`. The pilot started with pacing in `hevc-decoder`. The shared implementation moved to
`hevc-bitstream` when the [standalone archives](issues/fixed/092-hevc-cargo-abort.md) needed separate panic
handlers. The V3D example shows how a larger package grows without another workspace level.

```text
crates/
  hevc-bitstream/
    BUILD.bazel
    Cargo.toml
    src/
      lib.rs
      pace.rs
  graphics-v3d/
    BUILD.bazel
    Cargo.toml
    src/
      lib.rs
      device.rs
      iokit.rs
      job.rs
      offline.rs
      shader.rs
```

### Initial package boundaries

The C migration began with 12 packages. The shared A76 library now serves both the host and the EL1 build.
The graphics layout library serves three consumers with [different panic runtimes](#metal-stencil-pitch).
The table describes responsibilities and allowed integration points.
Derive actual Bazel dependencies from callers as each module moves.

| Package | Responsibility and boundary |
| --- | --- |
| `graphics-air` | Translate Apple shader bitcode through LLVM and Mesa. Keep the C++ compiler passes native. |
| `graphics-compiler` | Coordinate Metal compilation and the existing LLVM compatibility symbols. Use `graphics-air` for translation. |
| `graphics-compositor` | Compose desktop surfaces and manage the compositor stream in macOS user space. |
| `graphics-layout` | Share UIF geometry and stencil pitch between V3D, the render compiler and the Metal device. Keep native exports and panic handlers out of this library. |
| `graphics-v3d` | Encode GPU jobs and expose the IOKit and offline backends. The kernel GPU driver stays in `drivers/gpu/`. |
| `hevc-bitstream` | Own safe frame pacing, bitstream parsing, decoder state and command generation. |
| `hevc-commands` | Removed at `7dae6379`. The layout and bitstream tests now invoke Rust directly. |
| `hevc-decoder` | Supply the native decoder and pacing comparisons and the standalone CABAC workload. |
| `hevc-layout` | Share SAND geometry and scratch sizes across kernel and user space. |
| `hevc-registers` | Validate commands and prepare both register lists for the driver and host comparisons. |
| `hevc-videotoolbox` | Connect the engine, plug-in, video surfaces and decoder to macOS. Consume both shared libraries directly. |
| `kernel-a76` | Select instruction replacements in safe, freestanding Rust. The host converter and EL1 select different address spaces. |
| `kernel-el1` | Handle kernel-level CPU compatibility and the interrupt controller under EL1 linker constraints. |
| `kernel-el2` | Provide resident EL2 services under their own entry, register and image-size constraints. |
| `rosetta-hook` | Preserve the specialized runtime contract with the existing assembly hook. |
| `tools-cpu-translate` | Convert instruction streams on the build host. Preserve the command's binary input and output. |
| `tools-gpu-test` | Exercise the V3D backend offline on a Mac or on the physical Pi GPU. |

### Dependency rules

- Keep build-host tools, diagnostic executables and test helpers out of production library dependencies. A tool may
  use the same portable library as a runtime component. Build each for its own target.
- Keep kernel, driver and platform code freestanding. They may consume portable logic compatible with their target.
  Do not pull in user-space frameworks, host tools or an allocator through a transitive dependency.
- Keep macOS integration at the edges. For example, the video engine supplies timestamps and decoding costs to
  `hevc-bitstream`. The pacing module has no dependency on the engine, VideoToolbox or the GPU.
- Keep kernel and user-space implementations behind their existing interfaces. Share only the necessary layouts
  and portable logic. Avoid cyclic dependencies and catch-all `common`, `core` or `utils` packages.

### During the migration

The C phase leaves native code in `drivers/`, `graphics/`, `kernel/`, `media/`, `platform/` and `tools/`.
Limit changes there to preserving existing behavior, integrating verified ports and porting changes from
[upstream Pectin](https://github.com/Cosmo/pectin). Put new Pectin features in the owning crate even when the
original implementation still lives in a legacy directory. Keep feature work separate from behavior-preserving ports.

Keep the source path and revision for [upstream comparisons](rust-retirement.md#work-order). Update build rules,
tests, documentation and packaging as consumers move. For example, the [GPU diagnostic](../crates/tools-gpu-test/)
owns the production workload and an independent [offline reference](../crates/tools-gpu-test/src/reference.rs).

Keep LLVM, Mesa and Trusted Firmware-A integration in
`third_party/`, including Mesa's compatibility headers and patches. Resolve published Rust dependencies through Cargo
and Bazel. Discuss new dependencies before adoption. If vendoring is justified, put external material in
`third_party/`. Keep adapted code's notices with the implementation even when the destination is a first-party crate.
Follow [ACKNOWLEDGMENTS.md](../ACKNOWLEDGMENTS.md) and the [distribution rules](runtime.md#runtime-distribution).

Keep public headers, cross-language layouts, generated shader data, HEVC tables, `.metal` sources and assembly in
place while consumed. In particular, `graphics/metal/device.m` includes `mfws_glue.inc` and keeps
`stage_damage.inc` in its comparison branch.
The former `mfws_hdr_backdrop.inc` now lives in `graphics-compositor/src/fragment/hdr.rs` under `crates/`.
The [shader reference](../crates/graphics-compositor/src/color_nir/test_ffi/reference/shader.rs) also lives in Rust.
Trace tests, generators and packaging scripts before dropping dependencies on private headers or fragments.

### Phase 22 — Continuous deprecation

Review native consumers whenever a caller moves to Rust or an upstream change touches a port. Use the
[retirement map](rust-retirement.md) to record what still depends on each operation. A single translation unit
can contain several roles.

| Native role | Evidence and action |
| --- | --- |
| Active | A production caller, build tool or supported installation path still selects the operation. Identify the caller and the work left to port. |
| Required adapter | A named consumer needs a verified ABI, platform or toolchain interface. Document the boundary and keep it working. |
| Comparison | Only an explicit comparison or test uses the old implementation. Keep the workload isolated from production and record what it checks. |
| Dormant | No consumer selects the implementation. Confirm coverage and remove it once the replacement is complete. |

After host parity, switch verified callers and check the resulting artifacts. Drop obsolete build selectors, link
inputs and exports as their last users move. Remove superseded implementations and migration-only wrappers
when no production, test or tool needs them. Keep the necessary parts of a mixed file until their users move.

Record [final retirement](rust-retirement.md#verification-and-sign-off) per operation after consumer review.

- **Hardware-dependent operations** require the relevant workload on the 8 GB Pi 5. Verify the replacement there
  before disconnecting a hardware workaround or runtime fallback.
- **Host-only operations** can close with host evidence and a documented reason for marking the Pi check
  **N/A**. Leave any separate device workload open. For example, a host simulation cannot verify GPU submission.

## System checklist

Green means a reviewed Rust implementation passed host checks and the production build selects it.
Dashed edges lead to native adapters in the owning crate (blue).
Purple marks host comparisons. Amber marks checks deferred to [final Pi verification](#final-pi-verification).
Uncolored components provide context.
The [retirement map](rust-retirement.md) records the remaining consumers. Only mark a port migrated after
applicable target checks and retirement.

```mermaid
flowchart TD
    Installer[Installer or manual build] --> Translate["Host instruction translation<br/>Original host.c retired · Pi N/A"]
    Installer --> Fingerprint[Runtime source key, ordered downloads and fresh product receipts]
    Installer --> ButtonBuild[Power button addresses and vtable checks]
    ButtonBuild --> ButtonDriver
    Translate --> HostStdio[Direct libc streams and error status]
    Translate --> A76[Shared Cortex-A76 instruction selection]
    EL1 --> A76
    A76Test[Direct Rust instruction assertions] --> A76
    MacProbes[Apple Silicon hardware comparisons] --> EL1
    PiProbes[Storage, header and instruction diagnostics] --> FinalPiProbes[Pi execution pending]
    Translate --> Boot[Boot image]
    Installer --> BootRecord[Boot arguments, serial slot and radio handoffs]
    Installer --> AppleTree[IM4P parsing, Apple tree, reservation offsets, clock and identity patches]
    Installer --> DriveSettings[Per-drive root, logging, UART and fan settings]
    Installer --> DriveGpt[Protective MBR, GPT copies and xART role and checksum]
    DriveGpt --> WritePlan[Ordered source installation writes]
    SparseRanges[APFS data and hole offsets] --> Extents[Coalesce sparse extents]
    Extents --> WritePlan
    WritePlan --> PublishPlan[Python parent writes scratch plan]
    Receipts[ARM runtime receipt and signed bundle checks] --> Prebuilt[Prebuilt runtime and Python write plan]
    Prebuilt --> PublishPlan
    PublishPlan --> SwiftWriter[Swift checks, consent and disk I/O]
    BootFiles --> WritePlan
    DriveSettings --> BootFiles[Staged BOOT files]
    Boot --> BootFiles
    AppleTree --> InitialBank[CHRP v2 proxy and driver bank]
    AppleTree --> BootRecord
    BootRecord --> ImageLayout[Boot reservations, Stage 1 generation, transfers and zero fill]
    ImageLayout --> PublishImage[Python parent replaces packed image]
    PublishImage --> Boot
    Boot --> EL2[Resident EL2 services]
    EL2 --> EL1[EL1 controller and shim]
    EL1 --> CpuMath[FlagM liveness, integer vectors, rounding and scalar extension]
    EL1 --> KeptSlot[FlagM table index]
    EL1 --> ScalarAccess[Resolve and transfer scalar spans]
    ScalarTest[Direct Rust scalar fixture] --> ScalarAccess
    EL1 --> FloatInputs[Scalar and complex floating-point operands]
    FloatInputs --> FloatAsm[Native arithmetic and live register state]
    EL1 --> IrqOwner[GIC setup, interrupt ownership and redelivery]
    EL1 --> Drivers[Kernel drivers]
    Drivers --> FanDriver[RP1 fan driver]
    FanDriver --> FanPolicy[Fan control and RPM requests]
    FanDriver --> PollSample[Temperature validity and PWM update decision]
    FanDriver --> FanStart[Connector routing and PWM probe decisions]
    FanDriver --> FanReport[Registry values from a locked snapshot]
    PollSample --> ClockGuard[Clock hysteresis]
    Mailbox --> ClockGuard
    FanPolicy --> FanTrips[Thermal trips and hysteresis]
    FanPolicy --> FanRange[Feedback loss and observed RPM range]
    FanDriver --> FanFilter[Temperature filtering]
    FanDriver --> FanPwm[Duty slew and PWM ticks]
    FanDriver -.-> FanAbi[Fan policy interface]
    Drivers --> RtcDriver[DA9091 clock and IORTC]
    RtcDriver --> RtcTime[Epoch validation and write throttling]
    RtcDriver --> RtcStart[Locked calendar update, alarm preservation and retry]
    RtcDriver --> RtcBattery[Battery reporting and charging]
    RtcDriver --> RtcFrames[Shared frame exchange for native and simulated clocks]
    RtcFrames --> Channel[Shared Rust FIFO and frame exchange]
    Channel --> Mailbox[Native locking, MMIO, barriers and DMA copies]
    RtcTime --> RtcFrames
    RtcFrames -->|Successful write| ClockHistory[Update limiter history and written value]
    RtcDriver -.-> RtcAbi[Clock policy interface]
    Drivers --> PowerDriver[CPU clock and power reporting]
    PowerDriver --> Governor[Frequency selection and load accounting]
    Governor --> LoadSample[Busiest CPU and time at the acknowledged rate]
    Governor --> Rates[Startup, rate tables, caps and ARM and V3D replies]
    Governor --> TimeAtRate[Time at each frequency, reporting windows and operating points]
    PowerDriver --> Rails[PMIC commands, rail parsing and power readings]
    Rates --> Mailbox
    Rails --> RailSnapshot[Fourteen rail readings]
    Rails --> Mailbox
    PowerDriver -.-> PowerAbi[Governor and PMIC interfaces]
    Drivers --> ButtonDriver[Power button and HID service]
    ButtonDriver --> Button[GPIO sample, debounce, arming and HID decision]
    Button --> Key[Power key events and hold duration]
    ButtonDriver -.-> ButtonAbi[Button policy interface]
    Drivers --> Sysinfo[System information and IORegistry publication]
    Sysinfo --> FirmwareReply[Firmware commands, versions, LPDDR registers and product names]
    Sysinfo --> Mailbox
    Sysinfo --> BoardRevision[Product name, processor and board picture selection]
    Sysinfo --> ChipRevision[BCM2712 chip revision]
    Sysinfo -.-> IdentityAbi[Board identity interface]
    Drivers --> HeaderDriver[RP1 GPIO, I²C and SPI user clients]
    HeaderDriver --> Requests[Controller access, inventory and request validation]
    HeaderDriver --> GpioEvents[Edge saturation and collection readiness]
    HeaderDriver --> I2c[DesignWare I²C transactions and transfer replies]
    HeaderDriver --> Spi[SPI firmware limits, divisor and transfer replies]
    HeaderDriver -.-> HeaderAbi[GPIO request and bus transaction interfaces]
    I2c --> BusIo[Register access and interrupt waits]
    Spi --> BusIo
    Drivers --> SerialDriver[PL011 and IOSerialFamily]
    SerialDriver --> SerialQueue[Native queue storage, register access and lock]
    SerialQueue --> QueuePolicy[Line programming, waits, transfers and FIFO service]
    SerialDriver --> Line[UART divisor, framing, receive events and queue flags]
    SerialDriver --> SerialProtocol[Shared IOSerialFamily events and state flags]
    SerialDriver -.-> SerialAbi[UART line interface]
    Drivers --> Nvram[IONVRAMController]
    Nvram --> NvBank[Bank bounds]
    Nvram -.-> NvramAbi[Bank range interface]
    Nvram --> NvStore[AppleNVMeEAN storage]
    NvStore --> StoreGpt[Startup disk GPT validation and partition selection]
    NvStore --> Journal[Journal metadata encoding and validation]
    NvStore -.-> NvStoreAbi[GPT and journal interface]
    StoreGpt --> StoreCrc[CRC32]
    Journal --> StoreCrc
    NvStore --> StoreCrc
    Drivers --> IoMapping[Device register mappings]
    IoMapping --> IoPages[Page range and byte displacement]
    IoMapping -.-> IoPagesAbi[I/O page interface]
    Drivers --> RootLookup[BSD root lookup]
    RootLookup --> Discovery[One-shot board discovery]
    RootLookup --> RootActions[Media checks and actions after lookup]
    RootLookup -.-> StartupAbi[Startup policy interface]
    RootLookup --> Addon[Add-on driver callbacks]
    Addon --> AddonResult[Scanout result conversion]
    Drivers --> Usb[Apple USB on RP1]
    Usb --> PciRoute[PCI address decoding and BAR routing]
    Usb --> Handoff[xHCI probe, DWC3 tuning, reset and DMA page plans]
    Usb -.-> UsbAbi[USB bridge and handoff interfaces]
    Drivers --> Ethernet[RP1 Ethernet]
    Ethernet --> Gem[PHY commands, link mode and GEM configuration]
    Gem --> PhyEvents[MDIO validity, PHY sample and link transition]
    PhyEvents --> LinkOwner[Native link state, MAC, TimeSync and notifications]
    Ethernet --> RxChecksum[Receive checksum flags and sum]
    Ethernet --> NetInterface[Darwin requests, flags, MTU and media]
    Ethernet -.-> EthernetAbi[GEM and network interfaces]
    Drivers --> Bluetooth[CYW43455 UART transport]
    Bluetooth --> H4[H4 packet framing and command tracking]
    H4 --> BootReply[Cold command exchange, resets and baud changes]
    H4 --> BtPump[Locked receive and transmit queues]
    BtPump --> BtSession[Session, watch, line events and sleep decisions]
    BtSession --> SerialProtocol
    H4 --> Reports[Chip version and LE cancellation replies]
    Bluetooth -.-> H4Abi[H4 interface]
    FanDriver --> CoolingTree[Cooling map and fan discovery]
    Drivers --> SmcKeys[SMC keys, thermal reads, power and HID reports]
    Drivers --> Activity[ACT discovery, startup levels and blink timing]
    Activity --> SdActivity[SD request uses published GPIO levels]
    Drivers --> Rp1Pci[RP1 discovery, DMA windows and interrupt routing]
    HeaderDriver --> PinMux[Pin claims, mux and firmware declarations]
    I2c -->|Direct Rust call| BusTiming[DesignWare timing]
    Mailbox --> Property[Decoder votes, telemetry, thermal transitions and clock requests]
    DirectCases --> SimulatedFifo[Shared Rust mailbox simulation]
    SimulatedFifo --> Property
    SimulatedFifo --> EdidBlocks
    DirectCases --> MetalWorkloads[Metal layers, blending and heap checks]
    DirectCases --> CompositorWorkloads[Picture history, rings, scheduling and submission]
    CoolingTree --> TreeView[Shared Rust property lookup and cell decoding]
    Activity --> TreeView
    Rp1Pci --> TreeView
    Rp1Pci --> IoPages
    NvStore --> JournalPlan[Recovery, commit order and write planning]
    JournalPlan --> JournalEdits[Read padding, key swaps and erasures]
    NvStore --> BoardKeys[Board identity derivation]
    Drivers --> NativeTask[Native process name matching]
    PciRoute --> ConfigBytes[Whole PCI reads, masked writes and controller lookup]
    Ethernet --> RingsGem[Ring startup, transmit publication, receive batches and missed starts]
    Bluetooth --> BlueTool[Probe replies and chip publication]
    Drivers --> CameraPolicy[IMX219, CSI, UVC and image processing]
    CameraPolicy -->|Direct Rust call| BusTiming
    CameraPolicy --> UvcPayload[UVC descriptors, stream timing, sensor units and payload copies]
    CameraPolicy --> CsiCapture[Sensor probes, mode and layout selection, controls, receiver startup and stop]
    CsiCapture -->|Direct Rust call| DmaAddress
    Drivers --> HdmiAudio[Stream formats, speaker masks, buffer bounds and transport]
    HdmiAudio --> AudioWords[Clock readback, MAI, InfoFrame, DMA, PCM frames, progress and watchdog]
    Drivers --> CodecPolicy[Identity, mapping, submission and session tracking]
    CodecPolicy --> TreeView
    CodecPolicy --> Check
    RootLookup --> BootDisk[Boot arguments, tree traversal and partition selection]
    BootDisk --> BootProps[Boot, reset, USB, HDMI, DMA and Ethernet properties]
    BootProps --> Targets[I²C and SPI target collection]
    Targets --> HeaderDriver
    BootDisk --> BlockIo[Shared Rust block requests, partition tables and physical runs]
    BlockIo --> NvmePolicy[NVMe admin and I/O waits, polled I/O, host memory, trim and shutdown]
    NvmePolicy --> DmaAddress[Shared PCIe DMA conversion]
    Rp1Pci --> DmaAddress
    NvmePolicy --> Deallocate[Split discards and plan unmap batches]
    Deallocate --> TrimIo[Native DMA and submission]
    BlockIo --> SdPolicy[SD startup, recovery, partition inspection, raw and mapped requests]
    SdPolicy --> CardPower[Handle hotplug, initialize card and plan power negotiation]
    SdPolicy --> CardRecovery[Transfer attempts, identity checks and speed limits]
    Display --> MonitorPolicy[Polling, connector order, EDID, timing selection, HDR and IOAV records]
    MonitorPolicy --> Notify[Plan notification slots and port releases]
    Notify --> PortOwner[Native Mach send rights and callbacks]
    Mailbox --> EdidBlocks[DDC clocks, header checks, retries and extension reads]
    EdidBlocks --> RawEdid[Validate and parse base, CTA and DisplayID blocks]
    RawEdid --> EdidModes[Merge timings, select preference and add high rates]
    EdidModes --> MonitorPolicy
    MonitorPolicy --> HdmiLink[Sink handshake, retries, clocks, transmitter sequencing, planes and HDMI packets]
    Display --> FramePolicy[Framebuffer and scanout requests, cursor, colors and swaps]
    FramePolicy --> Latch[HVS latch, address words and redraw eligibility]
    Latch --> JobMatch[Direct job match before and after waiting]
    Drivers --> GpuPolicy[V3D memory, submissions, queue replies, client time and recovery]
    GpuPolicy --> GpuEndpoints[CL, TFU and CSD endpoints, cache spans, overlap and paired retirement]
    GpuEndpoints --> GpuOwner[Native authorization, pinning and rollback]
    GpuPolicy --> Display
    Drivers --> Sdio[SDIO commands, CIS tuples, core discovery and firmware]
    Sdio --> TreeView
    Sdio --> RadioFirmware[Boot data extraction and CRC32]
    Bluetooth --> HcdDescriptor[HCD descriptor validation and page mapping]
    HcdDescriptor --> HcdRecord[Read aligned HCD words and upload records]
    Bluetooth --> RadioFirmware
    Sdio --> StationPolicy[Scan matching, join retries, worker scheduling and station records]
    StationPolicy --> CheckIes[Information element validation]
    AppleWifi --> CheckIes
    StationPolicy --> AppleWifi[WCL, Skywalk and channel reports]
    StationPolicy --> Personal[Personal network selection and record copy]
    AppleWifi --> StationReports[Country, active BSS, traffic and extended BSS]
    AppleWifi --> TxRings[Packet ring cursors and transmit priorities]
    TxRings --> WifiInspection[Freestanding Wi-Fi ABI inspection]
    TxRings --> PacketsNative[Native endpoint lock, packet storage and completion]
    Drivers -.-> DriverAbi[Native device and kernel adapters]
    DriverCases[Native driver workloads] -->|Probe and recovery| CameraPolicy
    DriverCases --> GpuEndpoints
    DriverCases --> HdmiAudio
    DriverCases --> Gem
    DirectCases --> RtcFrames
    DirectCases --> FanDriver
    DirectCases --> ButtonDriver
    DirectCases --> BoardRevision
    DirectCases --> HdmiAudio
    DirectCases[Direct Rust workloads] -->|I²C framing and NV12 planes| CameraPolicy
    DirectCases --> SdPolicy
    DirectCases --> NvmePolicy
    DirectCases --> Sdio
    DirectCases --> AppleWifi
    DirectCases --> MonitorPolicy
    DirectCases --> FramePolicy
    DirectCases --> GpuEndpoints
    DirectCases --> IdentityVectors[Three SHA-256 known answers]
    IdentityVectors --> IdentityDigest[SHA-256]
    BoardKeys --> IdentityDigest
    DriverCases --> BoardKeys
    DriverCases --> Property
    Installer --> Metal[Runtime source key, Metal metadata and notices]
    OfflineTools[Offline graphics and media commands] --> LogoEncoder[BGRA palette and run encoding]
    OfflineTools --> LibraryArchive[Metal slices, functions and bitcode extraction]
    OfflineTools --> CabacGenerator[HM context table generation]
    class LogoEncoder,LibraryArchive,CabacGenerator integrated
    Metal --> FixedShaders[Fixed V3D recipes, program layout and pin checks]
    Metal --> Slice[Renderer archives, links, arm64e preparation and universal merge]
    OfflineTools --> GpuAssembly[Mesa decoders and GPU diagnostic assembly]
    Metal --> DrawRecords[Inline bytes, reflected bindings, fragment configuration and direct draws]
    DirectCases --> EncoderCases[Argument writes, texture ID reuse, vertices and transfers]
    EncoderCases --> DrawRecords
    DrawRecords --> MirrorTransfers[Upload cursors and attachment writeback]
    class MirrorTransfers integrated
    class GpuAssembly,DrawRecords integrated
    SliceTest[Rust fixture with 11 recorded SDK words] --> Slice
    Metal --> MipChain[Texture pitches, mip layout and allocation policy]
    MipChain --> Heap[Buffer placement, texture reuse and eviction]
    Metal --> Library[Library selection, MTLB parsing and shader names]
    Library --> AIR
    MipChain --> SharedPitch[Shared depth and stencil binding, attachment mips and UIF geometry]
    SharedPitch --> Layout
    Attachments --> SharedPitch
    MipChain --> Views[Descriptor checks and texture view offsets]
    Views --> BlitPlan[CPU transfer layout, mip runs and blit ranges]
    Views --> RenderAttachments[Image, store, resolve, samples and pass extent]
    RenderAttachments --> LateStores[Late color, depth and stencil stores]
    Metal --> DrawClass[Shader names, draw classification, layer sampling, placement and desktop quads]
    DrawClass --> CpuDrawing[Pixel conversion, fills, clipped blits and compact triangles]
    DrawClass --> ResidentDraws[Fixed geometry, compute, texture and submission plans]
    ResidentDraws --> SharedSupertiles[Shared Rust grid with separate 255 and 256 budgets]
    class CpuDrawing,ResidentDraws,SharedSupertiles integrated
    Metal --> EncoderPlan[Capabilities, pipelines, reflection, mirrors, samplers, replay, events, display and IOSurface planes]
    EncoderPlan --> TilePlan[Tile layout, validation, bindings, grid and pass resumption]
    EncoderPlan --> SamplerId[Sampler and texture identifiers]
    EncoderPlan --> EncoderGeometry[Vertex attributes, geometry and inline copy plan]
    EncoderGeometry --> BufferOwner[Native allocation, copies and retention]
    FixedShaders -.-> FixedNative[Mesa compiler and NIR builders]
    Installer --> Rosetta[Rosetta hook]
    Rosetta --> EL1
    Metal --> AIR[AIR translation, diagnostics, shader lifetime and lowering]
    AIR --> Linking[Visible functions and helper inlining]
    Linking --> Interface[Stage metadata and shader inputs and outputs]
    Interface --> StageBindings[Integer widths, vertex stores, varying slots and return checks]
    StageBindings --> ThreadValues
    StageBindings -.-> AirNative
    AIR --> Globals[Shared memory, inline samplers and constant tables]
    Globals --> ValueCache[LLVM values, constant expressions and GEP indices]
    MemoryOps --> Atomics[Atomic operations and OpenCL memory calls]
    Pointers --> Addresses[Pointer comparisons, selects and phi stores]
    Addresses --> MemoryOps[Private arrays, address calculation, loads, stores and memory intrinsics]
    AIR --> Flow[Block order, phi storage, I/O slots and SIMD barrier uniformity]
    Flow --> Unroll[Private array loop unrolling]
    Flow --> WideInt[64-bit arithmetic pass order and convergence]
    AIR --> Pointers[Pointer roots and nullability]
    Flow --> PhiPlan[Pointer queries and phi temporary selection]
    PhiPlan --> Pointers
    Flow --> PhiStore[Resolve branches and store incoming scalar, aggregate and pointer values]
    PhiFixture[Native pointer query and store comparisons] --> PhiPlan
    PhiFixture --> PhiStore
    AIR --> Analysis[LLVM type and use analysis]
    AIR --> AirTextures[Texture operations and size queries]
    AirTextures --> InlineSlots[Deduplicate inline samplers]
    AIR --> WorkItems[OpenCL grid dimensions and image channel queries]
    WorkItems --> ShuffleCL[OpenCL one- and two-vector shuffles]
    ShuffleCL --> ShuffleWidth[Shuffle input compatibility]
    AirTextures --> Compiler
    AIR --> Numeric[Arithmetic, casts, vectors, aggregates and return values]
    AIR --> Imageblock[Tile data and imageblock stores]
    Imageblock --> TileLayout[Tile shader detection and initial reservation]
    AIR --> Simd[SIMD groups and tile shader operations]
    Simd --> TileThread[Metal tile positions and thread indices]
    TileThread --> ThreadValues[Compute and tile thread arguments]
    AIR --> ArithmeticCalls[Arithmetic dispatch and direct stores of secondary results]
    ArithmeticCalls --> Intrinsics[Arithmetic intrinsics and casts]
    Intrinsics --> Lower[Comparisons and arithmetic builders]
    AIR --> Math[Arithmetic and control flow]
    Math --> ScalarConstants[Numeric scalar constants]
    ScalarConstants --> VectorConstants[Numeric vector assembly]
    AIR --> Stitch[Stitching and function constant tables]
    Compiler --> PackConstants[Pack scalar and raw function constants]
    PackConstants --> Constants
    Stitch --> Constants[Direct specialization, constructors and diagnostics]
    AIR --> Reflect[AIR tree, Metal bindings, vertex masks and OpenCL layout]
    AIR --> BC[BC1–5 texture reads]
    AIR --> Compiler[Shader compilation, variant traversal, dispatch, draw preflight and pass cleanup]
    Compiler --> ShaderReport[Shader diagnostics, instruction counts and disassembly]
    Compiler --> ProgramMetadata[AIR properties, V3D device revisions and program records]
    ProgramMetadata --> ClearRounding[ARM64 and Intel XR clear rounding]
    class ProgramMetadata,ClearRounding integrated
    class ShaderReport integrated
    Compiler --> RenderState[Metal raster, viewport, stencil, visibility and draw bounds]
    RenderState --> Attributes[Base vertex, point coordinates and stencil output]
    RenderState --> MetalRaster[Viewport, scissor and raster state]
    RenderState --> XR[BGR10_XR tile loads and masked stores]
    XR --> XrStore[Validate floating-point RGB stores]
    RenderState --> Colors[Sample count, attachment plans and blend validation during pipeline creation]
    RenderState --> Inputs[Shader stage validation and vertex inputs]
    Attributes --> StencilDraws[Stencil draw sequence]
    StencilDraws --> DrawBatch[Pass creation, wrappers, draw validation, splits and completion]
    DrawBatch --> RenderSubmit
    DrawBatch --> BindingTrace[Vertex uploads, index checks and texture split budgets]
    RenderState --> CompileQueue[Background compilation and draw takeover]
    CompileQueue --> PipelineRefs[Variant lifetimes, shared TFU encoding and vertex reuse]
    CompileQueue --> Admission[Worker loop, registry updates, cancellation and publication]
    CompileQueue --> Query[Pipeline status, memory access and draw eligibility]
    CompileQueue --> Acquisition[Deferred translation, polling and variant acquisition]
    Acquisition --> VertexFinish[Parallel vertex completion, sharing and cleanup]
    VertexFinish --> RenderCompile[Variant compilation and vertex shader reuse]
    Acquisition --> Keys[Pipeline sharing and disk cache keys]
    Keys --> Deferred[Deferred descriptor ownership and pipeline reuse]
    Keys --> KeyStorage[Pipeline key allocation and lifetime]
    KeyStorage --> Templates[Restore and publish serialized shader pairs]
    Templates --> TranslatePipeline[Render pipeline creation, translation and fixed position selection]
    RenderState --> Specialization[Fragment fields and variant selection]
    Specialization --> ConfigLoads[Fragment load substitution, folding and cache selection]
    RenderState --> Attachments[Render passes and attachments]
    Attachments --> CreatePass[Pass creation, attachment binding and pool retries]
    CreatePass --> Split[Draw capacity and split pass storage]
    Split --> PassActions[Storage waits, late stores, shadow release and buffer reuse]
    Split --> SplitTargets[Intermediate stores and continuation loads]
    CreatePass --> UploadArena[Render upload alignment and buffer growth]
    Split --> RenderSubmit[Queue admission, store damage and submission]
    RenderSubmit --> Retirement[Receipt completion, pass retirement and storage waits]
    RenderSubmit --> Writer[Job sharing and writer tracking]
    Retirement --> FaultCode[Metal command buffer error codes and messages]
    RenderSubmit --> Finish[Pass splits and final job completion]
    Finish --> Visibility[Visibility counter layout and accumulation]
    Visibility --> V3D
    Attachments --> Coverage[WindowServer triangle and strip bounds]
    Coverage --> Bounds[WindowServer coverage eligibility and scissor limits]
    Bounds --> DrawLayout[Matrix eligibility and indexed position offsets]
    Bounds --> V3D
    Compiler --> Catalog[Metal formats and direct inline sampler decoding]
    Catalog --> Bindings[Compute and render texture bindings]
    Bindings --> StageKeys[Render stage keys and direct V3D prediction]
    StageKeys --> VariantKeys[Assemble prediction, poll and draw keys]
    VariantKeys --> Lookup[Variant matching and specialization demand]
    Bindings --> ComputeKeys[Compute texture and sampler keys]
    StageKeys --> BindingErrors[Texture and sampler diagnostics]
    ComputeKeys --> BindingErrors
    StageKeys --> StageBuffers[Vertex and fragment buffer binding]
    StageBuffers --> VertexSlots[Draw parameters, stage bindings and vertex uploads]
    Bindings --> Blocks[Compute and render parameter blocks]
    Blocks --> Scratch[Compute buffer binding and scratch allocation]
    Scratch --> DispatchLocked[Compute bindings, texture copies and cleanup under lock]
    ComputeKeys --> PreDispatch[Dispatch validation and memory diagnostics]
    PreDispatch --> DispatchLocked
    Bindings --> Tmu[Texture unit selection and coordinate rounding]
    Tmu --> Unsampled[Compute and fragment unsampled masks]
    Tmu --> BindingPolicy[Sampler state, alias checks and mip selection]
    Tmu --> SampleNir[Raw texture samples, gathers and mip selection]
    SampleNir --> Texels[Texture reads, stores and format conversions]
    Texels --> MipSlot[Mip table slots and packing offsets]
    MipSlot --> TextureLayout[Compressed block heights and stencil pitch selection]
    Texels --> StorePlan[Memory sample results and image store conversion]
    Texels --> Texture
    Compiler --> CsSetup[Metal compiler initialization and backend changes]
    Compiler --> TextureWalk[Sampler and TMU operands, imageblock guards and compute traversal]
    Compiler --> CompilerAbi[Native Metal entry points, Mesa and LLVM interfaces]
    Compiler --> Shadow[Texture cache and buffer reuse]
    Shadow --> CacheState[Retained surfaces, target invalidation and eviction]
    Shadow --> AcquireTexture[Direct cache selection, layout and reservation]
    AcquireTexture --> Layout
    AcquireTexture --> ShadowOrder[Acquire, fill and release texture copies]
    Shadow --> Transfers[Mip copy order and synchronization]
    Transfers --> CopyShadows[Deferred copies, earlier readers and cache publication]
    CopyShadows --> CopyReceipt[Direct queue and receipt decisions]
    CopyReceipt --> CachePublish[Refresh pinned entries after storage waits and fill]
    Shadow --> JobViews[In-job texture copy reuse and capacity]
    Shadow --> Resources[Job pools and buffer conflicts]
    Resources --> PoolSizes[In-flight limits and command buffer sizes]
    StageBuffers --> FragmentSlot[Fragment buffer remapping during installation]
    Resources --> Device
    Compiler --> Usage[Compute parameter writes, texture bindings and workgroup constraints]
    Usage --> Barriers[Workgroup barriers and divergent loop exits]
    Barriers --> Limits[Thread limits, input waits and variant readiness]
    Limits --> Dispatch[Locked dispatch, workgroup boxes and adaptive slicing]
    Dispatch --> Variant[Compute shader variant preparation]
    Variant --> VariantCache[Resource and divergence scans, variant lookup and release]
    Dispatch --> Completion[Compute submission and cleanup]
    Variant --> Cleanup[Compute pass order and convergence]
    Variant --> Hoist[Imageblock flush hoisting]
    Hoist --> ConstantWalk[Imageblock scalar constants]
    Variant --> SizeLoads[Imageblock and workgroup size loads]
    Hoist --> Rounds[Workgroup coarsening and uniformity]
    Rounds --> Flush[Compute imageblock copies]
    Flush --> SharedMemory[Imageblock and threadgroup memory layout]
    SharedMemory --> Compute
    Compiler -->|Direct stage and block calls| AIR
    AIR --> Zstd[LLVM zstd stubs]
    Compiler -->|Direct Rust calls| AirCache[Template pairs and fragment cache]
    AirCache --> Shader
    Compiler --> Shader[Shared V3D backend, vertex and compute stages, counters and draw uploads]
    Compiler -->|Direct submission and retirement| Queue
    PreparedTest[Prepared shader test archive] --> Shader
    Shader --> HalfUses[Follow widened half values to comparisons]
    HalfUses -.-> NirCursor[Shared Mesa cursor and opcode names]
    Device --> CacheFree[Shader cache file checks, publication, dispatch and teardown]
    Shader --> V3D[V3D draw jobs]
    Shader --> Compute[Compute dispatch]
    Compute --> Texture[Texture and sampler state]
    V3D --> Render[Render lists and tile packets]
    V3D --> TileGrid[Supertile grid selection]
    Metal --> TileGrid
    Render --> Device
    V3D --> Texture
    Texture --> Device
    V3D --> Layout[Image layout and transfer descriptors]
    Layout --> StencilWord[Stencil shader pitch and XOR tiling]
    Layout --> Device[V3D device and buffers]
    Device --> BuiltinOps[Direct IOKit and offline backend calls]
    BuiltinOps --> Offline
    Device --> DeviceCases[Device probe, frame records and fragment key comparisons in Rust]
    AIR --> ReflectionCases[Scripted LLVM and assembled AIR reflection comparisons]
    Device --> DrawRecords[Compute packets, draw records and binning limits]
    AIR --> ArithmeticCases[Serialized shader arithmetic and control flow]
    Device --> RenderCases[Render lists and offline GPU reference]
    AIR --> PassCases[Block compression, unroll and compiler pool]
    Device --> WindowVectors[Window vectors, layers and video]
    Device --> ReportCases[QPU reports and packet checks]
    Device --> AssociationCases[WPA2 association order and keystore identity]
    Device --> GraphCases[AIR module, unordered, color and partial workgroup checks]
    Device --> LinkCases[SDIO2 voltage, restart and failed discovery]
    Device --> EventCases[WCL scans and HDMI modeset admission]
    Device --> RadioCases[SDIO frames and HDMI timing and wait histories]
    Device --> QueueCases[RX recycling, TX offsets and renderer layouts]
    Device --> UartCases[UART wakeups and audio slot interruptions]
    Device --> ClockCases[Startup order, clock and Mesa pipeline fixtures]
    Device --> TicketCases[Render ticket and Mesa texture fixtures]
    Device --> FanCases[Platform polling and audio interruption cases]
    Device --> SDKCases[Darwin interface and HEVC layout checks]
    Device --> ServiceFixture[GPU service and IOKit class cases]
    Device --> QuartzChecks[QuartzCore and WindowServer captures]
    Device --> CompilerCases[Dispatch, render, mip and pass checks]
    Device --> PictureCases[Pixel reference, blur, tint and upload checks]
    Device --> WindowCases[Clear, mip, scanout and split pass captures]
    AIR --> VariantChecks[Imageblock hoist, variants and coarsening]
    Device --> SharedCases[Shared jobs, mip copies and queue failures]
    AIR --> TextureCases[Shader attributes, texture accesses and imageblock stores]
    Device --> JobChecks[Seven offline jobs and ASTC validation]
    AIR --> SurveyChecks[Texture references and shader survey]
    Device --> CacheChecks[Shader preparation, interference and byte dots]
    AIR --> CallChecks[Pointer, imageblock, arithmetic and SIMD comparisons]
    Device --> SceneChecks[Fixed packets, textures and live scene]
    AIR --> ModuleCases[Bitcode loads and argument buffers]
    Device --> TimedEvents[Compute, shadow TFU and flush timing]
    TimedEvents --> FrameReport
    GpuCli[Diagnostic CLI and watchdog] --> GPU[GPU workloads]
    GPU --> GpuBuffers[Direct device and buffer operations, pipelines, jobs and transfers]
    GpuBuffers --> Device
    GPU --> V3D
    GPU --> Offline["V3D simulator<br/>Original C backend retired · Pi N/A"]
    OfflineTest[Rust queue and offline workloads] --> Offline
    OfflineTest --> Queue
    AllPorts["All code migrated and host verified"] --> FinalPi["Final 8 GB Pi 5 verification<br/>Boot and all subsystem workloads"]
    FinalPi --> GpuPi["Submission and readback pending"] --> Queue
    Metal --> Stream[WindowServer vertices, clips, fragment reads, texture bindings and blur]
    Stream --> Replay[Worker priority, replay, held commits, tint waits and scanout handoff]
    Stream --> SharedReceipt[Direct Rust shader construction, job submission and damage tracking]
    SharedReceipt --> Compositor
    Replay --> Compositor[Rust compositor entries, startup probes and picture metadata]
    Compositor --> Damage[Surface damage, clipping and reset]
    Compositor --> Scanout[Validate and attach display pairs before scanout conversion]
    Scanout --> DisplayJobs[Standalone copies and in-job scanout]
    DisplayJobs --> Present[Scanout fields, target selection, copies and held clears]
    Present --> Record[Recording ownership and shared receipts]
    Record --> Drawing[Active client fields, texture validation and blur copies]
    Drawing --> DrawRoom[Shared draw capacity and current stream slot]
    Scanout --> DrawRoom
    Drawing --> BlurCopy[Blur allocation and TFU copy order]
    BlurCopy --> BlurCrop[Update crop after successful fill]
    Drawing --> EncodeDraw[Draw admission, hardware clears and fallback order]
    EncodeDraw --> Batch[Parked job copies, batch order and texture sync]
    Batch --> Schedule[Held clears, target switches and flushes]
    Schedule --> Picture[Repeated picture detection]
    Picture --> BatchUploads[Set stream and upload lengths before encoding]
    BatchUploads --> Slots[Submission slots, waits and GPU recovery]
    Slots --> Flight[Pending jobs and completion accounting]
    Flight --> Waits[Direct V3D waits, pending dependencies and post-sync]
    Waits --> Device
    Waits --> Runtime[GPU availability, locked recovery and flush timing]
    Flight --> Order[Park, restore and replay deferred clears]
    Order --> Pool[Job slots, secondary targets and shared pass retries]
    Pool --> BatchFinish[Device setup, stream allocation, recovery and batch completion]
    BatchFinish --> Submit[Rust command list ownership, submission and receipts]
    Submit --> V3D
    Compositor --> Pipeline[Shared pipeline keys and lookup for draws and scanout]
    Pipeline --> StageSelection[Stage normalization, destination checks and raster plans]
    StageSelection --> TextureKeys[Color programs, texture keys, read tracking and blur eligibility]
    Pipeline --> VertexShader[Shader emission and compilation on cache misses]
    VertexShader --> Shader
    Pipeline --> Sampling[Texture sampling and conversion]
    Sampling --> Fragment[Stage inputs, shadows and distance fields]
    Fragment --> Output[Blur, glass, HDR and fragment output]
    Output --> Color[Tint, display color programs, YCC matrices and shader blending]
    Color --> Shader
    Compositor --> DrawPlan[Draw preparation, recording and picture hashing]
    DrawPlan --> Stages[Draw stages and blend selection]
    Stages --> Validation[Surface checks and raster state]
    Validation --> Geometry[Read footprints, blur crops and tile coverage]
    Geometry --> Vertices[Mapped vertex writes and scissor]
    Vertices --> Rings[Draw buffers and upload reservations]
    Rings --> Params[Mapped parameters and TFU blur copies]
    Params --> Upload[Surface layout and upload]
    Upload --> UploadSync[Plane copies, reuse, synchronization and failure recovery]
    UploadSync --> Storage[Buffer selection and snapshot reuse]
    Drawing --> UploadOwner[Upload owner after admission and replay]
    UploadOwner --> Storage
    Storage -->|Direct Rust call| Slots
    Storage --> V3D
    Device --> Queue[IOKit GPU queue]
    Device --> FrameReport[Metal frame counters, sampling and trace sessions]
    Queue --> Drivers
    Drivers --> Display[Display]
    Video[Incoming HEVC video] --> Provider[ARM64 VideoToolbox provider]
    Metal --> Provider
    Provider --> Kept[Keep samples and parameter sets]
    Provider -->|Direct Rust calls| Engine
    Provider -->|Session callbacks| Software
    Provider -->|Direct conversion| Sand
    ProviderTest[Scripted engine and session callbacks] --> Provider
    Kept -->|Direct Rust calls| Engine[Decode engine]
    Engine -->|Direct Rust calls| Client
    Engine --> Pace[Frame pacing in hevc-bitstream]
    Engine -->|Direct Rust call| Sizing[Buffer sizing in hevc-layout]
    CodecPolicy -->|Direct Rust call| Sizing
    PaceParity[Direct Rust pacing and replay workloads] --> Pace
    PaceParity --> Kept
    DirectCases --> Commands
    DirectCases --> Sizing
    FinalPi --> PacePi["Signed bundle playback pending"] --> Engine
    Pace --> Time{Time to decode?}
    Time -->|No| Skip[Skip eligible picture]
    Time -->|Yes| Decoder[Parse parameters and slices, emit commands]
    ContextsTest[Compare C and Rust CABAC streams] --> Decoder
    Decoder --> Client[IOKit decoder client]
    Client -->|User to kernel| CodecPolicy
    Check[Driver FIFO validation] --> Commands[Both register lists in hevc-registers]
    Commands --> Hardware[HEVC hardware]
    Hardware -->|Decode duration| Pace
    Hardware --> Sand[SAND pixel conversion]
    Sand --> Display
    Engine --> Software[Software decoding]
    Software --> Display
    El1Native[Rust register checks and native instruction probes] --> CpuMath
    AIR -.-> AirNative[Mesa graph, math and NIR adapters]
    V3D -.-> V3dNative[Device, job, shader and IOKit adapters]
    Stream -.-> StreamNative[SDK lock storage and native worker entries]
    Provider -.-> ProviderNative[VideoToolbox class records]
    classDef pending fill:#ffe2a8,color:#382600
    class FinalPi,PacePi,GpuPi pending
    classDef comparison fill:#8250df,color:#fff
    class PaceParity,EncoderCases,A76Test,SliceTest,PreparedTest,ContextsTest,OfflineTest,ProviderTest comparison
    class DriverCases,DirectCases,ScalarTest,PhiFixture,IdentityVectors,DeviceCases,ReflectionCases,DrawRecords,ArithmeticCases,RenderCases,PassCases,SceneChecks,ModuleCases,CacheChecks,CallChecks,JobChecks,SurveyChecks,SharedCases,TextureCases,WindowCases,VariantChecks,CompilerCases,PictureCases,WindowVectors,ReportCases,QuartzChecks,ServiceFixture,SDKCases,FanCases,TicketCases,ClockCases,UartCases,QueueCases,RadioCases,EventCases,LinkCases,GraphCases,AssociationCases comparison
    classDef moved fill:#1f6feb,color:#fff
    class El1Native comparison
    class AirNative,CompilerAbi,V3dNative,StreamNative,ProviderNative,FanAbi,RtcAbi,PowerAbi,ButtonAbi,IdentityAbi moved
    class HeaderAbi,SerialAbi,NvramAbi,NvStoreAbi,IoPagesAbi,StartupAbi moved
    class UsbAbi,EthernetAbi,H4Abi,DriverAbi,FixedNative moved
    classDef integrated fill:#238636,color:#fff
    class HostStdio,A76,EdidModes,Sizing,CacheFree,CheckIes,GpuBuffers,UvcPayload,CsiCapture,BtPump integrated
    class KeptSlot,ScalarAccess,DrawClass,LateStores,UploadOwner,WritePlan,Extents integrated
    class AudioWords,GpuEndpoints,PhiPlan,PhiStore,CopyReceipt,CachePublish,Notify,Latch,JobMatch integrated
    class ClockHistory,PhyEvents,BootReply,HcdRecord,Deallocate,CardPower,CardRecovery integrated
    class Personal,StationReports,EncoderPlan,SamplerId,EncoderGeometry,DrawRoom,BlurCopy,BlurCrop integrated
    class HalfUses,IdentityDigest integrated
    class FanPolicy,FanTrips,FanRange,FanFilter,FanPwm,FanStart,FanReport integrated
    class DriveGpt,FloatInputs,PollSample,ClockGuard,GpioEvents,RenderAttachments integrated
    class RtcTime,RtcStart,RtcBattery,RtcFrames integrated
    class Governor,Rates,TimeAtRate,Rails,Button,ButtonBuild,Key integrated
    class BoardRevision,ChipRevision integrated
    class Requests,I2c,Spi,Line,QueuePolicy,SerialProtocol,BtSession,TilePlan,RadioFirmware,HcdDescriptor,TileGrid integrated
    class NvBank,StoreGpt,Journal,StoreCrc,IoPages,Discovery,RootActions,AddonResult integrated
    class PciRoute,Handoff,Gem,RxChecksum,NetInterface,H4,Reports integrated
    class CoolingTree,SmcKeys,Activity,Rp1Pci,PinMux,BusTiming,Property,TreeView integrated
    class JournalPlan,BoardKeys,NativeTask,ConfigBytes,RingsGem,BlueTool integrated
    class BootProps,BootRecord,MipChain,TxRings integrated
    class DriveSettings,InitialBank,CpuMath,IrqOwner,LoadSample,RailSnapshot,FirmwareReply,BlitPlan integrated
    class Damage,Views,Targets,JournalEdits,ImageLayout,AppleTree,Heap,Library,AirCache integrated
    class CameraPolicy,HdmiAudio,CodecPolicy,BootDisk,BlockIo,NvmePolicy,SdPolicy,DmaAddress integrated
    class MonitorPolicy,HdmiLink,FramePolicy,GpuPolicy,Sdio,StationPolicy,AppleWifi,FixedShaders,Slice integrated
    class Pace,Commands,Client,Check,Decoder,Kept,Sand,Software integrated
    class Offline,Engine,Provider,Device,Zstd,Stream,Layout,Shader integrated
    class Queue,BC,Reflect,GpuCli,GPU,Math,Stitch,Compute integrated
    class Texture,Lower,Stages,Upload,Render,Dispatch,Intrinsics,Validation integrated
    class Geometry,V3D,Analysis,Vertices,Shadow,TextureWalk,Color,Pipeline,Pointers integrated
    class Sampling,Catalog,Flow,Batch,Fragment,RenderState,Rings,Picture integrated
    class Output,Numeric,Attachments,Present,Addresses,MemoryOps,VertexShader,Slots,Submit integrated
    class Coverage,Params,Visibility,AirTextures,SampleNir,Resources,Schedule,SharedMemory integrated
    class Texels,Bindings,Storage,Simd,Tmu,Specialization,DrawPlan,Imageblock integrated
    class Keys,Scanout,Rounds,Usage,ArithmeticCalls,Flight,CompileQueue,Flush integrated
    class Record,RenderSubmit,Constants,Hoist,Split,Runtime,Attributes,Unroll,BatchUploads integrated
    class Barriers,StageKeys,Order,Finish,Blocks,Transfers,Drawing,Variant integrated
    class Scratch,StencilDraws,StageBuffers,ComputeKeys,Bounds,DisplayJobs,MetalRaster,JobViews integrated
    class Completion,VertexSlots,EncodeDraw,Limits,Inputs,Acquisition,Colors,Retirement integrated
    class Pool,VertexFinish,AcquireTexture,CreatePass,XR,Waits,BindingErrors,PackConstants integrated
    class DrawBatch,UploadSync,Templates,KeyStorage,BatchFinish,DispatchLocked,StageSelection,PipelineRefs integrated
    class VariantCache,TextureKeys,PassActions,ConfigLoads,Compositor,FrameReport,UploadArena,CopyShadows integrated
    class TranslatePipeline,RenderCompile,StorePlan,VariantKeys,PreDispatch,Lookup,Admission,CsSetup integrated
    class Deferred,BindingTrace,Query,CacheState,WorkItems,PoolSizes,FragmentSlot,ShuffleCL integrated
    class SplitTargets,WideInt,FaultCode,Writer,BindingPolicy,MipSlot,ConstantWalk,SizeLoads,TileThread integrated
    class XrStore,Unsampled,TextureLayout,InlineSlots,StencilWord,ThreadValues,DrawLayout,ShadowOrder integrated
    class ScalarConstants,VectorConstants,Cleanup,Compiler,TileLayout,ShuffleWidth integrated
    class AIR,Linking,Interface,Globals,ValueCache,Atomics,Translate,EL2,EL1,Rosetta,TimedEvents integrated
    class StageBindings,SharedPitch,RawEdid,EdidBlocks,BuiltinOps integrated
```

## Migration order and file map

Each destination is relative to `crates/`. Each row tracks the mapped operations, including those in mixed files.
Check both consumers of a shared destination. **Retired** records
[Phase 22 sign-off](rust-retirement.md#verification-and-sign-off). A removed path identifies the source in Git history.
The source column records the commit that removed each obsolete file. The prior implementations are in
`8b9bac3b`. Removing a source leaves the target and retirement columns unchanged.
Document any boundary change before implementing it.

| Phase | Original source | Rust destination | Reviewed | Host | Production wiring | Target | Retired |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | `media/hevc/src/pace.c` · removed `3ed2fff8` | `hevc-bitstream/src/pace.rs` | ✓ | ✓ | ✓ | — | — |
| 2 | `drivers/video/hevc_layout.c` · removed `3ed2fff8` | `hevc-layout/src/lib.rs` | ✓ | ✓ | ✓ | — | — |
| 2 | `drivers/video/hevc_regs.c` · removed `7dae6379` | `hevc-registers/src/regs.rs` | ✓ | ✓ | ✓ | — | — |
| 2 | `drivers/video/hevc_check.c` · removed `7dae6379` | `hevc-registers/src/check.rs` | ✓ | ✓ | ✓ | — | — |
| 2 | `media/hevc/lib/check.c` · removed `7dae6379` | `hevc-registers/src/check.rs` | ✓ | ✓ | ✓ | — | — |
| 3 | `media/hevc/lib/params.c` · removed `e74cdd40` | `hevc-bitstream/src/params.rs` | ✓ | ✓ | ✓ | — | — |
| 3 | `media/hevc/lib/slice.c` · removed `e74cdd40` | `hevc-bitstream/src/slice.rs` | ✓ | ✓ | ✓ | — | — |
| 3 | `media/hevc/lib/emit.c` · removed `e74cdd40` | `hevc-bitstream/src/emit.rs` | ✓ | ✓ | ✓ | — | — |
| 3 | `media/hevc/lib/decoder.c` · removed `e74cdd40` | `hevc-bitstream/src/decoder.rs` | ✓ | ✓ | ✓ | — | — |
| 4 | `media/hevc/src/kept.c` · removed `3ed2fff8` | `hevc-videotoolbox/src/kept.rs` and `engine_samples.rs` | ✓ | ✓ | ✓ | — | — |
| 4 | `media/hevc/src/sand.c` · removed `88080788` | `hevc-videotoolbox/src/sand.rs` | ✓ | ✓ | ✓ | — | — |
| 4 | `media/hevc/src/software.c` · removed `88080788` | `hevc-videotoolbox/src/software.rs` | ✓ | ✓ | ✓ | — | — |
| 4 | `media/hevc/src/kern_v3d.c` · removed `88080788` | `hevc-videotoolbox/src/kern_v3d.rs`, `kern_ffi.rs` and `engine_kernel.rs` | ✓ | ✓ | ✓ | — | — |
| 4 | `media/hevc/src/engine.c` · removed `3ed2fff8` | `hevc-videotoolbox/src/engine.rs` and `engine_client.rs` | ✓ | ✓ | ✓ | — | — |
| 4 | `media/hevc/src/provider.c` · removed `23f21195` | `hevc-videotoolbox/src/provider.rs` and [ARM64 dependency selection](../crates/hevc-videotoolbox/README.md) | ✓ | ✓ | ✓ | — | — |
| 4 | `media/hevc/plugin/hook.c` · removed `23f21195` | `hevc-videotoolbox/src/hook.rs` | ✓ | ✓ | ✓ | — | — |
| 5 | `graphics/v3d/mfv3d_offline.c` · removed `3ed2fff8` | `graphics-v3d/src/offline.rs` and `offline_ffi.rs` | ✓ | ✓ | ✓ | N/A | [✓](#host-comparisons-and-retired-dependencies) |
| 5 | `graphics/v3d/mfv3d_device.c` · removed `db575946` | `graphics-v3d/src/device.rs`, `device/report.rs`, `abi.rs` and `device_ffi.rs` | ✓ | ✓ | ✓ | — | — |
| 5 | `graphics/v3d/mfv3d_job.c` · removed `948b6424` | `graphics-v3d/src/job.rs`, `job_ffi/setup.rs`, `job_ffi/render.rs`, [program records](../crates/graphics-v3d/src/abi.rs), [XR clear math](../crates/graphics-v3d/src/job_ffi/finish.rs), `graphics-layout/src/lib.rs`, `image.rs` and `transfer.rs` | ✓ | ✓ | ✓ | — | — |
| 5 | `graphics/v3d/mfv3d_shader.c` · removed `820cc334` | `graphics-v3d/src/shader.rs`, `shader/nir.rs`, [reports](../crates/graphics-v3d/src/shader/mesa/report.rs), [file policy](../crates/graphics-v3d/src/shader/files.rs), [synchronization](../crates/graphics-v3d/src/shader/sys.rs), [shared cursor](https://github.com/nikhil-pandey/pectin/blob/873a302e276faf3eb7f3113f8415e2f6d4eadbe4/crates/graphics-v3d/native/nir_cursor.h) and [Mesa adapter](../crates/graphics-v3d/native/mfv3d_shader_abi.c) | ✓ | ✓ | ✓ | — | — |
| 5 | `graphics/v3d/mfv3d_iokit.c` · removed `3ed2fff8` | `graphics-v3d/src/iokit.rs` | ✓ | ✓ | ✓ | — | — |
| 6 | `graphics/compiler/air_bc.c` · removed `bde966b2` | `graphics-air/src/bc.rs` | ✓ | ✓ | ✓ | — | — |
| 6 | `graphics/compiler/air_math.c` · removed `3f0d780c` | `graphics-air/src/math.rs` | ✓ | ✓ | ✓ | — | — |
| 6 | `graphics/compiler/air_reflect.c` · removed `2fb17044` | `graphics-air/src/reflect.rs` | ✓ | ✓ | ✓ | — | — |
| 6 | `graphics/compiler/air_stitch.c` · removed `e74cdd40` | `graphics-air/src/stitch.rs` | ✓ | ✓ | ✓ | — | — |
| 6 | `graphics/compiler/air2nir.c` · removed `3ed2fff8` | `graphics-air/src/air2nir.rs`, `graphics-air/src/llvm/graph.rs`, `air2nir/interface.rs`, `air2nir/interface/bindings.rs`, `nir/interface.rs`, `air2nir/flow.rs`, `air2nir/compute.rs`, `air2nir/call.rs`, `air2nir/constants.rs`, `air2nir/values.rs`, `air2nir/emit.rs`, `air2nir/emit/aggregate.rs`, `air2nir/emit/memory.rs`, `air2nir/emit/calls.rs`, `llvm/ir/entry.rs`, `nir/calls.rs`, `nir/values.rs`, `nir/memory_call.rs`, `llvm/ir/interface.rs`, `air2nir/pointer.rs`, `llvm/ir/flow.rs`, `llvm/ir/specialize.rs`, `llvm/translate.rs`, `llvm/translate/link.rs`, `nir/pointer.rs` and sibling modules | ✓ | ✓ | ✓ | — | — |
| 6 | `graphics/compiler/mfcs_zstd_stubs.c` · removed `3ed2fff8` | `graphics-air/src/zstd_stubs.rs` | ✓ | ✓ | ✓ | — | — |
| 6 | `graphics/compiler/mfcs.c` · removed `e221780c` | `graphics-compiler/src/compiler.rs`, `native/compiler_abi.c`, `compiler/dispatch.rs`, `compiler_ffi.rs`, `compiler_ffi/creation.rs`, [pipeline queries](../crates/graphics-compiler/src/compiler_ffi/metadata.rs), `compiler_ffi/cache.rs`, `compiler_ffi/bindings.rs`, `coarsen_ffi/analysis.rs`, `coarsen_ffi/passes.rs`, `coarsen_ffi/instructions.rs`, `texture/tmu.rs`, `sampling_nir/lower.rs`, `nir_ffi.rs`, `tmu_ffi.rs`, `render/templates.rs`, `texture_ffi.rs`, `pass.rs`, `pass/window.rs`, `pass_ffi/window.rs`, `pass_ffi/start.rs`, `pass_ffi/wrappers.rs`, `pass_ffi/bounds.rs`, `pass_ffi/counters.rs`, `pass_ffi/draw.rs`, `pass_ffi/draw/state.rs`, `pass_ffi/finish.rs`, `pass_ffi/pending.rs`, `pass/targets.rs`, `shadow.rs`, `shadow/cache.rs`, `shadow_ffi/acquisition.rs`, `shadow_ffi/binding.rs`, `shadow_ffi/storage.rs`, `shadow_ffi/transfer.rs`, `render_ffi/lifetime.rs`, `render_ffi/translation.rs`, `render_ffi/variants.rs`, `render_ffi/variants/fragment.rs`, `render_ffi/variants/instructions.rs`, `render_ffi/variants/attributes.rs`, `render_ffi/variants/lender.rs`, `resources/retirement.rs` and sibling modules | ✓ | ✓ | ✓ | — | — |
| 7 | `graphics/compositor/stream.c` · removed `88080788` | `graphics-compositor/src/stream.rs`, `stream_ffi/startup.rs`, [priority](../crates/graphics-compositor/src/stream_ffi/startup/priority.rs), `stream_ffi/tint.rs` and [held commits](../crates/graphics-compositor/src/stream_ffi/replay.rs) | ✓ | ✓ | ✓ | — | — |
| 7 | `graphics/compositor/mfws.c` · removed `4137c958` | `graphics-compositor/src/compositor.rs`, `runtime/report.rs`, `graphics-compositor/native/compositor_abi.c`, `color/display.rs`, `geometry_ffi.rs`, `entry_ffi.rs`, `display.rs`, `draw_plan.rs`, `drawing/render.rs`, `drawing_ffi/client.rs`, `drawing_ffi/frame.rs`, `drawing_ffi/inputs.rs`, `drawing_ffi/render.rs`, `drawing_ffi/surface.rs`, `pipeline.rs`, `pipeline_ffi.rs`, `color_nir.rs`, `pool_ffi.rs`, `runtime_ffi.rs`, `storage.rs`, `storage_ffi.rs`, `flight.rs`, `flight_ffi.rs`, `recording_ffi.rs`, `order.rs`, `order_ffi.rs` and sibling modules | ✓ | ✓ | ✓ | — | — |
| 8 | `tools/graphics/gpu_test/gpu_test.c` · removed `509ea608` | `tools-gpu-test/src/workload.rs`, `reference.rs`, `ffi/nir/stages.rs`, `graphics-v3d/src/diagnostic/pipeline.rs` and `diagnostic/render.rs` | ✓ | ✓ | ✓ | — | — |
| 9 | `kernel/translation/host.c` · removed `3ed2fff8` | `tools-cpu-translate/src/main.rs`, [libc streams](../crates/tools-cpu-translate/src/ffi.rs) and `kernel-a76/src/lib.rs` | ✓ | ✓ | ✓ | N/A | [✓](#continuous-retirement-and-direct-rust-calls) |
| 9 | `kernel/translation/controller.c` · removed `3ed2fff8` | `kernel-el1/src/controller.rs`, [GIC](../crates/kernel-el1/src/gic.rs) and `hardware.rs` | ✓ | ✓ | ✓ | — | — |
| 9 | `kernel/translation/el1_shim.c` · removed `3ed2fff8` | `kernel-el1/src/shim.rs`, [FlagM scan](../crates/kernel-el1/src/flag_sites.rs), [integer vectors](../crates/kernel-el1/src/lanes.rs), `kept_sites.rs`, `scalar.rs`, `memory.rs` and `kernel-a76/src/lib.rs` | ✓ | ✓ | ✓ | — | — |
| 9 | `kernel/translation/float_path.c` · removed `3ed2fff8` | `kernel-el1/src/entry.rs` | ✓ | ✓ | ✓ | — | — |
| 9 | `kernel/translation/unaligned.c` · removed `3ed2fff8` | `kernel-el1/src/unaligned.rs`, `user_access.rs` | ✓ | ✓ | ✓ | — | — |
| 9 | `kernel/shim/el2.c` · removed `3ed2fff8` | `kernel-el2/src/lib.rs` | ✓ | ✓ | ✓ | — | — |
| 9 | `tools/rosetta/hook.c` · removed `91a5bd73` | `rosetta-hook/src/lib.rs` | ✓ | ✓ | ✓ | — | — |

## Migration record

Advance individual components through **planned → in progress → host verified → target checked → migrated**.
Leave hardware-dependent rows at **host verified** until [final Pi verification](#final-pi-verification).
Pending Pi results do not block work on subsequent ports.
Record Pi evidence for hardware-dependent work or a reason for **N/A** for host-only work. Track final retirement
separately. Explain blockers and split rows when components advance independently. Record the exact source revision,
change link, checks, hardware configuration and issue links. Keep raw logs and private inputs outside the repository.

| Phase | Status | Evidence required to complete the phase |
| --- | --- | --- |
| 0. Foundation | In progress | Workspace and toolchain pins in place. CI, cache reuse and zero PR writes still need verification. |
| 1. Pacing | Host verified (Linux and macOS ARM64) | At `390e70a`, C and Rust matched on 12,518 pictures in fastbuild, release and native sanitizer runs. Verify playback with the signed bundle on the Pi. |
| 2. Commands | [Rust driver integration](#hevc-driver-and-compositor-draw-calls) verified on Linux ARM64 | Repeat the full 26B131 link after removing the command archive. Verify hardware jobs on the Pi. |
| 3. Decoder | Host verified (Linux and macOS ARM64) | CABAC, decoded state and FIFO matched the C reference. Verify playback. |
| 4. Video | Host verified (Linux and macOS ARM64) | Verify live framework ownership, IOKit and Pi playback. |
| 5. V3D | Host verified, including [shader traversal](#shader-traversal-and-hosted-fixtures) and [timing records](#graphics-layout-and-display-inputs). [Shared TFU encoding](#sd-requests-blur-and-texture-transfers) host verified. [Original simulator retired](#host-comparisons-and-retired-dependencies). [Shader diagnostics](../crates/graphics-v3d/README.md) and [device and program records](#device-records-compiler-queries-and-mirror-transfers) cross-linked. | Verify IOKit submission, buffer lifetimes and rendered output in the final Pi pass. |
| 6. Compilers | Host verified on Linux and macOS ARM64, including [AIR stage bindings](#air-inputs-and-outputs) on macOS and [variant lookup](#admin-queues-pipeline-variants-and-windowserver-kernels), [compute dispatch](#sd-transfers-vertex-projection-and-compute-dispatch), [binding](#sd-initialization-fragment-uniforms-and-shared-texture-binding) and [texture transfers](#sd-requests-blur-and-texture-transfers) on Linux. [Dispatch, shadow copies and pass cleanup](#camera-controls-and-renderer-builds) and [AIR metadata](#device-records-compiler-queries-and-mirror-transfers) cross-linked. [AIR storage and resource selection](#firmware-commands-driver-workers-and-iosurface-textures) built. | Verify the signed Metal build, visible functions, reference scenes and compute output on the Pi. |
| 7. Compositor | Host verified on Linux and macOS ARM64, including [batch closure](#compositor-batch-closure) on macOS and [display colors](#controller-startup-and-pipeline-ownership) and [geometry](#admin-queues-pipeline-variants-and-windowserver-kernels) on Linux | Verify native thread behavior, WindowServer, scaling and display output on the Pi. |
| 8. GPU tool | Offline output verified (Linux and macOS ARM64). [Supplemental Mesa UBSan failure](issues/open/086-mesa-packet-shift.md) open. | Verify hardware readback, signal handling, counters and watchdog on the Pi. |
| 9. CPU and hooks | Host verified (Linux and macOS ARM64), [original host converter retired](#continuous-retirement-and-direct-rust-calls) | The 4 GB Pi 5 reached login and SSH after the [USB range correction](issues/fixed/059-usb-capability-read.md). Verify boot, interrupts and Intel apps on the reference Pi. |
| 10. Native adapters | [9 of 9 relocated](#phase-10-native-adapters) | Existing C interfaces retained. Host checks passed. |
| 11. Sensors and power | [SMC and DVFS](#sensors-clocks-and-metal-fixtures), [PMIC and HID](#usb-hid-radio-and-render-passes), [Fan](#phase-11-fan-control-pilot), [RTC](#phase-11-real-time-clock) and [power](#phase-11-power-management) host verified. [Governor and PMIC operations](#firmware-commands-driver-workers-and-iosurface-textures) built. | Check cooling, clock persistence, CPU scaling, rails and button events on the 8 GB Pi 5. Verify [sensor and activity LED policies](#driver-and-metal-source-map) on the same board. |
| 12. Platform | [Shared mailbox](#sensors-clocks-and-metal-fixtures), [Mailbox setup](#usb-hid-radio-and-render-passes), [Board identity](#phase-12-board-identity), [firmware reader](#shared-firmware-reader-and-graphics-setup) and [RP1 mappings](#rp1-mappings-air-globals-and-compositor-locking) host verified. [Board and display queries](#firmware-commands-driver-workers-and-iosurface-textures) built. | Verify the model, processor, board picture and chip revision on the 8 GB Pi 5. Check [RP1 discovery, DMA windows and mailbox traffic](#board-header-and-kernel-checks). |
| 13. Expansion header | [GPIO, UART, I²C and SPI](#phase-13-expansion-header) and [controller publication](#startup-storage-radio-and-rendering) built | Check controller access, GPIO17, UART0 loopback, an I²C1 address NACK and a four-byte SPI0 transfer on the 8 GB Pi 5. |
| 14. NVRAM and kernel runtime | [Seven units](#phase-14-nvram-and-kernel-runtime), [EAN and startup media](#startup-storage-radio-and-rendering) built | Check NVRAM registration and reads, root selection, journal persistence, register mappings and add-on scanout on the 8 GB Pi 5. |
| 15. USB, Ethernet and Bluetooth | [USB startup and DMA](#usb-hid-radio-and-render-passes), [Initial six units](#phase-15-usb-ethernet-and-bluetooth), [PHY transitions and Bluetooth startup](#storage-networking-and-graphics-after-fb64a6e) host verified. [USB DMA plans](../crates/driver-usb/src/dma.rs) linked in both synthetic builds. | Check USB startup, input and storage, Ethernet link and transfers, and Bluetooth pairing and reconnection on the 8 GB Pi 5. |
| 16–19. Media, storage, graphics and radio | [Wi-Fi scans](#sensors-clocks-and-metal-fixtures), [Debug station and Skywalk](#usb-hid-radio-and-render-passes), [Boot selection, Wi-Fi and DDC](#startup-storage-radio-and-rendering), [mapped policies](#driver-and-metal-source-map), [NVMe admin](#admin-queues-pipeline-variants-and-windowserver-kernels), [SD transfers](#sd-transfers-vertex-projection-and-compute-dispatch), [recovery](#sd-initialization-fragment-uniforms-and-shared-texture-binding) and [SD requests and inspection](#sd-requests-blur-and-texture-transfers) host verified. [HEVC sessions](../crates/driver-hevc/src/session.rs) and [camera controls](../crates/driver-camera/src/sensor.rs) linked in both synthetic builds. [Audio timing, storage and Wi-Fi workers](#firmware-commands-driver-workers-and-iosurface-textures) built. [PHY sequencing](#hdmi-transmitter-installer-receipts-and-fixed-metal-rendering) linked in both modes. | Run the [component workloads](#remaining-native-work-and-hardware-gates) with real devices. |
| 20. Metal | [Storage and display](#sensors-clocks-and-metal-fixtures), [Render passes and geometry](#usb-hid-radio-and-render-passes), [Draw encoding and worker lifetime](#startup-storage-radio-and-rendering), [build tools](#metal-build-tools), [transfers](#installer-firmware-cpu-and-metal-transfers), [encoder records](#storage-networking-and-graphics-after-fb64a6e), [fragments](#pending-passes-visible-functions-and-fragments), [WindowServer kernels](#admin-queues-pipeline-variants-and-windowserver-kernels), [projection](#sd-transfers-vertex-projection-and-compute-dispatch), [uniforms](#sd-initialization-fragment-uniforms-and-shared-texture-binding) and [vertex inputs, clipping and blur](#sd-requests-blur-and-texture-transfers) host verified. [Blit plans and shared resolve formats](#driver-requests-shader-bindings-and-offline-tools), [inline bytes and direct draws](#camera-controls-and-renderer-builds) and [mirror transfers](#device-records-compiler-queries-and-mirror-transfers) cross-linked. [Display mapping, IOSurface geometry and Y′CbCr](#firmware-commands-driver-workers-and-iosurface-textures), [desktop layers](#desktop-layer-selection-and-placement) and [CPU drawing and fixed passes](#hdmi-transmitter-installer-receipts-and-fixed-metal-rendering) cross-linked. | Continue command encoder work. Check the signed plug-in with WindowServer and apps. |
| 21. Host tools | [Stage 1 generation](#pipeline-lookup-and-stage-1-generation), [source settings](#installer-firmware-cpu-and-metal-transfers), [partition layout](#partition-maps-render-attachments-and-driver-events), [write order](#host-integration-after-3d268fa), [publication](rust-host-tools.md#output-publication) and [prebuilt ARM inputs](rust-host-tools.md#prebuilt-runtime-verification) host verified. [Source key](rust-host-tools.md#runtime-source-key) and [renderer and GPU build commands](rust-host-tools.md#renderer-archives-and-gpu-diagnostic) compiled. [Source downloads](#firmware-commands-driver-workers-and-iosurface-textures) and [format 5 receipts](#hdmi-transmitter-installer-receipts-and-fixed-metal-rendering) built. | Verify an Intel-enabled package. Qualify installation and serial output in the final Pi pass. |
| 22. Continuous deprecation | [Dependency changes](rust-retirement.md#dependency-changes) and [hosted fixtures](#shader-traversal-and-hosted-fixtures) | Check callers, build inputs, selectors, tests, notices and applicable target evidence for each operation. |

### Apple silicon host verification

On December 27, 2026, an ARM64 Mac running macOS 27.3 (26C62) with Xcode 27.3 checked `67db4c3` with
[the HEVC test link fix](issues/fixed/058-hevc-reference-link.md). These results cover the host build.
The 26B131 runtime passed host verification. Separate [failure probes](issues/README.md#apple-silicon-findings)
reproduced six open issues, including a deadlock in both HEVC engines under controlled callback timing.

- All 86 Bazel checks passed separately in the default, release and native sanitizer profiles with cached test
  results disabled. The optimized freestanding EL1, EL2 and Rosetta archives built and passed lint.
- The Rust host converter matched the [26B131 kernel digest](../kernel/interfaces/26B131.json). The driver suite
  linked against the release kernel with the Rust HEVC commands. EL1 support used 15,552 bytes and coherency
  code used 380 bytes, leaving 452 bytes in the 16 KiB reservation. The separate dispatch table used 40 bytes.
  The [CPU suite](../tests/cpu/run.py) passed all four workloads in QEMU 11.2.0.
- The [runtime verifier](../tests/runtime.py) checked the packed device tree, boot arguments and both Metal
  signatures against 18,897 signature records. `make test` passed, including all 27 driver suites with the
  release bindings available. The installer receipt, source fingerprint and all 13 runtime file hashes matched.
- `make graphics` built PectinMetal with Mesa 26.3.2 and LLVM 23.1.8. Both ARM64 and ARM64e passed strict signature
  verification. Packaged notices matched. `make test-metal` passed the slice test and all 34 ARM64 host cases,
  including the fishEye source generated locally by Core Image. The Intel slice was outside this run.
- The [Apple compiler oracle](../tests/graphics/air_stitch/stitch_oracle.m) and
  [Rust comparison](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/tests/graphics/test_air_stitch.c) matched 31 stitching records and six function-constant
  tables. [AIR translation](https://github.com/nikhil-pandey/pectin/blob/800585803f207126a06aea142f9aa0c46bccb38a/tests/graphics/test_air2nir.c) compiled all 33 SkyLight functions to QPU code.
  The textured quad validated with zero errors.
- `make test-graphics` passed with that SkyLight pipeline in the offline GPU comparison. The C and Rust logs
  and command dumps matched. The suite covered Mach priority and thread suspension, 131 shared jobs and cold
  and warm compositor runs. The warm run read all 115 shaders from disk.
- The [installer tests](../tools/prepare/test_prepare.py) passed with Apple's pinned 26B131 Rosetta package.
  The Rust hook fit both translators. Both rebuilt copies passed strict signature verification with SHA-256
  as the only digest. Intel application execution still needs a Pi.
- The [five Pi probes](../tests/pi/README.md#run-the-first-five-probes) built and passed signature checks on the
  Mac. Hardware execution remains pending.

### HEVC verification evidence

The native baseline for commands, decoding, sample replay and conversion is `390e70a`. On Linux ARM64, run
`bazel test //crates/...` in the default profile and with each of `--config=release` and `--config=sanitize`.
Sanitizers instrument native C. The SAND comparison requires ARM64. The source files under `media/` and
`drivers/video/` remain available as test references.

| Area | Host comparison |
| --- | --- |
| Layout | 7,776,252 calls including boundaries and errors, comparing all output words |
| Register writes and FIFO | Both C copies matched Rust for 60 register plans and 48,678 streams, including 13,619 rejections |
| Decoder | 1,536 CABAC cases, 7 pictures, 2,603 FIFO words and 7 outputs, including tests for truncation, retries and resync |
| Replay | 29,699 samples, parameter set retention, image release counts and the 48 MiB limit |
| SAND | 4,000 guarded pictures and 14,700,006 samples, including padding and band boundaries |

The IOKit client port uses `c51e351` as its reference. All ten client operations passed scripted parity checks
on Linux ARM64 in the three profiles. The stand-in checks method arguments, returned status, mapping lifetime,
cleanup order, and the byte count of the submission header and FIFO. Live IOKit and hardware remain unverified.

The software session port uses `68f9813` as its reference. In all three profiles, real pthreads and test framework
symbols exercised session setup, recursion prevention, callback timing, refusal paths and retained object ownership.
The background case joins before the worker waits. It does not verify a callback waking a blocked worker.
Real framework loading and asynchronous callbacks still need macOS verification.

The [driver build](../kernel/interfaces/build.py) links the three HEVC commands from a freestanding ARM64 archive.
It checks the reachable object for runtime dependencies, x18 and floating-point or SIMD registers. The pinned
compiler warns that `+reserve-x18` will be retired. Recheck register allocation before changing the toolchain.
A compile-only comparison using Clang 22 and synthetic bindings produced 439,172 bytes of executable code versus
439,236 in C. Read-only data and writable data including BSS stayed at 72,840 and 24,565 bytes respectively.
Synthetic bindings cannot validate addresses in the target kernel or the native Wi-Fi configuration.

The engine and provider use `35fe571` as the reference. Host comparisons matched 165 emissions, 161 software
submissions, 8 simulated hardware jobs and 38,021 bytes of commands and inputs. The provider comparison covered
5 registrations, 3 engines, 2 submissions, 11 emissions and cropped planes. It uses scripted framework and SPI
declarations on every host, including macOS.

Through `9c4c52b`, the [Metal build](../graphics/metal/build.py) linked separate commands and VideoToolbox archives
in the ARM64 slice. The [engine now embeds both layout and decoding](#continuous-retirement-and-direct-rust-calls)
as Rust libraries. The kernel service retains the command ABI. Only tests need the standalone decoder archive
and its C exports. [provider_spi.c](../crates/hevc-videotoolbox/native/provider_spi.c) retains the WebKit class tables, constructor,
CFSTR literals and os_log encoding that require native declarations. The smoke link used both pinned WebKit
headers and synthetic SDK declarations. It produced one initializer and no direct media framework imports.

The optimized macOS decoder uses `no_std`, abort-on-panic and link-time optimization so its bounds checks do
not pull in a hosted panic runtime with thread-local storage. A Darwin ARM64 smoke link against stub system symbols
verified private HEVC symbols and no thread-local sections. It does not cover the SDK, signing, ARM64e conversion or
actual playback. The NEON converter retains the pixel layout and traversal order. Advisory prefetch hints are omitted
because stable Rust lacks a matching intrinsic. Measure timing on hardware before signing off the converter.

### V3D verification evidence

Frame reporting from `4f4654f` shares the V3D counter layout in `device/report.rs`. With diagnostics on and off,
22,112 scripted frames per mode matched the original clocks, file operations and output, including 20,101
snapshots and 4,096 sync calls. Both Darwin objects import the Rust snapshot function and diagnostic builds
use all four exports. The native adapter retains file descriptors, clocks, thread identity and image lookups.
The native logging state still assumes serialized access. Verify live WindowServer timing on the Pi.

The offline backend at `35fe571` is a host implementation used by graphics tests and the GPU test tool. The
[graphics build](../graphics/build.sh) places the Rust implementation in `libmfv3d.a` for ARM64 and x86-64.
Normal hardware submissions still use the IOKit backend. ARM64 Linux parity covered allocation, reuse, bounds
and 2,048 submissions per queue. With the five project Mesa patches and temporary stand-ins for the Mac shader
cache, the original command-list and packed-dot workloads produced identical C and Rust output, including all six
CLIF dumps. A cross-link with stub system symbols checked both Darwin architectures.
The [Mac run](#apple-silicon-host-verification) also exercised the native graphics suite and offline GPU tool.

The device port from `42f1d27` handles buffer ownership, timing and tracing. The native bridge keeps variadic formatting and
Mesa layout access. The command-list and packed-dot workloads produced byte-identical output on Linux ARM64
with both the default and optimized Rust archives. The optimized workload used C sanitizers with leak checks
disabled. Real device submission still needs a Pi.

The job port started at `10a5fc7`. Production uses the Rust encoder with Mesa metadata and native arithmetic
in `mfv3d_job_abi.c`. The C comparison sources are `tests/graphics/job_reference.inc` and `graphics/v3d/mfv3d_job.c`.

- [x] Image layout and texture transfer descriptors. Compared 66,248 layout cases and 509,214 descriptors.
- [x] Coverage, clipping, buffer lists, depth attachments, cleanup and submission descriptors.
- [x] Six job setup entry points, pooled allocations, binning prologue and branch calls. At `8995a54`, the
  additional tests compared packet bytes for pooled, layered, multisample and branching jobs. The patched Mesa
  command-list, packed-dot and prepared shader workloads matched C on Linux ARM64.
- [x] Compute dispatch and shared texture and sampler state from `423e26b`. All 651 paired compute cases
  matched. The GPU test tool reproduced the native offline log and all 11 command-list dumps, including
  vector-add and shared-memory barrier submission checks. No GPU executed the commands.
- [x] Render-list encoding and job completion from `ca71b5d`. Matched 416 render lists with the C encoder,
  including sparse tiles, resolves, depth and stencil attachments, and packed clear colors. For BGR10_XR the
  native bridge evaluates `channel * 510.0 + 384.0` with the same compiler flags as the original. At
  `-0x1.7efefefefeff0p-1`, fused ARM64 arithmetic rounds to 2 while separate operations round to 3.
  The regression test compares the boundary and its neighbors on each target.
- [x] Draw encoding, uniforms, buffer counting and command-list reservation from `0ba96e3`. Compared 1,838
  draw encodings, buffer preflights and failures. The offline compositor passed with the C draw encoder
  removed from the link. The GPU diagnostic matched all 11 CLIF files and all 12 with a synthetic AIR pipeline.

The same two patched Mesa workloads matched the C output including all six command-list dumps on Linux ARM64.
The image layout includes Mesa 26.3.2 tiling rules from `src/broadcom/common/v3d_tiling.c`.

The shader port from `ab88ef7` uses Rust for pipeline state, pass ordering and the program and prepared-NIR
caches. Mesa generated builders, bitfields and SDK-specific operations stay in `mfv3d_shader_abi.c`.
On Linux ARM64, 97,020 fragment-key comparisons passed. The patched Mesa command-list, packed-dot and prepared
shader tests matched the C output, including 19 program hashes and six command-list dumps. The cold and warm cache
runs matched all 16 programs and six prepared shaders. These checks used a fixed test image UUID and synchronous
cache writes. Verify the real dispatch queue and cache directory on macOS and rendered output on the Pi.

The IOKit port from `9d6b2a8` runs the same scripted queue test against the C reference and Rust. Only the test
archive exposes the private writer count. A separate Linux ARM64 comparison using a fixed clock matched all
3,329 lines for opening, attachment, probing, mapping, release, v1 and v2 submissions, cache synchronization
and failures. The hardware client in the Metal bundle and GPU test tool still needs real IOKit verification.

### Compiler verification evidence

The [AIR translator](../crates/graphics-air/src/air2nir.rs) now drives LLVM module lifetime, visible function
resolution, helper inlining, stage and interface metadata, global initializers, block traversal, phi stores,
address offsets, atomics and OpenCL memory calls. The [native adapter](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c) still
dispatches instructions, binds shader variables, links LLVM definitions, maintains the Mesa graph and lookup
tables, and reports diagnostics. The C++ cleanup passes remain native.

Against `735551f` on Linux ARM64, 12,116 memory cases, 17 boundary fixtures and 1,400 address, control-flow and
instruction cases matched serialized NIR and diagnostics. The atomic comparison matched 3,672 cases, including
1,836 structured cases checked with debug Mesa. Checked 22 initialized globals across 16 fixtures, including an
oversized array.
The existing 19,780 lowering comparisons, OpenCL, bit operations, rounding, ordered and unordered comparisons,
grid, partial groups, render targets, argument buffers, clipping and 131 simulated shared jobs passed.
Both variants of `fc_null_fragment` reached QPU compilation with the expected render target and buffer masks.
The host runs used patched Mesa, ASan and UBSan on native code, LLVM 22 headers with temporary branch declarations,
the LLVM 23.1 runtime and a host cleanup adapter. Both Darwin architectures compiled the AIR archive and C
adapters. The [Mac build](#apple-silicon-host-verification) included the native C++ cleanup entry point.
Verify real Metal libraries and visible function linking on the Pi.

AIR memory lowering uses Rust for private arrays, buffer and global accesses, OpenCL vector pieces and
LLVM memset, memcpy and memmove. The C caller supplies shader-owned addresses and LLVM alignment.
At `7fcae42`, the Linux ARM64 comparison matched 12,116 serialized graphs, diagnostics and memory flags
with release and debug Mesa, plus 17 boundary fixtures and both one-bit address cases. The shared builders
matched 13,098 recorded SIMD cases. The existing 19,780 AIR lowering comparisons and V3D ordered and
unordered optimizations passed. Native comparisons used ASan and UBSan, LLVM 22 headers with temporary
branch declarations and the LLVM 23.1 runtime. The full ARM Metal bundle built on macOS.

The compute and render compiler now selects Rust for the portable stages in the checklist. The host and wiring
checks for `mfcs.c` cover those stages. The C translation unit still supplies the public entry points, Mesa graph
access and mutation, native half-float conversion, atomics, locks, buffer ownership, job submission and diagnostics.
Two original helpers remain for the independent scalar and mip fixtures. Track these comparison helpers separately
from the required adapters. Verify the Metal bundle, device submission and output on the Pi.

Compute cleanup from `d9890bb` matched 36,864 scripted progress patterns. Each round runs all four common
passes. Divergence analysis adds copy propagation before them. Independent references matched 160 coarsening
shaders and 4,015 variant cases. The 9,450 hoist cases, partial groups and 131 offline shared jobs passed.
Both Darwin architectures compiled the callback interface.

The Rust library exports the same eight zstd stubs for LLVM as the compiler at `42f1d27`. Compression remains
unsupported. The parity harness compares return values and output buffers with the C reference. Both Darwin
architectures passed a synthetic link check with the compiler archive before its consumer. The ARM Metal
bundle also linked with static LLVM on macOS.

Workgroup planning and adaptive slicing from `mfcs.c` at `0ba96e3` use the Rust compiler archive.
The C adapter owns submission and evaluates the timing decay expression with the original compiler settings.
Both fused and separate arithmetic matched 6,336 plans, 284 runs and 10,609 submission slices. On Linux ARM64
with patched Mesa, 26 offline dispatches matched 46 shader hashes and 85 submission records. The workloads
used synthetic NIR and dimensions from the grid and partial-group fixtures. Verify live timings and scheduling
on the Pi.

Compute template scanning from `e0b17f6` matched 3,072 resource and barrier sequences and the original
resource masks and workgroup flags on 160 shaders. Mesa identifies native instructions and traverses
control flow. Rust tracks dynamic and fixed resource references, subgroup use and dispatch constraints.
The native grid, partial-group and OpenCL tests passed.

The control-flow scan from `a3d541f` matched 160 original resource and loop scans and eight nested
exit cases, including a jump in a barrier arm and different iteration counts within a workgroup. Mesa
computes divergence after cleanup. Rust walks the resulting loops and branches. The grid, partial-group,
OpenCL and 9,450 imageblock hoisting checks passed. Both Darwin objects call Rust.

The workgroup pass from `34c177d` matched 160 original shaders and 444,816 serialized NIR bytes, including
nested barriers, loop exits, shared stores, register spills and phi nodes. The grid and partial-group
interpreters and 131 shared jobs passed. Mesa owns graph storage. A read-only view handles uniformity
queries, and the native adapter controls mutation and cursor lifetimes. Check large groups on hardware.

Imageblock hoisting from `49cc9f8` matched 9,450 shaders and 9,901,960 serialized bytes in both debug and
release Mesa runs. The tests also check that each live merge retains both inputs. Rust selects the barriers,
direct moves and shared mailbox layout. Mesa applies the edits before workgroup coarsening. Both Darwin
objects reference Rust. Grid, partial-group, coarsening, deferred copies and 131 simulated shared jobs passed.

Deferred imageblock copies from `1077d12` matched 11,797 shaders and 12,509,052 serialized bytes across
67 destination formats and 16 slice types. AIR and the compute pass share the format table. The comparison
starts with synthetic instructions after hoisting. Both Darwin objects reference Rust. Check tile contents
on hardware before signing off the port.

The memory layout port from `37aced6` matched 65,536 cases including tile dimensions, length limits and
placement after a flush mailbox. A separate native dispatch run with three dynamic buffers and an imageblock
matched eight diagnostics, 48 shader hashes and 87 submissions across 26 dispatches. The existing grid and
partial-group workloads also passed. Verify the captured threadgroup memory results on a Pi.

Compute variant preparation from `e9054f9` uses Rust to order the passes, preserve whole-group indices in
partial groups, guard the grid and pack aligned shared accesses. Mesa retains graph ownership. The
[offline comparison](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/graphics/test_variant_nir.c) against the [C reference](https://github.com/nikhil-pandey/pectin/blob/4c52276124de0854527a9916c30c45bd882a2e2b/tests/graphics/variant_reference.inc)
with the vector correction from `3f65c62` matched 4,015 variants and repeat lookups, including 2,975 serialized
shaders (3,116,000 bytes) and 1,040 rejections. All 65,536 texture masks matched. Grid, partial-group and offline
dispatch runs matched 215 shader hashes, 172 submission records and eight diagnostics. Both Darwin objects
reference Rust. Verify compute output on the Pi.

Compute buffer binding from `c4ebfd5` keeps client pointers and actual copies in the native adapter.
Rust assigns aligned scratch offsets, shares cleared inputs and rejects missing outputs or oversized uploads.
The [dispatch test](https://github.com/nikhil-pandey/pectin/blob/844f343917ed950db0ee229b1a8a35eac318ea21/tests/graphics/dispatch/parity.c) matched 128,296 bindings, including a maximum-length
request checked without allocating it. Separate optimized and sanitized runs matched all 65,536 scratch bytes,
buffer views, read-only masks and diagnostics across 811 completed and 7,381 rejected dispatch loops.
Both Darwin objects import the Rust function. Verify mapped client buffers on the Pi.

Compute submission from `89549d6` keeps timing, allocation release and native diagnostics under the compiler
lock. Rust sequences workgroup boxes, accounts for failed slices and releases acquired resources in order.
The dispatch fixture checks 8,192 completion traces. A separate C comparison matched 1,639 setup failures,
1,368 submission failures and 5,185 successes, including 65,328 releases and 16,486 invalidations. All 85
offline submission records matched. Both Darwin objects reference Rust. Verify live scheduling on the Pi.

Compute preparation from `c845b13` matched 4,096 traces covering all 31 buffer and 16 texture slots,
the advertised and accepted subgroup limits, ordered waits, and the first failed variant. Native code owns
the lock, pending flag and buffer handles. Both Darwin objects import the Rust decisions. Grid, partial
groups, argument buffers, mip cache and 131 shared jobs passed offline.

Compute and render parameter packing from `dc83be0` matched 4,096 blocks of each kind, including empty
and sparse tables, unbound render slots, repeated levels and relative mip offsets. The parity test uses a
deterministic stencil layout word. Native code still queries the V3D layout and lends zeroed upload storage.
Both Darwin objects import the packers. Grid, partial groups, argument buffers, clip, targets, depth/stencil,
mip-cache and 131 shared jobs passed.

Render stage keys from `c203d6e` matched 65,536 stage inputs including 40,922 rejections and 65,536
predictions including 34,903 rejections. The host comparison checked partial keys and diagnostics and
used the texture fixture's half conversion on both sides. Both Darwin objects reference Rust. Disk reuse,
deferred configuration and 131 simulated shared jobs passed on Linux ARM64.

Render stage binding from `c4ebfd5` matched 8,192 vertex and fragment bindings across 786,432 table entries,
46,916 buffer wrapper checks, 1,559 failed uploads and 728 failed wraps. Rust selects the source and table
slot. Native code retains the locked upload arena and client memory. Both Darwin objects import the Rust
function. The argument buffer, clip, target, depth/stencil, mip cache and 131 shared jobs passed offline.

Vertex input binding from `89549d6` matched 8,192 draw traces, including failed uploads, slot exhaustion,
unbound buffers and 567 rejected wrapper allocations. The render parity test covers all 288 original slot
decisions, repeated slots, null byte pointers and first-error ordering. Both Darwin objects use Rust.
Clip, targets, depth/stencil, mip cache, open passes, argument buffers and 131 shared jobs passed offline.

Compute texture and sampler keys from `8962612` matched 65,536 cases including 18,048 rejections. The shared
descriptor readers preserve the order of validation and skip unused slots. Separate comparisons matched
40,960 compute diagnostics and 40,960 render keys. Grid, partial groups and offline dispatch matched 167
shader hashes and 85 submission records. Both Darwin objects reference Rust. Verify live sampling on the Pi.

The Metal texture catalog and sampler selection from `8caee5f` matched all 105 formats, 561,152 sampler
keys, 583,744 hardware bindings and 26,880 fragment variants. A separate patched Mesa comparison matched 688
serialized NIR graphs and 152 diagnostics. The mip cache, depth/stencil and open-pass workloads matched C.
The native adapter and parity harness compiled for ARM64 and Intel macOS. Verify live texture reads on the Pi.

Raw-memory sampling from `5a0441a` matched 936 serialized shaders (4,257,652 bytes) and mip masks.
An additional instruction replay matched 688 graphs and 152 diagnostics. All 131 simulated shared jobs passed.
Mesa supplies the builder operations. The initial adapter checked all 66 callback returns before using a definition.
An unexpected null aborts the host process. No normal operation returned null in these comparisons.

The texel port from `58bfa93` extends the Mesa table to 94 slots. All 4,403 serialized shaders across
67 formats matched C, including 5,083,808 bytes and the mip masks. The original 936 sampling comparisons
and 131 simulated shared jobs passed again. The standard native suite compares serialized output with
Mesa debug checks disabled. Verify hardware texture reads and writes on the Pi.

Compute and render texture binding from `0be377c` matched 133,560 checks across formats, dimensions,
access modes and mip levels. A separate comparison through the native compute dispatcher and render key
builder matched 81,920 results including diagnostic text. Both Darwin adapters use the Rust key builder.
The combined native link and 131 simulated jobs passed after disambiguating the compositor and Metal exports.

Texture unit selection, mip access, LOD quantization and coordinate rounding from `518203b` matched
2,245 shader and binding cases, including 1,660,044 serialized bytes. All 131 simulated jobs passed.
Bazel now runs the existing portable texture-access assertions against the Rust compiler archive.
The native graphics suite retains the Mesa comparison and checks the four-component coordinate limit.

The render state port from `6867c23` matched 256 vertex formats, 288 bindings, 322,944 color records,
98,304 primitive cases and 256 stencil faces. The Linux ARM64 harness matched 695,456 bytes across 768 AIR
pipeline descriptors, including 268 rejections. The target, clip, argument buffer, mip cache, depth/stencil
and open-pass tests matched C. Both Darwin architectures compiled and linked the parity harness. The
configuration test requires Mach thread priority information.

WindowServer tile coverage from `20fd91c` matched 7,980 triangle list and strip cases. The native adapter
fetches individual positions from retained uploads. Rust checks the transform and computes padded pixel
rectangles. The existing mip cache workload passed its indexed coverage and conservative render list checks.
Both Darwin architectures reference the Rust calculation.

The fixed draw layout from `6f9dfd0` matched the C functions at `72ea412` for 81,920 draw decisions,
66,048 unaligned position reads and 82,944 offset checks in optimized and native sanitizer comparisons.
The temporary comparison covered matrix uploads, zero buffers, index widths, restart indices and the
reported vertex length directly. The existing separated-triangle fixture starts with a prepared layout.
Its 12 modes passed with offline V3D. C retains the mapped buffer reads.

WindowServer coverage eligibility from `4303980` matched 1,296 scissor rectangles, 9,216 draw shapes
and 65,536 pass decisions. The native adapter only considers a matrix upload after the fixed-position
checks succeed. Both Darwin objects import the Rust rules. The mip cache fixture passed disjoint coverage,
mixed clips and the 64-draw limit. Verify the emitted tiles on hardware.

The compile queue from `4b26902` matched 180 scheduling decisions, 3,230 thread limits and 561 queue drains.
A native comparison held 33 jobs per round and varied how many had already started. Cancellation, retained
variants and reference counts matched across 64 rounds. Native pthreads retain the locks, condition variables
and priority overrides. The Linux configuration subset passed. On the Mac, the compiler thread inherited
the waiting draw's priority and released it when the wait ended.

Template restoration and publication from `203d427` matched 512 header and restoration combinations and
32 completion sequences. Each version loaded the other version's disk entry without recompiling. The native
fixture retained the 1,424-byte prefix, 700-byte vertex shader and 1,504-byte fragment shader. All 17 files
in the configuration workload matched byte for byte. Both Darwin objects use Rust. The Linux ARM64 polling,
clip, argument buffer and 131 shared-job checks passed.

Vertex stage completion from `dd1370e` matched the callback order and results in 128 combinations of worker
status, prediction, sharing and success. The integrated Linux ARM64 configuration, polling, clip and argument
buffer workloads matched the prior traces. With parallel vertex work disabled, 768 descriptors matched the
original pipeline state and diagnostics. Both Darwin objects reference Rust and 131 shared jobs passed offline.

Deferred pipeline sharing from `90f4328` matched 4,120 creation attempts, including 3,072 reuses and 18
failures. A separate comparison ran 16 creators through 256 synchronized rounds. Both implementations
queued 1,024 translations for 4,096 calls and released every entry after each round. These checks used
native locks and simulated queueing and teardown. The Linux ARM64 integration run matched all 17 cache
files, polling, clip and argument buffers. Both Darwin objects reference the Rust lookup and name copy.

Deferred translation and variant scheduling from `b5613de` matched 18 translation, 176 variant and 80
polling traces. Native code retains locks, condition variables, resource ownership and thread priority.
The Linux configuration subset, cancellation, worker unavailability, failed translation and background
polling matched C. Both Darwin objects import the Rust schedulers. All 131 simulated jobs passed.

The pipeline key serializer from `802c3b6` matched 512 byte streams and allocation capacities. From
`6fa0bb5`, Rust owns the allocation through the final native use. All 512 pairs of local and disk keys matched
the original bytes and capacities. The disk digest stays native. The configuration workload produced the
same 17 files and both versions read each other's shader pairs. Duplicate creation, cancellation, destruction
and 131 shared jobs passed on Linux ARM64. Both Darwin objects import the Rust builder and destructor.

Render attribute lowering from `92bde56` matched 680 serialized shaders (550,972 bytes), including point
size and positioning, base vertex, flipped point coordinates and stencil output. Both Darwin objects import
the Rust builders. The shared arithmetic adapter also passed 936 sampling, 4,403 texel, 2,245 TMU and 11,797
imageblock comparisons. Check real point and stencil output on the Pi.

Stencil draw sequencing from `525abd5` matched all 131,072 combinations of front and back write masks
and depth writes. The native adapter retains validation and stops on the first failed draw. Both Darwin
objects reference the Rust planner. Clip, target, depth/stencil and shared-job workloads passed offline.
Check fragment stencil values on the Pi.

Raster preparation from `e0a1237` matched 65,536 states, including empty scissors, wrapping coordinates,
signed zero, NaN bias, attachment selection and stencil reference truncation. Native adapters only read the
fields consumed by the draw. Both Darwin objects import the four Rust functions. Clip, targets, depth/stencil,
argument buffers, mip cache, open passes and 131 simulated shared jobs passed with the integrated adapters.

The BGR10_XR store check and shared unsampled texture mask from `a90fafc` matched 808 attribute and
2,245 texture shaders. Temporary comparisons covered 43,520 store inputs, 327,680 mask pairs and 4,224
public compute queries against the original texture scan. Vertex reads still pass through unchanged.
Both Darwin architectures compiled the two imports. All 131 shared jobs passed offline.

BGR10_XR shader lowering from `38e8def` adds 128 native comparisons covering tile reads, output validity,
repeated stores and every write mask. All 808 serialized attribute shaders matched (696,476 bytes). Both
Darwin objects use the Rust lowering. The 4,015 variants, targets, clip, reads, mip cache, argument buffers
and 131 shared jobs passed offline. Verify tile conversion and destination preservation on the Pi.

Render target setup from `2114b54` matched all 768 pipeline descriptors from the `3bc45d5` comparison,
including 56 software-blended pipelines and 268 rejections. The render parity test covers sample normalization,
sparse slots, vertex-only blending and diagnostic order. Both Darwin targets import the Rust functions. Clip,
targets, argument buffers, mip cache and 131 shared jobs passed offline on Linux ARM64.

Shader stage and attribute validation from `3bc45d5` checks all 65,536 masks and eight ordered diagnostics
in the render test. A separate comparison matched 81,923 inputs, including 6,690 failures after one or more
attributes were accepted. All 768 pipeline descriptors matched byte for byte. Both Darwin objects use Rust.
Clip, targets, argument buffers, 680 serialized attribute shaders and 131 shared jobs passed offline.

Fragment specialization from `4a3868b` matched 360 field discovery steps, 2,048 value lookups and 512
variant requests. The native adapter reads the selected buffer bytes and the compiler lock protects demand
tracking. The Linux ARM64 subset of `test_config.c` passed disk reuse, specialization and deferred translation
before and after the switch. Both Darwin objects reference Rust. The Mac run also passed the priority test.

The visibility counter port from `3e40a83` matched all 32,768 offsets and their misaligned and short-buffer
cases. The existing clip workload passed counting, boolean accumulation, zero draws and preservation of
untouched bytes. Native code retains buffer allocation and synchronization.

Draw coordination from `dd643d6` matched 2,048 draws including 960 successes, 768 early refusals and
320 failures after locking. A second comparison forced allocation failure on 1,024 draws per implementation.
Both Darwin objects use Rust. Clip, argument buffers, targets, depth/stencil, open passes, mip cache,
808 attribute shaders, 4,015 compute variants and 131 shared jobs passed on Linux ARM64.

Render pass creation from `2114b54` matched 4,096 accepted descriptors and 4,097 refusals, including
truncated diagnostics and allocation cleanup. The pass test exercises sparse attachments, late resolves,
pool retries and failure ordering. Both Darwin objects call Rust. Open passes, depth/stencil, targets,
clip, argument buffers, mip cache and 131 shared jobs passed on Linux ARM64.

Queued render admission and writer tracking from `05c6652` passed 65,536 temporary binding sequences
including duplicate handles, empty chunks, shared reads and every eligibility combination. Both Darwin
objects use Rust. Offline checks passed mip-cache dependencies, open passes and 131 shared jobs.

Metal fault mapping from `57c357e` matched all 65,537 probed codes and retained diagnostic strings.
The existing display and render callers use the same native signature. Supplemental cross-compiles using
the pinned Rust toolchain confirmed the exported symbol for both Darwin architectures. Offline mip-cache
and 131 shared jobs passed. Verify command buffer errors with the installed Metal bundle on the Pi.

Pass retirement from `212bf17` matched 256 retirement and receipt traces, 2,048 storage waits and idle queries,
copy failures and input ordering. The mip-cache test passes its original arguments as one access record.
Both Darwin objects reference all six exports. Mip cache, open passes, depth/stencil, targets, clip and
131 shared jobs passed offline on Linux ARM64. Verify actual queue completion and atomic publication on the Pi.

Render capacity from `9ac1c03` matched 15,420 layer and buffer budgets, 32 depth/stencil combinations and
65,536 compact-list and mip decisions. Packed depth and stencil still reserve two transient buffers when
both are missing but use one intermediate surface. Depth/stencil, mip-cache, open-pass and 131 shared-job
checks passed. Both Darwin objects use the Rust decisions.

Draw diagnostics from `9069adf` matched all 65,536 texture masks with varied and maximum-size fields
for 131,072 log and binding comparisons. The size test matched 36 boundary combinations. Native code
retains the diagnostic gates and output streams. Both Darwin objects reference Rust. Offline mip-cache,
open-pass and 131 shared jobs passed.

Render submission from `b34a30f` matched 4,096 callback traces and 65,536 queue and damage records.
A failed synchronous submit still checks all copies. Native code holds the compiler lock, submits commands
and times traced work. Both Darwin objects reference Rust. The mip-cache, open-pass and shared-job tests passed.

Attachment preservation from `08b9dd6` passed 6,912 temporary color comparisons and 6,144 depth and
stencil comparisons including allocation order and failures. Both Darwin objects use Rust. Offline tests
covered depth and stencil transfers, targets, mip cache, open passes, 131 shared jobs and the compositor.

Split and final job sequencing from `c203d6e` matched 128 callback traces. Rust orders target preservation,
mirror preparation, copies, visibility, timing and restart. The native adapter retains the pass until the
sequence returns and frees only unqueued jobs. Both Darwin objects reference Rust. Clip, visibility,
depth/stencil, mip-cache, open-pass and 131 shared-job checks passed with the combined compiler and compositor.

The pass planner from `3c9b1d9` matched 2,717 plans including independent depth and stencil formats,
23,618 target records, 18,416 diagnostics and 13,056 texture views. Replaying 6,132 pass descriptions
with offline V3D geometry matched all 411,869 bytes, covering 567 accepted passes and 5,565 rejections.
The native adapter retains the GPU resources, geometry queries and tiled copies.

Pool preparation and fragment uniform indices from `78728fe` matched 1,048,576 selection and sizing plans
and 65,537 indices. The shader rewrite and stage bindings share one Rust layout. Both Darwin objects use
the Rust plan, queue limit and remap functions. Open passes, depth and stencil, targets, mip cache,
configuration, draw polling, clip, argument buffers and 131 shared jobs passed on Linux ARM64.

The render pool and resource rules from `6396074` matched 1,048,576 pool choices and 4,096 binding and
conflict cases. The mip cache and open-pass tests exercised GPU address aliases, readers and writers, and
all sixteen open pools. Both native adapters retain the lock and allocation ownership.

Transfer planning from `0cfbd0f` matched 131,068 mip layouts and masks and all eight queue and source
synchronization modes. A single-level copy still ignores the mask. A chain syncs its source at most once
before submitting dirty levels in order. Native mip-cache, depth/stencil, open-pass, argument buffer and
131 shared-job checks passed. Both Darwin objects import the two Rust decisions.

In-job texture reuse from `70faa14` matched 202,752 lookups and 8,448 capacity estimates. Lookup requires
an exact format match. The pre-split estimate ignores format and counts each missing unit independently.
Both Darwin objects import the Rust routines. The mip cache, open passes, argument buffers, grid, partial
groups, targets and all 131 shared jobs passed offline.

Function constant packing from `9c05ecd` matched 262 AIR tables, including every individual bit in the
128-entry mask, scalar zero extension, full raw rows and empty masks. Both Darwin objects import the Rust
packer. The Linux ARM64 configuration, polling, clip and argument buffer traces matched the reference.
All 131 shared jobs passed offline. Check the Metal scalar and vector callers on macOS.

Pipeline queries from `a3247ef` matched 32,805 translation and variant combinations, 1,025 queue counts,
65,536 thread limits and texture masks, and 524,288 join and write checks. Both Darwin objects reference
Rust. The atomic query passed the same concurrent publication probe as the corrected C implementation.
Offline checks covered configuration, polling, clip, argument buffers, mip cache, open passes and 131
shared jobs. Verify live compiler priority and scheduling on macOS.

Compiler initialization from `3e20cab` matched 41,472 four-call sequences with scripted device operations.
The comparisons covered cached successes and failures, alternate backends, resource cleanup, scratch
allocation and optional disk caching. Both Darwin objects reference Rust. Grid, partial groups, open
passes, mip-cache checks and 131 shared jobs passed offline. Verify real IOKit attachment on the Pi.

Compiler worker scheduling from `bb019e9` matched 14,400 admission decisions and 9,620 mixed queue drains.
In separate optimized and sanitized runs, eight producers, two cancellers and a simulated worker processed
65,536 variant requests per build. Each job was started or cancelled once. Both Darwin objects import Rust
queue operations. The integrated polling, configuration, clip and argument buffer checks matched including
17 cache files. All 131 shared jobs passed. Verify real worker scheduling on macOS.

Variant selection from `e6b26af` matched 6,217 searches, 16,384 field keys and 20,416 draws, plus 336 checks
of truncated and inactive sources. The native adapter retains the lock and list cursor. Rust compares every
key byte, reads only the active source ranges and selects an available specialized pipeline without waiting.
Both Darwin objects reference Rust. Linux ARM64 configuration, polling, clip, argument buffers, 17 cache
files, render targets, open passes, depth and stencil and 131 shared jobs passed offline.

Compute validation from `2c2ed70` matched 65,536 scripted dispatch calls including 39,936 complete keys,
22,528 rejections and 3,072 zero-work skips. Both Darwin objects reference Rust before and under the lock.
Grid, partial groups, reads, OpenCL, argument buffers, arithmetic, 4,015 variants and 131 shared jobs passed
offline. The native adapter holds the compiler lock and truncates diagnostics to the caller’s buffer.

Render key assembly from `916c4fc` matched 8,192 draws, polls, predictions and configurations each,
including 2,878 draws retaining original samplers that differ from the canonical key. C and Rust explicitly
preserve the four reserved bytes. The vertex sharing and stage selection code use one binding layout. Both
Darwin objects import the key builders. Configuration, polling, clip, argument buffers, 17 cache files,
targets, depth and stencil, open passes and 131 shared jobs passed offline.

Texture results and image stores from `0d9b9a2` matched 4,403 serialized shaders across 67 formats, then
matched again with 16-bit store inputs in a private fixture. Another comparison checked 2,144 write plans
including rejection and deferred imageblock cases. Both Darwin objects import the new functions. Offline
runs passed 2,245 TMU shaders, 11,797 flushes, 9,450 hoists, 4,015 variants, reads and 131 shared jobs.

Variant compilation from `eb1ed0d` matched 104,448 lifecycle traces, 16 predictions, 9,120 reuse decisions
and eight native worker configurations. The integrated configuration, polling, clip and argument buffer logs
and all 17 shader files matched. Targets, open passes, depth and stencil and 131 shared jobs passed offline.
Both Darwin objects use Rust compilation, speculation and lender selection. Verify native thread priorities
and live GPU output on the target. The documented layered failure behavior is unchanged.

Pipeline creation and translation from `eb1ed0d` matched 24,576 creation and 262,144 translation traces,
including failures. Fixed-position selection matched 131,584 checks using injected digests. Verify actual
shader identities on macOS. Both Darwin objects use the three Rust exports. Integrated runs matched 81,923
stage inputs, 768 pipeline descriptors, polling, clip, argument buffers and 17 shader cache files. All 131
shared jobs passed offline.

Imageblock and workgroup size specialization matched 486 serialized loads from `cfba8ee`, including
all four replacements. This temporary comparison used the previous C instruction visitor because the
existing variant fixture shares the production visitor. Grid, partial groups and variant tests passed.

Imageblock hoisting and flushes now use one Rust scalar walker. The C reference from `06b6f16` remains
for the existing fixtures. The two paths matched 9,450 hoist shaders and 11,797 flush shaders across 67
formats. All 4,015 variant cases and 131 shared jobs passed on Linux ARM64. Both Darwin architectures
compiled the revised Mesa callbacks.

The V3D stencil word from `13f869d` uses the existing Rust surface layout, including 2×2 scaling for
four samples. The comparison with `cfba8ee` covered 524,400 layout words, including 98,345 XOR layouts
and 65,550 multisampled cases. Production and test archives matched 4,096 parameter pairs each. This
exercises the real surface layout separately from the parameter fixture’s simulated stencil pitch.

Texture layout selection from `dc4d313` matched 67,312 byte spans and 4,096 compute and render parameter
pairs against the same native helpers at `cfba8ee`. Rust now calls the internal layout callback only for
Stencil8. Every other format reads the raster pitch directly, as both existing callbacks did. The native
comparison used actual V3D layouts. Mip cache, concurrent passes, argument buffers, depth and stencil,
and all 131 offline shared jobs passed.

Mip offsets and slot masks from `3b94ad7` share the Rust parameter layout. The original C slot helper
remains an independent test reference. Both Darwin targets compiled with updated builder, sample and
flush layouts. The Linux ARM64 comparisons matched 936 sampling, 4,403 texel, 2,245 TMU and 11,797
imageblock flush shaders. Mip-cache dependencies and 131 shared jobs passed offline.

Shared sampler binding from `ac33de7` matched 131,072 paired render and compute inputs, including
13,963 supported bindings. The comparisons checked active texture and buffer aliases, sampler state,
level selection and write ownership. Both Darwin objects call Rust. Offline tests matched 2,245 TMU
and 4,403 texel shaders and passed grid, partial groups, reads, OpenCL, mip cache and 131 shared jobs.

The texture acquisition sequence from `8445fe2` matched 12,096 traces against `13f869d` in a temporary
native sanitizer comparison. A miss still prepares the cache when wrapping fails. A failed copy invalidates
a cached entry or recycles the uncached buffer. Native code retains the compiler lock and owns the GPU
objects throughout. Both Darwin architectures compiled the Rust callback interface.

Texture cache transitions from `45e7643` passed a temporary check across 8,192 tables of zero to 64 entries.
It compared selection with the scalar lookup and checked compaction, generation changes, pinning, failed
publication and final release. Both Darwin objects reference all six Rust functions. The offline mip-cache,
open-pass, grid, partial-group and 131 shared-job checks passed. Native code owns the table and GPU buffers.

Deferred texture copies from `eb1ed0d` matched the mip-cache and 131 shared-job runs. Rust submits earlier
readers before refilling a shadow, checks the dirty levels after storage waits and advances only after
success. C retains the receipt acquire load, storage wait and GPU transfer. Both Darwin objects reference
Rust. The integrated mip-cache and open-pass workloads passed again after the upload port.

Render upload placement from `bf25001` matched 4,096 native allocations, including zero-length uploads and
reaching 64 buffers. A temporary comparison checked 8,580 combinations of cursor, count, capacity and size. Both
Darwin objects call Rust. Targets, open passes, depth and stencil, argument buffers and 131 shared jobs passed.
Native code keeps the compiler lock, mapped memory, zero fill and upload tracking.

Render barriers and late attachment stores from `039ee0d` matched 8,192 native output records including
truncated diagnostics. The pass fixture checks 64 split traces plus empty and failed jobs and eight store
masks. Both Darwin objects use the Rust decisions. Depth and stencil transfers, open passes, targets and
131 shared jobs passed offline.

Fragment configuration and specialization from `c8f5666` matched 2,688 field lists, 28,224 serialized shaders
and 16,384 pass and cache traces. The render fixture checks constant lanes, mixed scalar values, discovery
thresholds and cache hits and misses. Rust bounds source slices before copying, so impossible overflowing
loads are left unchanged. Both Darwin objects call all four exports. Linux ARM64 configuration, clip, polling,
argument buffers, 17 cache files and 131 shared jobs matched.

Metal pipeline ownership from `4f4654f` passed 2,448 schedules with creator and queue references released
in different orders. Both Darwin objects import the Rust transition function. Linux ARM64 polling, configuration,
clip and argument buffer traces and all 17 shader cache files matched the reference. The mip cache, open passes,
targets and all 131 shared jobs passed. Concurrent registry access still needs a native Mac run.

Compute creation and variant caching from `c8f5666` matched 4,015 native variants including 2,975 serialized
shaders and 1,040 rejections. An independent run matched 8,192 lookups over 128 entries with 42 injected
compiler failures. Failed entries stay cached. Only compiled entries release a backend pipeline. Both Darwin
objects reference all three Rust exports. Grid, partial groups, reads, OpenCL, argument buffers, arithmetic,
clip and 131 shared jobs passed offline.

Locked compute dispatch from `203d427` matched 8,192 scripted dispatches including 5,993 failures and
17,371 texture releases. The native adapter and Rust coordinator both limit the compute stage to 16 units.
Both Darwin objects call Rust. Grid, partial groups, texture reads, OpenCL, argument buffers, mip cache and
131 shared jobs passed offline on Linux ARM64.

Compute and render binding diagnostics from `d285b7e` matched 4,048 native strings across all 16 slots
with truncation limits from one to 155 bytes. The pass test covers missing bindings with uninitialized
storage, invalid formats, alignment, mip levels, dimensions and swizzles. Both Darwin objects use Rust.
Reads, argument buffers, targets, clip and 131 shared jobs passed offline.

Texture acquisition from `780edba` matched 12,096 scripted traces including failed allocation, transfer and
cache insertion. The shadow test checks both new exports across the existing view and pin combinations.
Compute refreshes dirty entries immediately. Render defers the copy and keeps the entry invalid until success.
Both Darwin objects call Rust. Mip cache, reads, targets, argument buffers, depth/stencil, open passes and
131 shared jobs passed offline on Linux ARM64.

The shared render and compute cache from `b9d1b4a` uses Rust to select transient buffers, match or remove
cached textures and plan mip stores. C retains locking, resource ownership and transfer submission. The
comparison covered 7,200 pool decisions, 12,480 removal plans, 20,160 lookups and 2,520 mip stores. Linux
ARM64 replayed the existing mip cache, depth/stencil and open-pass tests with patched Mesa. Both Darwin
architectures compiled `mfcs.c` and linked the cache harness against the SDK. The same three offline tests
passed in the [Mac graphics suite](../tests/graphics.sh).

The AIR port from `8995a54` links into `libair2nir.a`. The BC1–5 parity target compares expression graphs,
including signed channels and constants. An independent run with patched Mesa compared serialized NIR bytes for
all 112 format and texel combinations on Linux ARM64. The native bridge exposes inline builders and checks
vector and bitfield ranges even when Mesa assertions are disabled.

The reflection tests compare resource trees and diagnostics with C for 277 scripted metadata cases. Real LLVM
18.1.8 matched all 81 lookups across 11 existing AIR fixtures using temporary declarations on Linux ARM64.
The Mac graphics suite matched 99 lookups across 16 modules with the driver's LLVM. The Metal
`reflection_host_test` passed. Verify reflection in a Metal client on the Pi before signing off either port.

The math port from `423e26b` implements the twelve arithmetic and control-flow exports. A patched Mesa run
matched the serialized C output for 1,586 cases, including wider operand lists for 24-bit multiplication.
The native test suite compares these outputs alongside the BC workloads.

The stitching port from `423e26b` shares the LLVM reader with reflection. LLVM 18.1.8 on Linux ARM64 matched
169 stitching records and 12 function-constant tables against the C reference, with all 81 reflection lookups
rechecked. The [Mac run](#apple-silicon-host-verification) covered the Apple compiler oracle and signed bundle.

64-bit arithmetic lowering from `4aaa463` matched all 244,132 bytes from 384 temporary shaders in both
debug and release comparisons. Both paths accepted 270 and rejected the same 114 with remaining wide
values. The shared pass interface also matched 180 private-array shaders. Both Darwin objects call Rust.
Bit operations, rounding, OpenCL, grid, partial groups and 131 shared jobs passed on Linux ARM64.

Private array loop selection and pass ordering from `c203d6e` matched 180 original shaders and 226,840
serialized bytes in both release and debug Mesa runs. The compiler still tries at most eight rounds with
a limit of 64 iterations. The comparison covers nested loops, branch placement, fixed and dynamic indices,
restoration of compiler options and loop control. Both Darwin objects call Rust.

AIR specialization from `9ae9698` matched 644 comparisons and 3,724,936 bitcode bytes after the LLVM
input corrections. The existing optional-buffer test matched the original target and buffer masks and
produced 10 QPU instructions when unset and 28 when enabled. The native runner assembles the specialization
fixture for the C and Rust comparison. Both Darwin compiler objects reference the Rust implementation.

Six builders from `air2nir.c` at `ca71b5d` now use Rust for shifts, bit counts, hyperbolic functions, packing
and integer and floating-point comparisons. On Linux ARM64, patched Mesa matched all 1,296 serialized NIR
cases and both versions passed the 64 unordered comparison cases. The host used temporary predicate declarations
checked against LLVM 18.1.8. The native build checks these values against the driver's LLVM headers.

Inline sampler assignment from `72ea412` matched 91,584 native comparisons, including 13,824 insertions,
76,032 reuses and 1,728 full-table rejections. The temporary comparison checked the entire table, count,
mask, slot and diagnostics. It included reusing a sampler when all eight slots were occupied.
The existing target and argument-buffer fixtures exercised translation with inline samplers. Both passed
along with 131 shared jobs on Linux ARM64.

The AIR texture port from `eeec4e2` matched 7,032 fixture comparisons including synthetic calls and boundary
cases. The harness compares operand identities, serialized NIR, resource dimensions, gradient flags and
diagnostics. Linux ARM64 used patched Mesa and LLVM 23.1 with LLVM 22 headers supplemented by the two
branch declarations. Run the same fixtures with the target LLVM on macOS.

Tile detection and initial imageblock reservation from `55f6cd7` matched the C blocks at `cea5d86`.
The default and optimized archives each matched 3,225 stage decisions and 777,924 allocation checks.
The temporary native comparison used LLVM 18 metadata, including 122 records from 16 existing modules,
and scalar stand-ins for the Mesa fields. Both Darwin slices compiled the two imports. The cross-compiled
graphics objects now match 355 C imports to Rust exports per architecture.
All 74 Bazel checks passed in each profile. Grid, partial groups, 9,450 hoist shaders, 11,797 flush
shaders, 4,015 variants and 131 shared jobs passed offline.

Imageblock lowering from `c85ca96` matched 5,868 generated calls and 84 malformed-input checks, including
serialized instructions, texture slots, tile dimensions and diagnostics. The native fixture compares 108
calls including a vector mip level and whitespace in a pixel type. Both Darwin objects use the Rust export.
Run the tile workloads on the Pi to verify output and synchronization.

Compute and tile argument lowering shares the exact grid load with OpenCL. A temporary native comparison
against `dc4d313` matched 752 runs in both debug and release, covering 7,348 parameter slots, 12 diagnostics
and 690,816 serialized NIR bytes per configuration. Four modes covered 188 kernels with different argument
orders and scalar and vector widths. All 64 V3D optimizer checks passed. Both Darwin builds compiled the
new thread and cast imports.
Grid, partial groups, OpenCL, targets, argument buffers and the 131-job replay passed offline. A separate
Darwin object check matched 349 C imports to Rust exports per architecture. The native LLVM cleanup
entry point remains in `air2nir_passes.cpp` and linked into the signed ARM Metal bundle on macOS.

Metal tile thread coordinates from `018ee4e` use the Rust SIMD builder. C caches the position and index
for the shader. On Linux ARM64, debug and release each matched 296 argument bindings and 249,736 bytes
of serialized NIR, including 144 temporary permutations and four existing kernels in tile and compute
modes. Each tile case emitted one invocation-index load. Run `tests/graphics/mfcs/tile_simdmap.m` on
the Pi to verify actual lane order.

The SIMD group port from `934fb84` matched the corrected C in 13,098 calls, including 2,114 diagnostics.
The comparison checked serialized instructions, subgroup flags, scratch storage and publication counts.
The native suite now compares 26 subgroup operations in six modes. The existing 19,780 lowering cases and
V3D optimizer checks passed. Verify lane behavior and barriers on hardware.

The shuffle builder now checks the input widths itself. Paired production objects and archives from
`5b5663f` and the new port matched 284,164 serialized bytes for 120 calls and the same 73-byte diagnostic
record for mixed widths. The existing OpenCL, bit operation, rounding and 131-job workloads passed.

OpenCL vector shuffles from `9e94fe7` matched the original 284,164 serialized bytes including the buffer
mask. The 120 calls used one or two inputs, 8-, 16- and 32-bit elements and input lengths 2, 3, 4, 8 and 16.
Both implementations rejected mismatched widths after the separate fix. Both Darwin objects call Rust.
OpenCL, bit operations, rounding and 131 shared jobs passed on Linux ARM64.

OpenCL queries from `8501d09` matched 8,352 bytes of serialized NIR and buffer mask for a temporary kernel
covering all seven grid vectors, constant and dynamic indices, work dimensions and both channel queries.
The final clamp and extraction use the original Mesa expression. Both Darwin objects reference Rust.
OpenCL, grid, partial groups, texture reads, arithmetic and 131 shared jobs passed on Linux ARM64.

AIR vector assembly from `cea5d86` uses the same private Rust scalar builder. Compared with `6f9dfd0`,
debug and release each matched 69,822 lookups, 36,888,672 serialized bytes and 41 diagnostics, including
failures at every lane index, one-lane vectors and cursor restoration. The release lowering suite matched
19,780 cases. The separate full debug suite reproduced the narrow shift assertion on the original C
reference described below. All 74 Bazel tests passed in each profile. Each Darwin slice matched 353 C
imports to Rust exports in a separate object check.

AIR scalar literal lowering from `7e81b58` matched 69,531 constant lookups and 36,456,232 serialized
NIR bytes against `6f9dfd0` per debug and release run. Temporary cases included every half bit pattern,
signed zero, NaNs, one- through 64-bit integers, narrowed integers, undefined and poison lanes, cache hits
and two unsupported constant diagnostics. A missing lane handle reaches the existing failure diagnostic
without passing a null value to LLVM. Legal AIR inputs are unchanged.

The arithmetic call dispatcher from `802c3b6` matched 7,056 generated and SIMD cases, including OpenCL
precedence, secondary stores, diagnostics and name normalization. The native fixture checks 150 calls.
OpenCL, bit counting, rounding, partial groups and all 131 shared jobs passed. The caller still supplies
well-typed intrinsic signatures, including matching vector widths for remainder operands.

The arithmetic dispatcher and shared casts from `0ba96e3` now run in Rust. The extended suite compared 7,646
serialized NIR results including the original 1,296 cases. The 64 optimizer checks passed against both versions.
Linux ARM64 used patched Mesa and supplied query results. The arithmetic suite also passed with LLVM 22 headers.
The complete translator requires newer branch opcodes missing from those headers. The [Mac run](#apple-silicon-host-verification)
used LLVM 23.1.8 and translated all 33 SkyLight functions.

Seven read-only LLVM queries from `2da7fdf` now run in Rust. They inspect types, integer widths, global tables,
memory writes and uses of values. On Linux ARM64 the native fixture harness with LLVM 22 headers and the LLVM
23.1 runtime compared 2,136 instructions, 16 globals and 106 reflection lookups across 19 modules. These checks
use the actual LLVM API separately from the portable Bazel reflection tests. C still owns the translator's
instruction loop, LLVM module lifetime and NIR emission outside the ported operations.

Four pointer queries from `2bcf1b8` now run in Rust during control-flow translation. The LLVM 23.1 host
comparison matched 13,644 walks in 20 modules, including cyclic phis, different buffers and lazy global
resolution. A separate temporary stress module matched 12,456 walks. The query harness ran with native ASan
and UBSan. A supplemental translation comparison matched 41 serialized shaders and nine rejections. It used
temporary LLVM branch declarations and disabled the UBSan pointer-overflow check after a diagnostic in Mesa’s
empty list iteration. The Mac suite used the driver's LLVM and matched 9,252 pointer walks.

Block ordering and SIMD barrier checks use the corrected C reference at `2c3d612`. The host compared 69
orders and 1,048 uniformity and cycle results across 20 modules. Temporary boundary fixtures matched 15 more
orders and 5,208 checks. The translation comparison matched 70 serialized outputs and 30 rejections with
the earlier pointer-overflow exclusion. After the [empty-list fix](issues/fixed/036-empty-phi-lists.md),
all 131 simulated shared jobs passed with that check enabled. Rust uses a temporary traversal stack and
reports allocation failure to the translator.

The 32 numeric and vector instructions use the corrected reference at `b48fdca`. Patched Mesa matched
12,148 serialized graphs, including 4,502 new cases. Direct translation matched 237 outputs and 38 diagnostics
under native ASan and UBSan. The additional 130 boundary translations matched the corrected C version.
The latter debug harness disabled pointer-overflow instrumentation only in Mesa's serializer. The separate
debug validator objects to the original narrow shift counts before V3D widens them. Preserve those counts
during this port. The 64 V3D optimizer comparisons passed.

Pointer comparisons, selections and phi stores from `f1935f6` share the Rust buffer identity rules.
The native test matched 19,780 serialized graphs. Mesa's debug validator accepted all 7,632 new pointer cases
with the same serializer exception described above. Direct control-flow translation matched 655 shaders and
370 diagnostics, and the original 13,644 pointer walks passed again.

### Compositor verification evidence

The compositor header port from `4f4654f` matched 1,048,576 color, trim and texture cases, 131,072 read areas
and 65,536 blur gates. C, Objective-C, C++ and Objective-C++ callers linked the color validator. The shader
fixture independently checks the opcode set in every slot. All 2,571 shader comparisons, desktop and failure
workloads, diagnostic traces and 131 shared jobs passed offline. Both Darwin objects use Rust texture keys
and blur selection. The early native clear guard still protects inactive fields.

The command stream from `10a5fc7` runs in `libpectin_graphics_compositor.a`. Native locks, thread creation,
priority and dispatch use `stream_abi.c`. The same stream test ran against C and Rust on Linux ARM64 using
test-only pthread and semaphore adapters. It covers wraparound, wakeups, retries, nested waits and 160,000
records from four producers. Mach priority and thread suspension checks run only on macOS. The native suite
retains the fully instrumented C ThreadSanitizer run. The Rust archive has no sanitizer instrumentation.
A synthetic link checked the twelve stream and thread exports on both Darwin architectures.

The first `mfws.c` units from `ca71b5d` run in the same archive. Rust now controls batch lifetime, submission,
draw entry, decline handling and flush selection. The C adapter retains the public API, pthread locks,
initialization state, projections of active fields, allocation and mapping, hashing of partly initialized texel
storage, Mesa and V3D calls, logging and native timing. The direct full flush call preserves caller attribution.

Against `039ee0d`, four native builds each matched 45,056 draw requests and 32,768 flush requests with diagnostics
enabled and disabled and with and without inlining. The comparisons include the 32-message cap and 4,096
out-of-line `clearkeep` calls. The draw and scanout tests check both reservation sizes. All 25 compositor tests
passed in three profiles. Both Darwin objects import the Rust draw entry. Desktop and failure runs, 2,571 shader
comparisons and 131 shared jobs passed offline. The signed bundle passed verification on the Mac.
WindowServer and physical display output still need a Pi.

- [x] Compare 1,140 upload layouts and 3,192 copies, including uneven pitches, padding and second planes.
- [x] Compare 1,668,002 draw-stage selections and rejections, plus blend factors and operations.
- [x] At `0ba96e3`, compare 438,480 destination and texture checks including the first decline reason,
  50,228 raster plans and 11,412 geometry cases. Keep native blur padding arithmetic under the original
  compiler settings. See the [vertex initialization fix](issues/fixed/038-rejected-vertex-uv.md).
- [x] Compare the vertex output bytes and scissor of `2da7fdf` for all 11,412 geometry cases, including
  rejected slots and large strips. The native coordinate expression keeps the target's contraction settings.
- [x] Port the color programs, matrices, texture functions and shader blending from `2da7fdf`. Patched Mesa
  matched 1,438 builder cases and 960 complete fragment shaders, including all 4,354,284 serialized bytes.
  The cold compositor run compiled 109 shaders. The warm run reused all 109. Both Darwin architectures compiled
  the C adapter and native comparison with the cached SDK.
- [x] Compare 98,352 pipeline selections against `2bcf1b8`, including the picture hash input, texture bits,
  color parameter count and the 31-entry program table. Compile the native caller for both Darwin architectures.
- [x] Port filtered texture reads, Y′CbCr and XR10 conversion, tile-buffer reads and variable blur from
  `f73971c`. Patched Mesa matched 365 texture and 1,438 color cases with the Bazel archive. A separate full
  shader comparison matched 1,547 shaders byte for byte (6,981,816 bytes). Both Darwin adapters compiled.
- [x] Compare 124,416 job dependencies, 2,560 parking decisions and 5,120 sync records against `2bcf1b8`.
  The shared-job test passed 131 jobs on Linux ARM64 with native ASan and UBSan. It used the existing
  simulated kernel, temporary macOS API adapters and the equivalent LLVM pass string from
  `air2nir_passes.cpp` on the clip fixture. Verify the native C++ passes and IOKit on macOS.
- [x] Port the stage inputs, masks, paired composition, rounded shadows and distance fields from `8caee5f`.
  Patched Mesa matched all 465 added NIR cases with the Bazel archive. A separate comparison matched all
  2,747 complete shaders (10,247,780 bytes) with both hosted Rust and the abort-on-panic LTO configuration.
- [x] Compare 1,176 draw ring states against `ef59039`, including 569,184 paired texture reservations,
  25,872 placements and 51 cache capacity boundaries. All 131 simulated jobs passed again with the Rust
  render state and draw ring ports linked together. The native caller compiled for both Darwin targets.
- [x] Port picture eligibility, source decisions and generation history from `009ddcf`. Compare 4,096
  history updates, including slot collisions, intervening writes and changed content. Keep raw byte hashing
  native because unsampled client texels can be unwritten. Rust only borrows the locked history.
- [x] Finish fragment shader construction from `9d21b0c` in Rust. The native Mesa suite compares 302
  complete shaders in addition to 2,268 builder cases. A separate full C comparison matched 2,747 serialized
  shaders (10,247,780 bytes). The simulated kernel accepted all 131 shared jobs.
- [x] Compare 38,912 clear plans, 58,368 display pairs and 291,840 tile copy decisions from `f1935f6`.
  Verify the six vertices for the existing clear draw and clip-space copy. All 131 simulated jobs passed
  with the Rust pass planner and display changes together.
- [x] Compare vertex shader NIR and 4,121 cache cases from `f1935f6`, including compilation failures and
  collisions. The offline workload built 109 shaders on the first run and reused all 109 on the second.
  Both Darwin objects reference the Rust vertex builder and pipeline cache.
- [x] Check slot rotation against `332c57f` for 14,400 slot combinations, 25 wait orders and 768 failure
  transitions, including the pause cap and reset boundary. The existing failure workload and all 131 shared
  jobs passed again. The native caller owns the queue lock.
- [x] Move GPU availability, pause deadlines, diagnostics and accounting from `efa8924` into Rust.
  Rust publishes the deadline atomically and rechecks it under the native mutex. Compare 121 delimiter pairs,
  40 failures and 128 counter updates. Native diagnostics produced identical logs with 24 callers and four
  environment settings. Offline recovery, 2,571 shader comparisons and 131 shared jobs passed.
- [x] Move job ordering, selective flushes and parked buffer lookup from `92bde56` to Rust. Compare 28,672
  submission sequences and 1,024 dependency cases. The 72-job parking run matched all 72 waits and 42 syncs
  after overwriting the open job's inline slots. Async, shared and diagnostic traces matched. The offline
  renderer, 2,571 shader comparisons and 131 shared jobs passed. Both Darwin objects reference Rust.
- [x] Move draw admission, upload reuse, cache publication and blur preparation from `e9054f9` to Rust.
  Native code retains raw row copies, GPU allocation and submission. Compare the binding and producer wait
  decisions against the C reference. The 83-job async, 72-job parking, five-job sharing and RGBA16F blur
  traces matched, including injected failures. All 2,571 shader comparisons and 131 shared jobs passed.
  Both Darwin objects import the Rust entry points. Verify live blur and texture reuse on the Pi.
- [x] Port draw encoding order and surface clears from `89549d6`. Compare 64 clear sequences and exercise
  eight scripted draw cases. Native traces for async, parking, blur, sharing, display, diagnostics and clears
  matched. An injected failure starting a hardware clear retained the original draw path and reacquired
  the lock. That trace matched three submissions, three waits, two syncs, five draws and three hardware clears.
  The offline renderer, failure recovery and 131 shared jobs passed. Both Darwin objects call Rust.
- [x] Port shader program lookup, active texture formats, blend validation and YCC filter decisions from
  `203d427` after the submission changes. Match 497,664 filter decisions, 195,000 stage and blend cases
  and 3,072 program pairs. The stage fixture includes both invalid blend boundaries. All 2,571 NIR checks,
  seven traces, failure recovery, offline rendering and 131 shared jobs passed. Both Darwin objects use Rust.
- [x] Move startup, closed-batch scheduling, failure recovery and receipt accounting from `203d427` into
  Rust. The direct comparison matched 2,336 startup and 16,384 batch sequences, including 72 allocation
  failure positions, 1,240 asynchronous submissions and 1,984 synchronous submissions. Both Darwin objects
  import the new operations. Offline rendering, failure recovery, seven traces and 131 shared jobs passed.
- [x] Port upload pool allocation and reuse, plane comparisons and copies, sync and receipt publication
  from `d285b7e`. Direct checks matched 4,096 allocation sequences, 7,616 plane operations and 256 history
  updates including failed allocation, retry and failed synchronization. Both Darwin objects call Rust.
  Offline rendering, failure recovery, seven native traces and 131 shared jobs passed on Linux ARM64.
- [x] Move wait order and completion handling from `dd1370e` to Rust. The 12,288 scripted sequences matched
  143,104 waits, 32,832 cache syncs, 31,904 skips and 18,560 injected failures. Both Darwin adapters call
  Rust. The offline renderer, failure recovery, seven native traces and 131 shared jobs passed. Verify live
  cache synchronization and completion timing on the Pi.
- [x] Port pooled job creation and shared-pass retries from `212bf17`. Compare 12,288 sequences covering
  slot reuse, held clear replay, secondary targets, failed starts and receipt limits. The seven native
  traces matched. Offline rendering, failure recovery and 131 simulated shared jobs passed on Linux ARM64.
  Both Darwin objects call Rust. The adapter rejects a null receipt before attachment. The production caller
  always supplies the pass receipt as required by `mfws.h`. Verify display submission and slot reuse on the Pi.
- [x] Move batch submission order from `20fd91c` into Rust. Check 32 closing states and 16 callback traces,
  including overflow, failed dependency waits and failed submissions. Both Darwin objects use Rust dispatch.
  The host failure workload and all 131 shared jobs passed.
- [x] Port draw parameter packing and the post-transfer blur crop from `ff22589`. Compare 98,304
  parameter blocks and partially initialized inputs, preserving the unwritten tails of color programs.
  Both Darwin objects reference the Rust writers. All 131 simulated shared jobs passed.
- [x] Move held clears, target switching and flush decisions from `6396074` to Rust. Check 128 switch
  combinations, all 24 pending slots, signed zero, NaN and different views of one allocation. The native
  adapter retains surfaces and executes operations under the lock. All 131 simulated jobs passed.
- [x] Port the target and source buffer wrappers, upload placement and cache reader decisions from
  `37aced6`. Check the newest matching upload, failed refresh, mixed generations and large-buffer rotation.
  Both 135-draw offline runs and 131 shared jobs passed. C compares the original client bytes under the lock.
- [x] Move draw planning and recording from `4a3868b` into Rust. Compare 26,112 draw, record and hash cases
  and 11,520 queue and drain choices. Native code mixes mapped bytes without assuming that padding is
  initialized. Both Darwin objects use Rust. The offline renderer, failure recovery and 131 shared jobs passed.
- [x] Port display pairing, conversion and stream selection from `479c35e`. Check 25,344 presentation states,
  7,200 stream choices and 2,080 lookups. The new RGBA16F scanout fixture passed cold and warm. A separate
  nine-job comparison matched 254,429 command and upload bytes with `2aef36e` and `479c35e`. The stock test
  decoder inspects at most 1,024 packets. Two 2,670-packet stress cases required a larger diagnostic buffer
  in the local test harness. Hardware pixels remain unverified.
- [x] Move standalone copies, in-job presentation and detachment from `1cba48f` into Rust. The adapter
  retains mapped writes and job encoding under the lock. All 288 scanout sequences matched, including
  damage timing, failed copies, conversions and job creation. The asynchronous trace matched seven jobs,
  seven waits, five syncs, 21 draws and 40 triangles. Both Darwin objects import Rust. The cold and warm
  renderer and all 131 shared jobs passed. Verify BGRA and RGBA16F display output on the Pi.
- [x] Move submission publication and completion tracking from `4b26902` into Rust. Compare 2,400 slot
  publications including parked slots and duplicate waits. A simulated asynchronous backend matched the
  original event log for 83 jobs, 83 waits, 42 cache syncs and two injected failures. All 131 shared jobs
  and the offline scanout and recovery tests passed. Verify native IOKit synchronization on hardware.
- [x] Move recording ownership and publication to Rust after the receipt correction at `b34a30f`.
  Check 338 ownership outcomes, lost batches, uploads and repeated pictures. A separate shared-pass
  harness filled a 12-part batch and opened another. All 131 integrated jobs and recovery tests passed.
  Pending receipts use release stores and the owner retains each receipt until publication.
- [x] Run the offline compositor and failure recovery tests against patched Mesa on Linux ARM64.
- [ ] Verify WindowServer rendering and hardware pixel comparisons on the Pi.

### GPU diagnostic verification evidence

The [diagnostic](../crates/tools-gpu-test/README.md) links the Rust port of the workloads at `ca71b5d` through the same
Bazel static library as the CLI and watchdog. The host tool uses `std` for file and console I/O. The native launcher
links Mesa and IOKit. [Device adapters](../crates/tools-gpu-test/native/gpu_test_abi.c) keep native records at stable
addresses and contain the signal probe so that `siglongjmp` never crosses Rust. The
[NIR bridge](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/crates/tools-gpu-test/native/gpu_nir_abi.c) exposes Mesa's inline builders and private shader fields.
The [graphics suite](../tests/graphics.sh) retains the corrected C tool at `20bc2cf` for offline comparisons.

- [x] Compare the full offline log and 11 CLIF files byte for byte on Linux ARM64 with patched Mesa, a fixed
      image UUID, scripted IOKit and the optimized Bazel archive. Instrument the native code with ASan and UBSan.
- [x] Match the C exit status and output for four invalid options, a missing non-UTF-8 path, a short header
      and a truncated payload. A synthetic MFAP containing serialized quad shaders matched all 12 CLIF files.
- [x] Exercise readback errors using untouched offline buffers in temporary builds. Both returned 1 with the
      same failures for all 13 workloads after excluding elapsed time.
- [x] Run the [Mac build](#apple-silicon-host-verification) with the real SkyLight pipeline from `test_air2nir`.
- [ ] Verify the signal probe, device counters, watchdog timeouts, pixel tolerances and both compute results on the Pi.

### CPU and hook verification evidence

Compared with `735551f` on Linux ARM64. The kernel builder and Rosetta installer select Bazel archives for
`aarch64-unknown-none-softfloat`. The [build helper](../tools/freestanding.py) checks for panic code, FP and
SIMD instructions and use of x18 where reserved. Assembly still owns register frames and entry points.
Rust 1.100.0 warns that the `+reserve-x18` flag will be retired. Recheck the register reservation when
updating the toolchain. The optimized freestanding build and lint checks passed. All 86 host tests passed in
each of the default, release and native sanitizer configurations. The host converter cross-linked for ARM64
and Intel macOS. The platform and Rosetta workloads cross-linked for ARM64 macOS.
Both ran on [Apple silicon](#apple-silicon-host-verification).

- The [host converter](../crates/tools-cpu-translate/src/main.rs) matched 9,306,112 instruction words, short
  final blocks, I/O failures and inherited SIGPIPE behavior. The [C adapter](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/tools-cpu-translate/native/host_abi.c)
  supplied stdio and A76 instruction rules at that revision. The translated 26B131 kernel matched the expected
  digest on [Apple silicon](#apple-silicon-host-verification).
  [Rust now owns instruction selection](#continuous-retirement-and-direct-rust-calls).
- The [EL1 shim](../crates/kernel-el1/src/shim.rs) and [controller](../crates/kernel-el1/src/controller.rs)
  link with the shared header algorithms through [el1_bindings.c](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/kernel-el1/native/el1_bindings.c).
  QEMU 10.1 passed the entry and frame workload and the C and Rust fast paths. The linked support section used
  12,736 bytes plus a 380-byte coherency block in 16 KiB. The dispatch table matched byte for byte at seven
  synthetic sites. The linker rejected an undersized reservation. Verify XNU exceptions and live interrupts.
- The [EL2 services](../crates/kernel-el2/src/resident.rs) passed the host power and diagnostic workload
  across 256 CPU IDs and 99,999 sampling decisions. The BCM2712 image used 8,721 packed bytes and 9,024 resident
  bytes of 64 KiB, with entry at `0x40080000` and vectors at `0x40080800`. For diagnostic builds,
  `PECTIN_EL2_SRC_DIR` supplies `cpu.S` and `resident.ld`. The builder always uses the checkout's Rust archive.
  The QEMU entry test uses mock callbacks. Verify startup, secondary CPUs, power calls and interrupt routing
  on the reference Pi.
- The [Rosetta hook](../crates/rosetta-hook/src/lib.rs) passed the C and Rust workloads for 396,576 marks
  across 118 instruction forms. The freestanding comparison matched 70,659,200 emitted words. The linked
  hook used 2,460 bytes at synthetic addresses. The [Mac run](#apple-silicon-host-verification) verified
  space and signatures in both 26B131 translators. Check Intel application execution before signing off the hook.

### Upstream changes after the baseline

The December 28, 2026 checks below ran on Linux ARM64. Target checks remain open for 26B131 on the Pi 5.

- `bc4962e` adds the display tone operation to the [Rust color builder](../crates/graphics-compositor/src/color.rs).
  The [C shader reference](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tests/graphics/color_reference.inc) and [pipeline reference](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/tests/graphics/pipeline_reference.inc)
  retain the selector and expression. The 25 release compositor checks and 2,723 NIR comparisons passed, including
  all six opcode positions and composed SDR and HDR programs. The offline renderer passed cold and warm with 25
  batched draws each. Check pixels on both displays with a matching Metal bundle and kernel.
- `03ea77b` splits out `float_path.c`. The existing Rust `platform_float` entry already calls the shared
  `float_registers` helper with the current thread's translation flag. The [shim](../crates/kernel-el1/src/shim.rs)
  dispatches runs of complex instructions through `complex_float.h` and its assembly, stopping at a 4 KiB boundary
  or after one instruction when single-stepping. The [alignment handler](../crates/kernel-el1/src/unaligned.rs)
  decodes and retries in Rust. The [boundary](../crates/kernel-el1/src/user_access.rs) calls XNU and the original
  assembly for recoverable user accesses. Read-only 16-byte loads retain the two-read limitation of the reference.
  [QEMU](../tests/cpu/run.py) passed the C and Rust fast paths and four-core emulation workload, including
  page changes during access. See [P055](issues/fixed/055-emulation-buffer.md) for the fixture correction.
  The host compared 4,288,000 complex and widening results. Check live fault recovery and Accelerate on the Pi.
- The first link with the shared header helpers at `-O2` exceeded 16 KiB by 512 bytes before coherency code.
  At `-Os`, the Rust-linked support section used 15,488 bytes and the coherency code used 380, leaving 516.
  The 40-byte dispatch area is separate. Nine synthetic routes resolved. The [release build](#apple-silicon-host-verification)
  also fit after the bounds checks below. Measure the fast path on hardware.
- `cfa329b` checks XNU's physical RAM bounds before instruction fetches and scalar accesses in the
  [C shim](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/el1_shim.c) and [Rust resolver](../crates/kernel-el1/src/memory.rs).
  Both passed the [device memory workload](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/tests/cpu/device_memory.c) in QEMU, including a split store
  that must leave the last byte of RAM intact. With the checks, EL1 support used 15,552 bytes plus the
  380-byte coherency block, leaving 452 bytes. Verify exception delivery for device mappings on the Pi.

### Verification checklist for each port

- [ ] Run the existing workload on the reference and the port. Check the ABI and compare observable outputs.
- [ ] Connect the production build and installer. Check which implementation the resulting artifact actually uses.
- [ ] Have a fresh reviewer inspect the diff, including safety contracts, target flags, failure paths and test coverage.
- [ ] Link relevant issues from the migration record. Update their status and evidence as findings are reproduced,
      fixed or verified. Track host and Pi results separately. Link replacement code and regression checks when
      retiring dependencies on a comparison or FFI adapter.
- [ ] Update the [Phase 22 map](rust-retirement.md). Check production, comparison and packaging consumers, including
      direct includes and generated inputs. Remove obsolete dependencies and verify the result.
- [ ] Resolve findings, rerun affected checks, record the evidence and commit the reviewed unit separately.
- [ ] Record [final retirement](rust-retirement.md#verification-and-sign-off) for reviewed host-only operations
      with Pi **N/A**. For hardware-dependent operations, list the workload for [final verification](#final-pi-verification)
      and continue porting.

### How to port one component

1. **Establish the reference.** Trace callers, build scripts, tests, generated inputs and licensing. Record the
   starting revision and existing failures. Identify exported symbols, layouts, ownership and observable error cases.
2. **Translate the smallest coherent unit.** Preserve integer widths, signedness, rounding, byte order, state changes,
   synchronization and failure behavior. Use `core` and `#![no_std]` for freestanding code. Start pacing with zero
   third-party Rust dependencies. Use `std` only where the host environment supports it. Add no executor by default.
3. **Keep the boundary narrow.** Preserve C calling conventions and exported symbols. Use `#[repr(C)]` for shared
   structures and verify size, alignment and offsets. Document unsafe operations and their preconditions. Prevent
   unwinding through native callers. Verify register restrictions, section layout and code size for injected objects.
4. **Run the same workload twice.** Build the original and Rust versions separately. Compare exact bytes for
   deterministic outputs and use the existing tolerances elsewhere. Confirm the Rust-linked test actually uses the
   replacement. Keep crate-local checks beside the Rust code and cross-language or hardware suites under `tests/`.
5. **Wire the production artifact.** Have the existing native build consume the Bazel-produced object or library for
   the correct architecture. Keep signing and packaging in their current sequence. Update manual and installer builds
   together. Recheck notices and signatures, then run the applicable runtime verification.
6. **Deprecate as consumers move.** Follow [Phase 22](#phase-22--continuous-deprecation) throughout the port. Retire
   obsolete production dependencies and selection flags. Recheck the artifacts and remove superseded C and C++
   once all workloads have a Rust owner.
7. **Schedule target verification.** Defer every Pi workload until all ports and host checks are complete.
   During the final pass, record the macOS build, boot drive and relevant peripherals on the 8 GB Pi 5.
   Check other boards when available. Record final retirement separately.

The pilot ports `media/hevc/src/pace.c` at `9811a22` to [pace.rs](../crates/hevc-bitstream/src/pace.rs).
The local macro in [ffi.rs](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/hevc-decoder/src/ffi.rs) forwards the three [pace.h](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/media/hevc/src/pace.h)
symbols without changing the state layout. The Bazel suite links [the original workload](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/hevc/pace.c)
once per implementation. For [the comparison test](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/hevc/pace_parity.c), Bazel redirects calls in the
unchanged workload to test-only adapters. Each adapter copies the incoming state for the C reference and calls Rust
on the original. It compares every decision and state field, ignoring padding. This works because pacing state owns
no pointers or external resources. Reuse the workload on future ports and choose comparisons that respect ownership.

The original workload covers 8,422 pictures. Another 4,096 exercise reset boundaries, repeated timestamps and extreme
layer and cost values. Run `//crates/hevc-decoder:tests` with `--config=release` for optimized coverage and separately
with `--config=sanitize` for ASan and UBSan on the C reference, adapter and workload. Rust code is uninstrumented.
The [Metal build](../graphics/metal/build.py) links the optimized Rust archive into the ARM64 slice before deriving
ARM64e. The Intel slice has no HEVC provider. Keep `pace.c` available for host comparisons. Verify the signed bundle
and playback on the reference board. Rebuild any cached installer runtime with the updated notices.

Some tests include implementation files directly. For example, [contexts.c](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/hevc/contexts.c) includes
`emit.c`, and [test_queue.c](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/graphics/test_queue.c) includes `mfv3d_iokit.c`. Preserve the assertions when
changing that boundary. At the baseline the two HEVC check sources are byte-identical. Verify their consumers and
build contexts before sharing one implementation. Preserve the Mesa provenance of `mfv3d_job.c` through translation.

### Defects discovered during migration

The [offline issue tracker](issues/README.md) holds the individual evidence records, including the original C
revisions, fixes, verification limits and follow-up checks. Use the [open index](issues/open/README.md) for
regressions and inherited risks. The [fixed index](issues/fixed/README.md) separates port changes from corrections
first made in native code.

The review from `0fb2d79` through `e9e3ab8` found issues in the [RTC](#phase-11-real-time-clock) and lab tools.
On the Mac, the corrected log reader skipped [incomplete records](issues/fixed/062-pctl-incomplete-records.md)
and the UART reader detected [port reuse](issues/fixed/063-pctl-uart-path.md) on pseudo-terminals.
In QEMU, recovery requested a new lease after a [brief carrier loss](issues/fixed/064-recovery-carrier.md).
The [hardware checks](issues/README.md#hardware-checks) remain open.

The [memory and performance comparison](issues/README.md#memory-and-performance) tracks measured changes and
unverified effects separately. Record board results under [hardware checks](issues/README.md#hardware-checks)
and keep the source map’s target gates open until the corresponding workload passes.

Treat a mismatch as a porting error until the evidence establishes otherwise. If C behavior is undefined or the
expected result is unclear, pause that component and consult the documented interface or a focused reproduction.
Record the source revision, function, trigger, expected and observed results, impact, and verification in the migration
record or a linked issue. Keep any necessary correction in a separate reviewable change. Defer unrelated fixes and
performance ideas. Do not weaken integrity checks or silently adopt new expected values to make a port pass.

## Phases 10 to 22

At `6dac8af`, the six legacy directories contained 64 C++ sources and 224 `.hpp` headers. Count header-defined
algorithms when mapping the work. The largest remaining Objective-C unit is [Metal device integration](../graphics/metal/device.m).
The installer and build also use Python, Swift and shell. Follow the [target tree](#repository-layout) throughout.

The order of phases 10–21 is provisional. Check actual dependencies before starting each phase. Run Phase 22
alongside every port. Defer all Pi checks to [final verification](#final-pi-verification). Apply the
[same verification checklist](#verification-checklist-for-each-port) to each replacement. Define the file map
before coding and create a package only when its first implementation lands.

| Phase | Scope | Intended owners under `crates/` |
| --- | --- | --- |
| 10 | Colocate the nine remaining C adapters | Existing graphics, VideoToolbox and EL1 crates |
| 11 | Fan control first, then sensors, clock and power management | `driver-sensors`, `driver-rtc`, `driver-power` |
| 12 | Board discovery, RP1 and firmware mailbox | `platform-bcm2712`, `platform-firmware`, `platform-pcie`, `platform-rp1`, `platform-mailbox`, `platform-mailbox-channel` |
| 13 | GPIO, UART, I²C and SPI | `driver-gpio`, `driver-serial`, `driver-serial-stream`, `driver-i2c`, `driver-spi` |
| 14 | [NVRAM, kernel runtime and shared driver interfaces](#phase-14-nvram-and-kernel-runtime) | `driver-nvram`, `kernel-io-pages`, `kernel-iokit`, `kernel-keystore`, `kernel-runtime` |
| 15 | [USB, Ethernet and Bluetooth](#phase-15-usb-ethernet-and-bluetooth) | `driver-usb`, `driver-ethernet`, `driver-bluetooth`, `driver-serial-stream` |
| 16 | [Camera, audio and hardware video decoding](#driver-and-metal-source-map) | `driver-camera`, `driver-audio`, `driver-hevc` |
| 17 | [Storage, boot device selection, NVMe and SDHCI](#driver-and-metal-source-map) | `driver-block`, `driver-storage`, `driver-nvme`, `driver-sdhci` |
| 18 | [Display and GPU drivers](#driver-and-metal-source-map) | `driver-display`, `driver-gpu` |
| 19 | [Wi-Fi and SDIO](#driver-and-metal-source-map) | `driver-wifi` and shared platform code |
| 20 | [Metal implementation and Objective-C integration](#driver-and-metal-source-map) | `graphics-metal` and existing graphics crates |
| 21 | Device trees, image preparation, packaging, installer and lab tools | `tools-device-tree`, `tools-image-builder`, `tools-kernel-pack`, `tools-installer`, `tools-lab` |
| 22 | [Continuous deprecation](rust-retirement.md) of superseded dependencies, flags and fallbacks | Each component owner |

Keep IOKit object lifetimes and C++ virtual dispatch, Objective-C selectors, Swift UI, assembly entry points and
Metal shaders in their native form where required. Move portable logic behind narrow interfaces. Keep the public
`./pectin-prepare` command and the existing installation workflow.

### Phase 10 native adapters

The [tool crates](tools.md) took ownership of their native files and recovery resources in `6dac8af`.
The nine files below are additional adapters outside the 38-path C map. Each moved unchanged to `native/` in
the crate that calls it. Shared headers and comparison sources remain with their existing consumers.

| Previous directory | Owning directory | Files moved |
| --- | --- | --- |
| `graphics/v3d/` | [graphics-v3d/native](../crates/graphics-v3d/native/) | `mfv3d_device_abi.c` (removed `5b434c1a`), `mfv3d_iokit_abi.c` (removed `a0ffaad7`), `mfv3d_job_abi.c` (removed `25bb6a18`), `mfv3d_shader_abi.c` |
| `graphics/compiler/` | [graphics-air/native](../crates/graphics-air/native/) | `air_math_abi.c`, `air_nir_abi.c` (removed `47f6b16a`) |
| `graphics/compositor/` | [graphics-compositor/native](../crates/graphics-compositor/native/) | `stream_abi.c` (removed `7e46ede7`) |
| `media/hevc/src/` | [hevc-videotoolbox/native](../crates/hevc-videotoolbox/native/) | `provider_spi.c` |
| `kernel/translation/` | [kernel-el1/native](https://github.com/nikhil-pandey/pectin/tree/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/kernel-el1/native) | `el1_bindings.c` |

At `dcb8082b` [the EL1 linker](../kernel/translation/el1.py) stopped consuming `el1_bindings.c`.
At `3ed2fff8` the [CPU harness](../tests/cpu/run.py) stopped compiling its static checks. The EL1 Rust
modules and independent probes now own the relevant assertions.

On December 27, 2026, all nine files matched their originals at `6dac8af` byte for byte. All 88 Bazel tests
under `//crates/...` passed on Apple silicon in default, optimized and native sanitizer builds. The
[offline graphics suite](../tests/graphics.sh), [Metal host checks](../tests/metal.sh), notices and
[four QEMU CPU workloads](../tests/cpu/run.py) also passed.

The rebuilt 26B131 runtime passed [runtime verification](../tests/runtime.py) for arm64 and arm64e. All 26
file-backed sections in each Metal slice matched the prior local build. Seven source paths changed in each
symbol string table and the code signatures changed. Rebuild the kernel and bundle together. This run excluded
the optional Intel slice and physical Pi checks.

### Phase 11 fan control pilot

The [RP1 worker](../crates/driver-sensors/src/fan_driver.rs) calls the [Rust policy](../crates/driver-sensors/src/fan.rs)
directly. The original
[fan_control.hpp](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/drivers/sensors/fan_control.hpp) at `0fb2d79` was the test reference.
The [sensor crate](../crates/driver-sensors/README.md) discovers the connector, plans the mappings,
shares [clock hysteresis](../crates/platform-firmware/src/lib.rs) with the mailbox and computes registry
values. Rust owns register access, lock scope, the worker thread and IOKit property setters.

| C++ unit in `fan_control.hpp` | Rust owner | Reviewed | Host | Production | Pi | Retired |
| --- | --- | --- | --- | --- | --- | --- |
| `pwm_ticks`, `Trips` | `driver-sensors/src/fan.rs` | ✓ | ✓ | ✓ | — | — |
| `Range`, `Controller` and associated state | `driver-sensors/src/fan.rs` | ✓ | ✓ | ✓ | — | — |
| `TempFilter`, `SlewLimiter` | `driver-sensors/src/fan.rs` | ✓ | ✓ | ✓ | — | — |

**Ownership and ABI.** The [Rust entry points](../crates/driver-sensors/src/ffi.rs) borrow initialized records
for one call. Both languages check the shared layouts at compile time. Rust compares an opaque client identity
and never dereferences it. Startup snapshots the active flag before the polling thread can borrow the controller.
When lock allocation fails, manual control cannot start, so closing a client skips the mutable borrow. These two
changes preserve the original decisions while ensuring exclusive access during Rust calls.

**Apple silicon, December 27, 2026.** All 92 Bazel tests passed in each of the default, release and native
sanitizer profiles. [Both host targets](../tests/drivers/BUILD.bazel) run the existing
[controller assertions](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/drivers/fan_test.cpp) with the stock Pi 5 curve. The
[local fan suite](../tests/drivers/run_fan_tests.sh) ran both implementations on five firmware trees and the
custom, missing tachometer, invalid, external and unknown fixtures. A temporary comparison matched 32 fields
at each of 100,000 steps, including invalid readings, ownership changes, filtering and PWM rounding.

The [driver build](../kernel/interfaces/build.py) checked the freestanding ARM64 objects for unsupported
instructions, unresolved dependencies and panic paths. Eight Rust fan entry points survived the final link.
Only the host workload used the standalone trip update entry.
[Direct Rust checks](#host-comparisons-and-retired-dependencies) have since replaced it. The 26B131 runtime passed
[verification](../tests/runtime.py) with the arm64 and arm64e Metal slices. The Intel slice was absent.

**Final Pi check.** On the 8 GB Pi 5 with a working fan, follow the [cooling guide](cooling.md).
Record the selected firmware curve, temperature, requested duty and actual RPM through warm-up and cooldown.
Check manual ownership and return to automatic mode once two stable speeds have been observed.

### Phase 11 real-time clock

The baseline at `56574c6` passed the [RTC workload](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/drivers/rtc_host_test.cpp) with ASan and UBSan.
At `2012a447` [IORTC registration](../crates/driver-rtc/src/controller.rs), locking, [sysctls](../crates/driver-rtc/src/calendar.rs)
and IORegistry publication moved to Rust. [The platform](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) supplies the channel.

| C++ unit | Rust owner in `crates/driver-rtc/src/` | Reviewed | Host | Production | Pi | Retired |
| --- | --- | --- | --- | --- | --- | --- |
| [RTC mailbox frames](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/drivers/rtc/rtc_bcm2712.hpp) | [`mailbox.rs`](../crates/driver-rtc/src/mailbox.rs) | ✓ | ✓ | ✓ | — | — |
| Battery telemetry and formatting | [`battery.rs`](../crates/driver-rtc/src/battery.rs) | ✓ | ✓ | ✓ | — | — |
| Epoch checks and write limiter | [`clock.rs`](../crates/driver-rtc/src/clock.rs) | ✓ | ✓ | ✓ | — | — |
| [PMIC clock and calendar offset](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/drivers/rtc/pmic_clock.hpp) | [`clock.rs`](../crates/driver-rtc/src/clock.rs) | ✓ | ✓ | ✓ | — | — |

The controller exchanges frames directly and records failures after releasing the mailbox lock.
Rust selects the reads and writes for startup, battery charging and alarm preservation. It validates the time,
coalesces writes and updates the history only after a successful [mailbox exchange](#storage-networking-and-graphics-after-fb64a6e).
The driver requires a lock at registration and holds it from sysctl offset conversion through the clock update.

The [Rust interface](../crates/driver-rtc/src/ffi.rs) fills a zero-initialized snapshot owned by the caller.
Returning the 36-byte snapshot by value pulled in a compiler-provided `memcpy` that used the reserved register
`w18`. Filling the snapshot in place passed the unchanged driver checks for register use, dependencies and
panic paths. All 15 production RTC entry points survived that link. The later frame exchange uses 12.

**Host verification.** On Apple silicon, the [RTC suite](../tests/drivers/run_rtc_tests.sh) passed with the
C++ and Rust implementations, including the simulated firmware, failure retries, Y2038, calendar recovery and
bounded battery output. The Mac calendar example runs as a runtime assertion across the Rust ABI and a compile-time
assertion in C++. At the time of the port, all 96 Bazel checks passed in each of the default, release
and native sanitizer profiles. The 26B131 runtime passed [verification](../tests/runtime.py) with the arm64 and
arm64e Metal slices. The optional Intel package was absent. A second kernel build produced byte-identical driver ELFs and
kernelcaches. The only differences in the packed images were the 256 bytes of `/chosen/random-seed`.

**Follow-up review.** Both implementations now reject the [two overflowing sums](issues/fixed/060-rtc-offset-limits.md)
found in the C++ reference. [P061](issues/fixed/061-rtc-write-lock.md) records the lock failure and concurrent
clock checks with simulated kernel calls. With the native corrections through `49b6ed7`, the
[startup](../tests/drivers/run_startup_tests.sh) and [fan](../tests/drivers/run_fan_tests.sh) suites passed.
The 26B131 runtime passed verification with arm64 and arm64e Metal slices and no Intel slice.

**Final Pi check.** On the 8 GB Pi 5, compare calendar and monotonic time across a warm restart and power
loss with and without a backup cell. Check the reported voltage, network time correction and preservation of an
enabled firmware alarm. Follow the [battery and alarm guidance](runtime.md#device-trees).

### Phase 11 power management

At `7009394` both [CPU frequency and telemetry](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/drivers/cpu_dvfs_host_test.cpp) and
[power button](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/drivers/pwrbtn_host_test.cpp) workloads passed against the C++ headers with ASan and UBSan.
Keep mailbox calls, kernel reporting, GPIO access, event dispatch and scheduling native.

| C++ unit | Rust owner in `crates/driver-power/src/` | Reviewed | Host | Production | Pi | Retired |
| --- | --- | --- | --- | --- | --- | --- |
| [Frequency governor](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/drivers/power/cpu_dvfs_governor.hpp) and [operating points](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/drivers/power/cpu_report.hpp) | [`dvfs.rs`](../crates/driver-power/src/dvfs.rs) | ✓ | ✓ | ✓ | — | — |
| [PMIC rail readings](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/drivers/power/pmic.hpp) | [`pmic.rs`](../crates/driver-power/src/pmic.rs) | ✓ | ✓ | ✓ | — | — |
| [Power button](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/drivers/power/pwrbtn_bcm2712.hpp) | [`button.rs`](../crates/driver-power/src/button.rs) | ✓ | ✓ | ✓ | — | — |

The [mailbox driver](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) calls the
[frequency policy](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/crates/driver-power/native/dvfs_policy.hpp) with the busiest core's load and the current
ceiling. Rust retains the 100 MHz steps, exact firmware maximum, faster choice on ties and one-step hysteresis.
C++ applies the result and records the rate the firmware actually acknowledged. The
[CPU reporter](../crates/driver-power/src/cpu_report.rs) publishes the same frequency and unavailable-voltage pairs.

The [PMIC adapter](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/crates/driver-power/native/pmic_policy.hpp) lends the firmware response and rail label for
one call. Rust parses decimal micro-units and computes power for paired readings. The
[button adapter](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/crates/driver-power/native/button_policy.hpp) keeps the reported key level in a separate
atomic flag. The work loop lends Rust only its private sample history while macOS can query the last reported
level. The [HID service](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/power/pwrbtn_bcm2712.cpp) still owns interrupts, timers and dispatch.

**Host verification.** On Apple silicon, both implementations passed the
[governor suite](../tests/drivers/run_cpu_dvfs_tests.sh), including two million randomized transitions,
the operating-point byte comparison, malformed rail data and truncated output. All 12
[button cases](../tests/drivers/run_pwrbtn_tests.sh) passed, including bounce and a button held at boot.
All 102 Bazel checks passed in each of the default, release and native sanitizer profiles. The freestanding
ARM64 checks passed and all 25 production power entry points survived the link. The 26B131 runtime passed
[verification](../tests/runtime.py) with arm64 and arm64e Metal slices. The optional Intel package was absent. A second kernel build produced byte-identical driver ELFs and
kernelcaches. The only differences in the packed images were the 256 bytes of `/chosen/random-seed`.

**Final Pi check.** On the 8 GB Pi 5, compare reported clock levels and time in each state during idle,
sustained load and cooldown. Check [power readings](cooling.md#power-readings) against the firmware response.
Verify a short press produces one down and one up event with the correct hold duration.
Verify the [ACT indicator](../crates/driver-power/src/led_ffi.rs) and the remaining sensor integration.

### Phase 12 board identity

The C++ reference comes from [sysinfo_pi5.cpp](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/platform/bcm2712/sysinfo_pi5.cpp) at `6f2409d`.
Extracting it into [board_identity.hpp](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/platform/bcm2712/board_identity.hpp) in `866097d` left all 901
AArch64 instruction words in `sysinfo_pi5.o` unchanged. The [product name workload](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/drivers/product_name_test.cpp)
can now run without kernel headers.

| C++ unit | Rust owner in `crates/platform-bcm2712/src/` | Reviewed | Host | Production | Pi | Retired |
| --- | --- | --- | --- | --- | --- | --- |
| `format_product_name`, `decode_soc_name` and `format_housing_color` | [`identity.rs`](../crates/platform-bcm2712/src/identity.rs) | ✓ | ✓ | ✓ | — | — |
| `decode_chip_revision` | [`identity.rs`](../crates/platform-bcm2712/src/identity.rs) | ✓ | ✓ | ✓ | — | — |

The [native adapter](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/crates/platform-bcm2712/native/board_identity.hpp) passes the firmware board revision
and chip product ID by value. The [Rust entry points](../crates/platform-bcm2712/src/ffi.rs) borrow output
storage for one call. The SoC lookup returns a static name or null. The Pi 500 and 500+ share board type `0x19`.
The factory memory field distinguishes the 500+ for both the product name and the `housing-color` value that
selects the picture in [About This Mac](../platform/PectinTypes.bundle/). Firmware queries, register access
and IORegistry publication remain in C++.

**Host verification.** On Apple silicon, all 106 Bazel tests passed without cached test results in each of the
default, release and native sanitizer profiles. All eight cross-compilation lint targets passed. The
[platform](../tests/drivers/run_platform_tests.sh) and [startup](../tests/drivers/run_startup_tests.sh)
suites passed, including the product name workload against both implementations.

Temporary comparisons linked the optimized Rust archive with both optimized and ASan/UBSan C++ callers.
Rust was uninstrumented. The implementations agreed on SoC names and all four `housing-color` words for
2,097,152 board revision codes and on chip revisions for 131,071 product IDs. All 7,471,104 product name
calls matched at capacities of 0 through 40 and 96 bytes, including 219,040 truncations and 5,832,704
rejections. Failed calls left the output untouched.

**Production build.** Inlining the product name prefixes introduced a compiler-provided `memcpy` that used
the reserved register `w18`. Keeping the bounded `append` loop out of line with `#[inline(never)]` passed the
unchanged [driver checks](../kernel/interfaces/build.py). The 26B131 driver linked all four calls from
`sysinfo_pi5.o`. Relative to `6f2409d`, `.text` grew by 96 bytes and `.rodata` by 24 bytes. The sizes of
`.data` and `.bss` were unchanged. The runtime passed [verification](../tests/runtime.py) with arm64 and
arm64e Metal slices. The optional Intel slice was absent.

**Final Pi check.** On the 8 GB Pi 5, compare the model, board revision and processor in About This Mac
and System Information with the firmware board revision code. Check `housing-color` on `/chosen` against the
board picture and `chip-revision` on `/arm-io` against the low byte of the logged BCM2712 product ID.

### Phase 13 expansion header

**C++ baseline.** At `5db2ca2`, the [header suite](../tests/drivers/run_header_tests.sh) passed with five
firmware device trees. The [boot device](../tests/drivers/run_bootdev_tests.sh),
[startup](../tests/drivers/run_startup_tests.sh), [camera](../tests/drivers/run_cam_tests.sh) and
[Bluetooth](../tests/drivers/run_bluetooth_tests.sh) suites also passed.

**Native source move.** Revision `8f48b99` moved UART queue storage and the `clear`, `push` and `pop` methods
from [line.hpp](https://github.com/nikhil-pandey/pectin/blob/d3a24cc5613bc547845a15ab4863f06f45ec79c8/drivers/serial/line.hpp) into [queue.hpp](https://github.com/nikhil-pandey/pectin/blob/d3a24cc5613bc547845a15ab4863f06f45ec79c8/drivers/serial/queue.hpp). Both implementations
share the queue and define `Queue::event()` and `Queue::flags()` in their own `line.hpp`. The native `event()`
wrapper checks for an empty queue before calling `receiveEvent`.

| C++ unit at `8f48b99` | Rust owner under `crates/` | Reviewed | Host | Production | Pi | Retired |
| --- | --- | --- | --- | --- | --- | --- |
| [GPIO and bus request checks](https://github.com/nikhil-pandey/pectin/blob/d3a24cc5613bc547845a15ab4863f06f45ec79c8/drivers/gpio/requests.hpp) · `accepts`, `permits`, `valid` | [`driver-gpio/src/requests.rs`](../crates/driver-gpio/src/requests.rs) | ✓ | ✓ | ✓ | — | — |
| [UART line settings, receive events and queue flags](https://github.com/nikhil-pandey/pectin/blob/d3a24cc5613bc547845a15ab4863f06f45ec79c8/drivers/serial/line.hpp) · `Line`, `receiveEvent`, `Queue::flags` | [`driver-serial/src/line.rs`](../crates/driver-serial/src/line.rs) | ✓ | ✓ | ✓ | — | — |
| [I²C transactions](https://github.com/nikhil-pandey/pectin/blob/d3a24cc5613bc547845a15ab4863f06f45ec79c8/drivers/i2c/transaction.hpp) · `transfer` and `Result` | [`driver-i2c/src/transaction.rs`](../crates/driver-i2c/src/transaction.rs) | ✓ | ✓ | ✓ | — | — |
| [SPI transactions](https://github.com/nikhil-pandey/pectin/blob/d3a24cc5613bc547845a15ab4863f06f45ec79c8/drivers/spi/ssi.hpp) · `divisor` and `exchange` | [`driver-spi/src/ssi.rs`](../crates/driver-spi/src/ssi.rs) | ✓ | ✓ | ✓ | — | — |

**Driver interfaces.** The [RP1 driver](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/gpio/header.cpp) checks the IOKit argument sizes before
calling the [GPIO adapter](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/crates/driver-gpio/native/requests.hpp). Rust checks the controller and user
permissions, then borrows the 40-byte [request header](../drivers/gpio/RP1IO.h) to validate the fields.
C++ retains pin ownership. The [UART driver](https://github.com/nikhil-pandey/pectin/blob/9c0f78a468312015225a284bb85b750f0f8e721e/drivers/serial/pl011.cpp) lends both queues under its port
lock through the [line adapter](https://github.com/nikhil-pandey/pectin/blob/9c0f78a468312015225a284bb85b750f0f8e721e/crates/driver-serial/native/line.hpp). The [Rust pump](../crates/driver-serial/src/pump.rs)
services the FIFOs, handles XON/XOFF and receive throttling and selects the interrupt mask. The driver
keeps register access, wakeups and the inactive check. The [port](../crates/driver-serial/src/port.rs)
handles line programming, request status and progress until the next native wait.

The [I²C](https://github.com/nikhil-pandey/pectin/blob/e41c679f664c777546f410b1e15c24f3cb9585fd/crates/driver-i2c/native/transaction.hpp) and [SPI](https://github.com/nikhil-pandey/pectin/blob/e41c679f664c777546f410b1e15c24f3cb9585fd/crates/driver-spi/native/ssi.hpp)
adapters lend Rust separate request and reply buffers for one transaction under the bus lock. Rust sequences
the transfer. Synchronous C++ callbacks access registers, wait for interrupts and drive the SPI chip select.
The clock callback adds timeout offsets at the caller's clock width. Rust then adds the SPI transfer
duration in 64 bits. The [header transaction](../crates/driver-i2c/src/transaction.rs) and
[camera setup](../crates/driver-camera/src/i2c.rs) call the
[Rust timing calculation](../crates/driver-i2c-timing/src/lib.rs) directly. The
[DesignWare reference](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/drivers/i2c/designware.hpp) supplies expected values to the host comparison.

**Host verification.** On Apple silicon, both implementations passed the [header](https://github.com/nikhil-pandey/pectin/blob/d3a24cc5613bc547845a15ab4863f06f45ec79c8/tests/drivers/header_test.cpp)
and [RP1](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/tests/drivers/rp1_test.cpp) workloads through [Bazel](../tests/drivers/BUILD.bazel). The eight
checks for UART line settings and receive events run at compile time in C++ and at runtime across the Rust
interface. The header suite passed again with all five firmware trees. The boot device, startup, camera
and Bluetooth suites also passed on the updated build.

All 118 Bazel tests passed without cached test results in each of the default, release and native sanitizer
profiles. The sanitizer build instrumented the native code with ASan and UBSan. Rust was uninstrumented.
All 12 freestanding ARM64 build and lint targets and both [notice tests](../tests/test_notices.py) passed.

Temporary comparisons against `5db2ca2` used optimized Rust without sanitizer instrumentation. Both optimized
and ASan/UBSan C++ callers matched 16,647,936 GPIO and bus requests, 196,620 controller checks, 655,400
permission checks, 6,268,482 UART settings, 131,072 receive samples and 81,921 queue states.

With ASan/UBSan C++ callers, the bus comparison matched 2,045,977 SPI divisor pairs, 3,459 SPI exchanges
and 4,786 I²C transfers. All 4,781,824 register accesses, clock reads, chip select changes and waits matched
in order. The 4,699 calls to the I²C timing helper also matched. Cases included clock wraparound, aborts,
address NACKs and cleanup. The temporary comparison forced an SPI wait followed by successful completion.
The existing SPI workload still checks that its transfer completes without waiting.

**Production build.** Disassembly of the linked 26B131 driver confirmed calls from `header.o` and `pl011.o`
to all 11 Rust entry points. Relative to `5db2ca2`, `.text` grew by 1,280 bytes. The sizes of `.rodata`,
`.data` and `.bss` were unchanged. The rebuilt runtime passed [verification](../tests/runtime.py) with arm64
and arm64e Metal slices. The optional Intel slice was absent.

**Final Pi check.** Run the [header workload](../crates/tools-pi/src/header_io/probe.rs) on the 8 GB Pi 5 with the
[standard header configuration](header.md#controller-discovery). Start with nothing connected to the header.

1. Run without arguments to check controller isolation and open UART0 at 115200 baud, 8N1.
2. Run `--empty-header` as a desktop user to check GPIO17 pulls, edge timeout, output and exclusive access.
   Confirm that I²C1 reports no device at `0x44` and SPI0 transfers four bytes at 1 MHz on CE0.
3. Run `--logged-out` over SSH as a non-root user who is signed out of the desktop. Inventory should succeed
   and the pin claim should fail.
4. Power down before connecting UART0 TX to RX on [physical pins 8 and 10](header.md). With only that jumper
   attached, run `--loopback` and compare all 512 bytes.

### Phase 14 NVRAM and kernel runtime

Seven units from four C++ files at `74ba3e3` now run in Rust. Key handling, block I/O, synchronization, service
registration, add-on loading and callbacks remain in C++. The existing native headers own the ABI constants.
They need no separate `kernel-abi` package.

| C++ unit at `74ba3e3` | Rust owner under `crates/` | Reviewed | Host | Production | Pi | Retired |
| --- | --- | --- | --- | --- | --- | --- |
| [NVRAM bank bounds](../crates/driver-nvram/src/bank.rs) · `in_bank` | [`driver-nvram/src/bank.rs`](../crates/driver-nvram/src/bank.rs) | ✓ | ✓ | ✓ | — | — |
| [GPT partition selection](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/kernel/runtime/nvstore_ean.cpp) · `find_store_partition` | [`kernel-keystore/src/gpt.rs`](../crates/kernel-keystore/src/gpt.rs) | ✓ | ✓ | ✓ | — | — |
| [CRC32](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/kernel/runtime/nvstore_ean.cpp) · `crc32_update` and `crc32` | [`kernel-keystore/src/crc32.rs`](../crates/kernel-keystore/src/crc32.rs) | ✓ | ✓ | ✓ | — | — |
| [Journal metadata](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/kernel/runtime/nvstore_ean.cpp) · `build_meta` and `meta_valid` | [`kernel-keystore/src/journal.rs`](../crates/kernel-keystore/src/journal.rs) | ✓ | ✓ | ✓ | — | — |
| [I/O page range and displacement](../kernel/runtime/vma2_kpi.hpp) · `IoPages::covering` | [`kernel-io-pages/src/lib.rs`](../crates/kernel-io-pages/src/lib.rs) | ✓ | ✓ | ✓ | — | — |
| [One-shot discovery and actions after root lookup](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/kernel/runtime/root_search.cpp) · `begin_discovery`, `report_media` and `finish_search` | [`kernel-runtime/src/startup.rs`](../crates/kernel-runtime/src/startup.rs) | ✓ | ✓ | ✓ | — | — |
| [Scanout result conversion](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/kernel/runtime/root_search.cpp) · `addon_target` and `addon_flip` | [`kernel-runtime/src/startup.rs`](../crates/kernel-runtime/src/startup.rs) | ✓ | ✓ | ✓ | — | — |

**C++ baseline.** At `74ba3e3`, all eight host suites passed. The [keystore](../tests/drivers/run_nvstore_tests.sh)
suite ran 84 checks on temporary disk images, including interrupted writes, corrupt data and rejected partitions.
The [startup suite](../tests/drivers/run_startup_tests.sh) ran five scenarios with both empty and filled add-on
slots, for 10 runs. The [boot device suite](../tests/drivers/run_bootdev_tests.sh) passed 47 checks. The other
five covered [kernel interfaces](../tests/drivers/run_kpi_tests.sh), [VM identity](../tests/drivers/run_identity_tests.sh),
[keystore identity](../tests/drivers/run_keystore_identity_tests.sh), [Bluetooth](../tests/drivers/run_bluetooth_tests.sh)
and [block storage](../tests/drivers/run_block_tests.sh).

**NVRAM.** The 26B131 device tree's 16 KiB `/chosen/pectin-nvram-bank` matched `nvram-proxy-data`. The [Rust
controller](../crates/driver-nvram/src/controller.rs) preserves five compile-time range checks. These
examples cover a full bank, its final byte, zero length, an offset past the end and an excessive length.
The controller checks the offset, length and bank size through a direct Rust call.
Bazel checks formatting, lints and the five compile-time examples for this crate. The existing host suites
do not exercise controller registration.

A temporary host probe of `74ba3e3` confirmed [P065](issues/open/065-nvram-sync-status.md). Controller sync
reports success when a data or metadata write fails. The live bank holds the new bytes while the store retains
the previous image and becomes read-only. The port leaves sync unchanged. The effect on macOS and the required
return status still need verification on the Pi.

**Keystore.** The [native adapter](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/crates/kernel-keystore/native/nvstore.hpp) lends Rust the primary GPT
header buffer. Rust checks the header and returns the location and size of the partition table. C++ reads whole
blocks. Rust checks the CRC32 over the declared table bytes and looks for a unique APFS entry matching the root
UUID and a single, nonoverlapping [keystore partition](keystore.md) on the same disk.

C++ initializes each 4 KiB `PECTNV01` metadata page with zeros and the board's opaque `key_check` value.
The [Rust entry points](../crates/kernel-keystore/src/ffi.rs) borrow the buffers for one call. Metadata creation
copies five scalar fields per image, leaves the image data pointers untouched and calculates the trailing CRC32.
C++ controls which copy to load and when to flush data and metadata to disk.

**I/O mappings.** The [native adapter](../crates/kernel-iokit/native/pages.hpp) supplies the host page mask.
Rust returns the full page range and the requested byte's displacement within the first page. A zero length
rejects an empty request, an overflowing address or a rounded range spanning the full address space.
[C++](../kernel/runtime/vma2_kpi.hpp) calls `ml_io_map` and accesses the registers.
At `a49035a`, [RP1 interrupt setup](../crates/platform-rp1/src/msi.rs) began using the same
[page library](../crates/kernel-io-pages/README.md) directly. Map the host first, validate the endpoint,
then map MSI-X, the bridge and the interrupt controller in order. A failed mapping stops the sequence.

**Startup.** The [startup adapter](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/crates/kernel-runtime/native/startup_policy.hpp) lends Rust the discovery
flag before querying the boot argument. This consumes the first attempt even if the board is disabled. A failed
lookup can still supply a disk name. The native caller checks the store whenever it supplies a name buffer with
nonzero capacity, publishes a boot UUID only on success and releases deferred SD devices after every lookup.
For [add-on drivers](runtime.md#add-on-drivers), the native callback supplies the IOKit return codes. A scanout
target in `kBadState` returns `kIOReturnBusy`, while `kBusy` takes the default `kIOReturnError` path. A flip
succeeds only with a nonzero owner and a `kOk` result.

**Host verification.** On Apple silicon, both implementations passed the [Bazel workloads](../tests/drivers/BUILD.bazel)
for kernel interfaces, all 84 keystore checks and all 10 startup runs. The five other baseline suites passed
again. All 152 slot constants generated from the [26B131 profile](../kernel/interfaces/26B131.json) without a
kernel image matched the verified build. The four [page range checks](https://github.com/nikhil-pandey/pectin/blob/10f145cda49c8ab9a3fa2589323e199ecdef5b80/tests/drivers/kpi.cpp) run at compile
time in C++ and at runtime through the Rust interface.

On a clean local snapshot, all 132 Bazel tests passed without cached test results in each of the default,
release and native sanitizer profiles. ASan and UBSan instrumented the C++ workloads. Rust was uninstrumented.
All 16 freestanding ARM64 build and lint targets and both [notice checks](../tests/test_notices.py) passed.

**Temporary comparisons.** On Apple silicon, optimized and ASan/UBSan C++ callers each ran against the
`fastbuild` and `opt` Bazel Rust archives. Rust was uninstrumented. All results matched in each run.

| Workload | Comparisons per run | Coverage |
| --- | ---: | --- |
| NVRAM offset, length and bank size | 5,589,968 | 1,143,396 accepted and 4,446,572 rejected |
| I/O mappings | 4,470,848 | All three fields, every displacement in a 16 KiB page, `u64` limits and full-address-space length wrapping to zero |
| Boot argument combinations | 49 | Reentry and retries |
| Root lookup traces | 1,048,870 | Actions after lookup |
| Paired scanout target and flip decisions | 1,310,724 | Includes 327,681 suppressed flips with a zero owner |

**Keystore comparisons.** A separate run linked optimized Rust to ASan/UBSan C++ callers and compared it with
both `74ba3e3` and the retained C++ reference. With 512-byte and 4,096-byte blocks, all 582 GPT outcomes matched
(229 successes and 353 rejections). In 128 additional cases, a single-bit error in the GPT signature stopped
the probe before it read the partition table. All 4,096 bytes matched on each of 576 journal pages. The results
of 4,268 additional metadata validations also matched. CRC32 agreed with zlib for 1,024 inputs, including
seeded checksums and updates split across calls.

**Production build.** All four new objects passed the [freestanding ARM64 checks](../kernel/interfaces/build.py)
for register use, instructions, dependencies and panic paths. The 26B131 build selected `PECTIN_RUST_IOKIT`
and left `PECTIN_CPP_REFERENCE` undefined. Disassembly of the linked driver confirmed branches to all 13 new
Rust entry points, including 32 calls to `pectin_iokit_covering`. Relative to `74ba3e3`, `.text` grew by
3,264 bytes, `.rodata` shrank by 56 bytes, `.data` grew by one byte and `.bss` was unchanged.
Two 26B131 builds produced byte-identical drivers and kernelcaches. The runtime passed
[verification](../tests/runtime.py) with the existing arm64 and arm64e Metal slices. The optional Intel slice
was absent.

**Final Pi check.** On the 8 GB Pi 5, [capture a cold boot](../tests/pi/README.md#capture-the-first-boot)
and a restart with the same prepared drive. Confirm that board discovery runs once per boot, the keystore matches
the mounted root and `PectinNVMode` reports `persistent` on `PectinNVStoreEAN`. Check that the journal reloads
after restart and the NVRAM controller registers and serves reads. Exercise register mappings with the
[expansion header workload](#phase-13-expansion-header). Check scanout target and flip results with a display
add-on.

### Phase 15 USB, Ethernet and Bluetooth

The port covers six headers at `0f46335`. C++ retains register access, PCI storage, DMA rings,
user-space copyout and the [Stage 1 USB range discovery](issues/fixed/059-usb-capability-read.md).
The [later bridge port](#native-boundaries-and-comparison-evidence) covers all configuration accesses after initialization.

| C++ unit at `0f46335` | Rust owner under `crates/` | Reviewed | Host | Production | Pi | Retired |
| --- | --- | --- | --- | --- | --- | --- |
| [xHCI capabilities, probe, DWC3 tuning and reset](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/drivers/usb/xhci_handoff.hpp) | [`driver-usb/src/handoff.rs`](../crates/driver-usb/src/handoff.rs) | ✓ | ✓ | ✓ | — | — |
| [PCI address decoding and BAR routing](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb/apple_usb_bridge.hpp) | [`driver-usb/src/bridge.rs`](../crates/driver-usb/src/bridge.rs) | ✓ | ✓ | ✓ | — | — |
| [GEM maintenance command, negotiated mode and configuration](../drivers/ethernet/gem.hpp) | [`driver-ethernet/src/gem.rs`](../crates/driver-ethernet/src/gem.rs) | ✓ | ✓ | ✓ | — | — |
| [Receive checksum status](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/drivers/ethernet/packets.hpp) | [`driver-ethernet/src/interface.rs`](../crates/driver-ethernet/src/interface.rs) | ✓ | ✓ | ✓ | — | — |
| [Ethernet ioctl decoding, flags, MTU and media policy](https://github.com/nikhil-pandey/pectin/blob/18b1e532f91c0fc2e38042fb37770782132b15b3/drivers/ethernet/interface.hpp) | [`driver-ethernet/src/interface.rs`](../crates/driver-ethernet/src/interface.rs) | ✓ | ✓ | ✓ | — | — |
| [H4 data, commands, chip reports and receive framing](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/drivers/bluetooth/h4.hpp) | [`driver-bluetooth/src/h4.rs`](../crates/driver-bluetooth/src/h4.rs) | ✓ | ✓ | ✓ | — | — |

**C++ baseline.** All six executables in the [USB](../tests/drivers/run_usb_tests.sh),
[Ethernet](../tests/drivers/run_ethernet_tests.sh) and [Bluetooth](../tests/drivers/run_bluetooth_tests.sh)
suites passed with ASan and UBSan at `0f46335`. The five [Apple USB checks](../tests/test_apple_usb.py),
[four header and RP1 workloads and five firmware trees](../tests/drivers/run_header_tests.sh),
[VM identity](../tests/drivers/run_identity_tests.sh) and the
[Bluetooth firmware descriptor checks in the SDIO suite](https://github.com/nikhil-pandey/pectin/blob/a5d53521405a3f4f5d28b64721807b3ec88dda46/tests/wifi/test_wifi_sdio.cpp#L462-L474) also passed.

**USB.** The [PCI bridge](apple-usb.md#usb-startup) routes by BAR address because IOPCIFamily can assign the
two BARs in either order. The [controller workload](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/drivers/usb_controller_test.cpp) covers all 256
capability lengths and 2,048 interrupter counts, both DWC3 register layouts and the halt and reset timeouts
of 20 ms and 500 ms. The [startup hooks](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb/apple_usb.cpp) retain MMIO mapping and interrupt setup.
The [native adapter](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/crates/driver-usb/native/usb.hpp) lends Rust synchronous register and delay callbacks.

**Native USB correction.** At `0f46335`, a simulated controller with `CAPLENGTH = 0x21` reached an
unaligned 32-bit command read. The [P072 fix](issues/fixed/072-usb-register-alignment.md) in `9986537`
checks alignment in C++ before handoff. Both implementations skipped all 72 unaligned lengths in the range and
completed all 25 aligned handoffs. The probe and DWC3 writes stayed unchanged.

**Ethernet.** The [GEM driver](../drivers/ethernet/eth_rp1_macb.cpp) keeps both idle waits under the MDIO
lock. A failed PHY read preserves the previous duplex and speed, using 1,000 Mb/s when no speed is known.
The [native adapter](../crates/driver-ethernet/native/ethernet_policy.hpp) keeps user pointers in C++.
Returning the five advertised media entries by value pulled in a compiler-provided `memcpy` that used the
reserved register `w18`. The [Rust interface](../crates/driver-ethernet/src/ffi.rs) now exports the same
list as a read-only static array.
The [interface workload](https://github.com/nikhil-pandey/pectin/blob/18b1e532f91c0fc2e38042fb37770782132b15b3/tests/drivers/ethernet_interface_test.cpp) checks Darwin requests, MTU bounds,
media list sizes and copy errors. A short list still reports the full count. A copy error takes precedence
over `E2BIG`.

**Bluetooth.** The [serial worker](../crates/driver-bluetooth/src/worker.rs) tracks only commands sent
to the chip. Data payloads stay opaque even if they contain command or event headers. H4 retains the `0x5c`
chip mapping for macOS and filters unsolicited LE cancel replies and their cancelled connection events.
The [Rust worker](../crates/driver-bluetooth/src/port.rs) consumes the returned bytes under the port
lock before reusing the receive buffer.
The [port workload](../crates/driver-bluetooth/src/tests/worker.rs) runs the worker against a simulated UART and
controller, including partial packets across close and reopen.

**Temporary comparisons.** On Apple silicon, optimized C++ callers and callers built with ASan and UBSan
each ran against both `fastbuild` and `opt` Rust libraries. Rust was uninstrumented. USB and Ethernet
matched the C++ reference at `0f46335` in each run.

| Workload | Comparisons per run |
| --- | --- |
| xHCI | 1,197,312 probes and 18,594 handoffs, including 9,111,722 register accesses and delays in order |
| PCI bridge | 1,048,576 address decodes, 1,376,256 read/write/read sequences and 8,196 BAR routes |
| PHY management | 2,097,152 MDIO commands and 98 transactions, including 48 timeouts |
| GEM | 786,456 link modes, 262,144 configurations and 16,777,216 receive checksum words |
| Darwin network interface | 18,874,656 ioctl commands, 262,144 flag changes and 524,289 MTU values |
| Ethernet media | 272,160 reports, including 64,512 copy errors and 32,256 `E2BIG` results |

The Bluetooth comparison used optimized Rust with ASan and UBSan on the C++ side. All 608,142 H4 cases
matched across 35,699,487 bytes and 24,769,566 write callbacks. All 16,920 UART traces covering discard,
reopen and timeout behavior also matched.

**Host verification.** On Apple silicon, a clean snapshot of `eadc5e7` with the port passed
all 150 Bazel tests without cached test results in each of the default, release and native sanitizer profiles
(450 runs). ASan and UBSan instrumented the C++ code in all 12 [driver workloads](../tests/drivers/BUILD.bazel)
across the reference and Rust variants. Rust was uninstrumented. All 19 optimized freestanding build and lint
targets and both [notice checks](../tests/test_notices.py) passed. Additional checks covered all 47
[boot device cases](../tests/drivers/run_bootdev_tests.sh), the header and RP1 workloads, five firmware trees,
VM identity, the Bluetooth firmware descriptor checks in the SDIO suite and 36 [fileset checks](../Makefile).

**Production build.** The [driver build](../kernel/interfaces/build.py) for 26B131 retained the alignment
check before handoff. Disassembly showed 30 direct branches to all 19 new Rust functions (six USB, eight
Ethernet and five Bluetooth). The Ethernet copyout used the 20-byte read-only media list. Relative to
`0f46335`, `.text` grew by 992 bytes to 483,512 bytes. The sizes of `.rodata`, `.data` and `.bss` were
unchanged. The entire 24 KiB Stage 1 matched the baseline byte for byte, including the 488-byte
[USB discovery helper](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/kernel/shim/usb_bridge.cpp).

Two builds produced byte-identical driver ELFs, kernelcaches, generated KPI headers and all three new Rust
objects. The packed images differed only within the 256-byte `/chosen/random-seed`. Both runtimes passed
[verification](../tests/runtime.py) with the existing arm64 and arm64e Metal slices. The optional Intel
slice was absent.

**Final Pi checks.** On the 8 GB Pi 5, record the build, startup disk and attached devices for each run.

1. [Capture an SD boot](../tests/pi/README.md#capture-the-first-boot) and check both `AppleUSBXHCIPCI`
   instances, the mounted root, keyboard and pointer input. Repeat with a USB startup disk and transfer files
   on a second USB drive. The earlier [P059 trial](issues/fixed/059-usb-capability-read.md) predates this port.
2. Check the negotiated Ethernet speed, duplex, media list and MTU. Transfer data in both directions, reconnect
   the cable and verify link recovery and SSH access.
3. Pair and use a Bluetooth mouse, turn Bluetooth off and back on, then verify reconnection and input.
   Check that the pairing survives a restart.

### Driver and Metal source map

These ports use the C++ sources at `fa7c578` for macOS 27.2.1 (26B131). Each row identifies the part of the
source selected in production. A row may cover several headers or extend a file already listed above.
The native buffer and synchronization corrections are isolated in `909e3a9`. The Metal build tools
landed in `4c4a4e6`. See the [retirement record](rust-retirement.md) for removed native references.
See [host and production evidence](#driver-and-metal-verification) for the limits of each check.

| Phase | C++ source and scope | Rust owner under `crates/` | Reviewed | Host | Production | Pi | Retired |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 11 | [Governor and PMIC](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) | [Startup and rate replies](../crates/driver-power/src/dvfs.rs) and [rail requests](../crates/driver-power/src/pmic.rs) | ✓ | Build | Synthetic | — | — |
| 12, 18 | [Board and display requests](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) | [Fixed tags](../crates/platform-mailbox-channel/src/property.rs) and [EDID replies](../crates/platform-mailbox-channel/src/display.rs) | ✓ | Build | ✓ | — | — |
| 20 | [Metal rasterizer](../graphics/metal/device.m) | [Binary16 transforms, packed addition and masked extended blending](../crates/graphics-metal/src/fragment/blend.rs) | ✓ | Build | ✓ | — | — |
| 12 | [VideoCore properties](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) and [board reports](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/platform/bcm2712/sysinfo_pi5.cpp) | [Display settings](../crates/platform-mailbox-channel/src/display.rs), [serial](../crates/kernel-keystore/src/board.rs), [MAC](../crates/platform-mailbox-channel/src/property.rs) and [firmware commands](../crates/platform-bcm2712/src/firmware.rs) | ✓ | Build | Synthetic | — | — |
| 16 | [HDMI stream](../drivers/audio/hdmi_audio_iokit.cpp) | [Admission](../crates/driver-audio/src/format.rs), [progress and watchdog](../crates/driver-audio/src/transport.rs) | ✓ | Build | Synthetic | — | — |
| 17 | [SD hotplug](../drivers/storage/sdhci/sdhci_bcm2712.cpp) and [NVMe waits](../drivers/storage/nvme/nvme_bcm2712.cpp) | [Card state](../crates/driver-sdhci/src/card.rs) and [queue polling](../crates/driver-nvme/src/queue.rs) | ✓ | Build | Synthetic | — | — |
| 19 | [Wi-Fi startup](../drivers/wifi/wifi_native_boot.cpp) and [join worker](https://github.com/nikhil-pandey/pectin/blob/e15c9aa18fd58b4158e490924fdbc2975833e8a3/drivers/wifi/wifi_native_join_worker.cpp) | [Worker policy](../crates/driver-wifi/src/worker.rs) and [scan matching](../crates/driver-wifi/src/apple.rs) | ✓ | Build | Object | — | — |
| 18 | [HDMI PHY](../crates/driver-display/src/link/phy.rs) and [KMS](https://github.com/nikhil-pandey/pectin/blob/4f471a1f5e98ead59c5d0035261435e8eb3f17f2/drivers/display/hdmi_kms_bcm2712.cpp) | [Pixel timing](../crates/driver-display/src/link/pipeline.rs), [completion](../crates/driver-display/src/link/completion.rs) and [plane selection](../crates/driver-display/src/link/selection.rs) | ✓ | Build | Synthetic | — | — |
| 20 | [Pixel formats](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/metal/pixels.h), [blits](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/metal/blit.h) and [triangles](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/metal/raster.h) | [Conversion](../crates/graphics-metal/src/pixels.rs), [composition](../crates/graphics-metal/src/bitmap.rs) and [rasterization](../crates/graphics-metal/src/raster.rs) | ✓ | Build | Cross-link | — | — |
| 20 | [Fixed renderer](../graphics/metal/renderer/) and [desktop draws](https://github.com/nikhil-pandey/pectin/blob/7b1258d1c8cbdf720d1805259dc0bf467732acce/graphics/metal/desktop_gpu.h) | [Fixed draws, compute, geometry, textures and passes](../crates/graphics-metal/README.md#fixed-function-render-lists), [shared grid](../crates/graphics-layout/src/lib.rs) and [desktop pass reuse](../crates/graphics-metal/src/desktop/pass.rs) | ✓ | Build | Cross-link | — | — |
| 20 | [Texture choice](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/graphics/metal/texture_choice.h), [layers](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/graphics/metal/layer.h), [desktop](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/graphics/metal/desktop.h) and [quad inputs](https://github.com/nikhil-pandey/pectin/blob/7b1258d1c8cbdf720d1805259dc0bf467732acce/graphics/metal/desktop_gpu.h) | [Binding selection](../crates/graphics-metal/src/texture/choice.rs), [placement](../crates/graphics-metal/src/layer.rs) and [desktop decisions](../crates/graphics-metal/src/desktop.rs) | ✓ | Build | Cross-link | — | — |
| 20 | [Display](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/graphics/metal/renderer/display.h) and [Metal textures](../graphics/metal/device.m) | [Mode and presentation](../crates/graphics-metal/src/display.rs), [IOSurface layout and color](../crates/graphics-metal/src/texture/iosurface.rs) | ✓ | Build | Cross-link | — | — |
| 16 | [CSI sensor control and shutdown](../drivers/camera/cam_rp1_csi.cpp) | [Sensor selection, mode, exposure and gain](../crates/driver-camera/src/sensor.rs) and [controller state](../crates/driver-camera/src/ffi.rs) | ✓ | Build | Synthetic | — | — |
| 20 | [Buffer mirrors and fragment configuration](../graphics/metal/device.m) | [Transfer order](../crates/graphics-metal/src/recording/mirrors.rs), [mapping and writeback](../crates/graphics-metal/src/recording_ffi/resources/mirrors.rs) and [fragment prefix](../crates/graphics-metal/src/recording/render.rs) | ✓ | Build | Cross-link | — | — |
| 20 | [Inline data, reflection and direct draws](../graphics/metal/device.m) | [Byte storage](../crates/graphics-metal/src/recording_ffi/bytes.rs), [reflective reads](../crates/graphics-metal/src/encoder_ffi/reflection.rs) and [draw records](../crates/graphics-metal/src/recording/render.rs) | ✓ | Build | Cross-link | — | — |
| 13 | [Header inventory and bus replies](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/gpio/header.cpp) | [GPIO](../crates/driver-gpio/src/requests.rs), [I²C](../crates/driver-i2c/src/transaction.rs) and [SPI](../crates/driver-spi/src/ssi.rs) | ✓ | Build | Synthetic | — | — |
| 15 | [Apple USB DMA](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb/apple_usb_dma.cpp) | [Transfer limits, page count and capacity](../crates/driver-usb/src/dma.rs) | ✓ | Build | Synthetic | — | — |
| 16 | [HEVC requests and reference slots](../drivers/video/hevc_service.cpp) | [Admission](../crates/driver-hevc/src/submission.rs) and [session progress](../crates/driver-hevc/src/session.rs) | ✓ | Build | Synthetic | — | — |
| 16 | [HDMI link](../drivers/audio/hdmi_audio_bcm2712.cpp) and [IOAudio](../drivers/audio/hdmi_audio_iokit.cpp) | [Stream plan](../crates/driver-audio/src/stream.rs), [format enumeration](../crates/driver-audio/src/format.rs) and [PCM](../crates/driver-audio/src/volume.rs) | ✓ | Build | Synthetic | — | — |
| 18 | [V3D client and display methods](../drivers/gpu/v3d_service.cpp) | [Client counters](../crates/driver-gpu/src/performance.rs), [queue](../crates/driver-gpu/src/queue.rs) and [scanout](../crates/driver-display/src/scanout/direct.rs) | ✓ | Build | Synthetic | — | — |
| 20 | [Blit encoding and resolve formats](../graphics/metal/device.m) | [Copy and fill plans](../crates/graphics-metal/src/transfer.rs) and [image formats](../crates/graphics-layout/src/image.rs) | ✓ | Build | Cross-link | — | — |
| 20 | [Metal selectors and attachment bindings](../graphics/metal/device.m) | [Capabilities](../crates/graphics-metal/src/capabilities.rs), [pipelines](../crates/graphics-metal/src/pipeline.rs) and [shader planes](../crates/graphics-layout/src/binding.rs) | ✓ | Build | Cross-link | — | — |
| 11 | [SMC](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/drivers/sensors/smc_pi5.cpp), the retained `smc_keys.hpp` comparison and [cooling map](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/platform/bcm2712/cooling.hpp) | [driver-sensors](../crates/driver-sensors/src/) · `smc.rs`, `smc_ffi.rs`, `cooling.rs` | ✓ | ✓ | ✓ | — | — |
| 11 | [Activity LED](https://github.com/nikhil-pandey/pectin/blob/18b1e532f91c0fc2e38042fb37770782132b15b3/drivers/power/act_led.cpp) and `led_tree.hpp` | [driver-power](../crates/driver-power/src/led.rs) · discovery, GPIO levels, startup, timer and heartbeat | ✓ | ✓ | ✓ | — | — |
| 11 | [CPU governor worker](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) | [Reporting](../crates/driver-power/src/dvfs/reporting.rs) · deadlines, delays, sample summaries and reset | ✓ | ✓ | ✓ | — | — |
| 12 | [Firmware properties](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/platform/bcm2712/firmware_tree.hpp) · cell, text, phandle and status checks | [Shared FDT reader](../crates/platform-firmware/src/fdt.rs) · RP1, power, sensors, HEVC and Wi-Fi | ✓ | ✓ | ✓ | — | — |
| 12 | [PCIe](../platform/bcm2712/pcie.hpp), `rp1_endpoint.hpp`, `rp1_msi.hpp`, `rp1_msi.cpp`, `rp1_interrupts.hpp`, `rp1_targets.hpp` and `header_config.hpp` | [platform-pcie](../crates/platform-pcie/src/lib.rs) and [platform-rp1](../crates/platform-rp1/src/) · `endpoint.rs`, `msi.rs`, `firmware.rs` and [header discovery](../crates/platform-rp1/src/firmware/header.rs) | ✓ | ✓ | ✓ | — | — |
| 12 | [VideoCore mailbox](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp), `properties.hpp`, `property_frame.hpp`, fixed `property_pair.hpp` requests, `display_properties.hpp` and `clock_policy.hpp` | [platform-mailbox](../crates/platform-mailbox/src/) · properties, display, [decoder clocks](../crates/platform-mailbox/src/decoder.rs) and [telemetry](../crates/platform-mailbox/src/telemetry.rs). [Shared channel](../crates/platform-mailbox-channel/src/) · transport and clock arbitration | ✓ | ✓ | ✓ | — | — |
| 13 | [GPIO claims and mux](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/drivers/gpio/pins.hpp) and [DesignWare timing](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/drivers/i2c/designware.hpp) | [driver-gpio](../crates/driver-gpio/src/pins.rs) and [driver-i2c-timing](../crates/driver-i2c-timing/src/lib.rs), shared with the camera | ✓ | ✓ | ✓ | — | — |
| 13, 15 | [IOSerialFamily](https://github.com/nikhil-pandey/pectin/blob/9c0f78a468312015225a284bb85b750f0f8e721e/drivers/serial/stream.hpp) and [RS-232 events](https://github.com/nikhil-pandey/pectin/blob/d3a24cc5613bc547845a15ab4863f06f45ec79c8/drivers/serial/line.hpp) | [driver-serial-stream](../crates/driver-serial-stream/src/lib.rs) · PL011 and CYW43455 | ✓ | ✓ | ✓ | — | — |
| 14 | [Native process matching](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/kernel/runtime/vmm_identity.hpp) | [kernel-runtime](../crates/kernel-runtime/src/vmm_identity.rs) | ✓ | ✓ | ✓ | — | — |
| 14 | [Board identity](https://github.com/nikhil-pandey/pectin/blob/d80e0da6c32e43a00eb50856c12c8e110236c158/kernel/runtime/keystore_identity.hpp) and [journal recovery and write planning](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/kernel/runtime/nvstore_ean.cpp) | [kernel-keystore](../crates/kernel-keystore/src/) · `identity.rs`, `sha256.rs`, `erase.rs` and `journal.rs` | ✓ | ✓ | ✓ | — | — |
| 15 | [PCI bridge](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb/apple_usb_bridge.hpp) · shared window offsets | [driver-usb](../crates/driver-usb/src/bridge.rs) · configuration storage, mask and byte access | ✓ | ✓ | ✓ | — | — |
| 15 | [GEM rings](../drivers/ethernet/gem.hpp), `packets.hpp`, `queue_memory.hpp`, [PHY polling and transmit decisions](../drivers/ethernet/eth_rp1_macb.cpp) | [Startup](../crates/driver-ethernet/src/ring/queues.rs), [transmit publication and recovery](../crates/driver-ethernet/src/ffi/transmit.rs), [receive](../crates/driver-ethernet/src/ffi/receive.rs), [PHY](../crates/driver-ethernet/src/ffi/phy.rs), [ring operations](../crates/driver-ethernet/src/ring.rs) and [link policy](../crates/driver-ethernet/src/gem.rs) | ✓ | ✓ | ✓ | — | — |
| 15 | [CYW43455 Bluetooth service](../crates/driver-bluetooth/src/ffi/register.rs) | [Firmware I/O](../crates/driver-bluetooth/src/ffi/boot.rs), [serial worker](../crates/driver-bluetooth/src/worker.rs), [port sessions](../crates/driver-bluetooth/src/session.rs), [queue service](../crates/driver-bluetooth/src/port.rs), [H4](../crates/driver-bluetooth/src/h4.rs) and [HCD records](../crates/driver-bluetooth/src/hcd.rs) | ✓ | ✓ | ✓ | — | — |
| 16 | [CSI, IMX219 and D-PHY](../drivers/camera/cam_rp1_regs.hpp), `cam_rp1_csi.cpp`, [UVC](../drivers/camera/cam_uvc_proto.hpp) and gain conversion in `cam_uvc_bridge.cpp` | [driver-camera](../crates/driver-camera/src/) · I²C, sensor, [receiver and capture ring](../crates/driver-camera/src/capture.rs), image, UVC controls, [frame timing and conversion](../crates/driver-camera/src/uvc/pump.rs) and [descriptors](../crates/driver-camera/src/uvc/descriptors.rs) | ✓ | ✓ | ✓ | — | — |
| 16 | [HDMI sink](../crates/driver-audio/src/sink.rs), [packets](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/drivers/display/hdmi_packets.hpp), [format checks](../crates/driver-audio/src/format/tests.rs), [loan checks](../crates/driver-audio/src/loan/tests.rs), [IOAudioFamily stream changes](../drivers/audio/hdmi_audio_iokit.cpp), DMA cursor and routing in [HDMI audio](../drivers/audio/hdmi_audio_bcm2712.cpp) | [driver-audio](../crates/driver-audio/src/) · sink, format changes, buffer bounds, speaker counts, transport, clock recovery, volume and loan | ✓ | ✓ | ✓ | — | — |
| 16 | [HEVC probe](../crates/driver-hevc/src/identity.rs), `identity_guard.hpp`, engine health and flush in `hevc_engine.cpp`, address and job checks in [the service](../drivers/video/hevc_service.cpp) | [driver-hevc](../crates/driver-hevc/src/) · probe, identity, engine, two-pass mapping, admission and [register lists](../crates/hevc-registers/src/regs.rs) | ✓ | ✓ | ✓ | — | — |
| 17 | [Boot selection](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/storage/boot_device.cpp), `partition_map.hpp`, [block checks](../crates/driver-block/src/block/tests.rs), `media.hpp`, `request.hpp` and `apple_block_raw.cpp` range checks | [driver-storage](../crates/driver-storage/src/) · boot arguments and tree walk, [driver-block](../crates/driver-block/) · GPT and [block I/O](../crates/driver-block/src/block.rs), [SD inspection and recovery](../crates/driver-block/src/gpt/card.rs) | ✓ | ✓ | ✓ | — | — |
| 17 | [NVMe](../drivers/storage/nvme/) · controller, queue, host memory, physical pages, identification, SMART, retry and deallocation policy | [driver-nvme](../crates/driver-nvme/src/) · [startup polling and queue addresses](../crates/driver-nvme/src/controller.rs), [admin queue](../crates/driver-nvme/src/queue.rs), [requests](../crates/driver-nvme/src/request.rs), [completion](../crates/driver-nvme/src/io.rs), [polling](../crates/driver-nvme/src/polled.rs), [host memory](../crates/driver-nvme/src/host_memory.rs), [revision](../crates/driver-nvme/src/identify.rs) and [trim](../crates/driver-nvme/src/trim.rs) | ✓ | ✓ | ✓ | — | — |
| 17 | [SDHCI](../drivers/storage/sdhci/) · detection, power and bus negotiation, command order, transfer layout and recovery, card layout and identity | [driver-sdhci](../crates/driver-sdhci/src/) · [card initialization](../crates/driver-sdhci/src/start.rs), [clock controls and tuning](../crates/driver-sdhci/src/bus.rs), [retries](../crates/driver-sdhci/src/retry.rs), [DMA and programmed I/O](../crates/driver-sdhci/src/engine.rs), [block requests](../crates/driver-sdhci/src/ffi/io.rs), [partition inspection](../crates/driver-sdhci/src/ffi/inspect.rs), command, card and identity | ✓ | ✓ | ✓ | — | — |
| 18 | [Monitor and mode table](../drivers/display/display_bcm2712.cpp), [notification clients](../drivers/display/display_hotplug.hpp), `display_firmware_scanout.hpp`, `monitor_controller.hpp`, DDC probes and clock selection, detailed timings, EDID extensions, sink capabilities and HDR | [driver-display](../crates/driver-display/src/) · [polling](../crates/driver-display/src/hotplug/watch.rs), [boot and runtime timings, HDR and IOAV records](../crates/driver-display/src/modes/selection.rs), [timing search and scanout reuse](../crates/driver-display/src/modes/reconnect.rs), [sink handshake](../crates/driver-display/src/link/sink.rs), port release plans, modes, [DDC acquisition](../crates/driver-display/src/ddc/discovery.rs), EDID and HDR | ✓ | ✓ | ✓ | — | — |
| 18 | [VideoCore mailbox](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) · EDID identity, extensions, timing lists, preferences, reduced blanking and high rates | [Block parser](../crates/driver-display/src/modes/edid/blocks.rs), [mode assembly](../crates/driver-display/src/modes/edid.rs) and [native interface](../crates/driver-display/native/edid_modes.hpp) | ✓ | ✓ | ✓ | — | — |
| 18 | [HDMI session](https://github.com/nikhil-pandey/pectin/blob/a5d53521405a3f4f5d28b64721807b3ec88dda46/drivers/display/display_session.hpp) · board clocks, timing, plane geometry, HVS channel, output signal, TMDS link, AVI and storage checks | [driver-display link](../crates/driver-display/src/link.rs) | ✓ | ✓ | ✓ | — | — |
| 18 | [Scanout](../drivers/display/scanout.hpp), software frames, cursor, HVS planes, latch and redraw checks, job matching, sample grids, swaps, overscan, text console, tint and transfer policy | [driver-display scanout](../crates/driver-display/src/scanout.rs) | ✓ | ✓ | ✓ | — | — |
| 18 | [GPU](../drivers/gpu/) · page arena and tables, address index, buffer use, job queue, completion, recovery, conversion, display mapping and submission | [driver-gpu](../crates/driver-gpu/src/) · memory, queue, recovery, endpoint checks, implicit handles, [cache plans](../crates/driver-gpu/src/submission.rs) and [utilization](../crates/driver-gpu/src/performance.rs) | ✓ | ✓ | ✓ | — | — |
| 19 | [SDIO](https://github.com/nikhil-pandey/pectin/blob/df9f083f16d422a6e9317b9756ff7773773eb7fa/drivers/wifi/sdio_protocol.hpp), `sdio_bcm2712.cpp`, backplane, firmware, board FDT, NVRAM, SDPCM, BCDC and link credit | [SDIO discovery](../crates/driver-wifi/src/sdio.rs) · [driver-wifi](../crates/driver-wifi/src/) firmware and control | ✓ | ✓ | ✓ | — | — |
| 19 | [Scan](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/drivers/wifi/cyw43455_scan.hpp), `cyw43455_station.hpp`, `wifi_io80211_26b131.hpp`, native channels, WCL scan and join, scan events and Skywalk bounds | [driver-wifi](../crates/driver-wifi/src/) · station, reports and Apple interfaces | ✓ | ✓ | ✓ | — | — |
| 19 | [Personal network selection](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/wifi/cyw43455_link.cpp) and [station records](../drivers/wifi/wifi_native_registry.cpp) | [Selection and copy](../crates/driver-wifi/src/station.rs) and [station reports](../crates/driver-wifi/src/reports.rs) | ✓ | ✓ | ✓ | — | — |
| 20 | [Fixed program compiler](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/metal/shaders/compile.cpp) and `recipes.hpp` | [graphics-metal](../crates/graphics-metal/src/) · pipeline list, recipes, NIR requests and record encoding | ✓ | ✓ | ✓ | — | — |
| 20 | [Slice command](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/metal/packaging/slice.cpp) and `slice.hpp` | [graphics-metal](../crates/graphics-metal/src/slice.rs) · Mach-O conversion and [command](../crates/graphics-metal/src/main.rs) | ✓ | ✓ | ✓ | — | — |
| 20 | [Device](../graphics/metal/device.m) · draw classification, AIR eligibility and late store actions | [graphics-metal draw routing](../crates/graphics-metal/src/draw.rs) and [attachment plans](../crates/graphics-metal/src/attachment.rs) | ✓ | ✓ | ✓ | — | — |
| 20 | [Display colors](../graphics/compositor/mfws.h) and [scanout tint](../graphics/metal/device.m) | [Compositor programs](../crates/graphics-compositor/src/color/display.rs) and [target rounding](../crates/graphics-compositor/src/color_ffi.rs) | ✓ | ✓ | ✓ | — | — |
| 20 | [WindowServer surface queries and copies](../graphics/compositor/mfws_glue.inc) | [Backing selection](../crates/graphics-metal/src/surface.rs) and [blits, damage and display copies](../crates/graphics-metal/src/copy.rs) and [compute kernels](../crates/graphics-metal/src/kernel.rs) | ✓ | ✓ | ✓ | — | — |
| 20 | [Generic inputs](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/graphics/compositor/fragment_inputs.h) and [blend grammar](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/graphics/compositor/fragment_blend.h) | [Fragment configuration](../crates/graphics-metal/src/fragment.rs) and [draw routing](../crates/graphics-metal/src/window.rs) and [texture binding](../crates/graphics-metal/src/sampling.rs) | ✓ | ✓ | ✓ | — | — |
| 20 | [WindowServer glue](../graphics/compositor/mfws_glue.inc) and [device](../graphics/metal/device.m) | [Raster bounds and Metal stages](../crates/graphics-metal/src/window.rs), [blur and glass](../crates/graphics-metal/src/blur.rs), [summed-area tables](../crates/graphics-metal/src/integral.rs), [fragment uniforms](../crates/graphics-metal/src/uniform.rs) and [color program packing](../crates/graphics-compositor/src/color.rs) | ✓ | ✓ | ✓ | — | — |
| 20 | [Arguments](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/metal/arguments.h), [geometry](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/metal/encoder/geometry.h), [inline data](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/graphics/metal/encoder/inline_data.h), [textures](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/graphics/metal/encoder/textures.h) and [device](../graphics/metal/device.m) | [Compute](../crates/graphics-metal/src/kernel/dispatch.rs), [tile dispatch](../crates/graphics-compiler/src/compiler/tile.rs), [pipeline limits](../crates/graphics-compiler/src/compiler/pipeline.rs), [AIR binding layout](../crates/graphics-air/src/reflect/metal.rs), [reflected field lookup](../crates/graphics-metal/src/encoder_ffi/reflection.rs), [encoder calculations and sampler bindings](../crates/graphics-metal/src/encoder.rs), [buffer bindings and command batches](../crates/graphics-metal/src/recording.rs), [texture bindings, mirrors and color mip chains](../crates/graphics-metal/src/sampling.rs), [stream worker](../crates/graphics-compositor/src/stream_ffi/replay.rs), [resource tracking](../crates/graphics-metal/src/recording_ffi/resources.rs), [listeners](../crates/graphics-metal/src/recording_ffi/events.rs), [queue links](../crates/graphics-metal/src/recording_ffi/queue.rs) and [input selection and vertex reads](../crates/graphics-metal/src/vertex.rs) with [projection and expansion](../crates/graphics-metal/src/vertex/project.rs) | ✓ | ✓ | ✓ | — | — |
| 5, 6, 20 | [Device texture creation](../graphics/metal/device.m), [render pass pitch](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) and [V3D geometry](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/v3d/mfv3d_job.c) | [Shared layout](../crates/graphics-layout/src/lib.rs), [texture](../crates/graphics-metal/src/texture.rs), [mip selection](../crates/graphics-metal/src/sampling.rs) and [pass](../crates/graphics-compiler/src/pass.rs) | ✓ | ✓ | ✓ | — | — |

### Driver and Metal verification

**Build boundary.** The [driver builder](../kernel/interfaces/build.py) compiles the native callers for the selected
configuration, intersects their unresolved ABI names with the exports of each of 27 Bazel archives, then links
each Rust object with section garbage collection. This keeps host-only functions out of the driver. Both storage
and kernel runtime use the same `core` string helper. Making non-ABI definitions local avoids a duplicate strong
definition without allowing duplicate exports. The final link can discard unreachable native callers and callees.

The ARM64 object check rejects unresolved dependencies, unwind symbols, SIMD, floating-point and reserved x18
instructions. Several aggregate copies reached a compiler-supplied `memcpy` using w18. The affected ports use
bounded copies, caller-owned records or native copies where the native driver owns the destination, including
the 512-byte SD header. The register check still applies to reachable compiler helpers. The toolchain warns that
`+reserve-x18` is being phased out. The [installer key](rust-host-tools.md#runtime-source-key) tracks runtime
inputs and excludes verified comparison sources.

**Apple silicon host at `78de17a`.** On macOS 27.3 (26C62), all 237 Bazel targets passed without cached results in each of the
default, release and native sanitizer configurations (711 runs). The sanitizer configuration instruments the
C and C++ callers with ASan and UBSan. Rust remains uninstrumented. All 31 optimized freestanding build and
lint targets passed. The [driver suite](../tests/drivers.sh) passed all 27 scripts using Apple Clang, with
the local firmware and generated 26B131 headers. The [Wi-Fi suite](../tests/wifi.sh) also passed with real
NVRAM and five firmware trees. Bazel uses public fixtures only. The 36 fileset and interface checks, 13 boot
tests and two notice checks passed. The installer passed 25 checks and skipped one Rosetta check.

**Target build.** The production 26B131 driver used 524,040 bytes of code, 76,936 bytes of read-only data and
25,232 bytes of writable storage including BSS. The separate synthetic build used 492,772 bytes of code. Native
objects referenced 479 Rust symbols before final linking. Two unused Wi-Fi entry points dropped out. The linked
driver contained 802 direct branches to 476 Rust functions and the read-only Ethernet capabilities array.
The [runtime verifier](../tests/runtime.py) matched both signed Metal slices in 18,897 signature records.
The optional Intel package was absent. A second kernel build produced byte-identical driver ELFs and
kernelcaches. The only differences in the packed images were the 256 bytes of `/chosen/random-seed`.

#### Board, header and kernel checks

- C++ and Rust callers agreed on five firmware trees and changed fixtures for cooling, LED, header routing and
  decoder identity. Combined runs used the Rust Wi-Fi property reader under the shared tree adapter. Diagnostic
  comparisons matched 4,917,216 SMC requests, 250,000 HID conversions and 1,572,864 LED schedules per build.
- The mailbox comparison matched 100,000 FIFO operations, 1,000,000 property frames, 1,000,000 clock sequences,
  200,000 framebuffer negotiations and 400,000 display clock transactions. Native code retains lock ownership,
  MMIO, DMA, interrupt waits and the generic multi-tag reader. Stage 1 still discovers the USB window independently.
- Both journal implementations passed 84 checks. The 11 synthetic board-identity cases matched all 92 output bytes
  and return status. The existing SHA vectors passed. Native code still obtains and clears the hardware inputs.
  The NVMe queue adapter passes individual cursor values to avoid borrowing live interrupt state. Check
  [polled completion ownership](issues/open/073-nvme-polled-completions.md) on hardware.
- At `78de17a` C++ passed scalar USB configuration bytes and masks to Rust. See the
  [whole-operation port](#integration-and-test-record) for the current interface. GEM comparisons
  matched 259,520 ring snapshots per run, including descriptor state at each barrier. The Bluetooth port workload
  exercised the worker, and the three BlueTool replies matched all 35 bytes. The mock does not check registry writes.

#### Media and storage checks

- Both camera variants passed eight checks. The [EP0 buffer](issues/fixed/074-camera-control-buffer.md) now starts
  initialized before a Rust borrow. RAW10 conversion checks complete five-byte groups and reads DMA data by value.
  The audio workloads covered seven rates, format limits, volume, channel ordering and packet restoration.
- The HEVC identity suite accepted five original trees and rejected four mutations. The native engine and service
  have compile and link evidence. No direct host workload exercises live IOMMU invalidation or decode submission.
- Both startup disk implementations passed 47 cases. The NVMe workload covers all 65,536 completion statuses and
  4,096 page offsets. The SDHCI comparison matched 3,920 GPT recovery attempts, including the bytes of the front
  and backup buffers, plus 65,536 SCR versions per run. Apple-managed raw disk I/O still needs a live device.

#### Display, GPU and wireless checks

- The display comparison matched 131,072 mode tables, 262,144 append requests and 2,097,152 hot-plug probes
  per build. HDMI tests covered both ports on simulated C0 and D0 chips. Pixel access stays with the native
  mapping owner. The [color query](issues/fixed/075-display-tint-reader.md) uses the existing swaps lock.
- The GPU workloads covered 4,096 physical segment splits, 24,000 indexed slot reuses, queue quotas, timeout,
  tile quarantine and recovery. Native code owns PTE publication, IOSurface identity and interrupt handling.
- All six Wi-Fi workloads ran against both implementations. The normal and diagnostic configurations select
  different parts of the same archive. Firmware I/O, security primitives, private framework calls and object
  lifetimes remain native.

#### Metal build tools

The [fixed programs and slice converter](../crates/graphics-metal/README.md) use the same native Mesa inputs and
signing order. The original and Rust tools produced identical 31,056-byte shader records, a 42,701-byte generated
header and a 32,087,904-byte arm64e intermediate. All 29 program hashes, seven shader tests, the offline graphics
suite and 34 Metal host checks passed. Two builds produced identical signed bundles. The
[LLVM passes](../graphics/compiler/air2nir_passes.cpp) require LLVM’s C++ templates and mutation APIs.
The [Mesa adapters](../crates/graphics-metal/native/) own private compiler representations and inline builders.

### Integration and test record

See [graphics layout and display inputs](#graphics-layout-and-display-inputs) for the current totals
and [shader traversal and hosted fixtures](#shader-traversal-and-hosted-fixtures) for the previous run.
Historical counts describe the named revision. Source links open the current files.

**December 28, 2026, through `47e1dc1`.** The source audits use `78de17a`. The integration run includes the
lab changes in `cb35d71`. Each row extends a previous map. The original files stayed in place. A check means
the indicated step passed for the operation described. A dash means pending. Track tests and host tooling
separately from the hardware behavior they exercise.

| Phase and change | Source operation | Rust owner | Reviewed | Host | Production | Pi | Retired |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 5, 20 · `2ffd76c` | [Supertile selection](../graphics/v3d/grid.h) | [graphics-v3d](../crates/graphics-v3d/src/job/render.rs) | ✓ | ✓ | ✓ | — | — |
| 13 · `2479df0` | [Queue cursors](https://github.com/nikhil-pandey/pectin/blob/d3a24cc5613bc547845a15ab4863f06f45ec79c8/drivers/serial/queue.hpp), [XON/XOFF and transmit gating](https://github.com/nikhil-pandey/pectin/blob/9c0f78a468312015225a284bb85b750f0f8e721e/drivers/serial/pl011.cpp) | [driver-serial](../crates/driver-serial/src/queue.rs) | ✓ | ✓ | ✓ | — | — |
| 13 · `e9b4180` | [PL011 pump](https://github.com/nikhil-pandey/pectin/blob/9c0f78a468312015225a284bb85b750f0f8e721e/drivers/serial/pl011.cpp) | [driver-serial](../crates/driver-serial/src/pump.rs) · FIFO budgets, XON/XOFF, queue writes and interrupt masks | ✓ | ✓ | ✓ | — | — |
| 13 · `1df7a85a` | [Port sessions](https://github.com/nikhil-pandey/pectin/blob/9c0f78a468312015225a284bb85b750f0f8e721e/drivers/serial/pl011.cpp) and [queue](https://github.com/nikhil-pandey/pectin/blob/d3a24cc5613bc547845a15ab4863f06f45ec79c8/drivers/serial/queue.hpp) | [driver-serial](../crates/driver-serial/src/port.rs) · line events, waits and transfers | ✓ | ✓ | ✓ | — | — |
| 15 · `cd6a404` | [PCI reads and writes](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb/apple_usb_bridge.hpp), [controller lookup](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb/apple_usb.cpp) | [driver-usb](../crates/driver-usb/src/bridge.rs) | ✓ | ✓ | ✓ | — | — |
| 15, 19 · `85255df`, `d43c94f` | [Radio descriptor, word extraction and firmware CRC32](https://github.com/nikhil-pandey/pectin/blob/a5d53521405a3f4f5d28b64721807b3ec88dda46/platform/bcm2712/radio_boot_data.hpp) | [driver-bluetooth](../crates/driver-bluetooth/src/hcd.rs) and [platform-firmware](../crates/platform-firmware/src/radio.rs) | ✓ | ✓ | ✓ | — | — |
| 16 · `0067f93` | [UVC conversion inputs and destinations](../drivers/camera/cam_uvc_bridge.cpp) | [driver-camera](../crates/driver-camera/src/ffi.rs) | ✓ | ✓ | ✓ | — | — |
| 17 · `603b060` | [Boot, reset, USB, HDMI, DMA40 and Ethernet properties](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/storage/boot_device.cpp) | [driver-storage](../crates/driver-storage/src/firmware.rs) | ✓ | ✓ | ✓ | — | — |
| 19 · `85255df` | Native Wi-Fi byte views | [protocol](../crates/driver-wifi/src/ffi.rs) and [station](../crates/driver-wifi/src/station_ffi.rs) call lifetimes | ✓ | ✓ | ✓ | — | — |
| 20 · `2ffd76c` | [Metal device](../graphics/metal/device.m) · `rvNewTexture:heap:` | [graphics-metal](../crates/graphics-metal/src/texture.rs) | ✓ | ✓ | ✓ | — | — |
| 21 · `47e1dc1` | [BootArguments](../kernel/image.py) and [packer](../kernel/pack.py) | [tools-image-builder](../crates/tools-image-builder/src/boot_args.rs) | ✓ | ✓ | ✓ | — | — |
| 21 · `6413624`, `c1ec1d8` | [Radio handoffs and IRQ settings](../kernel/pack.py) | [tools-image-builder](../crates/tools-image-builder/src/radio.rs) | ✓ | ✓ | ✓ | — | — |
| 21 · `7cbaeff` | [Power button generator](../kernel/interfaces/gen_pwrbtn_kpi.py) | [tools-kernel-pack](../crates/tools-kernel-pack/src/power_button.rs) · synthetic build compared, real table check pending | ✓ | ✓ | ✓ | — | — |

#### Which tests use FFI?

The [Linux ARM64 run](#storage-requests-and-shader-operands) covers 116 Rust cases across 22 unit targets,
up from [105 across the same targets](#integrated-checks-at-229e0b4). Count the interface by following the caller.

- The [eleven power cases](../crates/driver-power/src/tests.rs) call Rust directly, including the decimal
  formatter. The [slice](../crates/graphics-metal/src/slice/tests.rs) and
  [HEVC layout](../crates/hevc-layout/src/tests.rs) cases also call Rust directly.
- The seven additional [camera](../crates/driver-camera/src/tests.rs), [SDHCI](../crates/driver-sdhci/src/tests.rs)
  and [Wi-Fi](../crates/driver-wifi/src/tests.rs) cases exercise Rust directly. Native comparisons still
  cover the surrounding operations, including bad arguments and callbacks.
- The [nine direct cases added at `f1d9b0f`](#shader-traversal-and-hosted-fixtures) cover six display workloads,
  camera standby, GPU address ranges and the three identity vectors. The native HDMI, Ethernet and RTC
  fixtures use production entry points for checks that previously needed separate exports.
- The [monitor identification fixtures](#monitor-identification-blocks) use the production block parser.
  Direct Rust checks preserve the raw timing fields before mode selection consumes them.
- At `2425270`, the [RTC null check](../crates/driver-rtc/src/tests.rs) began using the output helper directly.
  The [firmware simulation](../crates/driver-rtc/src/tests/firmware.rs) now implements the Rust transport.
  The [native workload](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/drivers/rtc_host_test.cpp) checks the exported interface.
- The paired scalar and complex [CPU workloads](../tests/cpu/BUILD.bazel) call Rust through hosted C symbols
  and use the same native arithmetic routines as the references. The [driver counts](#current-driver-interfaces)
  cover their own executables. See the [FFI inventory](rust-ffi.md#test-dependencies) for the baseline.
- The [CABAC comparison](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/hevc/contexts_parity.sh) runs separate executables and compares streams.
  The packer calls command-line tools through pipes.

Use the Rust unit targets for decisions and the native workloads for real callers, layouts, callbacks and
comparison against the original. At `47e1dc1` these 32 Rust tests reused existing workloads. Together with the four
GPU diagnostic tests they gave 36 test functions across ten unit targets.

| Existing workload | Rust cases | Scope retained in native or independent checks |
| --- | --- | --- |
| [HEVC pacing](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/hevc/pace.c) · `fd7bfc2` | [1](../crates/hevc-bitstream/src/pace/tests.rs) | 8,422 pictures in Rust, 4,096 additional pictures in the comparison |
| [RTC](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/drivers/rtc_host_test.cpp) · `2425270` | [8](../crates/driver-rtc/src/tests.rs) | Native mailbox caller and null arguments. Both callers share register checks and UTC write decisions. |
| [Fan](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/drivers/fan_test.cpp) · `fd7bfc2` | [7](../crates/driver-sensors/src/fan/tests.rs) | Firmware discovery with local trees |
| [UART](https://github.com/nikhil-pandey/pectin/blob/d3a24cc5613bc547845a15ab4863f06f45ec79c8/tests/drivers/header_test.cpp) | [2](../crates/driver-serial/src/queue/tests.rs) | Queue fill, wrap, drain and receive events. The interrupt path needs hardware. |
| [PCI bridge](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/drivers/usb_bridge_test.cpp) | [1](../crates/driver-usb/src/bridge/tests.rs) | Native bridge initialization, mask and routing |
| [Boot device](../tests/drivers/run_bootdev_tests.sh) and [partition](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/drivers/partition_host_test.cpp) | 7 across [firmware](../crates/driver-storage/src/firmware/tests.rs) and [GPT](../crates/driver-block/src/gpt/tests.rs) | Both implementations passed all 47 boot cases. Keep tree and UUID integration checks. |
| [Radio firmware](https://github.com/nikhil-pandey/pectin/blob/a5d53521405a3f4f5d28b64721807b3ec88dda46/tests/wifi/test_wifi_sdio.cpp) | [1 Bluetooth](../crates/driver-bluetooth/src/hcd/tests.rs), [2 Wi-Fi](../crates/driver-wifi/src/tests.rs) | Aligned native reads, including partial words. Rust checked 90 copy ranges. |
| [ImageAbiTests](../tests/test_fileset.py) | [3](../crates/tools-image-builder/src/tests.rs) | Independent Python record, command limits and serial slot. The [later layout port](#graphics-drivers-and-boot-image) covers transfers. |

**Apple silicon host, macOS 27.3 (26C62).** Run `bazelisk test --config=ci --nocache_test_results //crates/...`
and repeat with `--config=release` and `--config=sanitize`. Each profile passed all 248 targets. Those 744
executions include 42 Clippy, 42 rustfmt, 10 Rust unit and 154 external targets per profile. The external set
includes 53 pairs of reference and Rust targets plus 46 parity targets and two other checks. ASan and UBSan
instrument the native callers only. All 31 optimized freestanding build and lint targets passed. Cargo resolved
42 packages offline with the lockfile frozen. No external dependency changed.

**Production and CI.** All 27 [driver scripts](../tests/drivers.sh) passed with Apple Clang, including
[the corrected HDMI fixtures](issues/fixed/077-hdmi-sdr-timings.md). [Wi-Fi](../tests/wifi.sh) also passed with
local NVRAM and five firmware trees. The [synthetic job](../.github/workflows/ci.yml) at `8aa3090` needs no
private inputs. The local LLVM 23.1.8 run checked all 27 Rust driver objects and linked 494,340 bytes of code.
The hosted LLVM 22 job remains unverified. Synthetic bindings exclude native Wi-Fi. Keep the full 26B131 build
and reserved-register inspection while the compiler warns about `+reserve-x18`.

Two local 26B131 builds produced identical driver ELFs and kernelcaches. The driver used 525,640 bytes of code,
76,760 bytes of read-only data and 25,232 writable bytes including BSS. The [independent runtime verifier](../tests/runtime.py)
matched both signed ARM Metal slices in 18,897 signature records. No reference Pi workload ran.

#### Native boundaries and comparison evidence

- **FFI scope.** For the 27 driver objects, intersect native imports with the Rust ABI exports. Compare them
  with the retained names in `pi5_kext.elf` and count direct `b` and `bl` sites to those names with `llvm-objdump`.
  From `78de17a` to `47e1dc1`, referenced names went from 479 to 481, linked functions from 476 to 478 and
  direct branch sites from 802 to 785. Both builds retain the Ethernet data array. These static counts exclude
  indirect callbacks and other binaries. Measure actual calls separately before drawing performance conclusions.
- **USB and storage.** Each valid bridge operation now makes one Rust call. The [bridge contract](../crates/driver-usb/README.md)
  explains per-byte atomic access and possible interleaving. A temporary comparison matched 524,288 pre-start
  lookups across all bus, device and function fields, four BAR assignments and two register patterns. One
  184-byte firmware record replaces individual startup property callbacks except for expansion header targets
  and UUID parsing. Removed the unused `pectin_storage_bootargs` and `pectin_storage_walk_fdt` exports. Both
  implementations agreed on reset and Ethernet MAC results for 15 synthetic trees, including malformed lengths,
  both reset spellings and invalid MAC addresses. Verify the actual firmware values on hardware.
- **Serial and radio.** A separate host comparison of the original and current port methods matched 15,360
  receive cases and 184,320 transmit decisions, including identical control characters, any-character restart,
  queue wrap and disabled transmission. The native owner still resets storage, controls interrupts and handles
  FIFO traffic. Radio reads retain one aligned native load per word and the native barriers.
- **Camera and Wi-Fi.** Borrowed data stays within one call. The C signatures are unchanged. Volatile reads
  cannot prevent capture slot reuse. Check [P076](issues/open/076-camera-frame-ownership.md) under load.
- **V3D and Metal.** V3D calls Rust directly with budget 255. Metal uses the same grid with 256. All
  [131,072 grid cases](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tests/graphics/grid_cases.h), 416 render lists and 1,838 draws matched. The offline
  suite passed with 131 simulated jobs. The [device comparison](../crates/graphics-metal/README.md#texture-allocation)
  matched 370 allocations including 496 mip levels across 20 workloads. Both implementations passed 34 Metal
  checks. All 29 shader hashes and both notice tests passed. Two signed ARM bundles matched byte for byte.
  Intel coverage ended at compilation and relocatable linking. The optional Rosetta package was absent.
- **Boot arguments.** Both encoders agreed on the two 4,096-byte records, serial slots and suffixes and ten
  rejections from the existing cases. In 32 additional command-line probes, all acceptance decisions matched.
  Two unreachable packer inputs produced different rejection text for an overflowing translated tree address
  and a tree length above `u32::MAX`. The [installer](../tools/prepare/prepare.py) fingerprints the new tool.
  All 36 fileset checks passed. The installer passed 25 and skipped one Rosetta check.

#### Skywalk and storage follow-up

**December 28, 2026 · `5ef3059` · macOS 27.3 (26C62) host, 26B131 target.** These changes extend the
`bbd3865` snapshot. No source moves or native reference removals were required.

| Phase and source | Rust owner | Reviewed | Host | Production | Pi | Retired |
| --- | --- | --- | --- | --- | --- | --- |
| 12 · RP1 | [Configuration and MSI](../crates/platform-rp1/src/controller.rs) and [service](../crates/platform-rp1/src/service.rs) | ✓ | Build | Synthetic | — | — |
| 14 · Board acquisition | [Properties](../crates/kernel-keystore/src/board.rs), [cache](../crates/kernel-keystore/src/ffi/identity.rs), [identity](../crates/kernel-keystore/src/identity.rs) | ✓ | Build | Synthetic and Darwin | — | — |
| 19 · Networking | [WPA2 station](../crates/driver-wifi/src/wpa2.rs), [authentication](../crates/driver-wifi/src/wpa2_auth.rs) and [Ethernet registry](../crates/driver-ethernet/src/registry.rs) | ✓ | Build | Station object and synthetic en0 link | — | — |
| 19 · CYW43455 firmware | [Windows and reset](../crates/driver-wifi/src/backplane.rs), [image transfer](../crates/driver-wifi/src/backplane_ffi.rs) and [WCL ranking](../crates/driver-wifi/src/apple_ffi.rs) | ✓ | Build | Synthetic link and station object | — | — |
| 19 · HVS lists and boot framebuffer | [Publication](../crates/driver-display/src/scanout_ffi/publication.rs), [swap requests](../crates/driver-display/src/scanout/submission.rs) and [mode selection](../crates/driver-display/src/modes/firmware.rs) | ✓ | Build | Synthetic and local links | — | — |
| 19 · SDIO2 and DAT1 | [Host](../crates/driver-wifi/src/sdio_host.rs), [mapping and ADMA2](../crates/driver-wifi/src/sdio_ffi.rs) and [interrupt](../crates/driver-wifi/src/dat1_ffi.rs) | ✓ | Build | Synthetic link | — | — |
| 19 · Monitor and planes | [DDC](../crates/driver-display/src/ddc.rs) and [HVS](../crates/driver-display/src/modes/hvs.rs) | ✓ | Build | Synthetic link | — | — |
| 19 · HDMI MMIO | [Register windows](../crates/driver-display/src/link_ffi/mmio.rs) | ✓ | Build | ARM64 link | — | — |
| 19 · WCL | [Delivery](../crates/driver-wifi/src/wcl_ffi.rs) and [notification order](../crates/driver-wifi/src/notifications.rs) | ✓ | Build | ARM64 object | — | — |
| 19 · HDMI modesets | [Transaction](../crates/driver-display/src/link_ffi/transaction.rs) | ✓ | Build | Synthetic link | — | — |
| 19 · Wi-Fi boot data | [Registry handoff](../crates/driver-wifi/src/boot_ffi.rs), [bounds and decoding](../crates/driver-wifi/src/firmware.rs) | ✓ | Build | Synthetic link | — | — |
| 19 · Skywalk RX and TX | [Ownership and assembly](../crates/driver-wifi/src/skywalk_packet.rs), [XNU packet access](../crates/driver-wifi/src/skywalk_ffi.rs) | ✓ | Build | Synthetic inspection | — | — |
| 19 · [Skywalk packet rings](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/wifi/wifi_native_skywalk.hpp) | [driver-wifi](../crates/driver-wifi/src/skywalk.rs) | ✓ | ✓ | ✓ | — | — |

The [native adapter](../crates/driver-wifi/native/apple_skywalk.hpp) sends a copy of the ring indices under
the endpoint lock. Rust keeps one slot free, selects the next occupied category and skips rejected categories.
Only native code loads packet pointers and queries flow control for a non-null candidate. It retains packet
ownership across retries. A temporary comparison matched all 1,296 combinations of empty, null and occupied
fronts with four blocking bits, including callback order, plus 65,536 push and drain iterations.

The first freestanding build pulled in `panic_bounds_check` and `rust_begin_unwind` through the variable
priority index. The object gate rejected it. Checked lookup removed both dependencies. Both new by-value
entry points survived the full 26B131 link. Verify concurrent submission while the worker transmits outside the
lock, then exercise congestion, retries and reconnect on the Pi.

| Existing native case | Direct Rust coverage | Native coverage retained |
| --- | --- | --- |
| [SDHCI](https://github.com/nikhil-pandey/pectin/blob/844f343917ed950db0ee229b1a8a35eac318ea21/tests/drivers/sdhci_host_test.cpp) · `a4e443e` | [3 tests](../crates/driver-sdhci/src/transfer/tests.rs) cover 1,444,365 clock requests, 4,096 CSD v1 sizes, two larger capacities and five transfer commands. | ADMA, callbacks and recovery |
| [NVMe](https://github.com/nikhil-pandey/pectin/blob/844f343917ed950db0ee229b1a8a35eac318ea21/tests/drivers/nvme_host_test.cpp) · `a4e443e` | [3 tests](../crates/driver-nvme/src/tests.rs) cover command words, doorbells, all 65,536 statuses, 4,096 page offsets and list limits. | Queue wrap, retries and ABI callers of `pectin_nvme_request_pair` and `pectin_nvme_create` |
| WPA2 · `f64185cc` | [Three association cases](../crates/driver-wifi/src/tests/wpa2.rs) | Firmware exchange and association timing |
| Board identity · `5d9d7a42` | [Six input groups](../crates/kernel-keystore/src/identity/tests.rs) and [three existing SHA-256 vectors](../crates/kernel-keystore/src/sha256.rs) | Board mailbox and persistent storage |
| AIR · `6d8e3a70` | [Instructions](../crates/graphics-air/src/nir/instruction.rs), [module](../crates/graphics-air/src/nir/module_workload.rs), [unordered operations](../crates/graphics-air/src/nir/passes/unordered.rs) and [workgroup checks](../crates/graphics-compiler/src/pipeline_test/partial_groups/mesa.rs) | Serialized shader and device comparisons |
| SDIO2 · `db5d1616` | [Card and register model](../crates/driver-wifi/src/tests/controller.rs), [CIS and EROM publication](../crates/driver-wifi/src/tests/sdio.rs) | Voltage, transfer and interrupt traces on the reference Pi |
| WCL · `b0ef3e73` | [Channels, join and scan delivery](../crates/driver-wifi/src/tests/wcl.rs) | Native association and command gate |
| KMS · `b9ab399f` | [Admission, DVI, SCDC and mailbox](../crates/driver-display/src/tests/kms/admission.rs) | Display hardware and dual screens |
| SDIO · `ff98ba3d` | [Station frames](../crates/driver-wifi/src/tests/frames.rs), [descriptor, reports and control](../crates/driver-wifi/src/tests/protocol.rs) | Radio upload, native association and scan results |
| HDMI · `8f19ba29` | [Timing and mode changes](../crates/driver-display/src/tests/kms/timings.rs), [poll histories](../crates/driver-display/src/tests/kms/waits.rs) | Real lock, shared caller state, SCDC and mailbox transport |
| Skywalk · `f44f76ea` | [Queue order](../crates/driver-wifi/src/tests.rs), [packet delivery, retries and cleanup](../crates/driver-wifi/src/tests/skywalk.rs) | Live packet pool, segment mappings and completions |

At `5ef3059` all three Bazel profiles passed 250 targets with test result reuse disabled. The 750 executions
included 84 lint and format targets, 12 unit targets with 43 Rust tests and 154 external targets per profile.
All 31 optimized freestanding targets passed. The native sanitizer scope is unchanged. The 27 standalone
driver scripts and the local Wi-Fi workloads passed. The synthetic driver used 494,212 bytes of code.

The full driver used 526,056 bytes of code, 76,756 read-only bytes and 25,232 writable bytes including BSS.
The 27 objects referenced 483 ABI names before final linking. The linked driver retained 480 Rust functions
and the Ethernet data array, with 793 direct branch sites. Two builds produced identical driver ELFs and
kernelcaches. Both signed ARM slices passed verification against 18,897 signature records.

**Phase 0 · `07b91af`.** The [synthetic object check](issues/fixed/078-wifi-object-coverage.md) now covers
all 85 Rust Wi-Fi and radio exports in a separate file. The synthetic link uses 46 and the native configuration
uses 81. Both driver ELFs and the production kernelcache remained byte-identical to their respective
`5ef3059` outputs. Signature verification passed again. The hosted LLVM 22 run remains pending.

**Separate hardware observation.** The running 4 GB Pi 5 reported 26B131 over SSH, an APFS root on SD,
two USB controller entries, WindowServer and loginwindow. The installed kernel predates this change.
This observation does not verify input, rendered output or any port at `5ef3059`.

### Graphics, drivers and boot image

**December 28, 2026, through `338cbcf`.** These changes extend the earlier maps. The comparison sources remain
available. The Python tree edits moved to a [host reference](../crates/tools-device-tree/reference.py).
Each row covers the listed operations only. A dash means the Pi check or retirement is pending.

| Phase and revision | Source operation | Rust owner | Reviewed | Host | Production | Pi | Retired |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 7 · `2f3b252` | [Compositor surface damage](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/graphics/compositor/stage_damage.inc) | [graphics-compositor](../crates/graphics-compositor/src/damage.rs) | ✓ | ✓ | ✓ | — | — |
| 13, 17 · `a0ed750` | [Expansion declarations](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/platform/bcm2712/rp1_targets.hpp) and [target collection](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/storage/boot_device.cpp) | [driver-storage](../crates/driver-storage/src/firmware/target.rs) | ✓ | ✓ | ✓ | — | — |
| 14 · `a9e31aa` | [Journal reads, swaps and erasures](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/kernel/runtime/nvstore_ean.cpp) | [kernel-keystore](../crates/kernel-keystore/src/journal.rs) | ✓ | ✓ | ✓ | — | — |
| 20 · `2f3b252` | [Metal device](../graphics/metal/device.m) descriptor checks and texture views | [graphics-metal](../crates/graphics-metal/README.md#descriptor-checks-and-texture-views) | ✓ | ✓ | ✓ | — | — |
| 21 · `398f60b` | [Image layout](../kernel/image.py), transfer instructions and streaming | [tools-image-builder](../crates/tools-image-builder/src/layout.rs) | ✓ | ✓ | ✓ | — | — |
| 21 · `338cbcf` | [Apple tree](../platform/device-tree/appledt.py), [USB bridge](../platform/device-tree/usb_bridge.py) and [packer edits](../kernel/pack.py) | [tools-device-tree](../crates/tools-device-tree/README.md) | ✓ | ✓ | ✓ | — | — |

#### Direct Rust tests and FFI

The following 28 cases reuse existing workloads. Their native and Python counterparts remain independent checks.

| Workload | Rust cases | Other coverage retained |
| --- | --- | --- |
| Display and scanout · `2d72cac` | [5 mode](../crates/driver-display/src/tests.rs) and [5 scanout](../crates/driver-display/src/scanout/tests.rs) cases cover candidate lists, timings, storage, 16,777,216 blends, 3,557,376 sample positions, 1,467 cursor clips and nine flip schedules. | [Hot-plug](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/drivers/hotplug_host_test.cpp), [HDMI notifications](../crates/driver-display/src/tests/kms/admission.rs) and [scanout callers](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/drivers/scanout_host_test.cpp) |
| GPU · `2d72cac` | [8 cases](../crates/driver-gpu/src/tests.rs) cover 4,096 page splits, rollback, releases, quota and overlap checks, completion history, reset retries and tile quarantine. | [Native handles, 24,000 slot reuses, guard writes and callbacks](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/drivers/gpu_host_test.cpp) |
| Image · `398f60b` | [3 additional cases](../crates/tools-image-builder/src/tests.rs) cover empty and unaligned payloads, reservations and transfer limits. | [Python image and ABI cases](../tests/test_fileset.py) and final image verification |
| Tree · `338cbcf` | [5 tree](../crates/tools-device-tree/src/tree/tests.rs) and [2 USB](../crates/tools-device-tree/src/usb/tests.rs) cases cover padding, serial offsets, duplicate siblings, removal, mapping and frame checks. | [Tree](../tests/test_tree.py), [bridge](../tests/test_apple_usb.py) and [runtime](../tests/runtime.py) checks |

At `338cbcf`, five display exports served native tests. [The changes through `ee0ab1a`](#driver-interfaces-at-ee0ab1a)
kept `pectin_display_same_id` and dropped `pectin_scanout_{channel,over,span,set}`. All 22 GPU imports had production
callers. The firmware tree walk collected I²C and SPI properties directly, suppressed duplicates and
initialized each 80-byte record. Moving the decoder from `platform-rp1` removed the visitor and
`pectin_rp1_target`. Native code still maps the tree, parses UUIDs
and allocates and frees records. Both paths passed 47 boot cases and the header checks with five trees.

Rust returns read, swap and erase plans under the existing journal lock. The native caller copies bytes and
commits changes before publication. Both paths passed 84 checks. A temporary native ASan/UBSan comparison
matched 312 reads, 13 swaps and 13 erasures per implementation across four disk images. It covered padding,
missing and equal keys, short writes, rename failures and recovery with simulated descriptors. Actual persistence
and restart still require hardware.

#### Graphics and boot comparisons

- The [damage adapter](https://github.com/nikhil-pandey/pectin/blob/c348f3dbb68e5a698d06255d1c2c2269166ba93f/crates/graphics-compositor/native/damage.h) keeps the native lock and table storage.
  Five exports cover admission, invalidation, region and triangle updates and consumption. The same
  [fixture](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/graphics/test_damage.c) passed through C and Rust. Eviction and overflow beyond 96
  rectangles remain outside its coverage.
- Both Metal branches passed 34 host checks each. Ordered traces matched across 21 workloads, including 763
  descriptor calls, 384 size checks and 25 view requests. Eight views were refused, three reused the texture
  and 14 created views spanning 22 mip levels. [P079](issues/fixed/079-metal-view-ranges.md) records the
  checked range arithmetic. The Intel slice compiled and linked relocatably with seven Metal imports.
  Intel runtime, WindowServer and GPU execution remain unverified.
- A local layout comparison matched 18 accepted and nine rejected inputs, including mailbox limits, zero fill,
  transfer assembly and preservation of an existing output. Python still publishes the completed file atomically.
- At a fixed seed, the production tree matched all 74,032 bytes and 816 properties. Another 48 combinations of
  memory, identities, RTC, HEVC, Wi-Fi and RAM disk settings matched all 39,120 indexed locations, tree bytes,
  serial offsets and removal flags. [P080](issues/fixed/080-tree-placeholder-budget.md) covers discarded values.
  Duplicate HEVC providers retain the original clean exit. Rust rejects truncated property data and missing
  final padding that Python silently shortened or restored. The 82,917,184-byte boot images matched outside
  the independently generated 256-byte `/chosen/random-seed`.

#### Validation at 338cbcf

On Apple silicon, all **257 targets passed in each of the default, release and native sanitizer profiles** with
test result reuse disabled. Each run comprised 43 Clippy, 43 rustfmt, 15 Rust unit and 156 external targets,
including separate C and Rust damage runs. The 771 executions include repeated workloads. Native ASan and UBSan
cover the callers. Rust instrumentation remains open. All 31 optimized freestanding targets built successfully.
Locked offline Cargo metadata listed 43 packages. The installer passed 25 checks and skipped one without Rosetta.

The first full build exposed a compiler-generated copy using XNU's reserved register `x18`. Reusing the bounded
field copy passed the object check. Keep the inspection while the compiler warns about `+reserve-x18`. The
synthetic build used 495,332 bytes of code. The full 26B131 driver used 527,144 bytes of code, 76,700 read-only
bytes and 25,232 writable bytes including BSS. Across 27 driver objects, 485 referenced ABI names yielded
482 linked Rust functions, one Ethernet data array and 795 direct branch sites. These counts exclude callbacks.

The notices, fileset, boot, HEVC, graphics, Metal, driver and Wi-Fi suites passed, including all 27 driver scripts.
The driver ELF and kernelcache matched across local builds. Both signed ARM Metal slices passed verification
against 18,897 signature records. The hosted synthetic job, 8 GB Pi 5 checks and reference retirement remain open.

### Installer, firmware, CPU and Metal transfers

**December 28, 2026 · `a3ce293` · macOS 27.3 (26C62) host and 27.2.1 (26B131) target.** The original
comparisons remain available. The production column covers the named operations only. A dash is pending.

| Phase and revision | Source operation | Rust owner | Reviewed | Host | Production | 8 GB Pi | Retired |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 9 · `a3ce293` | [FlagM](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/kernel/translation/flagm.h), [rounding](https://github.com/nikhil-pandey/pectin/blob/df9f083f16d422a6e9317b9756ff7773773eb7fa/kernel/translation/rounding.h), [translated flags](https://github.com/nikhil-pandey/pectin/blob/df9f083f16d422a6e9317b9756ff7773773eb7fa/kernel/translation/x86_float.h), [scalar extension](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/scalar.h) and [interrupt ownership](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/gic.h) | [kernel-el1 arithmetic](../crates/kernel-el1/src/arithmetic.rs) and [IRQ policy](../crates/kernel-el1/src/irq.rs) | ✓ | ✓ | ✓ | — | — |
| 11 · `2630eb8` | [VideoCore mailbox](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) sample aggregation and frequency residency | [driver-power load](../crates/driver-power/src/dvfs.rs) and [rail snapshot](../crates/driver-power/src/pmic.rs) | ✓ | ✓ | ✓ | — | — |
| 12 · `2630eb8` | [Firmware versions and mode registers](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/platform/bcm2712/sysinfo_pi5.cpp) | [platform-bcm2712](../crates/platform-bcm2712/src/firmware.rs) | ✓ | ✓ | ✓ | — | — |
| 20 · `849e5f0`, `7298e20` | [Texture transfers](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/metal/transfer.h) and [device blits](../graphics/metal/device.m) | [graphics-metal](../crates/graphics-metal/src/transfer.rs) | ✓ | ✓ | ✓ | — | — |
| 21 · `000f4ee` | [Empty CHRP v2 bank](../platform/device-tree/nvram.py) in both chosen-node properties | [tools-device-tree](../crates/tools-device-tree/src/nvram.rs) | ✓ | ✓ | ✓ | — | — |
| 21 · `de3e313` | [Per-drive boot settings](../tools/prepare/layout.py) for source-based installations | [tools-installer](../crates/tools-installer/README.md) | ✓ | ✓ | ✓ | — | — |

#### Direct cases and native interfaces

The 14 additional Rust tests bring the total to 85. Keep the native fixtures for interface and caller behavior.

| Existing workload | Direct Rust coverage | Retained boundary |
| --- | --- | --- |
| [Journal](../crates/kernel-keystore/src/nvstore_host.rs) · `bdb1bb8` | [5 cases](../crates/kernel-keystore/src/journal/tests.rs) cover saves, reboot, successive power loss, interrupted writes, corruption and legacy metadata. | Both native paths passed 84 checks each. Provider, descriptors and board binding remain native. Erase lacks a tracked direct case. |
| [Header tree](https://github.com/nikhil-pandey/pectin/blob/d3a24cc5613bc547845a15ab4863f06f45ec79c8/tests/drivers/header_tree_test.cpp) · `99375ef` | [4 cases](../crates/platform-rp1/src/firmware/header/tests.rs) cover interrupt routes, default and enabled buses, console settings and conflicts. | The [property trait](../crates/platform-firmware/src/lib.rs) borrows values from either a fixture or the native lookup. Keep physical mappings and actual console routing native. |
| [Boot device](../tests/drivers/run_bootdev_tests.sh) · `99375ef` | [1 case](../crates/driver-storage/src/firmware/tests.rs) checks collected I²C and SPI targets after releasing the source bytes. | Native node allocation, UUID parsing and boot selection integration |
| [Hot-plug](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/drivers/hotplug_host_test.cpp) and [scanout](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/drivers/scanout_host_test.cpp) · `89722ee` | [EDID identity](../crates/driver-display/src/tests.rs) and [tint](../crates/driver-display/src/scanout/tests.rs) cover invalid headers, comparisons, stale frames, redraw timing and mirrored IDs. | Native display and swap callbacks |
| [Installer](../tools/prepare/test_prepare.py) · `de3e313` | [2 cases](../crates/tools-installer/src/tests.rs) read the real command line and firmware templates. | Python orchestration, file-backed checks and the Swift drive interface |

- **Removed.** The unused `pectin_rp1_supports_msi` wrapper had no production import. Rust still checks MSI
  support internally. The EL1 binding count fell from 18 to 14 after removing `el1_flags`, `el1_extend_load`,
  `el1_claim_locally` and `el1_owner_of`. The [six hosted exports](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/crates/kernel-el1/src/host.rs)
  serve the C comparison programs and are excluded from the kernel.
- **Host only.** At `a3ce293`, native tests branched to `pectin_display_same_id` and
  `pectin_scanout_{channel,over,span,set}`. The two host executables contained 24 direct call sites in total.
  Neither driver configuration imported these names. The freestanding archive omitted the five exports.
- **Production.** The 27 driver objects referenced 486 Rust ABI names. The final driver retained 483 Rust
  functions and the Ethernet data array, with 796 direct branch sites. These counts exclude EL1, the Metal
  plug-in, indirect calls and runtime frequency. New bulk operations still need a native interface.

#### What the comparisons established

- **CPU.** Each arithmetic branch matched the Mac on 6,258,000 flag and rounding instructions. The platform
  workload checked interrupt ownership and scalar extension. Rosetta covered 40,000 translated AXFLAG
  comparisons, 396,576 marks and 118 replacements. The complex and x86 floating-point suites still exercise
  native code. All four [QEMU workloads](../tests/cpu/run.py) passed. EL1 used 15,552 bytes plus 380 bytes
  of coherency code, leaving 452 bytes in the 16 KiB allocation. Dispatch remained 40 bytes. Assembly,
  register access and fault handling retain their existing interfaces.
- **Firmware.** Temporary optimized and native ASan/UBSan comparisons matched 236,626 register reads,
  45,124 version string results, 65,536 CPU windows and 2,075 rail publication traces per configuration.
  Inputs came from tracked examples and generated variations. The 14-entry snapshot increased the compiled
  `sample_rails` stack frame from 112 to 544 bytes. Verify stack use, raw replies, clocks and rail readings
  under load. The running 4 GB Pi supplied only a processed firmware version on an older build.
- **Metal.** Both branches passed 3,360 transfer boxes and 34 signed host checks each. The
  [259 ordered trace records](../crates/graphics-metal/README.md#texture-transfers) matched after the
  [range correction](issues/fixed/081-metal-blit-ranges.md). The Intel relocatable link resolved all 14
  Metal imports. No Intel application or successful physical GPU copy was exercised.
- **Installer.** Rust matched 277 outputs and errors before switching the caller. The comparison included
  all logging modes, UART and HDMI conflicts, board filters, fan settings and line endings. Explicit
  `--runtime` installations still use the toolchain-independent Python renderer. Both prebuilt file checks
  passed with host builds disabled. All 11 Swift checks and 25 Python checks passed. One Python check skipped
  because the Rosetta package was absent. No physical drive or privileged installation was used.
- **Image.** Both 16 KiB bank copies matched the Python generator before and after integration. At a fixed
  seed the production tree matched all 74,032 bytes and 816 property entries. All 48 variants matched at
  39,120 locations. Two local builds produced identical EL1 binaries, driver ELFs and kernelcaches. The
  82,917,184-byte boot images differed only at the fresh 256-byte random seed. Both ARM Metal signatures
  verified against 18,897 records.

#### Validation at a3ce293

All **266 targets passed in each of three Bazel profiles** with test result reuse disabled. The 798 executions
comprise 44 Clippy, 44 rustfmt, 18 unit and 160 external targets per profile. This includes the existing
[CPU arithmetic](../tests/cpu/BUILD.bazel) and [Metal transfer](../tests/graphics/BUILD.bazel) comparisons.
Locked offline Cargo metadata listed 44 packages. All 31 optimized freestanding builds passed.

In the sanitizer profile the scanout, CPU arithmetic and transfer executables referenced ASan and UBSan.
Their Rust archives contained no corresponding imports. The pinned stable compiler rejects
`-Zsanitizer=address`. Keep recording sanitizer coverage by language. The
[reserved register warning](issues/open/082-reserved-register.md) remains open.

The notices, fileset, boot, HEVC, graphics, Metal, driver and Wi-Fi suites passed, including 27 driver scripts
and the native Wi-Fi ABI check. The full driver used 527,560 bytes of code, 76,796 read-only bytes and 25,232
writable bytes including BSS. The local synthetic link used 495,716 bytes of code. No hosted Actions run was
available for the revision. Only the 4 GB board was configured. No installation, restart or retirement occurred.

### Partition maps, render attachments and driver events

**December 28, 2026 · `f9007ad` · macOS 27.3 (26C62) host and 27.2.1 (26B131) target.**
The baseline for these changes is `1c256e0`. The comparisons remain in place. The checks below used a Mac,
QEMU, regular files and simulated driver inputs. No drive was installed and no Pi ran this build.

| Phase and change | Source operation | Rust owner | Reviewed | Host | Production | Pi | Retired |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 9 · `f9007ad` | [Scalar](https://github.com/nikhil-pandey/pectin/blob/df9f083f16d422a6e9317b9756ff7773773eb7fa/kernel/translation/x86_float.h) and [complex](https://github.com/nikhil-pandey/pectin/blob/df9f083f16d422a6e9317b9756ff7773773eb7fa/kernel/translation/complex_float.h) decode, operands and results | [float.rs](../crates/kernel-el1/src/float.rs) and [complex.rs](../crates/kernel-el1/src/complex.rs) | ✓ | ✓ | ✓ | — | — |
| 11 · `ec66bfa` | [Fan polling](https://github.com/nikhil-pandey/pectin/blob/52d928b246d40f49f6d92a7e8b60c626a6ea7a7b/drivers/sensors/fan_rp1.cpp), invalid samples, feedback and duty application | [driver-sensors](../crates/driver-sensors/src/fan.rs) and [shared clock hysteresis](../crates/platform-firmware/src/lib.rs) | ✓ | ✓ | ✓ | — | — |
| 13 · `6525808` | [GPIO interrupt](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/gpio/edges.hpp) counters and [collection](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/gpio/header.cpp) | [driver-gpio](../crates/driver-gpio/src/events.rs) | ✓ | ✓ | ✓ | — | — |
| 20 · `b9e2384` | [Application render-pass setup](../graphics/metal/device.m) | [graphics-metal](../crates/graphics-metal/src/attachment.rs) | ✓ | ✓ | ✓ | — | — |
| 21 · `2947bad` | [Source installer partition map](../tools/prepare/layout.py) | [tools-installer](../crates/tools-installer/src/gpt.rs) | ✓ | ✓ | ✓ | — | — |

#### Workloads and native boundaries

- **CPU.** Both implementations matched the Mac on 14,400,000 scalar results with the same 6,139 underflow
  flag differences. Each matched 4,288,000 complex and widening results across 134 forms and checked 114
  reserved encodings. The hook workload checked 396,576 marks and 118 replacements. All four QEMU workloads
  passed. The [EL1 adapter](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/kernel-el1/native/el1_bindings.c) fell from 14 to ten C functions.
  Rust calls `x86_run` and `vector_run` directly while native assembly preserves live register state.
  [Ten comparison exports](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/crates/kernel-el1/src/host.rs) are hosted only. EL1 uses 15,488 bytes plus 380
  for coherency, leaving 516 of 16,384 bytes. Dispatch remains 40 bytes in a separate area.
- **Power and cooling.** At `2ea5938`, ten [governor and rail cases](../crates/driver-power/src/tests.rs)
  moved into direct Rust coverage, including two million seeded steps. The [native caller](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/drivers/cpu_dvfs_host_test.cpp)
  checked nulls, output buffers, formatting and ABI layout. The C++ mailbox comparison used `pectin_dvfs_load`.
  The fan and mailbox share one Rust thermal decision. The freestanding sensor object omits
  `pectin_fan_{trips_update,sample,filter,slew}`. The original, comparison and Rust polls matched 131,072
  simulated traces each, including 40,802 PWM writes, 17,431 invalid temperatures and 16,384 polls without PWM.
  Five firmware trees and the modified fan fixtures passed. Native code holds the lock and handles registers.
- **GPIO.** Optimized and native sanitizer comparisons matched 34,720 simulated collection traces each,
  including 32,928 with an initial interrupt. The comparison covered counters, replies, wait results and ordering
  across all 28 pins. The native driver retains lock and register operations, wait addresses and wakeups.
- **Metal.** The original, native comparison and Rust branches matched 366 ordered records, including 293
  attachment slots, 39 image selections and 34 pass summaries. The uninstrumented signed Rust bundle passed
  34 checks. The Intel relocatable link resolved 17 imports. Objective-C retains textures and owns submission.
  [P083](issues/open/083-metal-attachment-layers.md) tracks inherited layer-count arithmetic. Recheck on hardware.
- **Installer.** Fixed UUIDs yielded 2,060 identical primary and backup GPT pairs, 8,240 partition records and
  six matching size rejections. Six file-backed assemblies matched all 42 planned writes. Source tool failure
  stopped preparation. Explicit `--runtime` used the Python implementation without invoking the build tool.
  [Publication checks](rust-host-tools.md#image-layout-and-device-tree) preserved the prior file on interrupted
  or rejected writes. The parent still controls replacement. Swift retains consent, device access and read-back.

#### Validation at f9007ad

All **271 targets passed in each of default, release and sanitizer** with test result reuse disabled.
The 813 executions repeat 44 Clippy, 44 rustfmt, 19 unit and 164 external targets per profile.
All 31 optimized freestanding targets built. The scalar, complex and fan executables imported both ASan
and UBSan in the sanitizer profile. The Rust EL1 and sensor archives imported neither. Rust instrumentation,
[the x18 warning](issues/open/082-reserved-register.md) and hosted CI verification remain open.

Notices, fileset, boot, HEVC, graphics, Metal, 27 driver scripts, Wi-Fi and the native station ABI check passed.
The full driver used 527,528 code bytes, 76,796 read-only bytes and 25,232 writable bytes including BSS.
The synthetic link used 495,684 code bytes. The driver objects provided 486 selected Rust ABI names. The final
driver retained 483 functions and one data array with 795 direct branch sites to those functions.
These counts exclude indirect calls, the Metal plug-in and EL1.

Both builds verified two Metal slices against 18,897 signature records. EL1, driver ELF and kernelcache bytes
matched. Only the fresh random seed differed in the 82,917,184-byte boot images. The device tree and property
index matched the Python reference in 48 variants with 39,120 locations. Both 16 KiB CHRP v2 values matched.
Swift passed 11 installer cases. Python passed 25 and skipped the Rosetta package check because the input
was unavailable. Intel application execution, physical GPU results and 8 GB Pi verification remain open.

### Continuous retirement and direct Rust calls

**December 28, 2026 · `9c4c52b` to `ee0ab1a` · macOS 27.3 (26C62) on Apple silicon · 27.2.1 (26B131) target.**
The [baseline](rust-retirement.md#baseline-at-9c4c52b) identified three mixed C files, 32 comparisons and
three dormant implementations. All 38 originals remain in place. The [FFI inventory](rust-ffi.md) records
the previous callers. The [dependency changes](rust-retirement.md#dependency-changes) identify what still
uses each interface. A retired test bridge does not sign off the driver or device it helped exercise.

| Phase and change | Operation and original source | Current owner and remaining boundary | Reference Pi |
| --- | --- | --- | --- |
| 2, 4 · `861b610` | [HEVC output sizes](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/drivers/video/hevc_layout.c) | [VideoToolbox](../crates/hevc-videotoolbox/src/engine_kernel.rs) calls [Rust layout](../crates/hevc-layout/src/lib.rs) directly. The [kernel service](../drivers/video/hevc_service.cpp) still used all three `hfe_*` exports at that revision. | Pending |
| 4 · `921ef33` | [Provider](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/media/hevc/src/provider.c) session calls | [Rust provider](../crates/hevc-videotoolbox/src/provider_ffi.rs) calls the engine, software session and SAND converter directly. [Native class records](../crates/hevc-videotoolbox/native/provider_spi.c) retain framework callbacks. | Pending |
| 5 · `863479a` | [Offline V3D](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/v3d/mfv3d_offline.c) | [Rust simulator](../crates/graphics-v3d/src/offline.rs) supplies the [callback ABI](../graphics/v3d/mfv3d_offline.h). The original simulator has no remaining build consumer. | N/A |
| 5 · `39e83ec` | [Device teardown](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/graphics/v3d/mfv3d_device.c) | [Rust device](../crates/graphics-v3d/src/device_ffi.rs) frees the [shader cache](../crates/graphics-v3d/src/shader/sys.rs) before compiler destruction. Only [device parity](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/graphics/device_mesa.c) needs the native stub. | Pending |
| 5, 8 · `ee0ab1a` | [GPU diagnostic](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tools/graphics/gpu_test/gpu_test.c) buffers and transfers | [Rust device harness](../crates/tools-gpu-test/src/ffi/device.rs) uses [V3D directly](../crates/graphics-v3d/src/diagnostic.rs). Signal recovery, Mesa records and command decoding remain native. | Pending |
| 9 · `af8a591` | [Host conversion](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/host.c) | [Converter](../crates/tools-cpu-translate/src/main.rs) and [kernel-a76](../crates/kernel-a76/src/lib.rs) use kernel image rules. [Four stdio helpers](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/tools-cpu-translate/native/host_abi.c) retain stream semantics. | N/A |
| 9 · `af8a591` | [Application instruction selection](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/a76.h) | [EL1](../crates/kernel-el1/src/shim.rs) calls the same Rust library with application rules. [Nine native bindings](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/kernel-el1/native/el1_bindings.c) supplied GIC, vector, kept-slot, flag-site and scalar access at this revision. | Pending |
| 13 · `fb9ba98` | [DesignWare timing](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/drivers/i2c/designware.hpp) | [Header transactions](../crates/driver-i2c/src/transaction.rs) compute timing directly under the existing lock. [Camera setup](../crates/driver-camera/native/rp1.hpp) retains the timing import. | Pending |
| 18 · `85db49b` | [Mailbox mode assembly](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) | [Rust timing list](../crates/driver-display/src/modes/edid.rs) owns ordering, preference, duplicate handling and rate synthesis. The native caller retains raw block traversal, storage and I/O. | Pending |

#### Host comparisons and retired dependencies

- **CPU.** Each A76 mode matched the [original](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/a76.h) on 83,886,080 encodings and
  10,698,752 words from the 26B131 kernel. The [platform test](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/cpu/platform.c) uses a new hosted
  entry point, bringing [hosted EL1 exports](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/crates/kernel-el1/src/host.rs) from ten to eleven.
  All four [QEMU workloads](../tests/cpu/run.py) passed. EL1 used 15,552 bytes plus 380 for coherency, leaving
  452 bytes in 16 KiB. Dispatch used 40 bytes separately.
- **Host converter retired.** The original and Rust converters agreed on 16 input lengths including partial blocks,
  read and write errors and inherited SIGPIPE behavior. After four release adjustments, the freshly translated
  81,674,240-byte image matched the [pinned 26B131 digest](../kernel/interfaces/26B131.json). The
  [kernel builder](../kernel/build.py) selects Rust. No build tool, installer or production caller selects
  `host.c`. This operation ends at the output stream on the Mac.
  Pi verification is **N/A** for conversion. Boot, live exception handling and application translation remain open.
- **HEVC.** [Rust sizing](../crates/hevc-layout/src/tests.rs) checked 7,776,251 calls. The
  [native workload](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/hevc/layout.c) also checks a null output. The ARM bundle dropped the separate
  command archive and the C engine comparison now links the original C layout. Separate
  [C](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/hevc/contexts.c) and [Rust](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/crates/hevc-decoder/src/contexts.rs) emitters matched all
  491,520 bytes from 1,536 CABAC cases. [Make](../Makefile) verified the unchanged digest on Rust output.
  The `pectin_test_contexts` bridge is gone. Decoder layout assertions and CoreVideo surface checks remain.
- **Provider.** The ARM64 provider archive retained 11 `mhp_*` definitions and dropped nine `mhe_*` names,
  six `mhs_*` names and `sand_convert`.
  The [session tests](../crates/hevc-videotoolbox/BUILD.bazel) retain these 16 names. The
  [scripted provider](../crates/hevc-videotoolbox/src/provider_test.rs) still imports them. The nine
  VideoToolbox targets passed in all three profiles. Provider parity matched five registrations, three
  engines, two submissions and eleven emissions. Engine parity matched 165 emissions, 161 software submissions,
  eight simulated hardware jobs and 38,021 bytes. Check [format reentry](issues/open/050-hevc-format-reentry.md)
  and live teardown separately.
- **V3D simulator retired.** The [last Bazel caller](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/graphics/offline_parity.c) now checks the
  [Rust callbacks](../crates/graphics-v3d/src/offline_ffi.rs) against expected records. The same fixture
  passed separately with each implementation in all three profiles. It checked both simulated revisions,
  1,024 buffer slots, reuse and overflow, and 2,048 submissions plus rejection on each of three queues.
  With the same C launcher, the backends matched 11 command dumps without AIR and 12 with AIR, plus both
  logs. The simulation submits nothing to a GPU, so the Pi check is **N/A**. The live diagnostic uses IOKit.
- **GPU diagnostic.** The [tool archive](../crates/tools-gpu-test/BUILD.bazel) embeds the Rust backend.
  The [launcher](../crates/tools-gpu-test/native/build.sh) links four V3D adapters without a second copy of
  the backend. Direct calls replaced six C imports and two wrappers for mapping and TFU submission.
  Of the six, only `mf_bo_create` and `mf_bo_destroy` remain in the executable for the native signal probe.
  Combining the two archives kept all 112 C ABI definitions and reduced external imports from 226 to 224.
  Both launchers produced identical logs and command dumps before and after this change. Runs without AIR
  matched 7,772 bytes and 11 dumps. Runs with an explicit AIR path matched 8,744 bytes and 12 dumps.
  The [independent decoder](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/graphics/command_decoder.c) still checks the commands.
- **V3D and Metal.** At `39e83ec`, production V3D archives defined 107 `mf_*` and `pectin_*` names on ARM64
  and Intel, down from 112 on ARM64. Four [shader helpers](../crates/graphics-v3d/src/shader/nir/prepared_test.rs)
  now link only into the [cache workload](https://github.com/nikhil-pandey/pectin/blob/2380d8a49de09b0d23792dacfe4c5f9d0801a72c/tests/graphics/test_prepared.c). Direct teardown removed
  `mf_shader_cache_free` from the production ABI.
  At `75a45bc`, a [Rust slice case](../crates/graphics-metal/src/slice/tests.rs) replaced three test exports.
  The [C++ SDK check](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/metal/test_slice.cpp) validated 11 shared words. Both converters produced
  identical 32,090,352-byte outputs. The [old test header](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/metal/slice_rust.hpp) is dormant.
- **Drivers.** Removing the I²C timing callback reduced the [callback record](https://github.com/nikhil-pandey/pectin/blob/e41c679f664c777546f410b1e15c24f3cb9585fd/crates/driver-i2c/native/transaction.hpp)
  from 48 to 40 bytes. Optimized and native sanitizer comparisons each matched 4,786 transfers and 3,332,165
  ordered events. At `2ee8a6b`, [power](../crates/driver-power/src/tests.rs), [RTC](../crates/driver-rtc/src/tests.rs)
  and [sensor](../crates/driver-sensors/src/fan/tests.rs) workloads dropped 15 helper exports and the RTC
  constants array. All 54 remaining hosted names have driver callers. Native fixtures still exercise real
  interfaces, record layouts, mailbox traffic, firmware trees and invalid arguments.
- **Display.** The original, C++ comparison and Rust paths matched 6,000 complete simulated mode lists on two
  ports, 20 cases around the strict 300 mHz merge threshold and 64 CVT reduced-blanking timings. Six
  [native entry points](../crates/driver-display/native/edid_modes.hpp) accept copied values or synchronous
  borrows. The port copies 28-byte timings by field. The full object check also caught a 36-byte AVI copy
  that used XNU's reserved x18. Inlining [the image builders](../crates/driver-display/src/link.rs) at `2d23b15`
  fixed [P085](issues/fixed/085-display-copy.md). All nine output words and return values matched in 4,096 cases.
  [P082](issues/open/082-reserved-register.md) remains open for the compiler warning.
- **Installer.** At `97b4508`, the [runtime key](../tools/prepare/prepare.py) excluded 82 native files and
  five Rust test sources by exact path. These include all 34 previously hashed non-production C originals.
  All 466 traced runtime inputs remained covered. The sixth Rust exclusion covers only the
  [standalone diagnostic module](../crates/graphics-v3d/src/diagnostic.rs). After `2eb1cd0`, editing the
  [Wi-Fi linker script generator](issues/fixed/084-wifi-generator-key.md) changed the key with Intel enabled and disabled.
  Reverting the edit restored each value. The generated 26B131 linker script matched byte for byte.

#### Driver interfaces at ee0ab1a

Using the [same symbol and branch filters](rust-ffi.md#reproduce-the-inventory) as at `9c4c52b`, compare
the 27 Rust driver objects with their native callers. Each pair shows **`9c4c52b` → `ee0ab1a`**.

| AArch64 build | Native imports from Rust | Linked functions | Linked data | Direct branch sites | Code bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full 26B131 with native Wi-Fi | 486 → 492 | 483 → 489 | 1 → 1 | 795 → 801 | 527,528 → 528,040 |
| Local synthetic driver | 451 → 457 | 450 → 456 | 1 → 1 | 722 → 728 | 495,684 → 496,196 |

The six new EDID imports raised both selections. At `15f0158`, [display and scanout](../crates/driver-display/src/scanout_ffi.rs)
dropped seven unused or test exports and limited five more to hosted builds. Neither driver requested those
names. At `074d28b`, removing the unused [Wi-Fi wrapper](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/crates/driver-wifi/native/station_scan.hpp)
for `pectin_wifi_valid_ies` left both selections unchanged. [Station parsing](../crates/driver-wifi/src/station.rs) and
[Apple network records](../crates/driver-wifi/src/apple.rs) still call Rust validation directly.

Across the 27 crates, the freestanding archives went from 516 to 508 names and hosted archives from 538 to
520. The two drivers together selected 493 distinct names, up from 487. Of the other 27, 15 remained in
freestanding archives and 12 were hosted only. The 47 release driver and Wi-Fi test executables branched
directly to 427 hosted names, down from 443. They reached all 27 outside the driver selections at 106 sites.
These static counts exclude indirect calls, EL1, Metal and runtime frequency.

#### Integrated checks at ee0ab1a

All **274 targets passed in default, release and native sanitizer profiles** with test result reuse disabled.
The 822 executions included 45 Clippy, 45 rustfmt and 21 unit targets with 98 Rust test functions per profile.
The 163 external targets comprise 57 native and Rust pairs, 46 targets named `parity` or `*_parity` and three
individual checks for the Metal SDK slice fixture, texture access and the GPU service. The Rust slice case,
HEVC layout case and decimal formatter case account for the increase from 95 unit tests. The CABAC emitter
runs in a separate process. At `a83a9ee`, `--strip=never` retained native source locations in sanitizer reports.
All 32 optimized freestanding targets built. ASan and UBSan instrument native callers.
Rust instrumentation and hosted ARM64 CI verification remain open.

The ARM64 bundle used six Rust archives and 13 native objects. All
[413 native imports from Rust and 370 Rust imports from native code](rust-ffi.md#metal-bundle) still resolved
in the linked slice. The 34 Metal host cases passed. The offline compositor loaded all 115 shaders from disk
on the warm run. Two notice checks, 36 fileset and interface checks and 13 boot checks passed.
The native Wi-Fi check verified station symbols, vtable slots and handler selectors.

Two 26B131 builds verified both Metal slices and 18,897 signature records each. EL1, its dispatch code,
the driver ELF and the final kernelcache matched byte for byte. Only the random seed differed between
the 82,917,184-byte boot images. The device tree and property index matched the Python reference for
48 variants covering 39,120 locations. Both CHRP v2 properties matched the 16,384-byte reference bank.
The installer passed 11 Swift and 25 Python cases. One Python case required the unavailable Rosetta package.
Intel application execution remains open.

The latest `pctl` status check could not reach the board. The last saved status identified a 4 GB Pi 5.
No 8 GB Pi 5 result applies to these changes. Follow the
[reference board matrix](../tests/pi/README.md#reference-board-verification-matrix) for root selection, both
USB controllers, login and restart, then record each device workload separately. Keep the signed bundle and
kernel together when checking HEVC sessions, shader cache reuse, display modes and GPU recovery.

### Freestanding driver exports and UVC payloads

**December 28, 2026 · `53dfe21` · macOS 27.3 (26C62) on Apple silicon · 27.2.1 (26B131) target.**
Of the [508 freestanding names at `ee0ab1a`](#driver-interfaces-at-ee0ab1a), 15 had test callers but no
import from either driver. Five crates now expose these functions only on hosted targets. Seven release
executables still call all 15 at 66 direct branch sites. The native workloads and upstream sources remain
in place. The [baseline inventory](rust-ffi.md#hosted-helpers) lists the exact names.

| Phase | Rust interface restricted to hosted builds | Native workload | Names | Direct sites |
| --- | --- | --- | ---: | ---: |
| 12 | [Mailbox clock conversion](../crates/platform-mailbox/src/ffi.rs) | [Mailbox](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/tests/drivers/mailbox_host_test.cpp) | 1 | 1 |
| 16 | [HDMI speaker layout](../crates/driver-audio/src/ffi.rs) | [Formats](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/drivers/hdmi_formats_test.cpp) | 1 | 2 |
| 16 | [Camera bus, sensor, UVC and pixel helpers](../crates/driver-camera/src/ffi.rs) | [Camera](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/drivers/cam_rp1_host_test.cpp) | 9 | 40 |
| 17 | [Card checksum](../crates/driver-sdhci/src/ffi.rs) and [current limit](../crates/driver-sdhci/src/ffi/bus.rs) | [Partitions](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/drivers/partition_host_test.cpp) and [SDHCI](https://github.com/nikhil-pandey/pectin/blob/844f343917ed950db0ee229b1a8a35eac318ea21/tests/drivers/sdhci_host_test.cpp) | 2 | 7 |
| 19 | [CMD53](../crates/driver-wifi/src/ffi.rs) and [channel width](../crates/driver-wifi/src/apple_ffi.rs) | [SDIO](https://github.com/nikhil-pandey/pectin/blob/a5d53521405a3f4f5d28b64721807b3ec88dda46/tests/wifi/test_wifi_sdio.cpp) and [WCL](https://github.com/nikhil-pandey/pectin/blob/873a302e276faf3eb7f3113f8415e2f6d4eadbe4/tests/wifi/test_wifi_native_wcl.cpp) | 2 | 16 |

The camera also limited [`nv12`](../crates/driver-camera/src/image.rs) and
[`register_gain`](../crates/driver-camera/src/sensor.rs) to hosted builds. Changing the export set exposed
[P087](issues/fixed/087-camera-copy.md) during the full driver build. The compiler emitted two calls to a
freestanding `memcpy` that used XNU's reserved x18. At `746b260`, a bounded
[UVC copy loop](../crates/driver-camera/src/uvc.rs) kept control replies within the request and buffer limits
and bulk payloads within the packet after its 12-byte header. Both camera objects retained 22 exports and a
48-byte copy routine with no `memcpy` or x18 use. Keep the object check while
[P082](issues/open/082-reserved-register.md) remains open.

#### Driver interfaces at 53dfe21

The [27 freestanding archives](rust-ffi.md#reproduce-the-inventory) defined **exactly the 493 names**
requested across the two driver builds. The 520 hosted names included another 27 test helpers. The 47
release executables branched directly to 427 names, reaching all 27 hosted helpers at 106 sites.
The native objects, selected names and direct branch counts matched [`ee0ab1a`](#driver-interfaces-at-ee0ab1a).
Only the camera and Wi-Fi Rust code changed in the linked objects.

| AArch64 build | Selected names | Linked functions | Linked data | Direct branch sites | Code bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full 26B131 with native Wi-Fi | 492 | 489 | 1 | 801 | 527,976 |
| Local synthetic driver | 457 | 456 | 1 | 728 | 496,100 |

The full driver dropped `pectin_wifi_pack_sae_tx` and `pectin_wifi_wcl_channel` during final linking.
Only the synthetic build requested `pectin_wifi_dhcp_frame`. Check both selections before removing an interface.

#### Integrated checks at 53dfe21

All **274 targets passed in each of the default, release and native sanitizer profiles** without test result
reuse. The [test mix](#integrated-checks-at-ee0ab1a) still includes 98 Rust tests across 21 unit targets.
All 32 optimized freestanding targets built. The camera cases covered endpoint zero control requests and
reassembled two 460,800-byte frames byte for byte using 65,536-byte and 5,120-byte transfers. Frame identifiers
and end-of-frame flags matched. All 27 driver scripts, Wi-Fi tests, native station ABI, fileset and boot checks passed.

The Bazel sanitizer profile covers native callers. Rust and the standalone Mesa command decoder remain
outside that coverage. With nonrecovering UBSan on the decoder, both offline GPU launchers aborted on the
same signed shift before and after the direct Rust calls in `ee0ab1a`. [P086](issues/open/086-mesa-packet-shift.md)
tracks that separate failure. The [offline output comparison](#host-comparisons-and-retired-dependencies)
used the regular decoder.

Two 26B131 builds verified both Metal slices against 18,897 signature records. The EL1 code, dispatch,
driver ELF and kernelcache matched byte for byte. Only the random seed changed in the 82,917,184-byte boot
images. All 48 device tree variants matched across 39,120 property locations. The installer passed 11 Swift
and 25 Python cases with one Rosetta package check skipped. Intel application execution, hosted ARM64 CI
and live device checks remain open. On the 8 GB Pi 5, check UVC streaming and
[DMA slot reuse](issues/open/076-camera-frame-ownership.md) separately. No original C path advanced its
hardware or retirement status in this step.

### Host integration after 3d268fa

**December 28, 2026 · `6201eaf` · macOS 27.3 (26C62) on Apple silicon · 27.2.1 (26B131) target.**
The [Phase 22 ledger](rust-retirement.md#changes-after-3d268fa) tracks the consumers of each interface.
These changes leave all original C and C++ paths in place. No hardware check ran or advanced a retirement.
Complete migration, host validation and production integration before the [final Pi pass](#final-pi-verification).

#### File map and native responsibilities

| Phase and revision | Source operation | Rust implementation | Remaining native responsibility |
| --- | --- | --- | --- |
| 6 · `f476de9` | [AIR pointer phi nodes](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c) | [LLVM control flow](../crates/graphics-air/src/llvm/ir/flow.rs) and [pointer lowering](../crates/graphics-air/src/air2nir/pointer.rs) | Fresh Mesa visited sets, lazy value lookup, registration and loads |
| 6 · `7c8c501` | [Deferred texture copies](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) | [Copy order](../crates/graphics-compiler/src/shadow.rs), [receipts](../crates/graphics-compiler/src/resources/retirement.rs) and [cache publication](../crates/graphics-compiler/src/shadow/cache.rs) | Lock, acquire loads, queue mutation, storage waits and timed TFU fills |
| 7 · `8858e67` | [Compositor uploads](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/compositor/mfws.c) | [Draw admission](../crates/graphics-compositor/src/drawing.rs), [upload pool](../crates/graphics-compositor/src/storage_ffi.rs) and [slot waits](../crates/graphics-compositor/src/flight_ffi.rs) | Lock, buffer creation and destruction, queue failure recovery and wait callbacks for other pools and blur |
| 9 · `f99f352` | [Kept slots](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/kernel/translation/kept_sites.h) and [scalar access](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/scalar.h) | [Slot index](../crates/kernel-el1/src/kept_sites.rs) and [scalar transfers](../crates/kernel-el1/src/scalar.rs) in [EL1 memory handling](../crates/kernel-el1/src/memory.rs) | [Table allocation](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/kernel/runtime/root_search.cpp), [assembly lookup](../kernel/translation/fast_path.S), size assertion and faultable access |
| 12, 17, 19 · `9ab2ad9` | [Mailbox](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/tests/drivers/mailbox_host_test.cpp), [NVMe](https://github.com/nikhil-pandey/pectin/blob/844f343917ed950db0ee229b1a8a35eac318ea21/tests/drivers/nvme_host_test.cpp), [SDIO](https://github.com/nikhil-pandey/pectin/blob/a5d53521405a3f4f5d28b64721807b3ec88dda46/tests/wifi/test_wifi_sdio.cpp) and [WCL](https://github.com/nikhil-pandey/pectin/blob/873a302e276faf3eb7f3113f8415e2f6d4eadbe4/tests/wifi/test_wifi_native_wcl.cpp) workloads | [Mailbox request](../crates/platform-mailbox/src/ffi.rs), direct [NVMe](../crates/driver-nvme/src/tests.rs) and [Wi-Fi](../crates/driver-wifi/src/tests.rs) cases | Clock assertion, startup and retry behavior, CIS callbacks and channel records |
| 16 · `1c42bd4` | [HDMI packet calculations](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/drivers/display/hdmi_packets.hpp) and [stream setup](../drivers/audio/hdmi_audio_bcm2712.cpp) | [Audio format and clock recovery](../crates/driver-audio/src/format.rs) | PCM records, clock reads, stream ownership, register order, waits and DMA |
| 16, 17 · `8c2e527` | [Camera](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/drivers/cam_rp1_host_test.cpp), [SDHCI](https://github.com/nikhil-pandey/pectin/blob/844f343917ed950db0ee229b1a8a35eac318ea21/tests/drivers/sdhci_host_test.cpp) and [partition](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/drivers/partition_host_test.cpp) workloads | [Three camera](../crates/driver-camera/src/tests.rs) and [two SDHCI](../crates/driver-sdhci/src/tests.rs) cases | [BT.601](../drivers/camera/cam_rp1_regs.hpp) and [CRC-32](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/drivers/storage/sdhci/card_layout.hpp) comparisons, record layout, invalid inputs and callback failures |
| 18 · `35e6f56` | [GPU address lookup](https://github.com/nikhil-pandey/pectin/blob/583797198e49aa8956b33f2308d93560c0e7cd47/drivers/gpu/address_index.hpp) and [job validation](../drivers/gpu/v3d71_hw.cpp) | [Memory ranges](../crates/driver-gpu/src/memory.rs) and [submission](../crates/driver-gpu/src/submission.rs) | Bounds reads, ownership checks, locks, pinning, rollback and cache synchronization |
| 18 · `6201eaf` | [Notification clients](../drivers/display/display_hotplug.hpp) and [scanout](../drivers/display/display_bcm2712.cpp) | [Client actions and release masks](../crates/driver-display/src/hotplug.rs), [latches, job matching and redraws](../crates/driver-display/src/scanout.rs) | Send rights, asynchronous callbacks, locks, GPU waits, register access, barriers and plane publication |
| 20 · `32c19ce` | [Metal draw routing and late stores](../graphics/metal/device.m) | [Draw classification](../crates/graphics-metal/src/draw.rs) and [attachment actions](../crates/graphics-metal/src/attachment.rs) | Read descriptors and configuration, retain resources, compile AIR, check pass joins and report errors |
| 21 · `d64f361` | [Sparse ranges](../tools/prepare/apfs.py) and [write order](../tools/prepare/layout.py) | [Write plan](../crates/tools-installer/src/plan.rs) on source installations, including runtime cache hits | Python discovers allocated ranges, publishes files and plans explicit `--runtime` installations. [Swift](../tools/prepare/Sources/PectinSetup/) validates bounds, obtains consent and writes. |

#### Comparisons against 3d268fa

- **AIR.** Rust groups pointer queries for nulls, a single root and candidate roots, then chooses offset,
  predicate and selector temporaries. The instrumented builds matched 70 NIR graphs totaling 100,080 bytes
  after lowering jumps and before conversion to SSA. Both modes compiled 33 SkyLight functions each.
  The linked pair and command dump matched. The separate [pointer workload](../crates/graphics-air/BUILD.bazel)
  retained `mf_air_query_pointer` for 9,252 walks over 16 modules. All 19,780 lowering cases passed.
- **Deferred texture copies.** Rust reads 16 bytes of state per slot and calls the queue and receipt code
  directly. The [adapter](../crates/graphics-compiler/src/shadow_ffi.rs) borrows pinned entries after storage
  waits and again after fill. It publishes each result before advancing the cursor on success. The
  [pass fixture](https://github.com/nikhil-pandey/pectin/blob/844f343917ed950db0ee229b1a8a35eac318ea21/tests/graphics/pass/parity.c) now checks the receipt returned by `pectin_retire_pass`.
  The nine targets passed in each profile, including 256 retirement traces, 2,048 waits and idle queries,
  202,752 texture lookups and 2,520 mip stores.
- **Compositor.** Rust records the upload slot after admission and replay. Removing the `upload_buffer`
  callback and `pectin_allocate_upload` reduced the native imports from the compositor from 75 to 74.
  [Drawing parity](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/tests/graphics/drawing_parity.c) used the real allocator. All 27 targets passed per
  profile. The host checks covered 12,288 sequences, 131 shared jobs and 2,723 NIR comparisons. The offline
  workload rotated eight buffers over 24 large draws and reused all 115 shaders from disk. Live asynchronous
  waits remain open.
- **EL1.** Rust resolves every required 4 KiB span before transferring a scalar. Removing `el1_kept_slot`,
  `el1_scalar_access` and the C resolver callback left [seven native bindings](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/kernel-el1/native/el1_bindings.c).
  The [platform fixture](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/cpu/platform.c) calls the twelfth hosted export, `pectin_scalar_access`.
  It checked 96 store and load pairs and 11 split failures in each direction. Equivalent C and Rust index
  calculations generated the same four instructions. All four QEMU workloads passed.
- **Camera and storage.** The five direct tests checked exposure, gain and reverse conversion, all 1,421
  D-PHY rates from 80 through 1,500 and both out-of-range neighbors, the USB string descriptor, all 256
  CMD6 current values and the CRC-32 of `123456789`. Six camera exports and two SDHCI exports accounted
  for 32 removed branch sites. Camera tests retain 15 calls to `i2c_transfer`, `standby` and `nv12` through
  the [native ABI](../crates/driver-camera/src/ffi.rs). All 12 targets passed per profile.
- **NVMe, Wi-Fi and mailbox.** Direct NVMe cases already covered queue setup and all 65,536 statuses.
  Two Wi-Fi cases cover 11 CMD53 examples, 8,192 writes and three channel widths. The mailbox fixture
  reaches MHz saturation through the production clock request. These changes removed six hosted exports
  and 22 direct call sites. All 26 targets passed per profile.
- **HDMI audio.** All six words returned by `pectin_audio_stream_words` matched across 20,665,008
  combinations of seven rates, three layouts, 12 clocks and 82,004 values of N. This included 9,582 ties
  rounded upward. The [slot workload](https://github.com/nikhil-pandey/pectin/blob/8d64de05b2184b63e153554768d0a9f736dae17c/tests/drivers/hdmi_audio_slot_test.cpp) matched 835,240 simulated
  register write attempts, including 28,430 MAI starts and 27,758 clock recovery starts.
- **GPU.** `pectin_gpu_endpoints` replaces the command span, index lookup and containment calls. The
  [hosted lookup fixture](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/drivers/gpu_host_test.cpp) retains `pectin_gpu_resolve`. With hardware
  and locks simulated, native ASan and UBSan runs matched 6,069 direct and 35,836 queued CL, TFU and CSD
  decisions. All 34,662 rejected queue requests preserved pin counts, including 1,023 rollbacks. All 378
  cache synchronization traces followed unlock.
- **Display.** The [hot-plug workload](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/drivers/hotplug_host_test.cpp) matched 180 checks for
  monitor identity, registration, replacement and slot reuse. Six paired workloads matched, including
  five scanout and five KMS groups. The first complete ARM64 link caught a bounds panic path in registration
  and a ten-byte EDID copy that used x18. Checked port lookup and inlining the identity reader fixed
  [P088](issues/fixed/088-display-client.md). Both display objects retained 107 exports with no panic
  handler, `memcpy` or x18 use. The [compiler warning](issues/open/082-reserved-register.md) remains open.
  A separate comparison of the locked paths matched 125,577,600 bytes of state, returns and ordered callbacks
  across 384,000 cases. These covered 196,608 latch decisions, 20,736 arm requests, 768 checks of direct
  jobs around waits and 165,888 redraw decisions. The harness simulated register access, clocks and barriers.
- **Metal.** [Classification and late store](../crates/graphics-metal/README.md#draw-classification-and-late-stores)
  comparisons matched 1,632 classifications from the [102 application records](../tests/graphics/mfcs/qcrp_pi_constants.txt),
  400 SkyLight combinations, 10,752 late store records and 2,506,752 WindowServer draw routes. Stub callbacks
  recorded compile, join and pass-end order. Both signed builds passed the 34 Metal host workloads. A relocatable
  Intel link resolved all 23 Metal imports. Intel execution remains open.
- **Write planning.** The [installer comparison](../crates/tools-installer/README.md) matched 222 sparse
  cases, including the 1 MiB gap limit. Six file-backed assemblies produced 42 identical entries per path
  after normalizing temporary names. Both paths kept iBoot and system data ahead of FAT, the backup GPT
  and the final primary write with the cleared store. A forced planning failure left `writes.json` absent
  and stopped preparation.
- **Runtime key.** At `c0dc4da`, both Intel settings excluded [116 exact paths](rust-host-tools.md#runtime-source-key).
  These comprise 83 native files, 30 Rust test sources, the two hosted CPU modules and the GPU diagnostic.
  The key retains both Rust EL1 modules and `kept_sites.h` because native code checks the table size.
  The original scalar header now serves comparisons only.

#### Driver interfaces at 6201eaf

Compare [`53dfe21`](#driver-interfaces-at-53dfe21) and `6201eaf` with the [same filters](rust-ffi.md#reproduce-the-inventory).
Both driver builds gained one audio and five display imports and replaced three GPU names with one.
Two scanout exports moved to hosted builds. The combined selection rose from 493 to **495 distinct names**,
exactly matching the definitions in the 27 freestanding archives.

| AArch64 build | Selected names | Linked functions | Linked data | Direct branch sites | Code bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full 26B131 with native Wi-Fi | 494 | 491 | 1 | 801 | 529,096 |
| Local synthetic driver | 459 | 458 | 1 | 728 | 497,252 |

The full driver still drops `pectin_wifi_pack_sae_tx` and `pectin_wifi_wcl_channel` at final link.
The 27 hosted archives define 511 names, down from 520. The 47 release test executables branch to 414
names, including all 16 outside the two driver selections at 92 sites. The table groups these 16 by caller.

| Hosted operation | Names | Direct sites |
| --- | ---: | ---: |
| HDMI speaker layout | 1 | 2 |
| Camera transfer, standby and NV12 | 3 | 15 |
| Monitor identity, HDR and SDR pointers, scanout and frame checks | 8 | 42 |
| Indexed GPU lookup | 1 | 30 |
| Keystore SHA-256 streaming | 3 | 3 |

#### Integrated checks at 6201eaf

All **275 targets passed in each of the default, release and native sanitizer profiles** with test result
reuse disabled. Each profile ran 45 Clippy, 45 rustfmt, 22 unit targets with 105 Rust tests and 163 external
targets. All 32 freestanding targets built. The [supplemental Mesa failure](issues/open/086-mesa-packet-shift.md),
Rust sanitizer coverage and hosted ARM64 CI verification remain open.

Across 13 native ARM64 objects and six Rust archives, the [Metal bundle](rust-ffi.md#metal-bundle)
resolved **416 native imports from Rust** and **371 Rust imports from native code**, up from 413 and 370.
Native code requested one fewer name from each of AIR, compiler and compositor, and six more from Metal.
AIR now calls `pectin_air_record_pointer_phi` in the native builder. These counts describe static references.

Two builds matched the [26B131 translation digest](../kernel/interfaces/26B131.json) and produced identical
EL1, dispatch, driver ELF and kernelcache bytes. EL1 used 15,552 bytes plus 380 for coherency, leaving 452
bytes free. Dispatch used 40 bytes separately. Both builds verified two Metal slices and 18,897 signature
records. Both 16 KiB NVRAM properties matched. The device tree and index matched across 48 variants with
39,120 locations. Only the random seed differed in the 82,917,184-byte boot images. The installer passed
11 Swift and 25 Python checks. One Python check required the unavailable Rosetta package.

### Storage, networking and graphics after fb64a6e

**December 28, 2026 · `229e0b4` · macOS 27.3 (26C62) on Apple silicon · 27.2.1 (26B131) target.**
The [dependency ledger](rust-retirement.md#changes-after-fb64a6e) lists the remaining callers. The original C
and C++ files remain at their upstream paths. These checks exercise host builds and simulated devices.
Complete the code migration and host integration before the [final Pi pass](#final-pi-verification).
Neither the 36 hardware-dependent rows nor the two host-only retirements changed status.

#### Source operations and interfaces

| Phase and revision | Source operation | Rust implementation | Retained boundary |
| --- | --- | --- | --- |
| 6 · `f9582e1` | [AIR pointer phi stores](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c) | [Block walk](../crates/graphics-air/src/llvm/ir/flow.rs), [record](https://github.com/nikhil-pandey/pectin/blob/800585803f207126a06aea142f9aa0c46bccb38a/crates/graphics-air/src/nir/pointer.rs) and [lowering](../crates/graphics-air/src/air2nir/pointer/lower.rs) | Native lookup and NIR builder position. The standalone [pointer fixture](../crates/graphics-air/BUILD.bazel) retains the query and store exports. |
| 7 · `229e0b4` | [Compositor draws and scanout](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/compositor/mfws.c) | [Capacity snapshot](../crates/graphics-compositor/src/draw_plan.rs), [shared check](../crates/graphics-compositor/src/draw_plan_ffi.rs), [blur allocation and fill order](../crates/graphics-compositor/src/drawing/render.rs) | Native frame and slot storage, command encoding and backend submission. The original blur implementation remains available. |
| 11 · `e0cfc4c` | [RTC reads and writes](https://github.com/nikhil-pandey/pectin/blob/d222ae2891e86ef7a13910bee47f2d0695843040/drivers/rtc/rtc_bcm2712.cpp) | [Exchange and diagnostics](../crates/driver-rtc/src/mailbox.rs), [write decisions and history](../crates/driver-rtc/src/clock.rs) | IORTC lock, calendar and publication. The [mailbox](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) retains transport readiness, locking, DMA, waits and logging. |
| 15 · `0e15e3b` | [Ethernet PHY polling](../drivers/ethernet/eth_rp1_macb.cpp) | [MDIO validity, sample interpretation and link changes](../crates/driver-ethernet/src/gem.rs) | Both status reads, conditional register reads, per-access locks, MAC and baud changes, TimeSync and XNU notifications |
| 15 · `13f9c66` | [Bluetooth firmware startup](https://github.com/nikhil-pandey/pectin/blob/e055d43d2b646c06758216031cec670494fa7287/drivers/bluetooth/bluetooth_cyw43455.cpp) | [HCD opcode, length and truncation](../crates/driver-bluetooth/src/hcd.rs), [command replies and baud payloads](../crates/driver-bluetooth/src/h4.rs) | Short-header guard, aligned reads, UART polling, response copy and length, retries, delays and baud changes |
| 17 · `5450b71` | [NVMe revision and deallocation](../drivers/storage/nvme/nvme_bcm2712.cpp) | [Revision string](../crates/driver-nvme/src/identify.rs) and [discard and unmap batches](../crates/driver-nvme/src/trim.rs) | Per-chunk readiness and bounds, locks, DMA copies, barriers, submission and completion |
| 17 · `874e1e4` | [SD card discovery and retries](../drivers/storage/sdhci/sdhci_bcm2712.cpp) | [Detection and power](../crates/driver-sdhci/src/card.rs), [attempts and recovery](../crates/driver-sdhci/src/transfer.rs), [speed limits](../crates/driver-sdhci/src/bus.rs) | Interrupts, buffer ownership, ADMA, cache operations, command execution, rail changes, reset, removal and publication |
| 19 · `09bc6e2` | [Scan worker](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/wifi/cyw43455_link.cpp) and [registry replies](../drivers/wifi/wifi_native_registry.cpp) | [Selection and copying](../crates/driver-wifi/src/station.rs), [country, traffic and BSS records](../crates/driver-wifi/src/reports.rs) | Ranking and selection callbacks, locks, clock reads, wakeups, authentication state and publication |
| 20 · `7173b29` | [Metal argument and encoder records](../graphics/metal/device.m) | [Offsets, record bounds, identifiers, geometry and copy plans](../crates/graphics-metal/src/encoder.rs) | Objective-C member traversal, pointers, byte copies, storage allocation, locks and retention |

#### Focused comparisons

- **AIR.** Rust consumes the 112-byte store record at the insertion point, including when a lookup already
  recorded an error. The NIR comparison matched 70 graphs totaling 100,080 bytes. The 19,780 lowering cases
  included 504 phi stores across 14 roots, 18 incoming values and two floating-point settings. All 9,252
  pointer walks and five Bazel targets per profile passed. Both production architectures retained 76
  `mf_*` and `pectin_*` definitions. The comparison archive retained 78.
- **Compositor.** Draws and scanout take the same capacity snapshot. After a successful blur copy, Rust
  updates the crop directly. The [parameter workload](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/tests/graphics/params_parity.c) retains
  `pectin_blur_crop`. All 27 targets passed per profile, including 288 [scanout](https://github.com/nikhil-pandey/pectin/blob/7fe014b1685068568099d10036e2c1f8c0470377/tests/graphics/scanout_parity.c)
  cases, 26,112 [planning, recording and hashing](https://github.com/nikhil-pandey/pectin/blob/df9f083f16d422a6e9317b9756ff7773773eb7fa/tests/graphics/draw_plan_parity.c) cases and 98,304
  parameter comparisons. Offline checks covered failure recovery, 131 shared jobs and 2,723 NIR comparisons.
  A separate [blur replay](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/graphics/test_mfws.c) matched all 1,056,864 bytes across 654 command
  list submissions, 218 TFU requests and 654 parameter blocks. The replay omitted hardware synchronization
  and pixel comparisons.
- **RTC.** The previous driver, the retained C++ implementation and Rust matched 8,901,570 bytes of
  ordered traces across 3,840 simulated scenarios. These covered 26,880 clock updates, 48,242 exchanges
  under the mailbox lock, 46,194 FIFO writes and 5,758 wait callbacks. Timeouts, malformed replies,
  diagnostic limits and retries preserved the original order. The adapter now passes complete eight-word
  frames. Rust updates history and the output value only on a successful write.
  Direct Rust cases cover ten register checks, two requests and 19 limiter evaluations. The native
  reference kept all 171 assertions. Only the host still needs `pectin_rtc_response`.
- **Ethernet.** Both implementations agreed on 65,541 MDIO inputs, 720,901 polls and 740 probe and
  setup cases, including 26,624 link-up events, 55,298 link-down events and 176,129 changes of mode
  without a link transition. The comparison included register traffic, delays, state, logs and events.
- **Bluetooth.** Both original paths and both Rust build modes produced the same 91,906,245-byte trace
  over 68,617 HCI exchanges, 65,541 baud cases and 20 simulated firmware uploads. The comparison covered
  an entire 501-record image, truncated tails, failed commands, register accesses and delays.
- **NVMe.** A variable divisor in the draft formatter pulled a panic handler into the kernel object.
  [P089](issues/fixed/089-nvme-revision.md) records the constant-ten correction. The 37 imports passed the
  object check. Comparisons matched 1,048,576 revision strings, 18,946 discard requests and 51,218 unmaps.
  The harness used the native batch code with simulated DMA and completions. It checked 1,348,752 ranges
  and 47,520 submissions, including 9,439 forced command failures and 8,462 errors after an earlier success.
- **SDHCI.** Initialization matched 7,776 ordered traces, including command failures, voltage negotiation,
  speed limits and retries. Separate comparisons matched 6,144 detection cases, 16,384 power decisions,
  177,310 speed selections and 63,360 transfer and recovery cases. Rust plans ADMA or PIO attempts and
  compares both card identity and block count before resuming transfers.
- **Wi-Fi.** The original and Rust-backed callbacks matched 60,815,794 bytes across 310,511 simulated
  requests. They covered every channel specification with and without an override, 43,200 network selections,
  country normalization, traffic counters, active and extended BSS records and null inputs.
  [P090](issues/fixed/090-wifi-copy.md) records two generated copies that used x18. A bounded six-byte
  BSSID copy and borrowing the 56-byte scan record removed both calls. The full driver selected 87 Wi-Fi
  names, the synthetic driver 48. The independent check inspected all 88.
- **Metal.** The [argument](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/graphics/test_arguments.c) and [geometry](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/graphics/test_geometry.c)
  workloads ran against both implementations. They covered 65,152 writes, 65,536 texture publications with
  wraparound and 364 line records. [Sampler traces](../crates/graphics-metal/README.md#argument-buffers-and-vertex-records)
  matched 77,824 IDs and decoded states, including all half-precision bit patterns. The reflected encoder
  matched 38 offsets. All ten Bazel targets passed per profile. Both signed builds passed
  34 host checks. The native device now uses 32 Metal exports, up from 23. The Intel object resolved
  all 32, with Intel execution still open.
- **Publication review at `60601e1`.** [Thirty-two file-backed trials](rust-host-tools.md#output-publication) compared
  source and prebuilt paths before and after the planner switch. The Python parent waits for the complete
  plan before opening `writes.json`. A failed write can leave a partial scratch file. Swift requires a
  successful exit before using it. Seven injected kernel image failures preserved the previous destination.
  Four nested trials confirmed that image replacements commit separately in reverse order. Publication
  remains with the parent so that cancellation stays under its control.

#### Driver interfaces at 229e0b4

The full driver gained 21 imports and dropped five relative to [`6201eaf`](#driver-interfaces-at-6201eaf).
The synthetic driver gained 17 and dropped the same five. Both use the two Wi-Fi selection and copy
functions. Only the full driver requests the four new registry functions. Together they select **511 names**.

| AArch64 build | Selected names | Linked functions | Linked data | Direct branch sites | Code bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full 26B131 with native Wi-Fi | 510 | 507 | 1 | 817 | 530,888 |
| Local synthetic driver | 471 | 470 | 1 | 740 | 498,532 |

All 511 names defined by the 27 freestanding archives have a driver import. The full link still discards
`pectin_wifi_pack_sae_tx` and `pectin_wifi_wcl_channel`. The six changed crates supply 12 RTC, 22 Ethernet,
12 Bluetooth, 37 NVMe, 24 SDHCI and 88 Wi-Fi names across the two selections.

The hosted archives defined 529 names. The 47 release test executables branched directly to 412, including
all **18 outside both selections** at 116 sites. The [previous 16 helpers](#driver-interfaces-at-6201eaf)
retained their 92 sites. [RTC](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/drivers/rtc_host_test.cpp) called `pectin_rtc_response` at 16 sites.
[Ethernet](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/tests/drivers/ethernet_host_test.cpp) called `pectin_ethernet_negotiated` at eight. Direct RTC
tests covered the register, request and limiter operations formerly exposed for comparison.

#### Integrated checks at 229e0b4

All **279 targets passed in each of the default, release and native sanitizer profiles** with test result
reuse disabled. Each profile ran 45 Clippy, 45 rustfmt, 22 unit targets with 105 Rust tests and 167 external
targets. The two new Metal pairs account for four additional targets. All 32 freestanding targets built.
ASan and UBSan cover native callers. Rust instrumentation, hosted ARM64 CI and the supplemental
[Mesa decoder check](issues/open/086-mesa-packet-shift.md) remain open.

In the ARM64 [Metal bundle](rust-ffi.md#metal-bundle), 13 native objects requested **423 names from six
Rust archives**. The reverse count stayed at 371. All resolved. The nine new encoder imports and the removal
of the AIR store and compositor crop imports account for the change from [416](#integrated-checks-at-6201eaf).

Two 26B131 builds verified both Metal slices and 18,897 signature records. EL1, dispatch, driver ELF and
kernelcache bytes matched. Only the random seed differed in the 82,917,184-byte boot images. The device
tree and property index matched across 48 variants and 39,120 locations. The native Wi-Fi ABI check passed.
The installer passed 11 Swift and 25 Python cases. One case required the unavailable Rosetta package.

### Shader traversal and hosted fixtures

**December 28, 2026 · `f1d9b0f` · macOS 27.3 (26C62) on Apple silicon · 27.2.1 (26B131) target.**

The [dependency changes](rust-retirement.md#changes-after-062db75) cover shader traversal and the
[remaining hosted driver helpers](rust-retirement.md#remaining-hosted-driver-helpers).
At `062db75`, [`mfcs.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) regained the original `rp_copy_step` callback
under `#if 0`. Its body matches `3d268fa` byte for byte. The production [shadow copy path](../crates/graphics-compiler/src/shadow.rs)
still calls Rust directly. The dormant callback preserves the source for upstream comparisons.

#### File map and comparison results

- **V3D at `a208712`.** The [shader pass](../crates/graphics-v3d/src/shader/nir.rs) now follows uses of a widened
  half-precision value in depth-first order. Rust checks for comparisons through up to three intermediate
  absolute value, negate, saturate or move operations. The [Mesa adapter](../crates/graphics-v3d/native/mfv3d_shader_abi.c)
  returns the next ALU user and its opcode name through `pectin_half_next_use`. Each level resumes from
  its own source operand, preserving repeated uses in the same instruction. The original
  [shader implementation](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/graphics/v3d/mfv3d_shader.c) stays in place. The Rust export `pectin_half_use`
  and the native callbacks `pectin_half_any_use` and `pectin_half_widened_use` are gone.
  A separate comparison covered 1,920 NIR graphs because the cache and diagnostic workloads triggered
  no qualifying walks. Both versions matched the original serialized NIR. The 1,280 qualifying walks
  visited 8,320 ALU sources in the same order. Comparisons matched in 128 cases at each depth from zero
  through three and none at depth four. The walk crossed the ABI 10,624 times, down from 12,416, excluding
  the unchanged conversion entry point. All ten V3D targets passed per profile. The offline compositor
  prepared 114 NIR programs, compiled 115 shaders and reused all 115 on a second run. Cache entries
  matched apart from the UUID-derived keys. The GPU diagnostic logs and all 11 CLIF dumps without AIR
  and 12 with AIR matched byte for byte.
- **Board identity at `a13a205`.** The [three known answers](https://github.com/nikhil-pandey/pectin/blob/d80e0da6c32e43a00eb50856c12c8e110236c158/tests/drivers/keystore_identity_test.cpp) run as one
  [direct Rust case](../crates/kernel-keystore/src/sha256.rs). The C++ reference retains all three vectors.
  Both native fixtures still exercise six groups of board inputs and the layouts of `HardwareInputs`
  and `BoardKeys`. This removes the three test exports for initialization, update and finalization.
- **Display at `102e67f`.** The [monitor workload](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/drivers/hotplug_host_test.cpp) supplied four identity
  comparisons for [Rust](../crates/driver-display/src/tests.rs). The [scanout workload](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/drivers/scanout_host_test.cpp)
  supplied four HVS controls and stale-state resets for [direct checks](../crates/driver-display/src/scanout/tests.rs).
  [Four color cases](../crates/driver-display/src/scanout/tests/hdr.rs) preserve the [HDR workload](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/tests/drivers/hdr_test.cpp),
  including the 18³ SDR grid, contrast tables, 256 round trips and 1,024 HDR gray levels. These six cases
  increased the display unit target from 12 tests to 18. Native checks still compare identity, plane words,
  frame state and cursor pixels.
- **Audio and Ethernet.** The [format checks](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/drivers/hdmi_formats_test.cpp) use the production
  rate parser for stereo and missing-center inputs. The [PHY checks](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/tests/drivers/ethernet_host_test.cpp)
  use the production link transition for all five negotiation inputs. The display, audio and Ethernet
  fixtures dropped ten hosted exports. All 31 targets passed per profile.
- **Camera at `cf7bfa2`.** The [direct standby case](../crates/driver-camera/src/tests.rs) checks the sensor address
  and stops on a simulated failure at each of 34 writes. The [C++ fixture](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/drivers/cam_rp1_host_test.cpp)
  keeps its mock writer. The Rust-linked binary dropped two calls to `pectin_camera_standby`.
- **RTC at `c1ffbd2`.** The [native fixture](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/drivers/rtc_rust.hpp) supplies scripted replies to the production
  sample and update calls. All 171 native assertions remain. Four of ten reads and two of six writes were
  accepted in all three comparisons. A failed read left the output unchanged. Two null frames reach Rust
  as failed replies. [Direct Rust tests](../crates/driver-rtc/src/tests.rs) also exercise missing frames.
- **GPU at `f1d9b0f`.** The [direct address case](../crates/driver-gpu/src/tests.rs) checks the first and last slots,
  crossing ranges, one-past limits, empty requests and invalid 64-bit spans. The
  [native fixture](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/drivers/gpu_host_test.cpp) still checks real index assignment, pointer identity,
  ownership and retirement over 24,000 cycles. It now calls the production `pectin_gpu_endpoints` for
  representable spans. The hosted and freestanding GPU archives define the same 20 names.
- **Runtime key at `2802406`.** With Intel support on and off, the [installer](rust-host-tools.md#runtime-source-key)
  read 1,133 distinct files and excluded 117 paths. The HDR case brings the excluded Rust tests to 31 alongside 83 native
  files, two hosted CPU modules and the GPU diagnostic. The shared shader, identity and display sources
  still affect the key.

#### Driver interfaces at f1d9b0f

The 27 freestanding archives still define exactly the 511 names selected across the
[full and synthetic drivers](#driver-interfaces-at-229e0b4). All 83 objects in the full build, all 75 in the
synthetic build including its separate Wi-Fi inspection, and both linked driver ELFs matched `229e0b4`
byte for byte. Both retained one Rust data symbol. The full and synthetic links retained 507 and 470 Rust
functions with 817 and 740 direct branch sites respectively.

The hosted archives dropped from 529 to **513 names**. The 47 release driver and Wi-Fi test executables
branched directly to 397, down from 412. Removing 16 of 18 test-only exports left
[two camera helpers](rust-retirement.md#remaining-hosted-driver-helpers) at 13 sites. Eleven calls to
`pectin_camera_i2c_transfer` check native bus callbacks and recovery. Two calls to `pectin_camera_nv12`
check buffer geometry and compare the converted pixels with the independent C++ calculation.

#### Integrated checks at f1d9b0f

All **279 targets passed in each of the default, release and native sanitizer profiles** with test result
reuse disabled. Each ran 45 Clippy, 45 rustfmt, 22 unit targets with 114 Rust tests and 167 external
targets. All 32 optimized freestanding targets built. The 27 driver scripts, Wi-Fi, fileset, boot, notices,
graphics, HEVC and all 34 Metal cases passed.

The ARM64 [Metal bundle](rust-ffi.md#metal-bundle) resolved 422 native imports from six Rust archives and
370 in the reverse direction. Each count fell by one. The V3D archive supplied 85 names to the native
objects and used 88 from them. ARM64 and Intel V3D archives defined the same 106 `mf_*` and `pectin_*`
names. The Intel archive check covered compilation and symbol sets only.

Both 26B131 builds verified both Metal slices and 18,897 signature records. EL1, dispatch, driver ELF,
kernelcache and 16 KiB NVRAM matched. Only the random seed changed in the 82,917,184-byte boot images.
The device tree and property index matched across 48 variants and 39,120 locations. The native Wi-Fi
ABI check passed. The installer passed 11 Swift and 25 Python cases. One Python case skipped because
the Rosetta package was unavailable.

ASan and UBSan cover native callers. Rust instrumentation, hosted ARM64 CI and the supplemental
[Mesa decoder check](issues/open/086-mesa-packet-shift.md) remain open. Offline graphics comparisons
cannot establish rendered output or device timing. The hardware pass follows the remaining code migration.

### Graphics layout and display inputs

**December 28, 2026 · `991e124` · macOS 27.3 (26C62) on Apple silicon · 27.2.1 (26B131) target.**

The following host and link comparisons use `d970067` as the starting point. See the
[current interface counts](rust-ffi.md#current-interfaces) and [dependency changes](rust-retirement.md#dependency-changes).

#### V3D timing records

At `9054e2b`, [Rust device calls](../crates/graphics-v3d/src/device_ffi.rs) began formatting compute,
shadow TFU and flush events [directly in Rust](../crates/graphics-v3d/src/device/report.rs). The
[compiler](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) and [compositor](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/compositor/mfws.c) still use the
[variadic C formatter](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/crates/graphics-v3d/native/mfv3d_device_abi.c) with the same tracing flag
and bounded append callbacks. The ARM64 Rust object dropped three branches to `mf_perf_trace`.

Compared with the [original device code](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/graphics/v3d/mfv3d_device.c), 24,008 trace and counter cases
matched across 3,137,803 bytes and 299 snapshots taken at lock release. These covered raw names up to
512 bytes, invalid UTF-8, null names, truncation at 159 bytes, rounding, full buffers and short reads.
The comparison passed with and without native ASan and UBSan. All ten V3D targets passed per profile.

#### AIR inputs and outputs

At `dc76fb7`, the [signature reader](../crates/graphics-air/src/llvm/ir/interface.rs) began walking
argument and result metadata in order, borrowing LLVM handles until each binding is ready.
The [Rust planner](../crates/graphics-air/src/air2nir/interface.rs)
selects varying slots, per-sample interpolation, imageblock members and system values. The
[compute module](../crates/graphics-air/src/air2nir/compute.rs) caches thread coordinates.
[Native emission](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c) creates Mesa variables, records values and reports the
first error. Its previous binding decisions remain dormant.

With native ASan and UBSan, all 5,010 signature comparisons matched across 26,812,880 bytes. The 1,783
accepted signatures produced 1,011,108 matching serialized NIR bytes. The other 3,227 produced identical
diagnostics. Separate checks matched 70 NIR graphs before SSA conversion (100,080 bytes), both function
constant branches and all 33 SkyLight functions in each mode. All 19,780 lowering cases, 9,252 pointer
walks and five AIR targets per profile passed. The ARM64 and Intel archives defined the same 71 `mf_*`
and `pectin_*` names. The ARM64 comparison archive defined 73.

#### Compositor batch closure

At `016c216`, [batch closure](../crates/graphics-compositor/src/flight.rs) began calling the
[picture history](../crates/graphics-compositor/src/recording_ffi.rs) directly. It traces repeated images
before skipping them. The [submission adapter](../crates/graphics-compositor/src/flight_ffi.rs) writes
the [five buffer lengths](../crates/graphics-compositor/src/storage.rs) in order before `mf_job_end`,
skipping absent buffers and mapping zero to one. The [native code](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/compositor/mfws.c)
retains locking, byte hashing, job measurements, tracing and failure callbacks. At `cea881c` it again
read the target dimensions before measuring rendered pixels. Both Darwin builds checked
the private [callback table](https://github.com/nikhil-pandey/pectin/blob/d80e0da6c32e43a00eb50856c12c8e110236c158/graphics/compositor/flight.h), which grew from 120 bytes to 160.

An ARM64 replay with simulated device, encoder and counters matched 14,115,060 bytes across 86,016 batches
and all 24 slots. This included 38,304 encoding attempts, 2,352 traced picture hits and 2,352 misses.
There were 5,472 cases each of overflow, synchronous submission failure and asynchronous submission failure.
In 10,944 cases, waits or post-sync callbacks failed 13,344 times. All 21,504 shared passes completed
with a nonzero receipt. Every case destroyed the recording once. All 27 compositor targets passed per
profile. The offline checks covered recovery, 2,723 NIR comparisons, 131 shared jobs and cold and warm
runs of 115 shaders.

#### Metal stencil pitch

At `ed59744`, the [texture allocator](../graphics/metal/device.m) began passing the pixel format to
[Rust](../crates/graphics-metal/src/texture.rs). Base images and mips use the
[shared layout](../crates/graphics-layout/src/lib.rs) for Stencil8 and Depth32Float_Stencil8.
The [V3D job encoder](../crates/graphics-v3d/src/job.rs) shares UIF geometry. The
[render pass compiler](../crates/graphics-compiler/src/pass.rs) shares the pitch calculation and
still obtains the S8 size through the format table. Objective-C retains descriptors, heap allocation,
object ownership and the reference calculations.

The separate `no_std` library keeps V3D plug-in exports and the panic handler out of the hosted
compiler. A draft Cargo dependency on the full backend gave that compiler
[two panic handlers](issues/fixed/091-graphics-layout-panic.md) with `panic=abort`. Both Cargo
configurations now pass. The Metal device uses the library through [Bazel](../crates/graphics-metal/BUILD.bazel).

An ARM64 comparison with the previous V3D and render pass implementations matched 20,210,912 bytes.
The sample covered 336,400 UIF sizes across 100 formats, 6,728 stencil and combined pitches, 47,096
image records and 70,644 mip chains with 750,491 levels. It included 1 × 1 images, padding boundaries,
four samples, arrays, volumes and numeric limits. All 31 graphics layout, V3D, compiler and Metal
targets passed per profile.

#### Monitor identification blocks

At `dd78b6c`, the [mailbox](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) switched to four
[Rust operations](../crates/driver-display/src/monitor_ffi.rs) to validate a block, read the base record,
consume an extension and finish the mode list. The [parser](../crates/driver-display/src/modes/edid/blocks.rs)
extracts manufacturer and serial information, chromaticity, ranges, timings, overscan, HDR and link
capabilities. It reads the first extension before requesting later blocks and synthesizes modes after
the last extension. Native code retains DDC reads, retries, per-port buffers, logging and the C++ comparison.
The [DisplayID compatibility check](rust-driver-audit.md#display-and-hdmi-audio) preserves the preferred
panel size before filtering timings. Checked division gives a malformed zero-period timing a zero refresh
rate, so the existing filter rejects it.

The C++ reference, mixed driver at `dc76fb7` and updated Rust path matched on 16,384 simulated records
with one to four blocks across both ports. Each produced 33,964,032 identical bytes, including the
1,028-byte mode records, statuses, retry counts, stored blocks and logged fields. The comparison covered
349,943 listed timings, 3,633 full tables and 16,957 additional read attempts, with and without native
ASan and UBSan. It included both DisplayID versions, HDMI Forum overrides, HDR, overscan and interlaced
and progressive timings. All 18 display unit tests passed.

The [extension fixture](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/tests/drivers/edid_rust.hpp) supplies a checksum for each descriptor payload.
The [EDID](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/tests/drivers/edid_extension_test.cpp), [HDR](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/tests/drivers/hdr_test.cpp) and
[scanout](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/drivers/scanout_host_test.cpp) binaries now use the production extension parser at
22 sites. The existing [identity case](../crates/driver-display/src/tests.rs) also checks raw DisplayID
timings before the mailbox uses the preferred bit to infer panel size.

#### Prebuilt ARM inputs

At `ade3a32`, the [installer key](rust-host-tools.md#runtime-source-key) stopped hashing the comparison-only
`sink_caps.hpp`. Both Intel settings read 1,138 distinct files and skipped 118. All 333 repository inputs
observed by Clang remained covered. Editing all 118 exclusions together preserved both keys. Each of
33 individual changes to covered files changed both keys.

Two isolated copies of the `f1d9b0f` runtime passed [format 5 receipt checks](rust-host-tools.md#prebuilt-runtime-verification).
The Swift CLI accepted one copy with Rust and Bazel absent using verified 26B131 inputs. An older runtime
matched its receipt but failed the wordmark check. Its boot image still carried the earlier artwork.
The checks used temporary receipts and no physical drive.

#### Current driver interfaces

At `7dae6379` both synthetic links use 452 of 502 Rust names. See the
[latest driver and callback audit](rust-ffi.md#driver-and-firmware-interfaces).
The following table records an earlier build with private inputs.


Both links replaced ten imports from the [previous build](#driver-interfaces-at-f1d9b0f) with four.
Only `vc_mailbox.o` requested the changed names. The eleven old branch sites became two validation
calls, one base call, two extension calls and one finalization call. All other direct Rust branch counts
were unchanged. Of the 83 full and 75 synthetic objects compared with `f1d9b0f`, only `driver_display.o`
and `vc_mailbox.o` changed in each build. The display archive supplies 101 names, down from 107.

| AArch64 build | Selected names | Linked functions | Linked data | Direct branch sites | Code bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full 26B131 with native Wi-Fi | 504 | 501 | 1 | 812 | 529,192 |
| Local synthetic driver | 465 | 464 | 1 | 735 | 496,804 |

Together the drivers select all **505 names** in the 27 freestanding archives. The full link still
discards `pectin_wifi_pack_sae_tx` and `pectin_wifi_wcl_channel`. The hosted archives define 507 names.
The 47 release driver and Wi-Fi executables branch directly to 395, down from 397. The two
[camera helpers](rust-retirement.md#remaining-hosted-driver-helpers) retain all 13 sites.

#### Integrated checks and open gates

All **281 targets passed in each of three profiles** with test result reuse disabled. Default, release
and native sanitizer each ran 46 Clippy, 46 rustfmt, 22 unit targets with 114 Rust tests and 167 external
targets. All 32 optimized freestanding targets built. Four QEMU CPU workloads, 27 driver scripts, Wi-Fi
including the native ABI check, fileset, boot, notices, HEVC, graphics and 34 Metal cases passed.

The [ARM64 Metal bundle](rust-ffi.md#arm64-metal-bundle) resolved **415 native imports from Rust**
and **370 Rust imports from native objects**. AIR eliminated five native imports and the compositor
eliminated two. Rust now calls `pectin_air_input_value` and no longer calls `mf_perf_trace`. The hosted
compiler archive has one `pectin_pass_pitch` definition and no `mf_*` exports. Locked offline Cargo
workspace checks and the release library build passed. A separate
[forced workspace abort build](issues/fixed/092-hevc-cargo-abort.md) failed in HEVC at that revision.

Both 26B131 builds verified both signed Metal slices and 18,897 signature records. The device tree
and property index matched across 48 variants and 39,120 locations. Only the random seed differed in
the 82,917,184-byte boot images. The installer passed 11 Swift and 25 Python cases. One Python case
required the unavailable Rosetta package. Intel archive checks did not exercise Intel applications.
Rust instrumentation, hosted ARM64 CI and the [supplemental Mesa check](issues/open/086-mesa-packet-shift.md)
remain open. All hardware checks follow code migration and host verification.

### Camera timing and compositor comparisons

**December 29, 2026 · Linux ARM64 · `34a6d31` through `2e7bbfa`.** These checks cover host workloads and a
synthetic driver. The previous [Apple silicon results](#integrated-checks-and-open-gates) apply to the earlier build.

- At `ccd8cfe`, [two direct cases](../crates/driver-camera/src/tests.rs) replaced the hosted transfer and NV12
  exports. [The fixture](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/drivers/cam_rp1_host_test.cpp) retains the original C++ calculations.
  All five camera targets passed in each profile, including six Rust cases. [P093](issues/fixed/093-scanout-pixel-readback.md)
  separately corrected an optimized C++ readback failure at `ed26652`. Both scanout targets passed in all profiles.
- At `2dd6628`, [the shared timing library](../crates/driver-i2c-timing/README.md) replaced two native calls per
  camera master. The 48-byte master carries the clock in Hz in place of two timing records. Across 4,112 clocks
  in both modes, the C++ reference and both Rust versions produced identical 1,336,320-byte traces, including
  a missing device, recovery and a disable timeout. The 11 timing, camera and header targets passed in each profile.
- At `2e7bbfa`, [Rust](../crates/graphics-compositor/src/display.rs) checks display eligibility before asking
  [the native caller](https://github.com/nikhil-pandey/pectin/blob/d80e0da6c32e43a00eb50856c12c8e110236c158/graphics/compositor/display.h) for the full layout under the lock.
  [Clear planning](../crates/graphics-compositor/src/drawing/render.rs) now runs with the hardware and draw
  sequence. The [comparison archive](../crates/graphics-compositor/README.md#comparison-sources) supplies
  intermediate results to 20 native parity workloads and the color shader comparison. All 27 compositor targets
  passed in each profile. Native ASan and UBSan runs covered 2,723 color comparisons, 115 shaders with cold and
  warm caches, and submission failure and recovery.

The [driver inventory](rust-ffi.md#current-interfaces) records the local symbol counts. Verify CAM0, I²C1,
repeated frames, display conversion and recovery in the final Pi pass. The original C retirement count stays at 2/38.

### Provider, compiler and V3D calls

**December 29, 2026 · Linux ARM64 · `eb53545` through `a9ca482`.** The
[interface inventory](rust-ffi.md#current-interfaces) distinguishes exports in each archive from imports in
the native objects. These local checks leave the full 26B131 link and signed bundle checks open.

- At `eb53545`, [stream operations](../crates/graphics-compositor/src/stream_ffi.rs), upload copies and flight
  waits began calling their Rust implementations directly. Their external entry points still serve native callers.
- At `43e9d80`, the [provider](../crates/hevc-videotoolbox/README.md) began using Rust sample ownership and
  kernel client methods internally. All nine provider targets passed in each profile. Review covered nested
  emission, callback and block releases, the FIFO layout and cleanup after partial allocation.
- At `c7b45bc`, the [compiler](../crates/graphics-compiler/README.md) and V3D started sharing
  [image geometry](../crates/graphics-layout/src/image.rs). The original acquisition callback remains dormant.
  The instrumented comparison matched 187 trace lines, including 18 transfers, 24 acquisitions and 11 stores.
- At `9e941f7`, [V3D](../crates/graphics-v3d/src/abi.rs) began routing both built-in backend tables to Rust.
  A copied or overridden native table keeps its own callbacks. All 13 V3D targets passed in each profile.
- At `36beeee`, the [translator](../crates/graphics-air/src/llvm/translate.rs) began specializing constants
  directly. Rust writes the first bounded diagnostic. The [comparison](https://github.com/nikhil-pandey/pectin/blob/2380d8a49de09b0d23792dacfe4c5f9d0801a72c/tests/graphics/reflect/specialize_parity.inc)
  checked 25 specialization cases against the original diagnostic and module. Offline checks covered 1,586 math
  cases, 19,780 lowering cases, 9,252 pointer walks and 99 reflection cases in 16 bitcode modules.
- At `c7ff3c2`, the [GPU diagnostic](../crates/tools-gpu-test/README.md) moved pipeline and render job ownership
  into V3D. Without the AIR pipeline the C launcher and both Rust revisions produced identical 7,772-byte
  logs and 11 CLIF files. The two new diagnostic modules left the [runtime key](rust-host-tools.md#runtime-source-key)
  at `a9ca482`.

The `a9ca482` release run passed 255 targets and skipped 28 on Linux. Compared with `34a6d31`, the six offline
graphics workloads matched after excluding elapsed times. They cover 131 shared jobs, compositor failures and
recovery, stream boundaries, mip transfers, concurrent passes and depth and stencil stores. Native code in
these runs used ASan and UBSan with host IOKit substitutes. Both fixed-shader compilers verified 29 program
hashes and emitted the same 42,701-byte header. The `36beeee` freestanding build and lint passed all 33 targets
and the HEVC context stream matched the digest in the [Makefile](../Makefile).

In an object-only check, the Metal device compiled for ARM64 and x86-64 with diagnostics disabled and enabled.
All four Mach-O objects and the 31 Objective-C method warnings per build matched `34a6d31`. The local Clang
omitted two unavailable selector-stub switches. All four objects referenced the ordinary message dispatch
functions. This leaves signing, bundle loading and Intel execution open.

### Shared HEVC libraries and compositor submissions

**December 29, 2026 · Linux ARM64 · `a7016c8` through `41fabb1`.** These checks do not cover the signed
26B131 builds. The original C and C++ implementations remain at their upstream paths.

- At `a7016c8`, [HEVC layout](../crates/hevc-layout/README.md) and
  [bitstream processing](../crates/hevc-bitstream/README.md) became safe Rust libraries. Cargo's workspace
  release build passed with default settings and forced panic abort. The command, decoder and provider
  archives each had one panic handler in both builds. See [P092](issues/fixed/092-hevc-cargo-abort.md).
- [P094](issues/fixed/094-hdmi-rate-assertion.md) corrected the GCC sanitizer build of the HDMI fixture
  at `9a49003`. All seven compile-time divider checks remain. The C++ and Rust workloads exercise all
  33,376 packet and timeout cases.
- The [synthetic link](../kernel/interfaces/build.py) caught a reserved register in a 44-byte copy after
  the HEVC split. At `577ec4d`, [P095](issues/fixed/095-hevc-layout-copy.md) restored direct stores.
  All 34 freestanding targets built and passed lint. The link selected 464 names across 27 archives,
  with 497,604 bytes of code, 73,192 bytes of read-only data and 24,929 bytes of writable storage.
  The 38 notice and fileset checks passed. All four [QEMU workloads](../tests/cpu/run.py) passed at `a9ca482`.
- At `aed206d`, the [compositor](../crates/graphics-compositor/README.md) and V3D began using one
  backend, one writer table and one set of counters per slice. At `41fabb1`, Rust took ownership of the
  encoded descriptor across recording release, dependency waits and submission. The scoped 37 V3D and
  compositor targets passed in each profile. Both Darwin architectures produced the same
  [interface set](rust-ffi.md#combined-compositor-and-v3d) in local cross-builds.

At `41fabb1`, the default and release profiles each passed 259 targets and skipped 28 on Linux ARM64.
All six offline graphics workloads matched the earlier results after excluding elapsed times. The locked
offline workspace check and both Cargo release library builds passed. The installer key covered both
shared libraries with either Intel setting. The signing and reference Pi checks remain open.

### HEVC mapping, HDMI streams and Metal defaults

**December 29, 2026 · Linux ARM64 · `8d9fe78` through `54d7555`.** All changes preserve the original
C and C++ sources. The following checks use local fixtures and cross-compiled objects.

- At `8d9fe78`, the [HEVC mapping cursor](../crates/driver-hevc/src/address.rs) took over both passes,
  including window order, padding, chroma offsets and table sizes. Across 1,592 layouts, the native and Rust
  traces matched all 599,389 physical requests and 137,114,436 bytes of results, including the page tables,
  allocation failures and address-space limits. The identity workload accepted five trees and rejected four mutations.
- At `1157536`, [HDMI audio](../crates/driver-audio/README.md) moved format matching, rate changes, buffer
  bounds and speaker counts to Rust. The comparison matched 419,328 format and rate cases, 1,306,368 buffer
  checks and all 512 speaker masks. The C++ and Rust records matched across 5,505,224 bytes.
- At `3f22b00` and `e006f9d`, the [compositor](../crates/graphics-compositor/README.md) took over upload
  reuse and copying, held clears, queue selection and recovery after a failed wait or submission. All six
  offline graphics logs matched the earlier results at `21171d7` after removing elapsed times.
- At `f949cad` and `21171d7`, [Metal](../crates/graphics-metal/README.md#vertex-pulls-and-deferred-commands)
  made Rust the default for rendering and textures. The comparisons matched 1,751 selector strings,
  988,672 attribute reads, 397,232 records and 589,824 source selections. The texture switch preserved all
  16 Mach-O objects across both architectures, diagnostic settings and render and texture choices.
  [P097](issues/open/097-vertex-attribute-offset.md) tracks the existing unchecked vertex offset.
- At `21171d7`, both fixed shader tools matched all 29 program hashes and produced identical 42,701-byte
  headers. The ARM64 and Intel device objects each requested exactly the 36 Metal operations in the Rust
  device archive with diagnostics on and off. The cross-build lacked Apple framework linkage. Check the
  signed plug-in on macOS and run the Metal workloads before hardware verification.

At `21171d7`, the locked Cargo check, release libraries with default and abort panic settings and all
34 freestanding lint builds passed. The synthetic driver selected 468 names from 27 archives, with
497,956 bytes of code, 73,192 bytes of read-only data and 24,929 bytes of writable storage.
The [HEVC provider comparison](issues/fixed/096-hevc-provider-callbacks.md) gained correctly typed session
callbacks at `54d7555` after Clang diagnosed an incompatible call through the scripted engine table.

### HEVC driver and compositor draw calls

**December 29, 2026 · Linux ARM64 · `95d3cf0` and `2c8fd2e`.**

The [compositor](../crates/graphics-compositor/README.md) now calls stage selection, validation, raster
planning, pooled surface setup and V3D job attachment directly. Native callbacks project only active fields
and keep the client draw and destination alive for the call. All 37 focused targets passed in each profile.
The offline runs matched the previous six workloads. The [production archive](rust-ffi.md#combined-compositor-and-v3d)
exposes 158 names on Linux ARM64 and both Darwin targets. The comparison archive retains 280.

[HEVC admission](../crates/driver-hevc/README.md) now uses [layout](../crates/hevc-layout/) and
[register planning](../crates/hevc-registers/) directly. The driver no longer links the separate command archive.
The native reference and Rust matched on 24,300 open requests and 51,514 submissions, including 184 successful
opens and 35,975 accepted jobs across the four streams. All 371,948,166 bytes matched. The command workloads
agreed on 60 register plans and on 35,059 accepted and 13,619 rejected FIFO streams.

At `2c8fd2e`, the default, release and Clang ASan and UBSan profiles each passed all 261 compatible
targets and skipped 28 macOS-only targets. The 34 freestanding targets passed lint and built.
The synthetic driver linked 26 archives
and selected 465 names, with 498,212 bytes of code, 73,192 bytes of read-only data and 24,929 bytes of
writable storage. The CABAC digest and 38 notice and fileset checks passed. The locked Cargo workspace
check and release libraries passed with the default panic strategy and forced abort. The native sanitizer
profile covers the C and C++ callers. Full Rust instrumentation, Intel execution, signed 26B131 builds
and the final Pi checks remain open.

### Compositor targets, GPU cache policy and boot reservations

**December 29, 2026 · Linux ARM64 · `5fd91ac` through `2e85b38`.**

- The [compositor](../crates/graphics-compositor/README.md) owns the draw record, picture hash, tile coverage,
  failed job cleanup, target selection and blur crop. It can inspect parked work before moving a job and
  retains the native halo calculation. The 37 V3D and compositor targets passed in each host profile. Checks
  covered 26,112 draw records and hashes, 28,672 submission sequences, 1,024 parked jobs, 11,412 geometries
  and 288 scanout sequences. All 229 cache files matched. [Interface counts](rust-ffi.md#combined-compositor-and-v3d)
  agree across Linux ARM64 and both Darwin targets.
- At `160a214`, the [GPU driver](../crates/driver-gpu/README.md) began choosing cache operations and computing
  utilization percentages in Rust. A native sanitizer comparison matched 777,600 cache plans and 131,072
  polls across 53,960,704 bytes, including repeated handles, scratch aliases and counter wrap.
- At `e9f2aea`, [AIR entry analysis](../crates/graphics-air/src/air2nir/interface.rs) moved into interface
  binding. Across 122 entries, all 671,212 bytes of interface and shader records matched. Fourteen device-store
  cases also matched on the vertex path. The native emitter now imports 34 AIR names.
- At `cc34ed2`, the [image builder](rust-host-tools.md#stage-1-reservations) took over memory reservations,
  kernel data bounds and USB frame translation. Eighteen fixed-seed synthetic images matched down to the last
  byte. [P098](issues/open/098-wifi-image-layout.md) records a pre-existing discrepancy in the standalone
  Wi-Fi image check. This comparison did not sign or boot images.

The local EL1 link at `2c8fd2e` produced 15,488 support bytes and 40 dispatch bytes before binding to an
Apple image. EL2 used 8,721 bytes of its 64 KiB reservation. All four QEMU CPU workloads passed. The pinned
TF-A timebase build produced a 32,874-byte binary. At `e9f2aea`, all 34 freestanding targets built and passed
lint. The synthetic driver linked 467 project names across 26 archives. It used 498,308 bytes of code,
73,192 bytes of read-only data and 24,849 bytes of writable storage. Signed builds still require the matching
26B131 inputs and macOS tools.

### Rust AddressSanitizer on Linux ARM64

At `21108cf`, an isolated, build-only run using the nightly below built 380 targets. The 25 unit
binaries contained ASan load or store checks. Of those, 23 had checks in named project or unit functions.
For Bluetooth and Ethernet that scan identified load or store checks only in generated helpers. Of 51
Rust static archives, 50 imported load or store checks. NVRAM initialized ASan without those imports. None of these
artifacts ran. Keep thread and dependency coverage open.

At `bfe4d6b`, all 261 compatible targets passed with GCC ASan and UBSan on native tests.
The [HDMI reference](issues/fixed/094-hdmi-rate-assertion.md)
ran all 33,376 cases in 14 shards. At `e9f2aea`, all 261 compatible targets passed in an isolated Bazel build
with AddressSanitizer on first-party Rust and ASan and UBSan on the native tests. Twenty-eight macOS targets
were skipped. All 22 Rust unit binaries contained instrumented memory accesses and passed 116 tests. Fifty
of 51 generated Rust static archives imported ASan load or store checks.
The [NVRAM operation](../crates/driver-nvram/src/ffi.rs)
receives three integers by value and had the runtime initializer only.

Use a separate source snapshot for this diagnostic. Change only the Rust toolchain version in its
`MODULE.bazel` to `nightly/2026-09-28` (Rust 1.101.0-nightly, `d080e7dff`). Allow only the snapshot’s
module lockfile to update. Keep the checked-in Rust 1.100.0 pin, lint settings and production builds intact.

```sh
bazelisk test --config=ci --config=sanitize --nocache_test_results --lockfile_mode=update \
  --@rules_rust//rust/toolchain/channel:channel=nightly \
  --@rules_rust//rust/settings:extra_rustc_flag=-Zsanitizer=address \
  --@rules_rust//rust/settings:extra_rustc_flag=-Zexternal-clangrt \
  --repo_env=CC="$(command -v clang)" --repo_env=CXX="$(command -v clang++)" \
  --repo_env=BAZEL_COMPILER=clang --linkopt=--driver-mode=g++ //crates/...
```

The C++ link driver supplies the shared sanitizer runtime. A separate `nightly/2026-12-21` run at
`bfe4d6b` passed 260 targets. Its compiler lint rejected two callback closures that Rust 1.100.0 requires
for C function pointers. The six offline graphics workloads also matched their baseline output with Rust
ASan and native ASan and UBSan at `e9f2aea`, excluding elapsed times. Leak detection was disabled for those
offline workloads. This evidence leaves Rust thread checks, uninstrumented dependencies, skipped platform
tests and actual device memory outside the verified scope.

### Pipeline lookup and Stage 1 generation

**December 29, 2026 · Linux ARM64 · through `ced038d`.**

| Phase | Source and operation | Rust owner | Native work |
| --- | --- | --- | --- |
| 6 · `9af5dbc` | [Compiler](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) inline sampler and attachment decisions | [Sampling](../crates/graphics-compiler/src/texture_ffi.rs) and [stage creation](../crates/graphics-compiler/src/render/templates.rs) | Mesa half conversion, allocation and diagnostics |
| 7 · `26f7c84` | [Compositor](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/compositor/mfws.c) draw and scanout pipeline lookup | [Draw inputs](../crates/graphics-compositor/src/drawing_ffi/inputs.rs) and [cache](../crates/graphics-compositor/src/pipeline.rs) | Stable pipeline addresses and native compiler |
| 21 · `4bdb1a2` and `ced038d` | [Packer](../kernel/pack.py) startup fragments and payload order | [Generator](../crates/tools-image-builder/src/stage1.rs) and [layout](../crates/tools-image-builder/src/layout.rs) | ARM64 instructions, native helpers, assembly and linking |

All 65,536 render pipeline traces matched across 5,173,676 bytes, including disabled rasterization with a
fragment shader, linked and deferred creation, and failures. The [compositor](rust-ffi.md#combined-compositor-and-v3d)
passed 98,352 pipeline and 4,121 cache comparisons. All 2,723 NIR comparisons and 229 cache files matched.
The final [Stage 1 comparison](rust-host-tools.md#stage-1-source) matched 27 complete synthetic images.

At `ced038d`, each of the default, release, Clang native sanitizer and
[separate Rust ASan](#rust-addresssanitizer-on-linux-arm64) runs passed 261 targets and skipped the same
28 macOS targets. The 22 Rust unit binaries passed 116 cases. All 34 freestanding targets and the
38 notice and fileset checks passed. The synthetic driver linked 467 project names from 26 archives.
Both freestanding EL1 and EL2 links reproduced the sizes at `2c8fd2e`. All four QEMU CPU workloads passed.
The locked offline Cargo workspace check and release library builds passed with both panic settings.
The [installer source key](rust-host-tools.md#runtime-source-key) includes all eight startup templates.

Six offline graphics workloads matched `34a6d31` after excluding elapsed times, both with and without
Rust ASan. Native ASan and UBSan were enabled for both runs. Leak checks stayed off for these workloads.
All 29 fixed programs matched the pinned hashes and both generators produced the same 42,701-byte header.
The Darwin arm64 and x86_64 device objects each imported the 36 Metal names with diagnostics on and off.
The same 31 method warnings remained per build. Cross-compiling did not exercise Intel code, link a signed
bundle or verify a device. The [interface check](rust-ffi.md#current-interfaces) excludes indirect calls.

### SD inspection and graphics dispatch

**December 29, 2026 · Linux ARM64 · `f6c6511` through `3a24ab7`.**

- At `647777a`, [SD inspection](../crates/driver-block/src/gpt/card.rs) began checking the startup GUID
  within the same Rust operation as recovery. Repair still requires an explicit request. A write attempt
  always triggers a fresh prefix read, including after a failed write. The native reference, previous Rust
  path and three new profiles produced identical 61,159,104-byte traces over 1,728 cases and 90 simulated
  writes per run. Both boot-device harnesses passed all 47 cases. No drive was written.
- At `6878705`, [compute dispatch](../crates/graphics-compiler/src/compiler_ffi.rs) took over scheduling
  inside the lock. A 36-call comparison matched 17,620 bytes including failed submissions in slices 1–11,
  exact timing updates and lock release. Grid, argument buffer and partial workgroup results also matched.
- At `f6c6511`, Rust started writing mapped vertex and parameter buffers, including the scanout quad.
  Checks covered 98,304 parameter cases, 11,412 geometries, 26,112 draw plans and hashes and 288 scanouts.
  At `3a24ab7`, [direct V3D calls](../crates/graphics-v3d/src/compositor.rs) replaced pooled target setup,
  scanout copies and blur transfers. All 229 cache files, 11 GPU command dumps and 99 log lines matched.

At `3a24ab7`, default, release, native Clang ASan and UBSan, and isolated Rust ASan runs each passed
261 targets with 28 macOS skips. All six offline graphics comparisons repeated the results at `ced038d`
with and without Rust ASan. The 34 freestanding targets, 38 notice and fileset checks, Cargo checks and
both release library builds passed. The synthetic link used 498,052 code bytes and selected 463 names.
Hosted and freestanding archives defined the same 503 names. The
[callback audit](rust-ffi.md#tracing-indirect-calls-in-local-builds) tracks remaining indirect calls.
The [x18 warning](issues/open/082-reserved-register.md) remains. All object checks passed.

### Shared firmware reader and graphics setup

**December 29, 2026 · Linux ARM64 · `cf01bba`.** The following changes reached host integration.

- At `f9ad0b0`, eight discovery paths started borrowing the tree directly. Across 235 property records the
  retained C++ implementation, previous Rust callback and new reader agreed byte for byte. Cases included
  absent and empty properties, malformed trees, a null pointer, the 40-byte header and the 1 MiB limit.
  Focused runs passed 42 targets per profile and 47 boot device cases. The separately linked archives
  produced five private copies of the reader. Synthetic driver text grew from 498,052 to 506,596 bytes.
  Recheck the 8,544-byte increase on the full link before considering changes to archive boundaries.
- At `c9dd03b`, the compute resource port matched 19,045,248 bytes of parameter blocks, bindings, shadow
  choices and diagnostic records across 4,096 dispatches with native ASan and UBSan. The comparison
  included 10,631 bindings, 8,294 mip requests, 5,022 reuses and 1,764 format rejections.
- At `cf01bba`, compositor setup retained the first-use log order, optional user cache, required explicit
  cache and three allocations per slot. All 229 cache files and 11 GPU command dumps matched. The first
  connection to a live IOKit device still needs the reference board.

Each of the default, release, Clang ASan and UBSan, and combined nightly Rust ASan and Clang runs passed
261 targets and skipped 28 macOS-only targets. The Rust run instrumented the 22 unit binaries (116 cases).
Of 51 static libraries, 50 had instrumented accesses. The remaining NVRAM initializer returns a value.
Locked offline Cargo checks and both HEVC release builds passed with one panic implementation each.
The six simulated graphics workloads matched `34a6d31` after removing timings, with and without Rust ASan.
Leak checking was disabled for these graphics comparisons. All 29 shader hashes and the 42,701-byte
generated header matched. Both diagnostic settings of `device.m` compiled for ARM64 and Intel with the
same 31 warnings. Neither set of Darwin production Rust objects imported a named C symbol defined by Rust.

All 34 freestanding targets built and passed lint. Each driver archive set defined the same 503 names.
The synthetic link selected 463 of them and contained 732 direct branches into the selected code.
Checks for runtime dependencies, floating-point instructions and x18 passed with the existing P082 warning.
The address-load scan found 45 argument loads and seven possible callback roots, down from 53 and 15 at
`3a24ab7`. It can miss indirect calls. Source review confirmed the eight firmware callbacks were gone.
The fileset and 38 notice checks passed. The synthetic link uses dummy kernel interfaces. Both signed
kernel builds and final Pi checks remain open.

### SDIO discovery, RTC and shader compilation

**December 29, 2026 · Linux ARM64 · `2425270`.** The host comparisons covered the following operations.

- At `29260ee`, paired AIR arithmetic matched 1,440 calls including null and private destinations,
  multiple buffers, prior errors and malformed inputs. The comparison covered 1,092,496 bytes of NIR and
  150,048 bytes of primary results, write flags and diagnostics. All 122 full translations matched.
- At `93af4d5`, SDIO command traces matched across 303 CIS and 1,240 core cases. The retained C++ paths,
  earlier Rust callbacks and all three new profiles each produced 2,082,025 bytes. The inputs included
  failed pointer reads, window changes, partial writes, command errors and timeouts.
- At `a9051bd`, pipeline cache misses matched 229 shader cache files and 11 GPU command dumps. All six
  simulated workloads matched the logs at `34a6d31` after timing normalization with native ASan and UBSan,
  both with and without Rust ASan. Leak checks were off for these workloads. All 29 program hashes and
  42,701 bytes of generated headers matched. The ARM64 and Intel Darwin objects had the same project
  symbol sets, with no named C import provided by another Rust archive. Each Metal configuration retained
  the same 31 warnings. EL1 support linked at 15,488 bytes, EL2 at 8,721 bytes and TF-A at 32,874 bytes.
  All four QEMU CPU checks passed.
- At `2425270`, the [RTC fixture](../crates/driver-rtc/src/tests/firmware.rs) kept all 112 assertion
  sites across eight cases. Three profile builds had no `pectin_rtc_*` names in the linked unit binary.
  The freestanding RTC object retained its public names and all 618 instruction words.

Both `a9051bd` and `2425270` passed 261 targets in each of the default, release, native Clang ASan and
UBSan, and combined nightly Rust ASan and Clang runs. Each skipped 28 macOS-only targets. The previous
GCC sanitizer run at `cf01bba` also passed 261. Both combined runs covered all 116 cases in 22 instrumented
unit binaries. Fifty of 51 static libraries had instrumented accesses. The remaining initializer returns
a value. Locked offline Cargo checks, both HEVC release configurations, freestanding lint and builds for
34 targets, fileset and notice checks passed. The 26 hosted and freestanding driver sets defined the same
503 names. Each synthetic link selected 463 with 730 direct branches, 507,076 bytes of executable code
and the existing x18 warning. Neither build includes the target kernel's real addresses or signature.
Full signed builds and hardware verification remain open.

### RP1 mappings, AIR globals and compositor locking

**December 29, 2026 · Linux ARM64 · `a49035a`.**

- At `e2e2877`, 152 global references produced identical output before and after the port, including
  638,348 bytes of NIR and metadata and 21,320 bytes of diagnostics. Cases included shared alignment
  and overflow, reused and exhausted sampler slots, aggregate padding, missing initializers and tables
  from zero bytes to beyond 32-bit sizes. All 122 full translations matched.
- At `7dbceb6`, six simulated graphics runs matched with native ASan and UBSan, with and without Rust
  ASan. The comparisons excluded timing and disabled leak checks. Before and after the port, 229 cache
  files and 11 command dumps matched. Both shader generators agreed on 29 hashes and 42,701 header bytes.
  Both diagnostic settings of the Metal device compiled for ARM64 and Intel with the same 31 warnings.
  Neither set of Darwin production archives imported a named C symbol supplied by Rust. The ordering fixture covers held
  clears. Direct execution of `mfws_flush_for` remains open.
- At `a49035a`, 315 simulated RP1 preparation traces matched both earlier Rust and retained C++. They
  covered bank failures, address overflow and displacement, locks, register order and repeated setup.
  A trial combining the static library and reusable code in one Cargo package lost the panic handler
  when RP1 built alone and duplicated it when both drivers built. The separate safe library keeps each
  handler with its driver. Both drivers built separately and together, and all 35 freestanding packages
  built together with locked offline Cargo for `aarch64-unknown-none-softfloat` and with Bazel lint.

The default, release, native Clang ASan and UBSan, and combined nightly Rust ASan and Clang profiles each
passed 261 targets at `7dbceb6` and 263 at `a49035a`, skipping 28 macOS targets. The GCC sanitizer run at
`2425270` passed 261. The combined runs covered 116 cases in 22 instrumented Rust unit binaries and
instrumented accesses in 50 of 51 static libraries. The value-only NVRAM initializer remains the exception.
Locked offline Cargo workspace checks, both HEVC panic configurations, fileset and notice checks passed.
The 26 driver archives matched by project symbol across hosted Bazel, freestanding Bazel and freestanding
Cargo builds. Of 503 names the synthetic link selected 463, with 730 direct branches. The executable
section grew by 224 bytes to 507,300. Reserved-register checks passed with the existing compiler warning.
The full kernel builds, signatures and final board checks remain open.

### Storage requests and shader operands

**December 29, 2026 · Linux ARM64 · `9051c75`.**

- At `f7bb45f`, Rust began reading the active client stages and texture fields. At `9051c75`, frame
  construction moved into Rust. Both ports preserved 229 shader cache files and the simulated graphics
  workloads. [MIR review](rust-ffi.md#tracing-indirect-calls-in-local-builds) caught three calls through
  C declarations inside the compositor. After splitting the wrappers, neither default nor all-feature
  MIR showed a direct call to those entries.
- At `1fe7d57`, 3,600 storage traces agreed across three hosted profiles and the freestanding object.
  All 47 boot device cases passed with C++, hosted Rust and freestanding Rust. During this change, an
  intermediate build copied a 72-byte firmware declaration using a routine with three writes or reads
  of w18. At `0d8ed9d`, borrowing the declaration and resetting it after publication avoided that copy.
  See [P082](issues/open/082-reserved-register.md) for the compiler warning and inspection requirement.
- At `3c7466d`, the AIR value resolver matched 122 full translations, 152 global cases, 1,440 paired
  operations and 1,728 repeated constant and GEP lookups, including diagnostics. The last set covered
  1,109,280 bytes. All five call emitters now share the resolver.
- At `a10e5d7`, 1,836 simulated NVMe records matched both earlier Rust and retained C++ through queue
  setup, trim publication, bounds checks, submission failure and slot release. RP1 DMA references in
  the NVMe object fell from 11 to eight. The remaining references have independent native callers.

The default, release, Clang ASan and UBSan, and combined nightly Rust ASan and Clang runs each passed
263 targets at `1fe7d57` and `3c7466d`, then 265 at `a10e5d7` and `9051c75`. Each skipped 28 macOS-only
targets. At `a10e5d7`, native GCC ASan and UBSan also passed 265 targets.
All 116 cases in 22 Rust unit binaries used instrumented builds. Fifty of 51 static libraries
contained instrumented accesses. The NVRAM initializer returns a value. At `9051c75`, six simulated
graphics workloads matched with native sanitizers and with Rust ASan added. Leak checks were off for
these workloads and logs excluded timings. Both shader generators agreed on all 29 program hashes and
the 42,701-byte header. Both diagnostic settings of the Metal device compiled for ARM64 and Intel with
the same 31 warnings. Neither set of Darwin production archives imported a named C symbol supplied by Rust.

All 36 freestanding packages built together in locked offline Cargo and passed Bazel lint and builds.
The 26 driver archives agreed on 501 project exports across hosted Bazel, freestanding Bazel and Cargo.
At `a10e5d7`, all 501 passed separate object inspection, including 40 additional Wi-Fi entries.
The synthetic link selected 461 names and 723 direct branches, with 508,324 bytes of executable code.
Fileset, notices and both HEVC panic configurations passed. A standalone Cargo build of the CPU converter
requires the four stream functions supplied by [Bazel](../crates/tools-cpu-translate/BUILD.bazel).
Linking the same [stdio adapter](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/tools-cpu-translate/native/host_abi.c) explicitly matched the
Bazel converter on 16 input lengths, three I/O failures and two SIGPIPE dispositions. At `1fe7d57`, all other packages
built with Cargo's `--all-targets` on Linux. Both signed kernel builds and final Pi checks remain open.

### AIR instruction dispatch and draw encoding

**December 29, 2026 · Linux ARM64 · `d8f74af`.**

- At `0c05c51`, 5,888 AIR control flow traces matched the preceding translator over 7,879,360 bytes of
  NIR and metadata. The comparison included 1,808 successful translations. Existing pointer walks, block
  ordering and uniformity checks passed under native ASan and UBSan.
- At `2b055a5`, surface and held clear access moved to Rust. The compositor matched 229 cache files,
  124 normalized trace lines and 131 shared jobs. The submission slot remains 80 bytes.
- At `ed15bce`, render encoding matched 48,988,839 bytes across 896 draw batches with 1,112 subdraws.
  The comparison included 742 failed batches in each of four profiles and checked partial uploads,
  table allocation failures and cleanup.
- At `d8f74af`, direct AIR instruction dispatch matched 4,488 cases over 5,971,424 bytes of NIR,
  metadata and operand records. Control flow, shader entries, paired results, globals and repeated
  lookups still matched. The unordered floating-point test passed against the old production archive
  and the new comparison archive. See the [interface counts](rust-ffi.md#current-interfaces).

At both `ed15bce` and `d8f74af`, default, release, native Clang ASan and UBSan, and combined nightly
Rust ASan and Clang builds each passed 265 targets. Each skipped 28 macOS-only targets. All 22 Rust
unit binaries were instrumented and passed 116 cases. Six offline graphics logs matched after removing
timings, with leak checking off, both with and without Rust instrumentation. Both shader generators
agreed on 29 hashes and the 42,701-byte header. The ARM64 and Intel Metal device objects compiled with
both diagnostic settings and 31 warnings apiece. Neither set of Darwin production archives imported a
named C symbol supplied by another Rust archive.

Bazel and locked offline Cargo built all 36 freestanding packages. The 26 driver archives agreed on
501 project symbols across hosted Bazel, freestanding Bazel and Cargo. The synthetic driver link
selected 461 symbols and 723 direct branches. Both HEVC panic configurations and all 38 fileset and
notice checks passed. Building and signing both real kernels still requires macOS and the private
26B131 inputs. Pi verification remains deferred.

### AIR memory and render state

**December 29, 2026 · Linux ARM64 · `938a480`.**

- At `211aa1c`, the compositor replaced five callbacks for stream slots, blur storage and parked jobs.
  The comparisons matched 229 cache files, 124 trace lines and 131 shared jobs. At `316d703`, host
  inspection of C and Rust LLVM IR confirmed relaxed byte accesses to the startup flag. The compositor
  still publishes its first attempt before opening the log. [P020](issues/open/020-compositor-initialization.md)
  remains open for the timing of real callers.
- At `6ef7242`, the AIR translator matched `d8f74af` on 529 functions in 28 modes. All 14,812 cases
  agreed on diagnostics and 20,893,124 bytes of NIR, cache and metadata. The checks included argument
  buffers, loads, stores, GEP offsets, aggregates, clip arrays and returns.
- At `938a480`, draw state matched 52,739,904 bytes over 1,344 batches, including 1,588 subdraws and
  1,162 intentionally failed batches. The comparison included 176 counter allocations, 208 visibility
  diagnostics, 196 partial clips and 108 fixed bounds. Neither configuration of the
  [LLVM scan](rust-ffi.md#checking-direct-calls-in-llvm-ir) found a direct call to a Rust-defined C symbol.

At `211aa1c`, `6ef7242` and `938a480`, default, release, Clang ASan and UBSan, and combined nightly Rust
ASan and Clang runs each passed 265 targets and skipped 28 macOS-only targets. The GCC sanitizer run
also passed 265 at `211aa1c`. All 116 cases in the 22 instrumented Rust binaries passed. The six offline
graphics logs matched with native instrumentation alone and with Rust ASan added. Comparisons excluded
timings and disabled leak checks. All 29 shader hashes and the generated header matched. Both diagnostic
settings of the ARM64 and Intel Metal device compiled with the same 31 warnings per object.

At `211aa1c` and `938a480`, eight more [shader checks](../tests/graphics.sh) matched across both
instrumentation configurations. Sampling covered 936 shaders, texels 4,403, texture units 2,245, attributes
808, workgroup coarsening 160, imageblock hoisting 9,450 and imageblock flushes 11,797. Of 4,015 compute
variants, 2,975 serialized and 1,040 were rejected. All 4,015 repeat queries hit the cache.

All 36 freestanding packages built. Hosted Bazel, bare-metal Bazel and bare-metal Cargo agreed on 501
exports across 26 driver archives. The synthetic link selected 461 names and 723 direct branches.
The 38 fileset and notice checks and both HEVC panic configurations passed. Both signed 26B131 builds
and final Pi verification remain open.

### Shader entries and WindowServer draws

**December 29, 2026 · Linux ARM64 · `d45e1ed`.**

- At `f264b6e`, the entry controller took over startup checks and lock order. The six simulated jobs
  matched with the production entry ABI and the scripted comparison where required. The native object
  references the startup flag only in its initializer and setup table.
- At `ea2d29c`, the AIR call comparison matched 8,938 translations over 218 inputs in 41 modes,
  including 13,160,460 bytes of NIR, cache, flags and metadata. The earlier memory, instruction and
  control flow comparisons still matched. One development run mixed objects from different revisions
  of the block emitter and failed in shared jobs. Rebuilding the matched
  [AIR inputs](../crates/graphics-air/README.md) restored all six workloads.
- At `669d62f`, split handling matched all 71,077,632 bytes across 768 batches. The traces covered 538
  encoding attempts, 158 list splits, 172 resource splits and 330 mirror preparations. Encoding,
  submission and restart each failed in 104 cases. All three hosted profiles and nightly Rust ASan
  agreed with the previous controller.
- At `036b129`, entry translation matched 120 shaders and two diagnostics over 679,136 bytes. Only
  `mf_air_translate` remained as a Rust import in the native translator on Linux and both Darwin targets.
  At `d45e1ed`, production AIR exported nine project names. The comparison archive exported 56.
- At `3635872`, 1,048,576 WindowServer read decisions and draw plans agreed, including 389,085 accepted
  descriptors. The replay also matched 262,144 pixel format queries, 131,072 color programs and 65,536
  clipped areas with vertex masks. All four native comparison device objects stayed byte-identical.

At `f264b6e`, `ea2d29c`, `669d62f`, `036b129` and `d45e1ed`, each of four profiles passed 265 targets
and skipped 28 macOS-only targets. These were default, release, native Clang ASan and UBSan, and combined
nightly Rust ASan and Clang. All 116 cases passed in 22 instrumented Rust binaries. All six simulated
graphics workloads matched with and without Rust ASan. The comparisons excluded timing and disabled
leak checks. At `d45e1ed`, the eight [additional shader logs](#air-memory-and-render-state) matched
`211aa1c` in both configurations. Six more fixtures matched `669d62f`. They covered 465 compositor
fragments, a vertex shader, 302 complete shaders, 112 block compression cases, 1,586 math cases,
19,780 lowering cases, 180 private arrays and ordered and unordered comparisons after optimization.

At `d45e1ed`, both shader generators matched 29 program hashes and a 42,701-byte header. The ARM64
and Intel device objects compiled in both diagnostic modes with 31 warnings each. The corresponding
Darwin archives supplied every imported `pectin_*` name. No direct call to a Rust-defined C symbol
appeared in either [LLVM scan](rust-ffi.md#checking-direct-calls-in-llvm-ir). Indirect calls remain under
review. All 36 freestanding packages built. The 26 driver archives agreed on 501 exports and the synthetic
link selected 461. All 38 fileset and notice checks and both HEVC panic configurations passed.
Neither signed 26B131 kernel has been rebuilt here. Final Pi verification remains open.

### Pending passes, visible functions and fragments

**December 29, 2026 · Linux ARM64 · `e00e009`.**

- At `01ea78f`, pass traces matched across 726,586 bytes and 256 modes. Of 1,536 attempts, 1,056
  succeeded and 480 failed. Traces included 1,920 writer waits, 38,368 write publications and 2,304
  output marks. The replay covered three hosted profiles and nightly Rust ASan.
- At `685e7ff`, visible function linking matched 664 translations of 320 inputs across 3,611,632 bytes
  with three diagnostic buffer lengths for failures. All 122 entry translations matched across 679,136
  bytes. A separate LLVM 23 comparison reproduced [P099](issues/fixed/099-air-linked-declaration.md).
  The Rust path reports the existing link error when LLVM replaces the destination declaration.
- At `e00e009`, generic fragment routing matched 1,048,576 configurations in each of three profiles.
  A second matrix covered prefilled raster state. The native and Rust image, blend and fragment
  fixtures also agreed under Clang ASan and UBSan with leak checks enabled. Both Darwin architectures
  resolved all 41 Metal imports in both diagnostic modes. All 29 shader hashes and the complete
  42,701-byte generated header matched.

At `01ea78f` and `e00e009`, default, release, Clang ASan and UBSan, and combined nightly Rust ASan
and Clang each passed 265 targets and skipped 28 macOS-only targets. All 116 cases passed in the 22
instrumented Rust binaries. With timing excluded and leak checking off, six simulated graphics workloads
matched with and without Rust ASan. At `e00e009`, eight shader logs in both configurations matched
`211aa1c` and six additional logs matched `669d62f`. Both [direct call scans](rust-ffi.md#checking-direct-calls-in-llvm-ir)
were clear. The mixed compiler still needs callback review.

All 36 freestanding packages built. Hosted and freestanding driver archives agreed on 501 exports.
The synthetic link selected 461. All 38 fileset and notice checks and both HEVC panic configurations
passed. Both signed 26B131 kernels and the final Pi workloads remain open.

### AIR bindings, buffer reuse and display copies

**December 29, 2026 · Linux ARM64 · `e0c0164`.**

- At `d11b3e3`, 524,288 surface attempts per profile matched, including 34,929 imports and 431,298
  waits under simulated device operations. At `00a5ce1`, 262,144 copies matched all 1,474,470
  vertices, 11,509 repeated availability probes, 4,911 isolated submissions and 10,456 damage events.
- At `a723d2e`, 256 buffer replay modes matched 907,191 bytes in four profiles. The trace included
  23,625 buffer destructions, 1,408 pool snapshots, 128 clears with outstanding pins and 256 mixed
  releases. The [compiler archive](rust-ffi.md#compiler-calls-at-9af5dbc) has 62 comparison-only names.
- At `bed5201`, 3,095 translations from 1,481 interface modules matched all 16,883,032 bytes of
  shader metadata, code and diagnostics. At `e0c0164`, 149 translations of 125 control-flow modules
  matched all 900,568 bytes. These covered all-null and two-buffer pointer merges, NaN and infinity
  flags and unsupported terminators. The earlier 122 entry, 664 link and 3,095 interface cases still matched.
- At `e00e009`, GCC ASan and UBSan passed 265 targets with 28 macOS skips. All four QEMU CPU checks
  and 21 host converter cases passed. The EL1 link with no kernel-specific sites used 15,488 bytes
  plus 40 dispatch bytes. EL2 used 8,721 bytes and the TF-A image used 32,874 bytes.

At `a723d2e`, `bed5201`, `00a5ce1` and `e0c0164`, each of the four profiles passed 265 targets with
28 macOS skips. These covered default, release, Clang ASan and UBSan, and combined Clang and nightly
Rust ASan. All 116 Rust cases passed across 22 instrumented binaries. Six simulated GPU workloads
agreed with and without Rust ASan, excluding timing and with leak checks off. The eight shader logs
in both configurations matched `211aa1c` and six more matched `669d62f`. The three paired fragment
fixtures passed with leak checks enabled. Both shader generators agreed on the complete header and
29 hashes. At `e0c0164`, both ARM64 and Intel objects resolved all 46 Metal imports in both diagnostic
modes. Both [direct scans](rust-ffi.md#checking-direct-calls-in-llvm-ir) found zero pairs.

All 36 freestanding packages built. The 26 driver archives agreed on 501 exports. The synthetic link
selected 461, including one data symbol. The [callback table review](rust-ffi.md#driver-callback-tables)
identified four routes for closer review. Both HEVC panic configurations and 38 fileset and notice
checks passed. The signed 26B131 images, Intel execution and reference Pi workloads remain open.

### Controller startup and pipeline ownership

**December 29, 2026 · Linux ARM64 · `48fbc1f`.**

- At `70203b4`, 256 pipeline lifetime cases matched 76,411 bytes in four profiles. These included
  576 polls, 384 cancellations, 1,408 snapshots, worker takeover and four refusal paths. The portable
  configuration checks covered caching, dynamic shaders and deferred setup. The Mach thread-priority
  check still requires macOS.
- At `4c656cf`, 65,536 simulated SD clock and control sequences matched 13,812,157 bytes, including
  delays, polling order and high-speed retries. At `48fbc1f`, 32,768 NVMe startups matched 31,059,504
  bytes, including wrapping deadlines, fatal status, failure and online state. Both comparisons used
  the reference C++, previous Rust, current hosted Rust and freestanding ARM64 object.
- At `82e4070`, 1,048,576 tint, display color and YCC cases per profile matched the original bytes.
  The copy replay matched 262,144 attempts. Target code preserved three double and one single fused
  multiply-add operations on ARM64 and separate multiply and add on Intel.

At `82e4070` and `48fbc1f`, default, release, Clang ASan and UBSan, and combined nightly Rust ASan
and Clang each passed 265 targets with 28 macOS skips. All 116 cases passed in 22 instrumented Rust
binaries. All six simulated GPU workloads, eight shader logs, six additional shader fixtures and
three paired fragment fixtures matched. Ten more [AIR workloads](../tests/graphics.sh) agreed with
and without Rust ASan. These covered clipping, argument buffers, arithmetic, grids, partial groups,
targets, address spaces, texture reads, OpenCL and function constants. The offline runs excluded
timing and disabled leak checking. The paired fragment fixtures used leak checks. All 29 shader hashes
matched. Both diagnostic modes on both Darwin architectures resolved all 46 Metal device imports and
the three new compositor entries.

All 36 freestanding packages built. At `48fbc1f`, all 26 archives agreed on 499 driver names in
hosted Bazel, freestanding Bazel and freestanding Cargo. The synthetic link selected 459 names with
719 direct branches in both diagnostic modes. Executable size was 508,932 bytes with diagnostics
off and 509,092 with them on. Both HEVC panic configurations and 38 fileset and notice checks passed.
The [indirect route review](rust-ffi.md#driver-callback-tables), signed 26B131 builds and the final
reference Pi pass remain open.

### Admin queues, pipeline variants and WindowServer kernels

**December 29, 2026 · Linux ARM64 · `326e738`.**

- At `290ca95`, NVMe command tagging pulled a copy using x18 into the driver. With
  [the fix at `7891679`](issues/fixed/100-nvme-command-copy.md), 32,768 admin sequences matched all
  85,886,256 bytes across four implementations. Both synthetic links and the all-export object passed
  the register check. Startup and standalone commands share the queue without a native submission hop.
- At `326ed9a`, the 256-case pipeline comparison matched all 76,411 bytes in four profiles, covering
  576 polls and 384 cancellations. Two 16-case worker runs matched when launching either thread failed
  and when fragment compilation failed with both workers live. Both joins finished before publication.
  The three portable configuration checks passed. Mach thread priority still requires macOS.
- At `326e738`, each profile matched 524,288 kernel attempts, 65,536 blur cases with competing NaNs,
  infinities and signed zero, and 1,048,576 display color cases. ARM64 preserves the original fused
  arithmetic. Intel emits separate operations. All four reference Metal objects were byte-identical.
  All 48 Metal imports resolved on each Darwin architecture with diagnostics off and on.

Default, release, GCC and Clang ASan with UBSan, and nightly Rust ASan with Clang each passed 265 targets.
Each skipped 28 macOS targets. All 116 cases passed in 22 instrumented Rust binaries. Six offline GPU
workloads, eight NIR logs and ten AIR workloads matched with and without Rust ASan. The offline runs
excluded timing and disabled leak checks. Three paired fragment fixtures included leak checks. Six
more shader fixtures and all 29 program hashes matched. Four CPU checks passed under QEMU. The host also passed 21
converter comparisons, 14 file-backed installer checks and 38 fileset and notice checks.

All 36 freestanding packages built. The 26 driver archives agreed on 500 names across hosted Bazel,
freestanding Bazel and freestanding Cargo. Both synthetic links selected 460 names with 716 direct
branches. Executable size was 510,052 bytes with diagnostics off and 510,212 with them on. The EL1
support link without kernel-specific sites used 15,488 bytes and 40 dispatch bytes. EL2 used 8,721
bytes and TF-A used 32,874. Both HEVC panic configurations passed.
Three [driver callback routes](rust-ffi.md#driver-callback-tables) remain to review.
Signed 26B131 builds, Intel execution and the final Pi pass remain open.

### Card recovery, texture filtering and vertex reuse

**December 29, 2026 · Linux ARM64 · `60e328f`.**

- At `2a32b02`, 65,536 negotiations and 4,096 retunes matched 46,452,270 bytes across the C++
  reference, previous Rust, release Rust and both linked drivers. At `60e328f`, 16,384 simulated
  requests matched 35,033,992 bytes, including retries, nested initialization and card replacement.
  Seven SD targets passed with default, release, GCC and Clang sanitizer settings.
- At `288b9aa`, 524,288 texture selections matched per profile, including 44,289 non-base levels
  and 21,368 fractional selections. The ARM64 density calculation used seven fused operations.
  Intel emitted separate operations. All four reference Metal objects stayed byte-identical.
- At `038f707`, 384 variant lookups with 264 shared vertex programs matched all 23,408 bytes
  against the restored C implementation in four Rust profiles.

At `038f707` and `60e328f`, default, release, Clang ASan with UBSan, and nightly Rust ASan with Clang
each passed 265 targets with 28 macOS skips. The 22 instrumented Rust binaries passed 116 cases
and then 117 after the SD checks moved. Six simulated GPU workloads, eight NIR comparisons and
ten AIR workloads matched with and without Rust ASan. The offline checks excluded timing and disabled
leak checks. Three paired fragment checks used leak detection. Six additional shader fixtures and
all 29 program hashes matched. All 53 Metal imports resolved on both Darwin targets in both modes.
Both Cargo configurations, 36 freestanding packages, 14 installer checks and 38 fileset and notice
checks passed. Neither direct LLVM scan found a C call between Rust functions across 110 units.

Both synthetic diagnostic modes selected 460 names with 714 direct branches at `038f707` and 455
with 708 at `60e328f`. Executable size changed from 511,364 to 511,620 bytes with diagnostics off
and from 511,524 to 511,780 with them on. See the [callback inventory](rust-ffi.md#driver-callback-tables).
Signed 26B131 builds, Intel execution and reference hardware verification remain open.

### SD transfers, vertex projection and compute dispatch

**December 29, 2026 · Linux ARM64 · `274b010`.**

- At `687344d`, 8,192 negotiations with verification reads matched 35,610,601 bytes, including
  short media, a mismatched second read, capacity rejection and nested recovery. At `274b010`,
  16,384 requests, half using direct DMA, matched 12,911,460 bytes. Comparisons included 13,389
  cache operations and 17,487 programmed I/O barriers across the C++ reference, previous and
  current Rust releases and both linked drivers. The descriptor checks moved into Rust.
- At `057a8de`, 262,144 draws per profile matched 3,815,342 projected slots, 1,663,494 rejections
  and 4,607,022 expanded vertices. Only the first UV pair was written for rejected vertices.
  [P101](issues/fixed/101-vertex-diagnostics.md) records 57 diagnostic failures before `5e98037`.
  All 78 cases passed MemorySanitizer after the fix. Valid output stayed byte-identical.
- At `ed5d2c5`, four compute replays matched all 415,200 bytes across 384 dispatches, 456 compiles,
  4,374 slices and 440 releases. These included 16 compile failures, 16 submission failures and
  66 requests for previously failed keys. ARM64 used fused multiply-add for the timing estimate.
  Intel used separate operations at both optimization levels.

At `057a8de`, `5e98037` and `274b010`, default, release, Clang ASan with UBSan, and nightly Rust
ASan with Clang each passed 265 targets and skipped 28 macOS targets. The 22 instrumented Rust
binaries passed 118 cases at `274b010`. Six GPU workloads, eight NIR and ten AIR comparisons matched
with and without Rust ASan, excluding timing and with leak detection off. Three paired fragment
fixtures used leak detection. Six additional shader fixtures and all 29 hashes matched. All 55
Metal imports resolved for ARM64 and Intel with both diagnostic settings. Fourteen installer and
38 fileset and notice checks passed, as did both HEVC panic configurations and 36 freestanding builds.

At `274b010`, the synthetic links selected 454 of 494 driver names with 708 direct branches.
Executable size was 511,780 bytes with diagnostics off and 511,940 with them on. All 26 driver
archives matched across hosted Bazel, freestanding Bazel and freestanding Cargo. The two direct
scans of 110 units found no Rust calls via C symbols. [Indirect calls](rust-ffi.md#driver-callback-tables),
signed 26B131 builds, Intel execution and the final Pi pass remain open.

### SD initialization, fragment uniforms and shared texture binding

**December 29, 2026 · Linux ARM64 · `cf2a955`.**

- At `a5020c2`, 524,288 fragment uniform cases per profile matched all output bytes and 255,193 log
  messages. The adapter skipped 36,594 inactive inline reads. Another 65,664 cases placed a guard
  page after bindings of 0 through 512 bytes, including unaligned glass traces.
- At `cf1ce10` and `cf2a955`, the C++ reference, previous Rust implementation, release and two linked
  drivers matched 56,063,266 bytes over 8,192 card setups. These included 4,452 successes, 3,740
  failures and 219 nested recoveries. At `cf2a955`, conservative Rust frame sums were 2,064 bytes for
  startup, 1,504 for a buffered request and 192 for direct DMA, excluding native frames.
- At `28024b1`, four compute replays matched 449,098 bytes over 384 sampled dispatches. All 516
  cache hits, 303 misses, 2,300 sampler records, 1,183 pins, 16 transfer failures and 48 rejected
  bindings matched. No pins leaked. The same dispatch count without sampling matched 415,200 bytes.

At `28024b1` and `cf2a955`, default, release, Clang ASan with UBSan and nightly Rust ASan with Clang
each passed 265 targets with 28 macOS skips. All 119 cases across 22 instrumented Rust binaries passed.
Six simulated GPU workloads, eight NIR and ten AIR comparisons matched with and without Rust ASan,
excluding timing with leaks off. Three paired fragment fixtures ran with leak detection. The six
additional shader fixtures and 29 hashes passed. Both Apple architectures resolved all 58 Metal imports
with both diagnostic settings. Fourteen installer checks, 38 fileset and notice checks, both HEVC panic
configurations and 36 freestanding builds passed.

The 26 driver archives matched by name across hosted Bazel, freestanding Bazel and separate Cargo
builds of both revisions. The synthetic links at `cf2a955` selected 448 of 488 names with 696 direct
branches. Executable size was 508,996 bytes with diagnostics off and 509,156 with them on. Both direct
scans of 110 units found no Rust calls via C symbols. [Storage callbacks](rust-ffi.md#driver-callback-tables)
remain. All four QEMU checks and 21 translator I/O comparisons passed. EL1 linked without kernel-specific
sites, along with EL2 and TF-A. Signed 26B131 builds, Intel execution and the final Pi pass remain open.

### SD requests, blur and texture transfers

**December 29, 2026 · Linux ARM64 · `d62631b`.**

- At `3c38ea7`, four Rust files moved unchanged to the [block library](../crates/driver-block/).
  Two literal stores for the SD serial prefix kept a slice-length panic out of the freestanding object.
  All 11 output bytes matched the previous link and C++ across 1,048,576 serials. At `460c128`,
  4,096 SD requests matched 18,391,404 trace bytes with 636 recoveries. At `d62631b`, 1,512 scans
  matched 152,035,632 bytes across the native, previous, release and linked drivers. The 756 opt-outs,
  720 refusals, 12 failed writes and 24 writes matched. [P103](issues/open/103-sd-recovery-buffer.md)
  separately records an inherited write-data failure during speed verification.
- At `4d2a62c`, 262,144 draws per profile matched 30,330 integral images and 37,905 blur tap sets.
  The [half check](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/crates/graphics-metal/src/integral/tests.rs) compared all 65,536 encodings.
  [P102](issues/fixed/102-blur-exposure.md) covers the offset correction. At `9f76064`, 1,048,576
  raster records per profile matched, including 692,512 empty or inverted clips. At `d543941`, the
  same number of vertex requests matched, including 797,914 skips and 12,525 accepted empty draws.
- At `b3f657a`, 384 sampled compute dispatches per profile matched all 564,977 bytes, including
  735 TFU requests, 170 source synchronizations, six synchronization failures and 16 rejected submits.
  Another 384 unsampled dispatches matched 415,200 bytes. The V3D command-list fixture matched
  nine outputs. The mip cache, prepared shader and compositor failure comparisons passed.

At `cf2a955`, the additional full GCC sanitizer profile passed 265 targets with 28 macOS skips.
At `3c38ea7`, 268 targets passed. At `460c128`, `9f76064`, `b3f657a`, `d543941` and `d62631b`,
default, release, Clang ASan with UBSan and nightly Rust ASan with Clang each passed 269 targets
with 28 macOS skips. At `d62631b`, 24 instrumented Rust test binaries passed 121 cases. Six GPU
workloads, eight NIR and ten AIR comparisons matched with and without Rust ASan, excluding timing
with leaks off. Three fragment pairs ran with leak detection. Six more shader fixtures and 29 hashes
passed. Both diagnostic modes resolved 66 Metal imports per Apple architecture. Fourteen installer
and 38 fileset and notice checks passed, along with both HEVC panic configurations.

Bazel and Cargo built 37 freestanding packages. All 26 driver archive export sets matched. The synthetic
links selected 447 of 487 names and contained 692 direct branches. Executable size was 509,060 bytes
with diagnostics off and 509,220 with them on. Both 114-unit direct scans found zero Rust calls via C
symbols. [NVMe callbacks](rust-ffi.md#driver-callback-tables), signed 26B131 builds, Intel execution
and reference hardware verification remain open.

### NVMe requests, render passes and WindowServer bindings

**December 29, 2026 · Linux ARM64 through `077932b` · local builds only.** The previous
[execution results](#sd-requests-blur-and-texture-transfers) apply to `d62631b`. These changes have build
and object evidence. Behavioral parity and the signed macOS build remain open.

| Phase | Production switch | Native work retained |
| --- | --- | --- |
| 6 · `50ca185` | [Render pass creation](../crates/graphics-compiler/src/pass_ffi/start.rs), shared buffer wrappers and [WindowServer bounds](../crates/graphics-compiler/src/pass_ffi/bounds.rs) | Compiler lock, V3D objects, resource allocation and submission |
| 20 · `c5806f2` | [Fragment inputs](../crates/graphics-metal/src/window.rs), [texture bindings and filters](../crates/graphics-metal/src/sampling.rs) | Objective-C resource ownership, synchronization and encoding |
| 17 · `077932b` | [Mapped and raw requests](../crates/driver-nvme/src/request.rs), [submission, completion and reset](../crates/driver-nvme/src/io.rs) | IOKit mappings, volatile reads, DMA barriers, locks, wakeups and doorbells |

Bazel built 370 host targets and 37 freestanding targets in release mode with lint. Both diagnostic settings
linked the synthetic ARM64 driver. The executable regions were 511,044 and 511,204 bytes. The standalone
EL1 body was 15,488 bytes with a 40-byte dispatch section. EL2 was 8,721 bytes. These links use no Apple
kernelcache. The [interface audit](rust-ffi.md#current-interfaces) covers both symbol sets and the
[driver callback tables](rust-ffi.md#driver-callback-tables). The compiled comparison objects for NVMe,
SDHCI and both Metal architectures matched their prior versions with diagnostics off and on.

Run the pending queue, trim, pass, coverage and Metal workloads before claiming parity. Keep
[polled completion ownership](issues/open/073-nvme-polled-completions.md) and
[SD recovery](issues/open/103-sd-recovery-buffer.md) open. The signed 26B131 runtime, Intel execution
and final reference board verification remain pending.

### AIR and compositor production switches

**December 29, 2026 · Linux ARM64 through `90ad1bd` · build checks only.** Both C files remain at their
original paths. The ARM64 and Intel build recipes select the new adapters. Their Rust archives cross-compiled
locally. No hardware sign-off or signed bundle is implied by a production source change.

| Change | Rust ownership | Native boundary and pending comparison |
| --- | --- | --- |
| `0af9b88`, `239ca26`, `d0e4610`, `8c618a4` | [Pipeline translation](../crates/graphics-compiler/src/render_ffi/translation.rs), specialization, point size and stencil outputs | Mesa objects, cache payload and synchronization. Compare immediate and deferred errors after [P106](issues/fixed/106-translation-borrow.md). |
| `2b9845a`, `ce4d164`, `7362b7c` | [Polled requests](../crates/driver-nvme/src/polled.rs), host memory, shutdown and admin commands | The driver owns locks, DMA and MMIO. Recheck [P073](issues/open/073-nvme-polled-completions.md) and [P104](issues/open/104-nvme-timeout-mapping.md). |
| `99eef0a`, `62f2b36`, `90ad1bd` | [AIR public entries](../crates/graphics-air/src/llvm/translate.rs), first diagnostic, output record, shader and layout lifetimes | The [Mesa adapter](https://github.com/nikhil-pandey/pectin/blob/18b1e532f91c0fc2e38042fb37770782132b15b3/crates/graphics-air/native/air_entry_abi.c) retains builders and arena access. Compare serialized NIR and error order. |
| `b2f5a42`, `e2368fe` | [Compositor entry points](../crates/graphics-compositor/src/entry_ffi.rs), initialized picture fields and statistics text | The [native adapter](../crates/graphics-compositor/native/compositor_abi.c) supplies storage, locks, caller addresses and opaque byte reads. Compare shared jobs, failures and scanout. |

Bazel built the default, release and native sanitizer configurations with lint through `d0e4610`, 370 targets
each. The 37 freestanding targets also built. The two synthetic drivers through `7362b7c` used 512,676 and
512,836 executable bytes. The [polled copy correction](issues/fixed/105-nvme-polled-copy.md) kept x18 out
of the linked Rust objects. The standalone [EL1 and EL2 links](#nvme-requests-render-passes-and-windowserver-bindings)
and the pinned TF-A timebase build require no private inputs.

The pinned LLVM 23.1.7 source passed its SHA-256 check. Its generated headers supported the C++ cleanup
pass and three AIR adapters. Both AIR archives linked relocatably with those objects and the OpenCL fixture.
That link imported `mf_nir_options` from the [V3D adapter](../crates/graphics-v3d/native/mfv3d_shader_abi.c).
At `764e1c99` the [builder](../crates/graphics-v3d/src/shader/builder.rs) uses an immutable pointer instead.
Both [direct LLVM scans](rust-ffi.md#checking-direct-calls-in-llvm-ir) at `90ad1bd` found zero calls
through Rust-defined C symbols. The [AIR allocation checks](issues/fixed/107-air-entry-allocation.md)
protect non-null Rust values. Only `mfcs.c` had graphics callback candidates in the three units scanned. See
[the remaining interfaces](rust-ffi.md#current-interfaces) and [the source keys](rust-host-tools.md#runtime-source-key).

### Workgroups, deferred commands and GPU retirement

**December 29, 2026 · Linux ARM64 through `3e0a65b` · builds and static inspection only.** All 370
Bazel targets built with lint in each of the default, release and native sanitizer profiles. All 37
freestanding targets built. Both synthetic ARM64 links succeeded, with 513,412 and 513,572 executable
bytes for diagnostics off and on. These links use synthetic kernel symbols and cannot boot a Pi.

| Source and revision | Rust owner | Boundary and pending verification |
| --- | --- | --- |
| [Compute compiler](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) · `bb10e90`, `7f620c4` | [Resource and divergence scans](../crates/graphics-compiler/src/coarsen_ffi/analysis.rs), [workgroup and imageblock passes](../crates/graphics-compiler/src/coarsen_ffi/passes.rs) | Mesa owns instructions and cursors. Check [store list allocation](issues/fixed/108-imageblock-snapshot.md), mutation order and output. |
| [Fragment compilation](../graphics/compiler/mfcs_render.h) · `5ef1f12` | [Vertex prediction](../crates/graphics-compiler/src/render_ffi/variants/lender.rs) receives the inputs without a C forwarding function. | V3D still invokes a C ABI function pointer. Keep the interface open and verify synchronous delivery and worker joins. |
| [Metal device](../graphics/metal/device.m) · `fb0dcd2`, `eb095d3` | [Recorded arguments and parallel replay](../crates/graphics-metal/src/recording_ffi.rs), [deferred commands and surface holds](../crates/graphics-metal/src/recording_ffi/commands.rs) | Objective-C registers listeners and supplies locks, messages and render barriers. Check parked waits, abandonment and final release. |
| [V3D worker](../drivers/gpu/v3d71_hw.cpp) · `51e4144`, `3e0a65b` | [Cache spans](../crates/driver-gpu/src/submission.rs), [overlap, paired retirement and snapshots](../crates/driver-gpu/src/queue.rs) | Native code pins mappings, runs jobs and publishes completion. Check [fault ownership](issues/open/109-gpu-fault-ownership.md) and wakeups on the Pi. |

Both Darwin archive sets built. The [symbol and callback scans](rust-ffi.md#current-interfaces) and
[installer key inventory](rust-host-tools.md#runtime-source-key) cover these source choices. Runtime parity,
the signed 26B131 build, Intel execution and final board verification remain open.

### Stage 1 patch planning and frame recording

**December 29, 2026 · Linux ARM64 through `431ed28` · build checks only.**

| Source | Production change | Evidence and next check |
| --- | --- | --- |
| [Performance reporting](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) · `dfb7704` | [V3D](../crates/graphics-v3d/src/device/report.rs) owns the trace session and line order. | Both diagnostic modes compiled. Check [simultaneous consumers](issues/open/110-frame-report-order.md). |
| [Imageblock lowering](../crates/graphics-compiler/src/coarsen_ffi/passes.rs) · `549d74b` | Rust collects the original store handles before any replacement. | [P108](issues/fixed/108-imageblock-snapshot.md) closed for production. Verify error order separately. |
| [Texture fixtures](../tests/graphics.sh) · `19a6169` | Sampling, texel and TMU fixtures use the comparison compiler. | All 11 mip, depth, pass and NIR binaries linked locally with native sanitizers and host platform shims. No fixture ran. |
| [Packer](../kernel/pack.py) · `431ed28` | The [Rust device tree builder](../crates/tools-device-tree/src/stage1.rs) validates and orders the patch fields. | Eight Bazel targets built for the tree and image tools. Check both identity modes and partial diagnostic trees on the 26B131 inputs. |

Both Darwin Rust archive sets built. At `dfb7704` each freestanding Objective-C device object resolved
all 80 `pectin_*` imports against its Rust archives with diagnostics off and on. These object checks used
the existing fixed program header. They do not verify the signed plug-in. At `431ed28` both direct scans
found zero matches across 114 units. At that revision the prediction callback still used the C ABI.

### Shared renderer and fixed programs

**December 29, 2026 · Linux ARM64 through `fb6ade3` · builds and static inspection only.**

| Source and revision | Production change | Evidence and pending verification |
| --- | --- | --- |
| [Texture lowering](https://github.com/nikhil-pandey/pectin/blob/f4c2102241bc7b5ffa1d71e93749c5acb64bc16b/graphics/compiler/mfcs_tmu.h) and [visibility](../graphics/compiler/mfcs_pass.h) · `d265c71`, `b801a3c` | [Texture queries, samples and conversions](../crates/graphics-compiler/src/texture/tmu.rs) and [visibility slot selection](../crates/graphics-compiler/src/pass.rs) | Compiler exports fell from 71 to 62 per slice. Check mask updates, failed allocations and counting modes. |
| [Fixed programs](../graphics/metal/shaders/link.py) · `65b540a` | [Rust](../crates/graphics-metal/src/link.rs) lays out the program image, verifies pins and replaces the generated header. | [All 29 pins matched](rust-host-tools.md#fixed-metal-programs). Recheck the signed slices and display scenes. |
| [Vertex prediction](../graphics/compiler/mfcs_render.h) · `cb2c523` | [Compiler](../crates/graphics-compiler/src/render_ffi/variants/lender.rs) and [V3D](../crates/graphics-v3d/src/shader/ffi.rs) share one backend with the compositor. Prediction uses a Rust closure. | Compare early and final lender selection, thread creation failures and layered draws. |
| [Draws](../crates/graphics-compiler/src/pass_ffi/draw.rs) and [shadow transfers](../crates/graphics-compiler/src/shadow_ffi/transfer.rs) · `8452438`, `a7236b7` | Rust calls V3D directly for job capacity, encoding, buffer counts, texture cache statistics and timing. | Verify split jobs, visibility, mapping lifetimes and failed submissions. |
| [Renderer fixtures](../tests/graphics.sh) and [heap diagnostics](../graphics/metal/device.m) · `7352d68`, `fb6ade3` | [Comparison dependencies](issues/fixed/111-renderer-fixture-links.md) remain separate. [Heap trace counts](issues/fixed/112-heap-trace-count.md) are captured under the lock. | Check the Mac test links and live allocation traces separately. |

After the fixture correction, 374 Bazel targets built with lint in each of the default, release and native
sanitizer configurations. All 37 freestanding targets built. The 11 pass and shader fixtures linked with
the combined comparison archive and host shims. The compiler, compositor and V3D shared one backend in
the ARM64 and Intel [archive checks](rust-ffi.md#current-interfaces). Synthetic Mach-O links with unresolved
platform imports allowed retained chained fixups. They cannot establish SDK linkage, signature validity or
device execution. Neither the host test suite nor hardware workloads ran.

### AIR cache and Metal libraries

**December 29, 2026 · Linux ARM64 through `dc9c740` · local builds and review only.**

| Phase and change | Source operation | Rust owner | Remaining native responsibility |
| --- | --- | --- | --- |
| 20 · `63f7599` | [Buffer placement and cache lookup](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/graphics/metal/heap_cache.h) | [Heap](../crates/graphics-metal/src/heap.rs) selects ranges, accounts for allocations and evicts unused textures. | Lock the heap and release objects after unlocking. |
| 5–6 · `225c8b7` | [Stage translation](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) and [block samples](https://github.com/nikhil-pandey/pectin/blob/f4c2102241bc7b5ffa1d71e93749c5acb64bc16b/graphics/compiler/mfcs_sample.h) | The [compiler](../crates/graphics-compiler/src/render_ffi/translation.rs) calls [AIR](../crates/graphics-air/src/llvm/translate.rs) directly with shared varying slots. | Lend stage descriptors, Mesa objects and output slots under the frontend lock. |
| 5–6 · `dab3861`, `d3cae50`, `62d703a` | [Render passes](../graphics/compiler/mfcs_pass.h), compute timing and fragment prediction | [Pass completion](../crates/graphics-compiler/src/pass_ffi/finish.rs), [variant timing](../crates/graphics-compiler/src/compiler_ffi/cache.rs) and [prediction](../crates/graphics-compiler/src/render_ffi/variants/lender.rs) use V3D directly. | Handle native tickets, diagnostics and worker joins. |
| 20 · `9d969cd`, `8cd2e6c` | [Metal device](../graphics/metal/device.m) library origin, function and bitcode lookup | [Library reader](../crates/graphics-metal/src/metallib.rs) and [cache publication](issues/fixed/114-library-publication.md) | Map each file and read Objective-C names and resolved function constants. |
| 5–6 · `dc9c740` | [AIR cache](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) reads and writes | [Template validation](../crates/graphics-compiler/src/render/templates.rs) and [fragment specialization](../crates/graphics-compiler/src/render_ffi/variants/fragment.rs) use the [V3D cache](../crates/graphics-v3d/src/shader/ffi.rs). | Serialize and restore Mesa objects, retaining the original disk layout. |

At `9d969cd`, all 37 freestanding targets built. The host linked 11 pass and shader fixtures, eight
standalone AIR and compositor fixtures and 11 shared-job and compiler fixtures. These links used local
Mesa and LLVM objects and host substitutes for missing platform calls, including Mach thread inspection.
[P113](issues/fixed/113-compositor-capacity.md) records the comparison-only capacity query. At `dc9c740`,
all 375 Bazel targets built with lint in the default, release and native sanitizer profiles.
See [the interface checks](rust-ffi.md#current-interfaces) for the separate direct and indirect results.
The local builds did not run fixture assertions, sign a bundle, build the 26B131 images or exercise a Pi.

### RTC, power button and graphics queues

**December 29, 2026 · Linux ARM64 through `0d3b850`.** All 375 Bazel targets built in the default,
release and native sanitizer profiles with lint, along with 37 freestanding targets. The two synthetic
ARM64 links used 512,868 and 513,028 executable bytes. Both selected 416 functions and one data symbol
from [457 shared driver exports](rust-ffi.md#current-interfaces). Hardware checks remain open.

| Phase and change | Native source | Rust owner and handoff |
| --- | --- | --- |
| 6 · `d6875c2` | [Mesa options](../crates/graphics-air/native/air_math_abi.c) | [AIR](../crates/graphics-air/src/air2nir/unroll.rs) runs the loop directly. The adapter scopes the 64-iteration option to each borrowed Mesa call. |
| 11 · `98c9293` | [RTC](https://github.com/nikhil-pandey/pectin/blob/d222ae2891e86ef7a13910bee47f2d0695843040/drivers/rtc/rtc_bcm2712.cpp) | [Calendar](../crates/driver-rtc/src/clock.rs) manages conversion, history, reporting and start retries under the native lock. |
| 5–6 · `53b9fb2` | [Compiler submission](../graphics/compiler/mfcs_pass.h) | [V3D queue](../crates/graphics-v3d/src/iokit/compiler.rs) handles transfer, submission, writers and retirement. Six hooks remain for the [mip fixture](https://github.com/nikhil-pandey/pectin/blob/4f584496719239d68bc6c4fa3ec7067112b216d2/tests/graphics/test_mip_cache.c). |
| 11 · `0d3b850` | [Power key](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/power/pwrbtn_bcm2712.cpp) | [Button](../crates/driver-power/src/button.rs) combines sampling, counters and the event decision. The adapter publishes the atomic button state and dispatches the event. |

At `53b9fb2`, 30 graphics fixtures linked using the same host substitutions as the
[previous check](#air-cache-and-metal-libraries). Both Metal slices resolved 83 Metal device imports
with diagnostics off and on. The [expanded scan](rust-ffi.md#driver-callback-tables) identified RTC
and display mailbox callbacks that the earlier pointer scan missed. No host fixture or Pi workload ran.

### Shared mailbox and renderer calls

**December 30, 2026 · Linux ARM64 through `25e9c49`.** All 378 Bazel targets built with lint in
the default, release and native sanitizer profiles. The full build caught an unused IOKit attachment
helper in the scripted queue at `05494f7`. The [fix](../crates/graphics-v3d/src/iokit/ffi.rs) keeps it
in the renderer. At `572f1ee` all 38 freestanding targets built. No test programs or Pi workloads ran.

| Phase and revision | Rust owner | Dependency removed from production |
| --- | --- | --- |
| 5–6 · `afc103f` | [Vertex stages](../crates/graphics-compiler/src/render_ffi/variants/lender.rs) and [pipeline release](../crates/graphics-compiler/src/render_ffi/lifetime.rs) | Vertex and coordinate compilation, fallback and destruction no longer return to V3D through C. |
| 6 · `d9ca68e` | [Storage](../crates/graphics-compiler/src/shadow_ffi/storage.rs) and [wrappers](../crates/graphics-compiler/src/pass_ffi/wrappers.rs) | Job, pool and buffer teardown call V3D directly. |
| 6 · `7c2d458` | [Draw uploads](../crates/graphics-compiler/src/pass_ffi/draw.rs) and [checkout](../crates/graphics-compiler/src/shadow_ffi/acquisition.rs) | Rust owns buffer checkout, mapped uploads and stencil surface layout. |
| 5–6 · `e44a211`, `05494f7` | [Compute backend](../crates/graphics-compiler/src/compiler_ffi.rs) | Initialization, scratch allocation, variant compilation, sliced dispatch and release use the V3D library. Shader capture stays in comparison builds. |
| 6 · `9f21600` | [Visibility](../crates/graphics-compiler/src/pass_ffi/counters.rs) | Explicit requests and draws share counter storage. Stencil copies derive pitch from the Rust layout. |
| 11–12 · `c5ff5ef` | [VideoCore channel](../crates/platform-mailbox-channel/README.md) | RTC and display share the Rust transport across two static archives. The library adds no native entry point or shared mutable state. |
| 5–6 · `4287327`, `d4ca4b8` | [Pass setup](../crates/graphics-compiler/src/pass_ffi/start.rs) and [split jobs](../crates/graphics-compiler/src/pass_ffi/finish.rs) | Pool reservation, coverage, color and depth attachments and restarts call V3D directly. |
| 11 · `572f1ee` | [ACT](../crates/driver-power/src/led.rs) | Rust computes GPIO levels and controls the timer and heartbeat. SD activity uses a native register write. |
| 7, 20 · `4ff6d3b` | [Stream worker](../crates/graphics-compositor/src/stream_ffi/replay.rs) | The worker reads the ring and waiter state directly. Objective-C retains encoder dispatch and command ownership. |
| 5 · `25e9c49` | [Input prediction](../crates/graphics-v3d/src/shader/nir.rs) | The Mesa cursor returns each input to Rust. Allocation failure stops iteration before the next variable. |

At `c5ff5ef` both synthetic links selected 415 functions and one data symbol with 632 direct branches.
Executable sizes were 513,604 and 513,764 bytes with diagnostics off and on. The
[aggregate scan](rust-ffi.md#driver-callback-tables) no longer found the 13 mailbox routes.
At `572f1ee` both links kept the same counts with 513,700 and 513,860 executable bytes.

At `4175e94`, the ARM64 and Intel Darwin archives resolved 92 device imports in both diagnostic modes.
The native compiler used 57 Rust `pectin_*` names. Thirty graphics fixtures linked with the
[host substitutions](#air-cache-and-metal-libraries). Dead stripping retained `keep_and_compile` and
`cs_submit` for partial workgroups and `capture` for the NIR variant fixture. The two installer keys
each selected 1,281 files.

At `25e9c49` the same 30 links built. Both device architectures resolved 93 imports with diagnostics off
and on. The [native callback scan](rust-ffi.md#current-interfaces) found no candidate pairs in the
compiler or Metal device translation units. The separate review of callbacks passed from Rust to native
libraries still covers Mesa, dispatch, thread and image-loader interfaces. Both installer keys read 1,282
files. The final kernel images, signed bundles and hardware checks remain open.

### Pipeline workers and graphics tracing

**December 30, 2026 · Linux ARM64 through `67a3778`.** The [graphics scan](rust-ffi.md#cross-file-callbacks)
now joins callers in ten native translation units. Follow callbacks saved in globals and in each pass's
output record even when every individual translation unit has zero matches.

| Phase and revision | Rust owner | Native dependency change |
| --- | --- | --- |
| 5 · `7522e7b` | [Shader precision](../crates/graphics-v3d/src/shader/nir.rs) | Mesa now calls Rust for both half conversion passes and width decisions. The native adapter still reads NIR fields and instantiates the pass macros. |
| 6 · `e59c18d` | [Pipeline registry](../crates/graphics-compiler/src/render_ffi/lifetime.rs) | Rust owns creation, list updates, cancellation, worker dispatch and result publication. Native code retains pthread effects and storage for Mesa. |
| 6 · `afc9ee5` | [Compute bindings](../crates/graphics-compiler/src/compiler_ffi/bindings.rs) | Rust initializes the dispatch, checks bindings, populates uploads and storage, waits for pending users and releases temporary resource lists. |
| 6 · `0f26913` | [Retained buffers](../crates/graphics-compiler/src/shadow_ffi/storage.rs) | Rust snapshots locked cache entries and collects attachment handles before invalidation can release a buffer. |
| 6 · `67a3778` | [Texture bindings](../crates/graphics-compiler/src/shadow_ffi/binding.rs) | Rust publishes each cached or deferred surface to a retained slot. Render and compute jobs keep their separate cleanup rules. |
| 5–7 · `5dbb52e`, `0a40c38` | [Compositor](../crates/graphics-compositor/src/flight_ffi.rs) and [compiler](../crates/graphics-compiler/src/render/draw.rs) | Both record through V3D directly, with the existing 159-byte event limit and per-event logging check. |

All 378 Bazel targets built in the three lint profiles. Both direct scans covered 116 units across 54
packages. Both installer keys selected 1,284 inputs. The same 30 host graphics fixtures linked as in the
[previous check](#shared-mailbox-and-renderer-calls). No tests ran.

Four Darwin renderer links combined the two Rust archives, Metal device, native renderer adapters and
LLVM cleanup passes on ARM64 and Intel with diagnostics off and on. They resolved the project symbols
with external dependencies left to dynamic lookup. They omit the HEVC provider. Both public WebKit
headers matched the [pin file](../media/hevc/spi/HEADERS.sha). Building the provider requires the full
VideoToolbox SDK. The signed plug-in, complete 26B131 images and final Pi checks remain pending.

### Shared jobs and render pass state

**December 30, 2026 · Linux ARM64 through `02acd31`.** Rust now handles [sharing](../crates/graphics-compiler/src/pass_ffi/finish.rs),
[receipt retirement](../crates/graphics-compiler/src/pass_ffi/pending.rs) and [earlier readers](../crates/graphics-compiler/src/shadow_ffi.rs)
without registering compositor callbacks in the Metal device. The compiler enters the compositor
without holding its lock. Damage updates borrow the existing table under its native unfair lock.

| Phase and revision | Change | Build evidence |
| --- | --- | --- |
| 6–7, 20 · `06ca2a7` | The [device](../graphics/metal/device.m) always uses the Rust damage adapter in production. | Both settings of the [ten-unit callback scan](rust-ffi.md#cross-file-callbacks) dropped from 29 possible pairs to zero at `b794df3`. |
| 7 · `7a12b7d` | Confine `mfws_call` and `pectin_damage_region` to the [shared job and damage fixtures](../tests/graphics.sh). | Both production renderer slices dropped from 167 project names to 165. `mfws_submit` still has native callers. |
| 6 · `112975a` | [Late stores](../crates/graphics-compiler/src/pass/targets.rs) update both the active job and the retained pass. Color validation precedes locking. The encoder owns depth and stencil exclusively. | Both native profiles and the depth, mip, open pass and shared job fixtures linked. |
| 6 · `02acd31` | [Draw binding](../crates/graphics-compiler/src/pass_ffi/draw.rs) publishes uploads and wrapped buffers and checks split budgets. | ARM64 and Intel device objects each resolved 92 project imports in both diagnostic modes. |

All three Bazel profiles built 378 targets each. Both Rust scans covered 116 units. The 30 host fixture
links and four [partial Darwin renderer links](#pipeline-workers-and-graphics-tracing) passed. Both
installer keys read 1,284 files. No application, fixture or Pi workload ran. The compiler still builds
from its original C file. A matching object from a trial source split alone cannot close that row.

### Fan startup and registry reports

**December 30, 2026 · Linux ARM64 through `52f6c4d`.** [Startup](../crates/driver-sensors/src/fan.rs)
requests full cooling before the PWM probe and restores it on an invalid reading or failed worker launch.
It calls [page coverage](../crates/kernel-io-pages/src/lib.rs) in Rust. The [RP1 adapter](https://github.com/nikhil-pandey/pectin/blob/52d928b246d40f49f6d92a7e8b60c626a6ea7a7b/drivers/sensors/fan_rp1.cpp)
keeps the shared clock interlock, register order and delays. The worker writes duty under the fan lock and
reports from a copy after unlocking. The retained C++ fixture still checks PWM rounding and the
[direct cases](../crates/driver-sensors/src/fan/tests.rs) cover all four levels.

Both synthetic drivers selected 416 [project names](rust-ffi.md#current-interfaces). Code occupied 514,692
and 514,852 bytes with diagnostics off and on. All 38 freestanding and 378 targets in each of three host
profiles built. The [compiler](../crates/graphics-compiler/src/compiler/pipeline.rs) at `73582de` also moved
bitcode dump selection and atomic numbering into Rust. Native file creation retains the exclusive Darwin
open mode. All 30 fixture links and four partial renderer links passed. No workloads ran. Check the electrical
probe, automatic curve, missing tachometer and manual release on the reference Pi during final verification.

### Texture lowering and vertex bindings

**December 30, 2026 · Linux ARM64 through `196d6b0`.** At `f66d3e6` and `98693da` the compiler
started querying V3D resolve support and enabling its cache writer with Rust calls. At `cdeafd3`
[texture lowering](../crates/graphics-compiler/src/sampling_nir/lower.rs) replaced seven native imports.
At `196d6b0` [vertex binding](../crates/graphics-compiler/src/pass_ffi/draw.rs) began writing the primary
and four additional slots directly. It rejects a missing index handle before wrapping the buffer and
updates the recorded stride only for the primary slot. The native draw table lost one function pointer.

Each of the three profiles built 378 targets. All 30 fixture links and four partial Darwin links passed.
The default and all-feature Rust scans covered 116 units each. Following pointers passed into native
functions revealed [additional Mesa paths](rust-ffi.md#native-function-arguments). Both diagnostic
settings had 33 NIR candidates, down from 61. The two installer configurations read 1,285 sources each.
They include the Rust lowerer, exclude `texel_fetch.h` and still read `mfcs.c` as the only original C
input in the 38-path ledger. No test binaries ran.

### Sensor reads and shader traversal

**December 30, 2026 · Linux ARM64 through `358342c`.** The [13-key SMC directory](../crates/driver-sensors/src/smc.rs)
at `d5f88ac` selects cached and live thermal readings, formats PMIC replies and plans HID reads. Only
cached data is read through callbacks. The [service](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/drivers/sensors/smc_pi5.cpp) requests a live
mailbox or NVMe reading after Rust returns. The C++ directory now serves the comparison only.

The 26 hosted and freestanding archives agree on 455 names. Both synthetic links select 414 functions
and one data symbol. Code occupies 514,820 and 514,980 bytes with diagnostics off and on. All 38
freestanding targets built. Both fan fixtures, render parity and texture access built in all three
profiles. Keep SMC and HID checks for the final Pi pass.

| Revision | Operation and owner | Dependency change |
| --- | --- | --- |
| `159c60f` | [Output and damage tracking](../crates/graphics-compiler/src/pass_ffi/pending.rs) | One locked view replaces two callbacks. Published receipts suppress reader inspection. |
| `a430ec7` | [Texture queries](../crates/graphics-compiler/src/render_ffi/variants.rs) | The texture access fixture links the comparison archive. Deferred translation can request prediction. |
| `0df709a`, `19396f8` | [XR selection](../crates/graphics-compiler/src/schedule/compile.rs), [pass completion](../crates/graphics-compiler/src/pass_ffi/finish.rs) and pool policy | Rust selects parallel vertex compilation, target invalidations and the buffer count reported on a split. |
| `869e997` | [Translated stages](../crates/graphics-compiler/src/render_ffi/translation.rs) | Rust checks indirect resources and combines texture and sampler masks. |
| `479a9c7` | [Rust traversal](../crates/graphics-compiler/src/nir_ffi.rs) and [Mesa cursor](https://github.com/nikhil-pandey/pectin/blob/873a302e276faf3eb7f3113f8415e2f6d4eadbe4/crates/graphics-compiler/native/nir_pass.h) | The cursor saves each successor before edits and consumes its validation state once. Three texture passes no longer invoke Rust through a Mesa visitor. |
| `358342c` | [Visibility readback](../crates/graphics-v3d/src/iokit/compiler.rs) | Rust synchronizes counter buffers through the selected backend, preserving native overrides. |

All 378 targets built per profile. The 31 host fixture links include texture access. Four partial renderer
links resolved all project symbols. The [callback review](rust-ffi.md#native-function-arguments) found
32 NIR candidates. The staged [notice resource](../graphics/metal/notices.py) built and verified at
120,360 bytes, including both Mesa headers. Signed bundles and kernel images still need the macOS build
and 26B131 inputs. No test executables, installers or Pi workloads ran.

### Metal scheduling and compute passes

**December 30, 2026 · Linux ARM64 through `90a13a6`.** At `0ec7d3c` the [compiler](../crates/graphics-compiler/src/render_ffi/lifetime.rs)
took over the public worker limit and its environment setting. At `6a21f52` the [Metal queue](../crates/graphics-metal/src/recording_ffi/queue.rs)
took over FIFO links, selection of the active runner and wakeup retries under the existing native lock.
Rust releases its borrow of the command list before registering a listener that can wake immediately.
[Notification allocation failure](issues/open/115-metal-event-delivery.md) remains open.

At `663e99d` Rust began driving [partial IDs, threadgroup offsets and packed shared access](../crates/graphics-compiler/src/coarsen_ffi/instructions.rs).
At `11cd4b7` the separate vertex and fragment compiler exports left production. The
[command-list fixture](https://github.com/nikhil-pandey/pectin/blob/800585803f207126a06aea142f9aa0c46bccb38a/tests/graphics/test_v3d71_cl.c) still links the prepared comparison archive.

All 378 targets built in each profile, 31 host graphics fixtures linked and the four partial Darwin
links resolved all project names. Both direct Rust scans covered 116 units and found no direct pair.
The [expanded check](rust-ffi.md#native-function-arguments) still flagged 28 possible Mesa pairs and
24 worker launches. Neither test binaries nor Pi workloads ran.

### All original C paths outside production

**December 30, 2026 · Linux ARM64 through `750e2e9`.** The [graphics build](../graphics/build.sh) uses
the crate's [compiler adapter](../crates/graphics-compiler/native/compiler_abi.c). The original
[`mfcs.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) remains available for comparisons and upstream changes. Neither
26B131 installer key reads any of the 38 originals. The adapter still has 4,961 lines of C. Count portable
work in it, shared headers and the other native units separately.

| Commit | Changed production behavior or dependency |
| --- | --- |
| `30c0a82` | Fourteen V3D format, job and counter wrappers remain available to tools and fixtures. |
| `51fc9fe`, `b754899` | Rust steps through fragment values, configuration, point coordinates, base vertex and XR instructions. The lint build caught two obsolete imports, removed at `b754899`. |
| `0c3f727` | Metal records unique resources and heaps and decodes 12, 16 and 20 byte indirect argument records. Reject wrapped spans before mapping memory and prevent capacity overflow. Keep signed base vertices and wrapping index offsets. |
| `9dd5442` | Rust requests texture, workgroup, operand and use records without passing a Rust visitor to Mesa. |
| `41eaa75` | [P116](issues/fixed/116-metal-event-lock.md) puts the empty listener check under the list lock before Rust borrows the list. |

All 378 Bazel targets built in each of three profiles. The 31 sanitized host graphics fixtures linked.
On ARM64 and Intel with diagnostics off and on, optimized compiler objects matched the original after
normalizing nine diagnostic source locations in comparison copies only. Separate-object and archive
links resolved every Pectin symbol and had identical external name sets per configuration. These partial
Darwin links allow external system and compiler symbols. They do not verify the signed plug-in.
The [indirect scan](rust-ffi.md#native-function-arguments) found two compositor routes to close.
No test executables or Pi workloads ran.

### Shader callbacks and Metal event handling

**December 30, 2026 · Linux ARM64 through `6a50233`.** The [graphics audit](rust-ffi.md#native-function-arguments)
now checks stored function addresses as well as direct arguments. The earlier scans missed seven shader
callbacks selected through local variables in the GPU tool. Neither configuration retains those seven.

| Revisions | Rust owner and native contract |
| --- | --- |
| `a1a976a`, `5dd277d` | [Metal events](../crates/graphics-metal/src/recording_ffi/events.rs) run under the list lock. Pin the event through registration, release the lock before posting and preserve the two separate queue lock intervals. [Admission](../crates/graphics-metal/src/recording.rs) selects immediate, held, recorded or ignored operations. Keep [P115](issues/open/115-metal-event-delivery.md), [P117](issues/open/117-metal-signal-capacity.md) and [P118](issues/open/118-metal-wait-logging.md) open. |
| `87bb0ca` | [Compositor](../crates/graphics-compositor/src/pipeline_ffi.rs) calls vertex and fragment builders directly. Mesa initializes a borrowed 40-byte builder aligned to eight bytes. |
| `ec67496`, `fffc36e` | [V3D](../crates/graphics-v3d/src/shader/nir.rs) prepares 452 opcode widths and drives both conversion walks through the [shared Mesa cursor](https://github.com/nikhil-pandey/pectin/blob/873a302e276faf3eb7f3113f8415e2f6d4eadbe4/crates/graphics-v3d/native/nir_cursor.h). Mesa reads current operand widths while rewriting each instruction. |
| `b7a4be1` | Four standalone AIR exports left the renderer. The compiler comparison keeps `mf_bc_texel`. |
| `58f8b5a`, `6a50233` | Restore the [ASTC query](issues/fixed/119-gpu-block-link.md) for the command decoder. The [GPU shader stages](../crates/tools-gpu-test/src/ffi/nir/stages.rs) call the scoped builder directly. |

All 379 targets built in three Bazel profiles, 31 sanitized Linux fixtures linked and four partial Darwin
renderer links resolved all project names with separate objects and with archives. The standalone diagnostic
links include the command decoder and both ARM64 diagnostic settings. Seven ARM64 fixture links use
the production renderer for bits, grid, targets, address space, read, OpenCL and function constants.
The 120,360-byte notices resource includes both Mesa header notices. Complete SDK linking, signature
checks and hardware workloads remain open. No test executables ran.

### Firmware, Ethernet and WindowServer

**December 30, 2026 · Linux ARM64 through `c9a3b77`.** The production source map still excludes all
38 original C paths. The following changes reduce native operations within the remaining adapters.

| Revisions | Port and remaining boundary |
| --- | --- |
| `182380a`, `892e35f` | [Rust](../crates/graphics-compositor/src/stream_ffi/startup.rs) starts the stream through libdispatch and pthreads. A native tint thread owns the autorelease pool. [Rust](../crates/graphics-compositor/src/stream_ffi/tint.rs) tracks failed changes on each display, waits through the separate connection and returns scanout buffers. |
| `e741a8c`, `b327c36` | [Compute](../crates/graphics-metal/src/kernel/dispatch.rs) preserves ordered handle checks, grid rounding, texture completion and built-in bindings. [Texture lowering](../crates/graphics-compiler/src/texture/texel.rs) selects SSBO or UBO loads and offsets. |
| `3ef41bd`, `4418589` | [WindowServer draws](../crates/graphics-compiler/src/pass/window.rs) check 16 buffer slots per stage for aliasing, gather all 31 for submission and call the compositor directly. [P120](issues/fixed/120-split-pass.md) pairs the manual split-pass fixture with its comparison ABI. |
| `ad3a338`, `61b7dea`, `126a1bf`, `54b2741` | [Ethernet](../crates/driver-ethernet/README.md) owns mapping decisions, chain publication, reclamation and receive budgets. C++ keeps DMA, barriers, locks and XNU packet effects. Use [both lock fixes](issues/fixed/121-ethernet-ring-locks.md) from `944d09b` and `c414c65`. The [linear copy result](issues/open/122-ethernet-copy.md) remains unchecked. |
| `db02990`, `fadd73b`, `1f9f7cc` | [Firmware](../crates/platform-mailbox/README.md) handles decoder and ISP votes, boot and runtime telemetry, AVS conversion and thermal transitions. Existing display and thermal comparisons exercise production requests. |
| `b7a753e`, `c9a3b77` | [PHY](../crates/driver-ethernet/src/ffi/phy.rs) covers locked MDIO access, probe, configuration and polling. A timeout before issuing the command must leave the register untouched. |
| `bf127a0`, `348c886`, `21108cf` | [Unsigned metadata and notices](../crates/graphics-metal/src/bundle.rs) match the previous 794-byte plist and 120,360-byte notices in default and release builds. [Source restore](../crates/tools-installer/src/restore.rs) extracts IM4P payloads between the existing integrity checks. Prebuilt verification still works without a compiler. |

At `21108cf`, 31 native sanitizer fixtures linked. Four partial Darwin renderer links, the seven additional
production renderer fixtures and both GPU diagnostics resolved every project symbol. At `c9a3b77` both
synthetic drivers linked with 415 of 455 exports, 617 direct branches and 42 callback addresses.
The [indirect audit](rust-ffi.md#native-function-arguments) separates OS worker starts from same-thread
calls. Freestanding builds and fixture links do not verify actual DMA, clock transitions or display timing.
No executable tests, signed kernel images or reference Pi checks were performed.

### Governor reports, radio records and Ethernet startup

**December 30, 2026 · Linux ARM64 through `4d547ee`.** The [governor](../crates/driver-power/src/dvfs/reporting.rs)
now schedules sampling, publishing and logging together. At `037aeae` the worker reports average and peak
load, residence times, rail readings, frequency and temperature before resetting the reporting window.
[Radio handoffs](rust-host-tools.md#radio-records) at `6413624` and `c1ec1d8` retain strict encoding at
the original boot argument step. The [Ethernet driver](../crates/driver-ethernet/README.md) initializes
DMA queues in Rust at `5f9a69f` and checks for missed starts after waking a stalled interface at `4d547ee`.
The fixture leaves pipeline settings, DMA configuration and failed receive allocations to source review.

Bazel built 380 targets per profile, 38 freestanding targets and 26 hosted driver archives. Both synthetic
links selected [418 of 458 names](rust-ffi.md#current-interfaces). Both Rust scans covered 116 units
across 54 packages without a direct exported call between Rust implementations. The four partial Darwin
renderer links, seven additional ARM64 fixtures and both GPU diagnostics resolved the project symbols.
Both runtime source keys covered 1,317 inputs and excluded the 38 original C paths and Rust test modules.
The links use substitute platform symbols where required. No test binaries ran. Full 26B131 images,
signatures, radio record comparison on real inputs and final Pi checks remain open.

### Camera descriptors, serial service and kernel build tools

**December 30, 2026 · Linux ARM64 through `d43c94f`.** The workspace now includes a host-only
[kernel build tool](../crates/tools-kernel-pack/README.md). The 38 original C paths remain outside production.

| Revisions | Production switch and build evidence |
| --- | --- |
| `4f4f306` | [Camera initialization](../crates/driver-camera/src/ffi.rs) copies a Rust constant with volatile byte stores. Both 229-byte port variants matched the C++ descriptor bytes. Both driver builds retained the original base template and avoided a call to a copy routine during installation. |
| `bc0c6d1`, `7cf0112` | [Ethernet](../crates/driver-ethernet/src/ring.rs) commits packet metadata, requests transmission and acknowledges the low status byte on the submission path. The worker skips that acknowledgement. Native callbacks implement barriers, volatile register access and packet release. |
| `7cbaeff` | [Power button bindings](rust-host-tools.md#power-button-bindings) came from Rust. The two complete synthetic ELF images matched `7cf0112` byte for byte. The real translated image is still required for the live table checks. |
| `e9b4180` | [Serial service](../crates/driver-serial/src/pump.rs) handles FIFO budgets, flow control and interrupt masks in one call. Check [early interrupt delivery](issues/open/124-serial-startup.md) on hardware. |
| `d43c94f` | The [aligned word reader](../crates/platform-firmware/src/radio.rs) moved from Wi-Fi to platform firmware. Both radio drivers can use a Rust dependency. This move alone retires no native caller. |

Bazel built 383 targets and 53 selected driver and host tool targets in default, sanitizer and release
profiles. The sets overlap. All 38 freestanding targets built. Both synthetic driver links selected 418
of 458 matching [driver symbols](rust-ffi.md#current-interfaces). Both installer settings read 1,323
paths, including the shared reader, with no original C source, retired Python generator or Rust
`tests.rs` modules. Each Rust feature scan covered 118 units across 55 packages. No test executable ran.
The 26B131 kernel, signed bundle and Pi checks remain open.

### Metal reflection, Bluetooth startup and camera streaming

**December 30, 2026 · Linux ARM64 through `af67017`.** The production renderer builds Metal reflection
directly from the Rust AIR tree. The synthetic driver links now include the cold Bluetooth exchange,
camera pacing and sensor controls. Firmware and DMA behavior still need separate checks.

| Revisions | Rust operation | Native work and next check |
| --- | --- | --- |
| `8fc0bfb` | [Argument fields](../crates/graphics-metal/src/encoder.rs) resolve sparse and nested indices, resource strides and record bounds. | Eleven property readers borrow the immutable tree. Exercise argument encoders with the signed bundle. |
| `66683d3` | [AIR reflection](../crates/graphics-air/src/reflect/metal.rs) builds nested types, vertex masks and OpenCL binding order. The renderer calls the parser and destructor through their Rust interfaces. | Objective-C constructs and retains framework objects. The argument-buffer fixture linked with both C tree entry points in the comparison build. |
| `985f7c8`, `af67017` | [Camera](../crates/driver-camera/src/uvc/pump.rs) prepares stream state, schedules frames, selects RAW10 or bars and publishes exposure and gain. EP0 returns both USB and sensor units. | The driver owns CSI waits, locks, DMA, sensor I/O and USB completions. Check [frame ownership](issues/open/076-camera-frame-ownership.md) and stop and restart both streams. |
| `9929916` | [Bluetooth](../crates/driver-bluetooth/src/boot.rs) sequences UART polling, resets, the HCD download, address programming and final baud verification. The reply loop avoids a [reserved-register copy](issues/fixed/126-bluetooth-copy.md). | Keep board address lookup between the two calls. Check [deadline sampling](issues/open/125-bluetooth-deadline.md) and [session logs](issues/open/127-bluetooth-session-log.md) during final Pi work. |

Bazel built 465 repository targets in each of the default, sanitizer and release profiles, including
383 under `//crates/...`. All 38 freestanding targets built. The two synthetic driver links selected 415 of
455 matching [driver symbols](rust-ffi.md#current-interfaces). At `66683d3` the four partial Darwin
links, seven additional ARM64 renderer fixtures, two GPU diagnostic configurations and 31 native
sanitizer fixtures linked. No signed bundle or kernel was produced. Both runtime source keys covered
1,332 inputs with no original C paths or standalone Rust test modules. No executable tests or Pi checks ran.

The separate Rust AddressSanitizer build at `af67017` compiled 383 targets with the pinned September 28
nightly in a disposable source copy. Object inspection found load or store checks in 50 of 51 static
archives. NVRAM initialized ASan without those imports. All 25 unit binaries contained checks, with 23 showing
calls in named project functions. The Bluetooth and Ethernet units had load or store checks only in helpers.
This leaves execution and the macOS sanitizer and concurrency workloads open.

### Camera capture, Bluetooth queues and compute limits

**December 30, 2026 · Linux ARM64 through `357648e`.** Three changes removed eight driver entry
points and one compiler query. The original C and C++ implementations remain at their upstream paths.

| Revision | Production owner | Native boundary and remaining checks |
| --- | --- | --- |
| `bf42bab` | [Compute properties](../crates/graphics-compiler/src/compiler/pipeline.rs) supply thread limits, execution width and imageblock storage. | The Metal selectors read one record. Check built-in and AIR kernels with the signed bundle. |
| `1fdde29` | [H4 service](../crates/driver-bluetooth/src/port.rs) transfers at most 64 bytes each way, preserves partial packets and sets flow control and wake decisions. | Native code holds the lock, accesses UARTA and publishes reports after unlocking. Check CTS, queue saturation, BlueTool and pairing. |
| `357648e` | [Capture](../crates/driver-camera/src/capture.rs) sizes frames, acknowledges channel 0, selects the next slot and calls [PCIe](../crates/platform-pcie/src/lib.rs) directly to rearm DMA. | Native code orders the slot reads and publication. Verify IRQ and polling paths and [frame ownership](issues/open/076-camera-frame-ownership.md). |

Bazel built 465 targets per profile across default, sanitizer and release, including 383 crate targets.
The 38 freestanding targets, both synthetic driver links, EL1, EL2 and TF-A built. The [interface audit](rust-ffi.md#current-interfaces)
covered both Rust feature sets and both driver diagnostic modes. Four partial Darwin links, seven ARM64
renderer fixtures, both GPU diagnostic configurations and 31 native sanitizer fixtures linked. Both installer
keys tracked 1,335 inputs. The full build stopped at the missing 26B131 reference profile. No signed image,
executable test result or hardware result is recorded for these changes.

### Shared serial definitions, camera receivers and Metal tiles

**December 30, 2026 · Linux ARM64 through `58a274d8`.** The freestanding [CI list](../.github/workflows/ci.yml)
now names 39 targets, including the shared mailbox and IOSerialFamily libraries. Both serial drivers use
the same protocol values. They preserve their different thresholds for waking writers.

| Revisions | Operation | Verification still needed |
| --- | --- | --- |
| `54424b2`, `a99b21e` | [Bluetooth sessions](../crates/driver-bluetooth/src/session.rs) own acquisition, release and events. Rust selects the interrupt wait or 1 ms and 4 ms polling intervals. | Check PL011 loopback, pairing and the [unlocked Bluetooth logs](issues/open/127-bluetooth-session-log.md). |
| `44f1d53` | [CSI receiver](../crates/driver-camera/src/capture.rs) starts the PHY, arms the first slot and distinguishes stream-on failure from normal shutdown. | Check the first frame, failed sensor startup and restart on CAM0. |
| `58a274d8` | [EDID discovery](../crates/driver-display/src/ddc/discovery.rs) confirms two records on one port, retries extensions and calls the parser directly. | Check cable changes between reads, missing segments and recovery on both HDMI ports. |
| `374082a`, `59b3f021` | [Metal tiles](../crates/graphics-compiler/src/compiler/tile.rs) validate the layout, select bindings and groups and plan attachment reloads for both encoders. | Verify the signed framework interface and actual pixel results through split passes. |

Bazel built 468 targets per profile, including 386 crate targets. All 39 freestanding targets built. At `a99b21e`,
EL1, EL2, TF-A and both synthetic driver links built. The [symbol review](rust-ffi.md#current-interfaces)
covered 120 Rust units per feature set. The two runtime keys tracked 1,343 files each.
At `59b3f021` four partial Darwin links, seven production and six comparison renderer fixtures for ARM64,
two GPU diagnostic variants and 31 native sanitizer fixtures linked. The [compute workload](https://github.com/nikhil-pandey/pectin/blob/62521ff77bd96b33aedcd7d79df3092923829600/tests/graphics/test_mfcs.c)
uses the comparison archive because its command decoder reads ASTC block sizes. External framework and
compiler symbols remain unresolved in the partial links. No executable tests, signing or Pi checks ran.

### Serial sessions and display probes

**December 30, 2026 · Linux ARM64 through `1d7d279c`.** At `1df7a85a` [PL011](../crates/driver-serial/src/port.rs)
moved session control, line programming, event status and partial transfers into the driver crate.
The driver holds the guard for one operation and releases the Rust borrow before sleeping. The
[initial reset](issues/open/124-serial-startup.md) remains native. At `1d7d279c` the [DDC code](../crates/driver-display/src/ddc.rs)
uses the controller clock and classifies the probe header. The fixture can still supply a raw clock.

Bazel built 468 targets in each of three profiles and all 39 freestanding targets. The 109 focused
targets include both driver comparisons. Each synthetic driver selected 423 of 463 matching names.
Both installer keys tracked 1,342 files. The PL011 queue and DDC wire headers remain comparison inputs.
No executable tests or hardware checks ran. Review of [recorded Metal commands](issues/fixed/128-metal-recording-reentry.md)
found synchronous returns to Rust that the direct symbol scan cannot identify.

### Metal replay and HDMI connection handling

**December 30, 2026 · Linux ARM64 through `3854e084`.** The [selector audit](rust-ffi.md#objective-c-message-dispatch)
identified two ways that recorded commands could call back into Rust through Objective-C. Both now
return work to the native caller before sending encoder messages. The [P128 record](issues/fixed/128-metal-recording-reentry.md)
tracks the affected methods and remaining runtime checks.

| Revisions | Rust operation | Native work and verification |
| --- | --- | --- |
| `f7a7db80` | [Replay batches](../crates/graphics-metal/src/recording.rs) preserve empty segments, reset counts and wait positions. | The native runner creates and ends encoders and releases retained commands. Check parked waits, parallel encoding and teardown. |
| `c0288bd8`, `3854e084` | [Stream consumption](../crates/graphics-compositor/src/stream_ffi/replay.rs) retains the current record until the worker reports completion. | Objective-C owns the thread entry and autorelease pool. Verify retries, picture ordering and held swaps in WindowServer. |
| `7c9ef907` | [Sink state](../crates/driver-display/src/link/sink.rs) drives HDMI preparation, live retries, retirement and detach. | Keep the HDMI guard while mapping the controller for each attempt. Check high-rate modes, failed acknowledgements and reconnects. |
| `eb1befc6` | [Monitor polling](../crates/driver-display/src/hotplug/watch.rs) selects the interval, probe order and need for EDID confirmation. | Preserve display locks and hardware operations. Check both ports and the add-on after hot-plug. Two existing add-on assertions also build in Rust. |

Bazel built 468 repository targets in each of the default, sanitizer and release profiles. This includes
386 crate targets. All 39 freestanding targets and both synthetic driver links built. The larger driver
used 528,228 bytes of executable space. A synthetic link omits the full Wi-Fi integration. EL1, EL2 and
TF-A built. The 26B131 kernel builder stopped at the missing reference profile. The source keys for
both Intel settings covered 1,344 inputs.

The four partial Darwin links, seven production and six comparison renderer fixtures, two GPU diagnostic
variants and 31 native sanitizer fixtures linked. These partial links allow external system symbols.
The separate nightly Rust AddressSanitizer build covered 386 targets. Object inspection found load or
store reports in 50 of 51 archives. [NVRAM](../crates/driver-nvram/src/bank.rs) compares three integers
by value. Its archive initializes ASan and imports no load or store reports. All 25 unit binaries had
instrumented calls in project functions when counting memory copies and fills. The narrower load and
store scan found 23. The Bluetooth unit had five calls to `__asan_memcpy` and one to `__asan_memset`.
The Ethernet unit had three calls to `__asan_memcpy`. Both linked host fixtures contained load and
store checks inside the Rust driver code.

At `3854e084`, both [Cargo release library builds](issues/fixed/092-hevc-cargo-abort.md) passed offline
without extra link inputs. The commands, decoder and VideoToolbox archives each defined one panic
handler in each configuration. No executable tests, signature checks or hardware workloads ran.
Full macOS builds, sanitizer execution and the reference Pi pass remain open.

### Display reconnection, Metal bindings and radio dependencies

**December 30, 2026 · Linux ARM64 through `c19d85db`.** The seven changes below preserve the original
driver and renderer implementations. Peer review covered timing order, mode IDs, native ownership,
shader metadata, boot data lifetimes and unoptimized link dependencies.

| Revision | Rust operation or dependency removed | Remaining work |
| --- | --- | --- |
| `daa0e309`, `c7d4d94b` | [HDMI reconnection](../crates/driver-display/src/modes/reconnect.rs) selects one timing per attempt, compares EDID blocks and decides when to replace the framebuffer and rebuild the mode table. | Check unchanged, replaced and disconnected monitors on both ports. Keep the [x18 check](issues/fixed/129-display-identity-copy.md). |
| `3691cb2a`, `e36ad396` | [Buffers](../crates/graphics-metal/src/recording.rs) and [textures](../crates/graphics-metal/src/sampling.rs) share binding logic across encoders. The old mip entry point is gone. | Check mirrored, indexed, inline and buffer-backed resources. Native owners retain mapping, upload and synchronization. |
| `2c44b19a` | [Fragment installation](../crates/graphics-compiler/src/render_ffi/variants/fragment.rs) remaps constant indices even when the byte offset varies. The Mesa cursor replaces a separate traversal and the temporary remap array. | Compare the shader graph before optimization and check a signed bundle. |
| `8538c510` | The [native Wi-Fi header fixture](../tests/wifi/BUILD.bazel) no longer links an unused driver archive. Both header configurations remain. | Both fixture binaries matched their originals in default, unoptimized, sanitizer and release builds. Keep the separate header checks. |
| `c19d85db` | [Bluetooth](../crates/driver-bluetooth/src/hcd.rs) uses the Rust page and radio libraries directly. The port fixture links without Wi-Fi even at `-O0` with GCC and Clang. | Verify the firmware handoff, mapping failure, cold startup and upload on the reference board. |

Bazel built 468 targets in each of the default, sanitizer and release profiles, including 386 crate
targets. All 39 freestanding targets built. The [driver links](rust-ffi.md#current-interfaces) used
529,444 and 529,636 bytes of executable space. Both omit full Wi-Fi integration. EL1, EL2 and TF-A built.
Both installer configurations included 1,345 inputs, with 873 under `crates/`. Neither included an
original C implementation or a standalone Rust test module.

All four partial Darwin renderer links matched their archive builds. They still allow external compiler
and system symbols. Seven production and six comparison ARM64 fixtures linked, along with both GPU diagnostic
variants and 31 Linux native sanitizer fixtures. The nightly Rust AddressSanitizer build covered 386 crate
targets. The same 50 of 51 archives imported load or store reports. All 25 unit binaries had instrumented
project calls including memory copies and fills. Both Cargo release library builds passed with a single
panic handler in each HEVC archive.

The 26B131 builder stopped at the missing `inputs/reference.json` before loading the kernelcache or
verifying the signed bundle. Both full kernel images, signature verification, executable tests and all
reference hardware checks remain open.

### Display timings, Metal sampling and iBoot checkpoints

**December 30, 2026 · Linux ARM64 through `d9f2aec1`.** Peer review covered the raw timing fields,
native call order, texture ownership and validation of every detached volume copy before modification.
The C and C++ implementations remain available for comparison and upstream changes.

| Phase and revision | Source | Rust owner and scope | Remaining check |
| --- | --- | --- | --- |
| 18 · `98111baf`, `116833df`, `d9f2aec1` | [HDMI display](../drivers/display/display_bcm2712.cpp) | [Mode selection](../crates/driver-display/src/modes/selection.rs) shares boot and hot-plug synthesis, handles runtime selection and HDR admission and packs the 20 IOAV words. | Check both ports, refresh changes, overscan and [concurrent white-level updates](issues/open/130-hdr-white-access.md). |
| 20 · `edcbc319`, `b127a489` | [Metal device](../graphics/metal/device.m) | [Mirror planning and color mip chains](../crates/graphics-metal/src/sampling.rs) and [direct and argument-buffer samplers](../crates/graphics-metal/src/encoder.rs). The six sampler assertions also compile in Rust. | Verify uploads, invalidated generations, LOD clamps and mip stores in the signed bundle. |
| 21 · `a2d17238` | [Detached iBoot image](../tools/prepare/apfs.py) | [xART](../crates/tools-installer/src/xart.rs) checks the volume UUID and each checkpoint and returns the checksum and role. Python verifies all replies before writing. | Check the [detached image](rust-host-tools.md#detached-iboot-checkpoints) on macOS, including a damaged later copy and the explicit prebuilt option. |

Bazel built and linted 468 targets in each of the default, sanitizer and release profiles, including
386 crate targets. All 39 freestanding targets built. The [synthetic drivers](rust-ffi.md#current-interfaces)
used 529,956 and 530,116 executable bytes. EL1, EL2 and TF-A linked. Both installer configurations read
1,346 paths, including 874 crate inputs. All 38 original C implementations stayed outside both keys.

The local Darwin cross-links produced nine executables per architecture, including the Metal and
installer unit binaries. Four partial renderer links matched the corresponding archive builds. Seven
production and six comparison ARM64 fixtures and both GPU diagnostic variants linked. These partial
links allow external compiler and system symbols. They do not verify a signed bundle.

All 31 Linux graphics fixtures linked with native sanitizers. A separate nightly Rust AddressSanitizer
build covered 386 crate targets. Inspection found load or store reports in 50 of 51 archives and
instrumented calls in all 25 unit binaries, including memory operations in Bluetooth and Ethernet.
The two macOS HDMI notification suites were unavailable through Bazel on Linux. Their four underlying
native and Rust mock binaries linked separately.

The 26B131 builder stopped because `inputs/reference.json` was missing. Both full images, signature
verification, executable tests and Pi workloads remain pending. The [native dependencies](rust-retirement.md#dependency-changes)
and [call scans](rust-ffi.md#current-interfaces) have separate records.

### CPU translation and EL1 without C adapters

**December 30, 2026 · Linux ARM64 through `bea2754e` · 26B131 target.** Both production links dropped
their C adapters. The original implementations and comparison headers remain available for upstream changes.
The [new Rust suites](../crates/kernel-el1/BUILD.bazel) compile the existing platform assertions directly.

| Phase and revision | Reference | Rust owner and scope | Remaining check |
| --- | --- | --- | --- |
| 9, 21 · `15eaedfa`, `63e4dd19` | [Standard streams](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/tools-cpu-translate/native/host_abi.c) | The [converter](../crates/tools-cpu-translate/src/ffi.rs) calls libc directly. Cargo skips two empty harnesses for the libc entry point. | Exercise short I/O, flush errors and signal handling. Compare translated images. |
| 9 · `c3205fc7`, `6699159c` | [FlagM scan](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/flag_sites.h) and [lane operations](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/lanes.h) | The [scanner](../crates/kernel-el1/src/flag_sites.rs) preserves the read order, 512-word window, 32 pending branches and 2,048-step limit. [Vector emulation](../crates/kernel-el1/src/lanes.rs) reads saved operands. | Check live register state, page boundaries and translated applications. |
| 9 · `59821bb1` | [GIC-400](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/gic.h) | [Bank setup and redelivery](../crates/kernel-el1/src/gic.rs) preserve operation order and byte versus word accesses through [volatile I/O](../crates/kernel-el1/src/hardware.rs). | Verify boot, secondary cores, timer and interprocessor interrupts. |
| 9 · `dc970aad`, `07209aa7`, `c84fdd09` | [Platform fixture](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/cpu/platform.c) | Direct [EL1](../crates/kernel-el1/src/tests.rs), [scalar](../crates/kernel-el1/src/scalar/tests.rs) and [EL2](../crates/kernel-el2/src/firmware/tests.rs) cases replace eight exports and the mixed platform target. | Run both Rust suites and the C reference. Check faults, sleep and wake on hardware. |
| 9, 22 · `dcb8082b`, `432186a0`, `38954e18` | [EL1 bindings](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/kernel-el1/native/el1_bindings.c) | The [linker](../kernel/translation/el1.py) takes assembly and the Rust object. Only freestanding EL1 and its unit suite need the [A76 library](../crates/kernel-a76/). | Recheck the final image layout and register constraints on every toolchain change. |
| 5, 22 · `bea2754e` | [Coverage fixture](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tests/graphics/job_parity.c) | The [V3D test configuration](../crates/graphics-v3d/src/job_ffi/render.rs) includes both coverage operations when Cargo enables all features. Production exports are unchanged. | Run the comparison suite on its supported hosts. |

With two code generation units, EL1 and the following cache routines left four bytes in the 16 KiB
reservation. Using one unit for freestanding EL1 gave a 15,616-byte body and 380 bytes of cache code,
leaving **388 bytes**. The 40-byte dispatch is separate. GCC 13 and 14 produced identical bodies and
dispatches with no undefined references. The FlagM frame uses 672 bytes, 16 more than the previous
two frames together. The register checks passed with the existing [x18 warning](issues/open/082-reserved-register.md).
EL2 linked to the same 8,721 resident bytes. TF-A and seven CPU fixture images linked. The loadable
bytes of the entry fixture and three C references matched `d9f2aec1`.

In clean output directories Bazel built and linted 468 compatible targets in each of the default,
sanitizer and release profiles. The separate crate builds covered 386 targets per profile plus 39
freestanding targets. The locked, offline Cargo workspace build with all targets and features completed
without warnings. GCC still warns about a possible uninitialized element in the retained
[scalar comparison](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/scalar.h). The direct Rust fixture covers 96 read/write pairs,
including 11 split positions with injected failures, and four extension cases.

The separate nightly Rust AddressSanitizer build covered 386 targets. Inspection found load or store
reports in 48 of 50 archives. NVRAM only compares values here and EL2 has no hosted exports. All 27 unit
executables had instrumented Rust calls, including memory operations in Bluetooth and Ethernet. Of 43
native fixture links, 42 showed instrumentation in named Rust code. The Wi-Fi `native_wpa2_rust`
fixture uses a header comparison.

The [installer source keys](rust-host-tools.md#runtime-source-key) excluded all 38 original C inputs.
Both synthetic driver payloads matched `d9f2aec1` byte for byte. The [interface audit](rust-ffi.md#current-interfaces)
records the retired names, native callers and limits of the static checks. Darwin cross-links produced
18 host tool and unit executables, 14 CPU executables and four ARM64 startup variants.

The [release profile](../tools/prepare/26B131.json) and six verified device tree inputs let the
[kernel build](../kernel/build.py) reach the missing Apple input `apple/vma2_raw.img`. Full kernel images,
the complete Wi-Fi link, the signed Metal bundle and signature verification remain open. This round
compiled and inspected build products only. No tests, sanitizer workloads or Pi checks ran.

### Driver requests, shader bindings and offline tools

On December 30, 2026, the driver (`89697b49`), graphics (`ba560bdd`) and host tool (`12d33d03`)
changes moved more operations in mixed files to Rust for the 26B131 target. The [driver map](#driver-and-metal-source-map) and the following paths extend
the previous inventory. The original 38-path totals and hardware retirements are unchanged.

| Original operation | Rust owner | Remaining native boundary |
| --- | --- | --- |
| [GPU launcher](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tools/graphics/gpu_test/gpu_test.c) and [command decoder](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/graphics/command_decoder.c) | [V3D device and buffers](../crates/graphics-v3d/src/diagnostic/device.rs) and [watchdog](../crates/tools-gpu-test/src/ffi.rs) | Signal probe, logging, Mesa packets and C comparison |
| [Compiler passes](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) | [Shader operands, imageblock and attribute passes](../crates/graphics-compiler/README.md), [template storage](../crates/graphics-compiler/src/render_ffi/translation/storage.rs), pipeline creation, cache insertion, queued results, dispatch, draw and completion failures | Mesa objects, allocations, generated builders, locks and reporting |
| [Metal selectors](../graphics/metal/device.m) | [Capabilities and pipeline decisions](../crates/graphics-metal/README.md#device-source-map), [plane transforms](../crates/graphics-layout/src/binding.rs) and [attachment mips](../crates/graphics-metal/src/sampling.rs) | Object and descriptor access, GPU mapping, resource retention and native completions |
| [Shader cache](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/graphics/v3d/mfv3d_shader.c) | [Private files and publication](../crates/graphics-v3d/src/shader/files.rs), [UUID lookup, waits and writer dispatch](../crates/graphics-v3d/src/shader/sys.rs) | Loaded image, SDK constants, inode records, pthread and queue lifetime |
| [Command stream](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/graphics/compositor/stream.c) | [Mach priority](../crates/graphics-compositor/src/stream_ffi/startup/priority.rs), [timing, locks, semaphore and completion waits](../crates/graphics-compositor/src/stream_ffi.rs) | Static lock storage, SDK checks and Objective-C worker entries |
| [Fixed shader compiler](../crates/graphics-metal/native/fixed.c) | [Stage keys, uniform IDs and compiler lifetime](../crates/graphics-metal/src/nir/compiler.rs) | Private Mesa key and program fields, generated builders and VPM metadata |
| [Renderer build](../graphics/metal/build.py) | [Archive checks, thin links and universal merge](../crates/graphics-metal/src/renderer.rs) | [Native headers and stubs](../crates/graphics-metal/native/renderer/), WebKit checks, signing and bundle verification |
| [Installer fingerprint](../tools/prepare/prepare.py) | [Ordered runtime paths and exclusions](../crates/tools-installer/src/source_key.rs) | Build lock, receipt handling and the system digest command |
| [Boot artwork](../tools/graphics/boot_logo.swift) | [Palette and runs](../crates/tools-image-builder/src/logo.rs) | AppKit rendering and atomic publication |
| [Metal library command](../tools/graphics/metallib.py) | [Slice and record reader](../crates/graphics-metal/src/archive.rs) | Python launcher and host digest command |
| [CABAC generation](../tools/hevc/contexts.py) | [HM table selection and emission](../crates/hevc-bitstream/src/generate_contexts.rs) | Python launcher, system digest command and Clang preprocessing |

The [driver review](rust-driver-audit.md#driver-decisions-after-3b4a9627) covers the header buses, HDMI
stream planning, client accounting, legacy scanout commands, all 12 direct opcodes, USB DMA pages and
HEVC session progress. The two synthetic images used 531,524 and 531,684 bytes of executable space with
diagnostics disabled and enabled respectively. Both passed the existing
[reserved-register checks](issues/open/082-reserved-register.md). All six changed
driver translation units compiled with both the production and retained C++ branches.

| Linux ARM64 build or inspection | Result |
| --- | --- |
| Bazel default, sanitizer and release with lint | 471 targets in each profile |
| Freestanding ARM64 release | 39 targets |
| Nightly Rust AddressSanitizer | 389 crate targets in a separate local source snapshot |
| Synthetic driver suite | Both modes linked, 449 selected names each |
| Default and all-feature LLVM output | Six scans on Linux ARM64, Darwin ARM64 and Darwin Intel. Each covered 125 units in 56 packages with zero direct Rust calls through C exports |
| Darwin Cargo workspace | Each architecture and feature selection produced 72 Mach-O executables with `NOUNDEFS`. Some are also covered by the separate links below. |
| Darwin host, CPU and startup cross-links | 24 host programs and unit harnesses, 14 CPU executables and four ARM64 startup variants, all 42 with `NOUNDEFS` |
| Standalone CPU and timebase builds | EL1 body 15,616 bytes and dispatch 40 bytes, EL2 resident 8,721 bytes and TF-A 32,874 bytes |
| Renderer cross-links | Both architectures with diagnostics off and on, all project symbols resolved. A second link in each configuration exported only the Metal device class. |
| Standalone GPU diagnostic | Both ARM64 launchers with diagnostics off and on, all project symbols resolved |
| Stream comparison links | C and Rust on ARM64 and Intel Darwin, the same 40 external names with no undefined symbols at link time |
| Compiler comparisons | Eight Linux ARM64 fixtures linked with local platform shims and 19 direct native consumers passed syntax checks |
| Depth and stencil | ARM64 and Intel Darwin inspection links used the comparison archive and command decoder. Both pitch queries were absent from the production archive. |

The two CPU objects linked without undefined references. The [existing x18 warning](issues/open/082-reserved-register.md)
remains. The previous [388-byte EL1 margin](#cpu-translation-and-el1-without-c-adapters) includes cache
routines. This build checked the standalone support object and dispatch.

The [interface review](rust-ffi.md#current-interfaces) found and removed GPU diagnostic detours that the
direct-call scan alone could miss. The [compiler and Metal review](rust-native-audit.md#graphics-operations-after-3b4a9627)
also identified [AIR record padding](issues/fixed/046-air-cache-padding.md) and a possible
[diagnostic race](issues/open/131-metal-compute-diagnostics.md). The padding change preserves the existing
cache layout. Four retained Objective-C comparison objects matched the starting revision byte for byte.
The four renderer links retained the same external names after the compiler, shader cache, stream and
Metal changes. The [selector check](rust-ffi.md#objective-c-message-dispatch) traced the two remaining
name matches outside the native worker entries to framework reflection objects. The two GPU launchers
omit cache directory creation. Only their unused `access` import disappeared.

Locked, offline Cargo builds covered default and all features on Linux ARM64 and both Darwin targets.
The Intel builds exposed unused dependencies on HEVC bitstream processing and layout.
The [provider](../crates/hevc-videotoolbox/) selects these only on ARM64 in production.
Both architectures retain the dependencies for session comparisons.
The three offline tools also built with their launchers' release flags.
The [Metal reader](../crates/graphics-metal/src/archive.rs) rejects truncated records and bulk extraction
names containing a slash. It verifies any bitcode digest before opening the destination.
Compare the valid output of each command before retiring the old behavior.

The [source key audit](rust-host-tools.md#runtime-source-key) matched all 59 source directories in order
and 174 individual exclusions. The fixed shader compiler linked with the local Mesa libraries. Check
the generated header against the pinned programs and compare the ARM and Intel runtime keys on macOS.

These are local builds and static checks only. Renderer and GPU diagnostic inspection links used
freestanding headers and dynamic lookup for external libraries. Native macOS compilation, the signed bundle,
full Wi-Fi integration, the private kernel image and signature verification are outstanding.
Existing warnings remain in freestanding builds, Objective-C declarations, Clang attributes and
the pass and stream fixtures. No workloads, sanitizer runs or hardware checks ran.
Review the [remaining native work](#remaining-native-work-and-hardware-gates) and
[Phase 22 dependencies](rust-retirement.md#driver-and-graphics-changes-after-3b4a9627) before sign-off.

### Camera controls and renderer builds

**December 30, 2026 · `1d9bf3dc` through `f5e6d7f3` · macOS 27.2.1 (26B131) target**

| Revision | Rust integration | Still native |
| --- | --- | --- |
| `66525e2f` | [Camera probe, standby, mode selection, layout, gain, exposure and shutdown](../crates/driver-camera/README.md) | Power, clocks, mapping, locking, DMA and interrupts |
| `45038424` | [Shader reports and disassembly](../crates/graphics-v3d/README.md), [compositor and V3D export selection](rust-ffi.md#current-interfaces) | Mesa instruction unpacking, private program fields and native workloads |
| `708791cb` | [Compute creation, variant traversal, dispatch, render preflight, pass cleanup and deferred copies](../crates/graphics-compiler/README.md) | Mesa objects, atomic receipts, thread creation, locks and selected diagnostics |
| `f5e6d7f3` | [Inline bytes, reflection, render area, defaults and direct draws](../crates/graphics-metal/README.md#device-source-map) | Metal property access, GPU waits, object lifetimes and submission |
| `f5e6d7f3` | [Renderer archives, bundle assembly and diagnostic links](rust-host-tools.md#renderer-archives-and-gpu-diagnostic) | Shell bootstrap and common flags, SDK tools and Python input and signature checks |

The [shader report](../crates/graphics-v3d/README.md#shader-diagnostics) skips uninitialized signal fields
on decoded branches. This is a diagnostic correction. No instruction generation or cache format changed.
The [camera reference](rust-driver-audit.md#camera-controls-after-1d9bf3dc) and full Metal reference
objects matched their previous builds byte for byte. All original C and C++ files remain in place.

| Local Linux ARM64 check | Build or static result |
| --- | --- |
| Bazel default, sanitizer and release | 472 targets per profile with lint, 88 hosted links and 94 archive references checked per profile |
| Freestanding ARM64 | 39 targets |
| Nightly AddressSanitizer | 390 targets in an isolated workspace, 85 links and 91 archive references checked |
| Synthetic drivers | 494 hosted and freestanding names agree. Both links select 446 functions and one datum. |
| Diagnostics disabled | 531,204 code bytes, 73,760 read-only bytes, 24,849 writable bytes including BSS |
| Diagnostics enabled | 531,364 code bytes, 73,776 read-only bytes, 24,857 writable bytes including BSS |
| Locked offline Cargo | Default and all features on Linux ARM64, Darwin ARM64 and Darwin Intel. Both Darwin targets linked 74 executables per feature selection with `NOUNDEFS`. |
| [LLVM review](rust-ffi.md#current-interfaces) | 127 units across 56 packages per scan. All six scans found zero direct Rust calls through C exports. |
| Darwin host tools | 26 programs and unit harnesses, including both new graphics commands on each architecture. The earlier 14 CPU and four startup links are unchanged. |
| Darwin renderer | Four inspection links resolved all project names. Each restricted link exported only the device class. Sixteen Objective-C builds retained 894 methods. |
| Native consumers | Seven production archive workloads and one depth/stencil comparison linked on both architectures. Eight Linux Mesa fixtures linked and 19 compiler consumers passed syntax checks. |
| GPU diagnostic | ARM64 inspection links resolved all project names with diagnostics off and on, including the 4.2 and 7.1 Mesa decoders. |
| Runtime key | The 59 source directories and 174 individual exclusions still agree with the previous Python list. The new production modules are included. The diagnostic command remains outside the runtime trees. |

The renderer, fixture and diagnostic inspection links allow dynamic lookup for external libraries. They
check project symbols and archive selection. The [interface review](rust-ffi.md#current-interfaces)
separates named calls, native callback candidates and dynamic dispatch. Rebuild all native callers with
the Rust archives because several private layouts and signatures changed together.

These checks compiled the test and sanitizer targets without executing them. Existing reserved-register
and native compiler warnings remain. Full macOS integration, pinned shader regeneration, runtime key and
bundle comparisons, complete Wi-Fi and kernel image builds, signature checks and hardware verification
remain open. The standalone EL1, EL2 and TF-A results are from the [previous build](#driver-requests-shader-bindings-and-offline-tools).

### Device records, compiler queries and mirror transfers

**December 30, 2026 · `fb070438` through `45229764` · macOS 27.2.1 (26B131) target**

- `c7113803` reads Mesa's [device and program records](../crates/graphics-v3d/README.md#device-and-program-records)
  through checked Rust layouts. Both targets built the native size and offset checks. The ARM64 XR clear
  conversion emits one fused multiply-add per channel. Intel emits separate multiply and add instructions.
  Both match the earlier Clang output and add 0.5 separately. Five Linux parity executables linked.
- `2c8a804a` shares the [AIR record](../crates/graphics-air/src/nir/interface.rs) with the
  [compiler](../crates/graphics-compiler/src/compiler_ffi/metadata.rs). Rust checks pipeline creation,
  draw readiness, barriers and color store requests. Six metadata operations have production consumers.
  The other six are confined to the comparison archive. The reference device and
  [compute workload](https://github.com/nikhil-pandey/pectin/blob/62521ff77bd96b33aedcd7d79df3092923829600/tests/graphics/test_mfcs.c) linked against that archive in both diagnostic modes
  on both architectures. Eight local Mesa fixtures linked and 19 compiler consumers passed syntax checks.
- `45229764` moves [mirror traversal](../crates/graphics-metal/src/recording/mirrors.rs), upload cursors,
  writeback and fragment configuration into Rust. A mapped fragment prefix outside the backing allocation
  now returns zero bytes before pointer arithmetic. This bounds check preserves the valid 49-byte prefix.
  Sixteen Objective-C configurations retained 894 methods and the full reference objects matched byte for byte.

Linux ARM64 Bazel builds with lint covered 472 targets per profile in default, sanitizer and release.
Each checked 88 hosted links and 94 archive references. The isolated nightly AddressSanitizer build
covered 390 targets, 85 links and 91 archive references. All 39 freestanding targets built.
The [earlier driver, startup and host links](#camera-controls-and-renderer-builds) are unchanged.

The locked offline builds and [six LLVM scans](rust-ffi.md#current-interfaces) covered Linux ARM64,
Darwin ARM64 and Darwin Intel with default and all features. The four renderer inspection links
resolved all project names. Each restricted link exported only the Metal device class. The seven
workloads using the production archive and the depth/stencil comparison linked on both architectures.
Both ARM64 GPU diagnostic links included the V3D 4.2 and 7.1 decoder objects.

External SDK and compiler libraries still use dynamic lookup in the inspection links. No binaries or
sanitizer workloads ran. The existing native fixture and freestanding warnings remain. Full macOS builds,
runtime callback verification, signed images and the final reference Pi pass remain open.

### Firmware commands, driver workers and IOSurface textures

**December 31, 2026 · `0eccb923` through `4f36c752` · macOS 27.2.1 (26B131) target**

- `6cc109ab`, `57773330` and `c13c7478` moved governor startup, ARM and V3D replies, display settings,
  board identity and PMIC requests. The [board and power drivers](rust-driver-audit.md#driver-operations-after-0eccb923)
  call the shared firmware channel directly in Rust.
- `a56f662f`, `c2b248b6` and `e0bac09c` moved Wi-Fi scan and retry decisions, SD insertion and removal,
  HDMI audio timing and NVMe completion waits. The [native comparisons](#driver-and-metal-source-map)
  for all five driver objects matched their previous builds. Both Wi-Fi workers compiled separately.
  The synthetic driver excludes them.
- `f6f54478` moved [download planning and new receipt enumeration](rust-host-tools.md#runtime-downloads-and-receipt-inputs)
  for source installations. The source key includes the two new modules. Prebuilt installations still use
  independent verification without requiring a Rust toolchain.
- `a6c0af09` moved [AIR phi storage, stage bindings and resource selection](rust-native-audit.md#air-storage-and-metal-surfaces-after-0eccb923).
  `9e511642`, `0fd6bec8` and `4f36c752` moved display mapping checks, aspect fit, IOSurface plane layout
  and Y′CbCr sampling. All four device objects with native texture and render comparisons matched
  `0eccb923` byte for byte on ARM64 and Intel with diagnostics off and on.

| Local build or inspection | Evidence |
| --- | --- |
| Linux ARM64 Bazel with lint | 472 targets each in default, sanitizer and release. All 39 freestanding ARM64 targets built. |
| Isolated nightly Rust AddressSanitizer | 390 targets compiled with the nightly toolchain. |
| [Synthetic drivers](rust-ffi.md#driver-and-firmware-interfaces) | Both links selected 451 of 503 project names. The hosted and freestanding archive inventories match. |
| Standalone boot components | EL1 body 15,616 bytes with separate 40-byte dispatch, EL2 resident 8,721 bytes and TF-A 32,874 bytes. EL1 retains [388 bytes of headroom](#cpu-translation-and-el1-without-c-adapters) with the existing cache code. |
| [LLVM scans](rust-ffi.md#current-interfaces) | Default and all features on Linux ARM64 and Darwin ARM64 and Intel. Each scan covered 127 units in 56 packages and found zero direct Rust calls through C exports. |
| Darwin Cargo links | Each architecture and feature selection linked 74 Mach-O executables with `NOUNDEFS`. |
| [Renderer](rust-ffi.md#renderer-interfaces) | Both architectures and diagnostic modes resolved all project imports. Archive and object links agreed on external names. Each restricted link exported only the Metal device class. Seven production and six comparison workloads linked on each architecture. |

The renderer inspection links allow dynamic lookup for external SDK and compiler symbols. Existing
native fixture warnings and the [reserved-register warning](issues/open/082-reserved-register.md) remain.
No workload, sanitizer test or Pi check ran. Dynamic callbacks, the full Wi-Fi link, macOS integration and
signed images remain open. This host lacks the private 26B131 `apple/vma2_raw.img` and macOS signing tools.

### Desktop layer selection and placement

**December 31, 2026 · `070139b0` · macOS 27.2.1 (26B131) target**

The [Metal device](../crates/graphics-metal/README.md#desktop-layers) now samples and ranks textures,
decodes colors and quads, places layers and selects the desktop action and GPU input in Rust.
Native code still owns the objects, gathers bindings and submits work. The four native reference
objects remained byte-identical to `0eccb923`. All eleven new [interfaces](rust-ffi.md#renderer-interfaces)
have native device callers on ARM64 and Intel with diagnostics off and on.

The existing [layers, desktop, draw and resources fixtures](../tests/graphics.sh) linked against both
implementations on each Darwin architecture. All 16 cross-links have no undefined symbols. The same
16 configurations also compiled with AddressSanitizer and UndefinedBehaviorSanitizer. The cross-build
used the project's LP64 IOKit declarations. The separate Rust grid build imports `pectin_grid` without
requiring the device archive. Both Darwin architectures also repeated the seven production and six
comparison links. The four restricted renderer links each exported just the Metal device class and
still use dynamic lookup for external SDK and compiler symbols.

Bazel with lint built 472 targets in each of the three Linux ARM64 profiles. The isolated nightly Rust
AddressSanitizer build compiled 390 and the freestanding build compiled 39. All six LLVM scans covered
127 units from 56 packages each and found no direct Rust calls via C exports. The [driver and boot
links](#firmware-commands-driver-workers-and-iosurface-textures) are unchanged. No fixture ran. Compare
icon placement, menu coordinates, desktop fills and planar XR with the signed bundle on the reference Pi.

### HDMI transmitter, installer receipts and fixed Metal rendering

**January 1, 2027 · `b6b5f222` · macOS 27.2.1 (26B131) target**

| Revision | Rust integration | Boundary and remaining check |
| --- | --- | --- |
| `891d052d` | [HDMI PHY startup and shutdown](../crates/driver-display/README.md#hdmi-transmitter) | The KMS owner retains the lock, calibration data, MMIO and waits. Check gate order, the pulse and hot-plug on the reference board. |
| `78c0e0e9` | [Installer receipt generation](../crates/tools-installer/src/products.rs) | Python publishes and independently verifies the file. Compare format 5 bytes, hashes and reuse on a build Mac with and without Intel support. |
| `ae766158` | [CPU pixels, blits and triangles](../crates/graphics-metal/README.md#pixel-conversion-and-cpu-drawing) and [fixed draws](../crates/graphics-metal/src/fixed_draw.rs) | Check planar XR, clipped edges, half conversion, padded rows, depth, lighting and fixed shader records. |
| `b6b5f222` | [Desktop pass reuse](../crates/graphics-metal/src/desktop/pass.rs), [fixed geometry, textures, compute and submission](../crates/graphics-metal/README.md#fixed-function-render-lists) | Native code owns the mappings, generated program tables, Mesa packet packing and IOKit calls. Verify packet bytes, dependency order and the signed bundle. |

The original triangle routine assumes complete input records and sufficient color and depth storage.
The Rust port checks these lengths, including the actual capacity of the private depth allocation.
A bound but incomplete lighting record rejects the draw. An absent binding still selects identity lighting.
Projection assembly retained ARM64 multiply-add contraction and separate Intel operations.

**Local builds only.** Linux ARM64 Bazel with lint built 472 targets per default, sanitizer and release
profile, 39 freestanding targets and 390 in an isolated nightly Rust AddressSanitizer build. At `891d052d`,
both [synthetic driver links](rust-ffi.md#driver-and-firmware-interfaces) selected 452 of 504 names.
At `ae766158`, EL1 linked at 15,616 bytes with a separate 40-byte dispatch and
[388 bytes of headroom](#cpu-translation-and-el1-without-c-adapters). EL2 linked at 8,721 bytes
and TF-A at 32,874. The subsequent renderer changes do not affect those links.

At `b6b5f222` the six [LLVM scans](rust-ffi.md#current-interfaces) each covered 127 units from 56 packages
and found zero direct Rust calls through C exports. Each Darwin architecture linked 74 executables per
feature setting with no undefined symbols. All four native renderer reference objects matched `0eccb923`
byte for byte. Production objects and archives linked in both diagnostic modes. The restricted
[renderer inspections](rust-ffi.md#renderer-interfaces) exported only the device class and used dynamic
lookup for external SDK and compiler dependencies.

The existing pixel, blit, raster, draw, resources, layers, desktop and transfer workloads linked against
both implementations on ARM64 and Intel. The same 32 configurations compiled with AddressSanitizer and
UndefinedBehaviorSanitizer. Both standalone grid links used the comparison backend. The ARM64
[fixed probe](../tests/pi/build-fixed.sh) linked with both implementations for inspection using the
project's LP64 IOKit declarations and dynamic lookup. The IOKit imports agreed. Rust also imports
libSystem’s `abort`. Both architectures repeated seven production and six comparison compiler links.

No runtime tests or hardware workloads ran. Dynamic callback verification, complete macOS integration and
signing remain open. This Linux host lacks the private `apple/vma2_raw.img` and macOS signing tools.
The [retirement count](rust-retirement.md#dependency-changes) remains unchanged.

### Native source removal and direct Rust workloads

January 2, 2027, Linux ARM64, targeting 26B131. The file map records source removal independently of Pi
verification. Earlier notes about retaining implementations describe the checkout at the cited revisions.
Use `8b9bac3b` for the original files and `3ed2fff8` for the intermediate workload and adapter changes.

| Revision | Changes | Boundary still in use |
| --- | --- | --- |
| `68f247b8` | Removed 5,595 lines net across [22 driver units](rust-driver-audit.md#driver-branches-after-8b9bac3b). | Kernel interfaces, interrupt and register access, mappings and ownership |
| `3ed2fff8` | Moved the board, button, fan, volume, pacing, layout, engine, sample replay, SDK slice, pixel, blit, raster, zstd, offline V3D and queue workloads. Removed CPU comparison adapters and superseded implementations. | Independent CPU probes, graphics ABI checks, provider and decoder comparisons |
| `7dae6379` | Moved RTC, command registers, FIFO decisions, transfers, argument records, texture publication and vertex workloads. Removed `hevc-commands` and unselected renderer and compiler branches. | IOKit, Objective-C locking and retention, live platform and compiler callbacks |
| `93653ac9` | Restored the independent [map count](../crates/hevc-videotoolbox/src/engine/tests.rs) across failed and successful decoder sessions in addition to map/unmap balance. | The scripted client still needs live validation. |

**Build evidence only.** No runtime suite, test program or board workload ran. All 431 targets built in
default, sanitizer and release profiles with lint and locked dependencies. The ARM64 freestanding build
covered 39 targets. The isolated nightly Rust AddressSanitizer build covered 364. The
[six LLVM scans](rust-ffi.md#current-interfaces) each covered 125 units in 55 packages with no direct Rust
calls through C exports. Both Darwin architectures linked 73 executables per feature setting without
undefined symbols. Dynamic callbacks remain open. The test-only HEVC libraries retain unwinding so the
optimized host test harness can link while production keeps its abort strategy.

The last production change was `7dae6379`. Both synthetic driver links selected 452 names. EL1 occupied
15,616 bytes with a separate 40-byte dispatch and 388 bytes left in its reservation. EL2 was 8,721 bytes
and TF-A 32,874 bytes. Four CPU workloads linked without unresolved symbols. The
[RTC formatter](../crates/driver-rtc/src/battery.rs) keeps its copy loop out of line so the compiler does
not introduce a call that clobbers x18. The [toolchain warning](issues/open/082-reserved-register.md)
and [button argument order](issues/fixed/132-button-mode-order.md) are tracked separately.

Both Darwin architectures linked the production renderer with diagnostics off and on. The inspection
links used dynamic lookup for external libraries and exported only the device class. Draw, resource,
layer and desktop fixtures compiled with and without native sanitizers and linked in both configurations.
Both grid links and the two ARM64 fixed-scene links resolved the expected project symbols. The
[SDK slice workload](../crates/graphics-metal/src/slice/tests.rs) checks recorded wire words and no
longer detects a change to SDK bitfield definitions automatically.

The private `apple/vma2_raw.img` input is absent. Complete kernel images, native Wi-Fi linkage, signed
macOS integration and reference hardware remain unverified.

### Driver and decoder workloads

At `520eb57e` the 11 original C sources still in the tree were the VideoToolbox provider and hook,
three V3D sources, three AIR sources, `mfcs.c`, `mfws.c` and the standalone GPU diagnostic. Their
[remaining comparison callers](rust-retirement.md#dependency-changes) are separate from the native
implementations and adapters outside this map.

| Revision | Rust work and removed dependencies | Remaining boundary |
| --- | --- | --- |
| `3248f95e` | [HDMI](../crates/driver-audio/) owns rate records and both nine-word snapshots. [Power](../crates/driver-power/) owns governor, PMIC and LED fixtures. | The slot workload still checks register sequencing. The boot fixture uses the current SDHCI card interface and read-only prefix. |
| `88080788` and `64ee9148` | [VideoToolbox](../crates/hevc-videotoolbox/) owns kernel replies, software sessions and SAND. [Compositor](../crates/graphics-compositor/) owns damage and stream cases. Metal owns integral images. | Native framework mocks, layout assertions, lock storage and Mach scheduling remain. The producer reports assertion failures after releasing the state lock. |
| `d70ea55f` | [Block and GPT](../crates/driver-block/) cases cover chunk boundaries and repair bytes. Power fixtures call Rust directly. | IOKit descriptor traversal, vtables and firmware input remain native or local. |
| `91a5bd73` | [Rosetta](../crates/rosetta-hook/src/tests.rs) covers instruction history, parity and borrowing. | The ARM64 probe checks marks and emitted instructions against EL1. |
| `e74cdd40` | [USB bridge](../crates/driver-usb/) owns both PCI functions and mask. [HEVC bitstream](../crates/hevc-bitstream/) owns CABAC and decoder fixtures. [AIR stitching](../crates/graphics-air/src/stitch/ffi/tests.rs) checks exact metadata and response records. | The host LLVM mock, real metadata inputs and native layout checks remain. |
| `520eb57e` | [HEVC identity](../crates/driver-hevc/src/identity/tests.rs) checks local firmware and mutations. Both startup-disk binaries call the same Rust probe. | The native mailbox still uses shared hardware constants. |

**Build and static evidence.** At `d70ea55f` all 413 host targets built in each profile and 39 freestanding
targets built. Each of six LLVM scans covered 127 units in 55 packages, with no direct Rust calls through C
exports. Both Darwin architectures linked 75 executables per feature setting. An earlier scan had identified
two direct calls in the new power tests. Both were fixed before this check. See the
[interface inventory](rust-ffi.md#current-interfaces) for the limits of the callback scan.

At `e74cdd40` the default, sanitizer and release builds each completed 400 targets. The freestanding build
completed 39. EL1 still occupied 15,616 bytes plus 40 bytes of dispatch, with 388 bytes of headroom.
EL2 linked at 8,721 bytes and TF-A at 32,874. The two USB configuration spaces, mask and Stage 1 USB object
matched the previous build byte for byte. Both boot-device and mailbox objects matched after the identity
move. The SAND timing tool compiled for Darwin ARM64. The local cross SDK lacks CoreVideo for its final link.

No workloads ran. The decoder expectations, pinned command digest, hardware behavior, complete image,
macOS integration and signatures still need verification. The private 26B131 input `apple/vma2_raw.img`
is missing.

### Mailbox and graphics workloads

January 2, 2027. Build and static checks only. The two original host-only retirements and the 36 pending Pi
checks are unchanged. Use the source paths in the preceding revisions for the original implementations.

| Revision | Port and retired callers | Remaining interface |
| --- | --- | --- |
| `0b0f89f6` and `7c4949aa` | [Apple Silicon arithmetic, floating point and complex workloads](../crates/kernel-el1/README.md) and [Apple AIR comparison](../crates/graphics-air/src/test_air_stitch.rs) replace four C fixtures. Removed four hosted EL1 exports, two AIR inspection exports and three stale HEVC FIFO layout assertions. | Instruction tables, native SIGILL recovery, the Apple capture tool and the host LLVM link |
| `d150f56d` through `92d42049` | [Mailbox](../crates/platform-mailbox/src/tests.rs), [EDID](../crates/driver-display/src/tests/edid.rs), [color](../crates/driver-display/src/scanout/tests/hdr.rs) and [DDC](../crates/driver-display/src/tests/ddc.rs) replace five C++ workloads. | Native scanout checks still exercise pointer and cursor writes. [Hardware callbacks](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) own registers and locks. |
| `f90425c6` and `e5cacda6` | [Pi commands](../crates/tools-pi/README.md) replace `raw_read.c`, `nvme_smart.c`, `header_io.c` and `instructions.c`. | Darwin IOKit, POSIX process and thread APIs, ARM64 instructions and Accelerate |
| `d3a24cc5` | [Metal](../crates/graphics-metal/README.md) takes six C workloads, fragment arithmetic and the last render-reference branches. | Native display, resource and draw fixtures still check platform records and generated programs. |
| `32f79cd8` | [Power](../crates/driver-power/src/tests.rs) and mailbox fixtures share a [Rust FIFO](../crates/platform-mailbox-channel/src/channel/simulation.rs) without a C callback table. | The native channel still supplies interrupt and DMA operations. |
| `b7ba5dcb` | [GPIO](../crates/driver-gpio/), [serial](../crates/driver-serial/), [I²C](../crates/driver-i2c/), [SPI](../crates/driver-spi/) and [RP1](../crates/platform-rp1/) own request, controller and firmware checks. Five comparison headers left the tree. | [Pin registers](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tests/drivers/header_pins.cpp), [console and USB routing](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/tests/drivers/header_tree_native.cpp) |
| `3af8a84c` | [Compositor](../crates/graphics-compositor/src/unit.rs) moves picture history, ring reservations, scheduling and submission. Removed four C clients, four reference fragments and 18 comparison exports. | The 17 other compositor fixtures still need their comparisons. |

All 1,334 instruction and return pairs, three execution stubs and two floating-point runners matched their
previous compiled bytes. At `7c4949aa` EL1, EL2 and TF-A linked. EL1 still has 388 bytes free.
At `b7ba5dcb` both synthetic configurations linked and passed the instruction checks, including the
[EDID copy](rust-driver-audit.md#mailbox-and-expansion-header). Both matched all 500 hosted and freestanding names.
The [FFI inventory](rust-ffi.md#current-interfaces) records the six scans through `d3a24cc5` and their limits.

At `3af8a84c` the default, sanitizer and release builds each completed 389 targets. Freestanding ARM64 built 39
and nightly Rust AddressSanitizer built 334. Linux and both Darwin targets linked all 17 remaining compositor
workloads for inspection. Cross-linking used the available IOKit declarations for Metal fixtures. Full macOS
linking still needs IOKit, Accelerate, CoreVideo, LLVM and the Xcode sanitizer runtimes. The complete signed
kernel also needs the private 26B131 kernelcache. No workloads or hardware checks ran.

### Stage 1 and native workloads

January 2, 2027. The following checks covered compilation, linking and static inspection only.

| Revision | Source move and retirement | Open boundary |
| --- | --- | --- |
| `4aab686b`, `1d1bf1e6` | [Bluetooth](../crates/driver-bluetooth/src/tests.rs) and [Ethernet](../crates/driver-ethernet/src/tests.rs) take H4 replies, cancellation, register and queue checks. | IOSerialFamily, descriptors, interface calls and packet release |
| `23f21195` | [VideoToolbox](../crates/hevc-videotoolbox/src/provider_test.rs) takes the last provider and hook comparisons. All 16 HEVC originals are gone. | Framework calls, SPI layouts and live registration |
| `3eb82d8a`, `093e22ef`, `533d37be`, `e89d05e4`, `f49c352f` | [Rosetta](../crates/rosetta-hook/src/probe.rs), [EL1](../crates/kernel-el1/src/qemu.rs) and [EL2](../crates/kernel-el2/src/qemu_entry.rs) take the probe, device memory, exception entry, register predictions and emulation workload. | Assembly, signals and instruction checks |
| `cc7d1f28`, `77c7f53b` | [Stage 1](../crates/platform-rp1/src/stage1.rs) shares endpoint discovery. [USB tuning](../crates/platform-firmware/src/usb.rs) serves the header and driver. Removed both C++ shim helpers and duplicate board and boot fixtures. | Physical PCIe, serial, quiet boot and USB root on Pi |
| `8668c06e`, `6c7d2658` | [Camera](../crates/driver-camera/) and [SDHCI](../crates/driver-sdhci/) take UVC, CSI, RAW10, bus negotiation and step-down comparisons. | Native register and service probes |
| `3764e180`, `3d37d761`, `ac4c0415`, `df9f083f` | [Compositor](../crates/graphics-compositor/src/unit.rs) takes ten workloads including uploads, validation, pipeline caching and recording. Removed 38 comparison exports. | Seven native comparison clients at `df9f083f` |

At `6c7d2658` the default, sanitizer and release builds completed 378 targets each. Nightly Rust ASan built 323
and freestanding ARM64 built 39. Both synthetic driver links selected 453 of 499 names. EL1 uses 15,616 bytes
plus 40 dispatch bytes, leaving 388. EL2 uses 8,721 bytes and TF-A built a 32,874-byte image. With synthetic
image offsets and the repository splash, the three Stage 1 links used 18,476, 19,492 and 19,700 of 24,576 bytes.
The ARM64 and Intel Darwin renderer links and the [six LLVM scans](rust-ffi.md#current-interfaces) completed.

The four standalone CPU workloads and Stage 1 also built together with `f49c352f`. The compositor unit,
comparison archive, seven other native clients and installer unit built through `df9f083f`. The emulation
image preserves the original 104 bytes of EL0 instruction programs and the 88-byte read and swap routines.
The full 26B131 image still needs the private `apple/vma2_raw.img`. macOS integration, signature checks, live
callbacks, workload execution and final Pi verification remain open.

### CPU probes and graphics comparisons

January 2, 2027. Builds, links and static inspection only. Source removal and runtime sign-off remain separate.

| Revision | Moved or removed | Remaining work |
| --- | --- | --- |
| `a9192527` | [NVMe controller](../crates/driver-nvme/src/tests/controller.rs) covers startup, Identify, SMART, shutdown and queues. Removed five comparison headers. | DMA, trim, native structure returns and completion callbacks |
| `9d60886b`, `d551d926` | [Complex probes](../crates/kernel-el1/src/mac_test/probe.rs) and [Rosetta](../crates/rosetta-hook/src/probe/native.rs) use Rust signal contexts. No CPU C workloads remain. | Native register runners, trap handling, real Mac and Pi checks |
| `b3735588`, `55bfa30b` | [Decoder](../crates/hevc-bitstream/src/types.rs) and [register](../crates/hevc-registers/src/abi.rs) layout checks, names for 25 statuses and [CABAC values](../crates/hevc-bitstream/src/cabac.rs) live in Rust. | Real driver records and offline generation from the original HM header |
| `fafb5ff3`, `288bced8` | [Compositor](../crates/graphics-compositor/src/unit.rs) takes display, draw plans, ordering and pools. Removed 25 comparison exports. | Drawing, geometry and scanout comparisons at this revision |
| `ed9a47f7`, `b1e39a75` | [SDIO](../crates/driver-wifi/src/tests/sdio.rs) and [GPU](../crates/driver-gpu/src/tests/allocation.rs) retire six native headers. | Six link scenarios, device registration, completion and mapping probes |
| `bde966b2` | [BC1–5](../crates/graphics-air/src/bc_test.rs) takes seven expression graphs. All 457 builder calls matched the C source in order, operands and immediates. | Serialized Mesa output across 112 cases |
| `7fe014b1` | [Software framework](../crates/hevc-videotoolbox/src/software_test/framework.rs) takes 14 scenarios. Twelve dynamic lookups check addresses, then calls use Rust. | Native SDK declarations, mutex data and real asynchronous callbacks |
| `3f5d1430`, `8d8e538c` | [Platform](../crates/platform-pcie/src/tests.rs) takes link speeds and DMA checks. [Scanout](../crates/graphics-compositor/src/scanout/tests.rs) takes 288 damage, failure and recovery cases. | Native platform callbacks, drawing and geometry |

At `7fe014b1` the default, sanitizer and release builds each covered 363 targets, nightly Rust ASan 313 and
freestanding ARM64 39. Both synthetic drivers selected 453 of the same 499 names. The [six LLVM scans](rust-ffi.md#current-interfaces)
found no direct Rust calls through C exports. The one indirect candidate is a Boolean data object.
The scanout unit, comparison archive, remaining two native clients and installer unit also built through
`8d8e538c`. EL1 retained 388 bytes of headroom, EL2 retained 8,721 resident bytes and TF-A linked.
All eight ARM64 Darwin driver executables linked again. The private 26B131 kernelcache, full macOS SDK,
signature checks and execution remain outstanding.

At `ed9a47f7` the three host profiles built 369 targets each. Nightly Rust ASan built 317 and freestanding ARM64
built 39. Both synthetic drivers linked. EL1 left 388 bytes and EL2 occupied 8,721 bytes. TF-A linked. At
`b1e39a75` eight ARM64 Darwin executables linked with synthetic KPI slots and no undefined symbols, including
both startup configurations and the GPU service probe. The ARM64 and Intel Mesa comparison links used dynamic
lookup for framework and Mesa dependencies. The [driver](rust-driver-audit.md#cpu-and-driver-workloads-through-7fe014b1)
and [graphics](rust-native-audit.md#bc-and-decoder-workloads-through-7fe014b1) records describe remaining checks.

### Device and reflection workloads

January 2, 2027. Local compilation, links and static inspection only. No test workloads ran in this batch.

| Revision | Moved or removed | Remaining native checks |
| --- | --- | --- |
| `938813d3`, `11621787` | [RP1 windows](../crates/platform-rp1/src/msi.rs) check firmware BAR7 reuse for NVMe. [Hot-plug](../crates/driver-display/src/tests/hotplug.rs) covers monitor transitions. | Controller MMIO, framebuffer copies, notification rights and monitor ABI |
| `55612380`, `eab17821` | [Geometry](../crates/graphics-compositor/src/geometry/tests.rs) checks fused and separate transform rounding. [Drawing](../crates/graphics-compositor/src/drawing/tests.rs) includes blur, buffer ownership and synchronous waits. | Live compositor submission and Mesa surfaces |
| `d25e6d4c` | [Provider framework](../crates/hevc-videotoolbox/src/provider_test/framework.rs), session and workload replace the C mock. | VideoToolbox SPI registration and real framework dispatch |
| `2fb17044` | [Reflection reference](../crates/graphics-air/src/reflect/reference.rs) and [scripted LLVM](../crates/graphics-air/src/llvm/scripted.rs) keep 277 comparisons in the Rust workload. | Assembled modules still exercise real LLVM |
| `212e2eec` | [Metal diagnostics](../crates/graphics-metal/src/diagnostics.rs) filter commands, limit records and account for truncated writes. | Objective-C variadic formatting and presentation |
| `db575946`, `820cc334` | [Device initialization](../crates/graphics-v3d/src/device_test.rs), counters, tracing and [97,020 shader keys](../crates/graphics-v3d/src/shader/tests.rs) use direct Rust checks. | Pinned Mesa probe, native record offsets, shader execution |
| `b19981a9`, `4ccae234` | [Texture access](../crates/graphics-compiler/src/texture/access/tests.rs) and [recovery](../crates/graphics-compositor/src/drawing_ffi/failure_test.rs) use Rust masks, bindings and offline command-list failures. | NIR comparison, compositor storage and macOS links |

At `11621787` each of the default, sanitizer and release profiles built 350 targets. Nightly Rust ASan built
307 and freestanding ARM64 built 39. Both synthetic drivers linked. EL1 retained 388 bytes, EL2 occupied 8,721
bytes and TF-A occupied 32,874 bytes. Three synthetic Stage 1 links left at least 4,876 bytes of 24 KiB.
The [driver audit](rust-driver-audit.md#controller-and-hot-plug-checks) records link boundaries.
All six [LLVM scans](rust-ffi.md#current-interfaces) found zero direct Rust calls through C exports.
[Graphics and media](rust-native-audit.md#device-and-reflection-workloads) track the later focused checks.
The full signed image still requires the private 26B131 kernelcache. Pi checks stay deferred.

### HDMI and shader comparisons

The last three removed originals are available at `72311229`. Each had comparison consumers only.

| Revision | What moved | Still native or pending |
| --- | --- | --- |
| `5466c56a`, `e917dd99` | [Display](rust-driver-audit.md#hdmi-and-scanout-comparisons) checks timing, planes and link plans in Rust. | Register traces, lock and fault injection, reference displays |
| `4137c958` | Removed the compositor source and extra backend. [Compute dispatch](../crates/graphics-v3d/src/device_test/compute.rs) now uses direct Rust submissions. | Mesa packet packing and offline backend |
| `3f0d780c` | [AIR math](../crates/graphics-air/src/nir/math/workload.rs) builds 1,586 pairs including quotient and precision checks. | Mesa serialization and execution |
| `ff327f39`, `ec0c4894` | [Color cases](../crates/graphics-compositor/src/color_nir/test_ffi/cases.rs) and the [vertex reference](../crates/graphics-compositor/src/color_nir/test_ffi/reference.rs) moved into Rust. | Fragment reference builders |
| `cbfb63c9`, `3df2a8e0`, `948b6424` | [Draw inputs and packet checks](../crates/graphics-v3d/src/device_test/draw.rs) use 69 checked Mesa bindings. | Format, render job and mip comparisons |

At `3df2a8e0`, Linux ARM64 built 347 Bazel targets in each of default, sanitizer and release, 307 with
nightly Rust ASan and 39 freestanding. Both synthetic drivers, eight ARM64 Darwin driver executables and
three Stage 1 variants linked. The smallest Stage 1 margin was 4,876 bytes. EL1 retained 388 bytes, EL2 used
8,721 bytes and TF-A used 32,874 bytes. See the [graphics evidence](rust-native-audit.md#shader-and-packet-comparisons)
and [six LLVM scans](rust-ffi.md#current-interfaces). These checks did not execute the workloads.
Signed kernel images still need the private 26B131 kernelcache. Keep Pi checks deferred.

### Original C source removal

At `509ea608` the independent [GPU reference](../crates/tools-gpu-test/src/reference.rs) replaced the C
launcher. At `e221780c` compiler comparisons switched to the shared [native adapter](../crates/graphics-compiler/native/compiler_abi.c).
All 38 paths are absent from the tree. Native adapters, other C and C++ files and hardware checks remain open.

| Revisions | Rust owner and workload | Remaining boundary |
| --- | --- | --- |
| `1c288223`, `0666e381` | [Startup](../crates/kernel-runtime/src/tests.rs), page layouts and HDMI audio fields | Kernel callbacks, locks and register access |
| `34b513bf`, `8e46d352`, `181c0545` | [Firmware and GPIO](rust-driver-audit.md#board-startup-and-pin-operations) parse board settings and order pin transfers | Private Wi-Fi inputs, live MMIO and interrupts |
| `83634774`, `da5541d7`, `19b4ae67` | [V3D](../crates/graphics-v3d/src/device_test/render.rs) checks layout, transfers, residency and render lists | Mesa packets and hardware readback |
| `ddac0463`, `97cb1a9b`, `fde71bfa` | [Color references](../crates/graphics-compositor/src/color_nir/test_ffi/reference/) and AIR block compression and loop traversal | NIR allocation and serialization |
| `7553c576`, `a6b5d726`, `56068412` | [Open passes](../crates/graphics-compiler/src/pass_ffi/open_passes.rs), [fixed draws and resources](../crates/graphics-metal/src/fixed_test/) | Device locks, inline Mesa writers and IOKit |

At `181c0545` Linux ARM64 built 342 targets each in default, sanitizer and release, 306 with nightly Rust ASan
and 39 freestanding. Both synthetic links selected 453 of 498 shared names. EL1 retained 388 bytes, EL2 used
8,721 bytes and TF-A used 32,874 bytes. Three Stage 1 variants linked with at least 4,876 bytes free.
At `f0c38987` the [AIR lowering](../crates/graphics-air/src/nir/lower_workload.rs) and display workloads
moved to Rust. All eight focused Bazel targets built. See the [interface audit](rust-ffi.md#current-interfaces)
and [graphics link details](rust-native-audit.md#offline-references-and-shared-compiler). No workloads ran.
Final signed images still require `apple/vma2_raw.img` for 26B131. Keep reference board checks deferred.

### Driver transfers and graphics workloads

| Revision | Source move | Remaining native consumer |
| --- | --- | --- |
| `698d70e2` | [Packet fields and compressed textures](../crates/graphics-metal/src/fixed_test/encoders.rs), [unordered comparisons](../crates/graphics-air/src/nir/passes/unordered.rs) | Generated Mesa writers, shared Metal decoders and V3D passes |
| `d1d7cff2` | [GEM descriptors](../crates/driver-ethernet/src/ffi/descriptor.rs) publish DMA words and reclaim packets | Native cache operations, barriers and packet releases |
| `d9e3ec39` | [Tint](../crates/graphics-compositor/src/tint.rs) owns both displays’ wait state and retries | Objective-C draw callback and IOKit transport |
| `36aaa3e2`, `74b0318d` | [AIR modules](../crates/graphics-air/src/nir/module_workload.rs) and [pipeline cases](../crates/graphics-compiler/src/pipeline_test.rs) | LLVM, Mesa and native compiler initialization |
| `542aa2db`, `594a223f` | [Camera modes](../crates/driver-camera/src/sensor.rs), [RAW10 and USB requests](../crates/driver-camera/src/ffi/tests.rs) | CSI mapping and packed USB bridge records |
| `9a339f87` | [Pi scene](../crates/graphics-metal/src/fixed_test/scene.rs) owns the nine pipeline draws and clipped pass | Real mappings and packet writers |
| `b86840be` | [Argument buffers](../crates/graphics-compiler/src/pipeline_test/argument_buffer.rs) and [reflection runner](../crates/graphics-air/src/llvm/ir/workload.rs) | Other native reflection comparison sections |

At `d9e3ec39` all three Linux ARM64 profiles built 344 targets each. Nightly Rust ASan built 308 and
freestanding ARM64 built 39. [Six LLVM scans](rust-ffi.md#current-interfaces) covered 55 packages. At `9a339f87`
eight Darwin driver fixtures and both [synthetic driver configurations](rust-driver-audit.md#ethernet-ownership-and-camera-transfers)
linked. See the [graphics checks](rust-native-audit.md#fixed-scene-and-module-fixtures) for the distinction between
the live IOKit scene and the offline workloads. No executables ran. Pi sign-off and signed images remain open.

### Shared GPIO and compiler workloads

| Revision | Rust implementation | Native interface retained |
| --- | --- | --- |
| `1b6cf4f9` | [NVMe identify and SMART](../crates/driver-nvme/src/ffi/reports.rs) | Admin queue DMA and doorbells |
| `1c62142d` | [Control flow](../crates/graphics-air/src/llvm/ir/workload/flow.rs) and [pointer tracing](../crates/graphics-air/src/llvm/ir/workload/pointer.rs) | LLVM value and block inspection |
| `64784422` | [Clip draws](../crates/graphics-compiler/src/pipeline_test/clip.rs) and [live intervals](../crates/graphics-v3d/src/register_intervals.rs) | Tile packet readers and Mesa's private graph |
| `9ab365ec` | [Specialization](../crates/graphics-air/src/llvm/ir/specialize/workload.rs) and [imageblock stores](../crates/graphics-air/src/nir/reflection/imageblock.rs) | LLVM and Mesa serialization |
| `e1770aaa` | [Packed byte dots](../crates/graphics-v3d/src/byte_dot.rs) | Mesa NIR and QPU unpacking |
| `35977804`, `762afddf` | [Arithmetic](../crates/graphics-air/src/nir/reflection/arithmetic.rs) and [SIMD](../crates/graphics-air/src/nir/reflection/simd.rs) | Mesa definition uses and tile builders |
| `4835dde0` | [Always-on GPIO bank](../crates/platform-bcm2712/src/aon.rs) | One shared XNU lock and barriered register accesses |
| `f399247a` | [Pipeline configuration](../crates/graphics-compiler/src/pipeline_test/config.rs) | Native compiler initialization and fixture records |
| `80058580` | [Prepared shader cache](../crates/graphics-v3d/src/shader/nir/prepared_test.rs) | Mesa builder and shader validation |

At `f399247a` all three ARM64 Linux profiles built 350 targets each. Nightly Rust ASan built 314 and
freestanding ARM64 built 39. Both [synthetic driver configurations](rust-driver-audit.md#shared-bank-and-storage-reports)
and eight ARM64 Darwin driver workloads linked. EL1 has 388 bytes spare, EL2 occupies 8,721 bytes and TF-A
built BL31. The largest synthetic Stage 1 image used 19,700 bytes with 4,876 spare. The
[graphics builds](rust-native-audit.md#compiler-and-preparation-workloads) cover the subsequent comparisons.
No workload ran. Signed images, native Wi-Fi, macOS integration and reference Pi checks remain open.

### Interrupts, scanout and rendering workloads

| Revision | Rust implementation | Native interface retained |
| --- | --- | --- |
| `a53dcd85` | [MSI routing](../crates/platform-rp1/src/msi.rs) | XNU lock, register access and HVC |
| `74bc40ed`, `41ae39be` | [Texture reflection](../crates/graphics-air/src/nir/reflection/texture/reference.rs) | LLVM layout checks and generated Mesa operations |
| `d685d46b` | [Partial compute groups](../crates/graphics-compiler/src/pipeline_test/partial_groups.rs) | Mesa compilation and command inspection |
| `e5c011b2` | [HEVC phase interrupts](../crates/driver-hevc/src/interrupt.rs) | Register reads, locking, timestamps and wakeup |
| `589975d5`, `25ba7658` | [Command lists](../crates/graphics-v3d/src/command_list.rs) and [decoder](../crates/graphics-v3d/src/decoder.rs) | Mesa builders and packet decoding |
| `af085eaa` | [Shader survey](../crates/graphics-air/src/survey.rs) | LLVM passes and NIR serialization |
| `11c64203`, `3a0fe65a` | [Storage](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/crates/driver-display/src/storage.rs) and [console handoff](../crates/driver-display/src/scanout.rs) | IOKit allocation and platform console calls |
| `c908691f` | [Depth and stencil cases](../crates/graphics-compiler/src/pass_ffi/depth_stencil.rs) | Private render pass and texture layouts |
| `4f584496` | [Compositor joins](../crates/graphics-compiler/src/pass_ffi/finish.rs) and [submission](../crates/graphics-compiler/src/pass_ffi/pending.rs) | Native queue records |

At `c908691f` each Linux ARM64 profile built 353 targets. Nightly Rust ASan built 317 and freestanding
ARM64 built 39. Both [synthetic drivers](rust-driver-audit.md#interrupt-routing-and-scanout) and eight ARM64 Darwin
driver workloads linked. All six [LLVM scans](rust-ffi.md#current-interfaces) covered 55 packages. The later
console and [shared job changes](rust-native-audit.md#rendering-workloads-and-shared-jobs) have focused build checks.
No workload ran. The private 26B131 kernelcache, full macOS integration and reference board checks remain open.

### Display updates and shared graphics jobs

| Revision | Rust implementation | Native interface retained |
| --- | --- | --- |
| `2b661174` | [Tint selection and wait](../crates/driver-display/src/scanout.rs) | Lock, sleep, clock and display activity |
| `722308dd`, `e08497f4` | [Texel access](../crates/graphics-compiler/src/sampling_nir/lower/workload/texel.rs) and [sampling](../crates/graphics-compiler/src/sampling_nir/lower/workload/sample.rs) | NIR construction and serialization |
| `1666b124` | [Mip cache](../crates/graphics-compiler/src/pass_ffi/mip_cache.rs) and [queue script](../crates/graphics-v3d/src/iokit/compiler/mip.rs) | Compiler storage views |
| `0016faa2` | [Cursor pixels and color requests](../crates/driver-display/src/scanout_ffi.rs) | IOSurface reads and DMA mappings |
| `73cda322` | [Texture unit operations](../crates/graphics-compiler/src/sampling_nir/lower/workload/tmu.rs) | Mesa's instruction iterator |
| `098e3756` | [Shared jobs](../crates/graphics-compiler/src/pipeline_test/shared.rs), [draws](../crates/graphics-compositor/src/drawing_ffi/shared.rs) and [queue](../crates/graphics-v3d/src/iokit/sys/shared.rs) | Decoder, platform globals and private pass storage |
| `cedec7d2` | [Attribute lowering](../crates/graphics-compiler/src/render_ffi/variants/attribute_test.rs) | Mesa clone and metadata access |
| `bffb5666` | [Display history](../crates/driver-display/src/scanout/stats.rs) | Locked display state |
| `48ec8343` | [Imageblock flush](../crates/graphics-compiler/src/sampling_nir/lower/workload/flush.rs) | Mesa passes and tagged stores |

At `098e3756` Linux ARM64 built 358 targets in each of three profiles, 322 with nightly Rust ASan and 39
freestanding. Both [synthetic driver configurations](rust-driver-audit.md#cursor-tint-and-presentation)
and eight ARM64 Darwin driver fixtures linked. All six [LLVM scans](rust-ffi.md#current-interfaces)
covered 55 packages. Subsequent [graphics ports](rust-native-audit.md#texture-operations-and-the-shared-queue)
and display statistics have focused build checks. No workload ran. Full macOS integration, the private
26B131 kernelcache and reference Pi checks remain open.

### Display notifications and compositor comparisons

| Revision | Rust implementation | Native interface retained |
| --- | --- | --- |
| `678702a4`, `7f3d61e7` | [Shader fixtures](../crates/graphics-compiler/src/sampling_nir/fixture.rs), [texture parity](../crates/graphics-compiler/src/texture/parity.rs) and [workgroup inputs](../crates/graphics-compiler/src/sampling_nir/fixture/workgroup.rs) | Mesa object access |
| `e004004e` | [Frame layout, clipping, packing and boot copies](../crates/driver-display/src/scanout/frame.rs) | 32-bit and 64-bit mapped access |
| `2e0df4d1` | [Split passes](../crates/graphics-compiler/src/pipeline_test/split.rs) and [capture](../crates/graphics-v3d/src/offline_ffi/capture.rs) | Mesa command decoder and CLIF output |
| `0a16c0d1` | [Hoisting](../crates/graphics-compiler/src/sampling_nir/lower/workload/hoist.rs) and [variant cache](../crates/graphics-compiler/src/compiler_ffi/variant_test.rs) | Mesa NIR construction |
| `649fb08d` | [Hot-plug rights and notifications](../crates/driver-display/src/hotplug/notify.rs) | Locked XNU reference creation and Mach rights |
| `0048049e`, `8f443d5a` | [Compositor client](../crates/graphics-compositor/src/drawing_ffi/window.rs), [offline draws](../crates/graphics-compositor/src/drawing_ffi/window/offline.rs) and [scanout](../crates/graphics-compositor/src/drawing_ffi/window/scanout.rs) | [Remaining draw cases](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/graphics/test_mfws.c) |
| `4c522761` | [Process identity and firmware default](../crates/kernel-runtime/src/vmm_identity.rs) | Sysctl entry and three Darwin callbacks |
| `05e619e8`, `b2dfc3e7` | [Shadow parity](../crates/graphics-compiler/src/shadow/parity.rs), [variant reference](../crates/graphics-compiler/src/compiler_ffi/cache/reference.rs) and [divergence](../crates/graphics-compiler/src/coarsen_ffi/reference/flow.rs) | Mesa fields, builders and final coarsening reference |
| `88e96fdf` | [Boot matching](../crates/driver-storage/src/boot.rs) and [firmware ranges](../crates/driver-storage/src/firmware.rs) | IOKit object ownership, uncached reads and barrier |

At `4c522761` Linux ARM64 built all 362 targets in each of the default, sanitizer and release profiles, 326
with nightly Rust ASan and 39 freestanding. Both synthetic drivers, eight ARM64 Darwin driver executables,
EL1, EL2 and TF-A linked. EL1 used 15,616 bytes plus 40 bytes of dispatch and retained 388 bytes. EL2 used
8,721 bytes. Plain, static and dynamic synthetic Stage 1 images used 18,476, 19,492 and 19,700 bytes.
The largest left 4,876 bytes. The protected 26B131 kernelcache remains a prerequisite for complete images.

The [interface audit](rust-ffi.md#current-interfaces) covers the same snapshot. Later comparison ports have
focused build checks. At `844f3439` all six Cargo checks of V3D and compositor libraries and test targets
were warning-free. The dedicated Bazel compositor workload retains its drawing and geometry helpers.
No workloads or hardware checks ran.

### Storage, GPU and graphics comparisons

The following changes through `9d15ab38` move existing workloads, including their failure cases.

| Removed or reduced code | Rust owner | Preserved behavior |
| --- | --- | --- |
| `sdhci_host_test.cpp` | [Bus cases](../crates/driver-sdhci/src/bus/tests.rs) | 256 masks, CMD6 current limits, CMD19 words, clocks, tuning, timeouts and voltage transitions |
| `nvme_host_test.cpp` and SMART wrapper | [Request decoder](../crates/driver-nvme/src/ffi/smart.rs) and [queue cases](../crates/driver-nvme/src/tests.rs) | Packed inputs, all seven writes, both wrapped depths, zero budgets and completion failures |
| GPU write callback, `display_mapping.hpp` and `address_index.hpp` | [Page table](../crates/driver-gpu/src/memory.rs), [mapping](../crates/driver-gpu/src/submission.rs) and [publication](../crates/driver-gpu/src/recovery.rs) | Split writes, rollback, 24,000 reservation operations, flag exchange and retry |
| `dispatch/` and `pass/` under `tests/graphics/` | [Compute](../crates/graphics-compiler/src/compiler/parity.rs) and [render passes](../crates/graphics-compiler/src/pass/parity.rs) | 6,336 plans, 284 scheduler runs, attachment geometry, parameters, retirement and errors |
| `test_coarsen_nir.c` and both references | [Graph transform](../crates/graphics-compiler/src/coarsen_ffi/reference/transform.rs) | Independent split, barrier, phi, slot, rejection and cleanup logic on Mesa graphs |
| `tests/graphics/render/` | [Render cases](../crates/graphics-compiler/src/render/parity.rs) | 22 top-level checks, including shader inputs, draw encoding and blend cases |
| Portions of `test_mfcs.c` | [Compiler workload](../crates/graphics-compiler/src/mfcs_test.rs) | Jump flood, depth bounds, 126 fill ranges, 206 copies, linked functions, quad maps and 2D and 3D mipmaps |
| Portions of `test_mfws.c` | [Window workload](../crates/graphics-compositor/src/drawing_ffi/window.rs) and [pixel reference](../crates/graphics-compositor/src/drawing_ffi/window/reference.rs) | Short draws, rotating uploads, cropped blur, coverage, HDR, tints, sampling, mask and blend operations |

At `d8825ee2` Linux ARM64 Bazel built 360 targets each in default, sanitizer and release modes, 324 with
nightly Rust AddressSanitizer and 39 freestanding. Both synthetic driver configurations linked, as did seven
ARM64 Darwin driver fixtures. EL1 retained 388 bytes of headroom. EL2 used 8,721 bytes and TF-A linked.
Synthetic Stage 1 images used 18,476, 19,492 and 19,700 bytes in plain, static and dynamic configurations.
Complete images still require the private 26B131 kernelcache at `apple/vma2_raw.img`.

Later focused builds covered the compiler and mipmap workloads in all three profiles. Both Darwin architectures
retained the 4,192-byte and 4,336-byte mip inputs at four-byte alignment. Driver builds preserved the atomic
exchange and store barrier. See the [interface scan](rust-ffi.md#current-interfaces) for its scope.

At `ddd41393` the [GPU workload](../crates/tools-gpu-test/src/ffi/device.rs) began validating jobs directly.
The compiler [tile](../crates/graphics-compiler/src/mfcs_test/tile.rs) and
[threadgroup](../crates/graphics-compiler/src/mfcs_test/threadgroup.rs) cases retained 13 captures and four
boundary dispatches. The [window frame](../crates/graphics-compositor/src/drawing_ffi/window/frame.rs)
retained the four-position probe, seven draws, clipped pixels and full-frame dump. It linked in all three Linux
profiles and on both Darwin architectures. At `9d15ab38` Rust took over recovery readiness and tile retirement,
removing `drivers/gpu/recovery.hpp`. No workloads or hardware checks ran in this batch.

### Driver interfaces and graphics workloads

The following map covers changes through `10c7539f`. See the [driver review](rust-driver-audit.md#registration-and-device-access)
and [graphics review](rust-native-audit.md#window-compiler-and-decoder-workloads) for the retained interfaces.

| Removed or reduced code | Rust owner | Preserved behavior |
| --- | --- | --- |
| `kernel/runtime/iokit.cpp` | [Registration](../crates/kernel-iokit/src/registration.rs) | XNU lock order, failure cleanup, post result and Darwin variadic stack |
| `platform/bcm2712/dma.hpp` and NVMe host memory callbacks | [IOKit DMA](../crates/kernel-iokit/src/storage_ffi.rs) and [host memory](../crates/driver-nvme/src/ffi/host_memory.rs) | Zeroing, cache maintenance, barrier order, retry and list release |
| `drivers/storage/request.hpp` and `request_host_test.cpp` | [Segment dispatch](../crates/kernel-iokit/src/segment.rs) and [fixture](../crates/kernel-iokit/src/segment/tests.rs) | Whole, split, nested and clipped ranges through each descriptor's virtual method |
| `hevc_bus.cpp` and header, USB cache walk and fan register helpers | [HEVC](../crates/driver-hevc/src/bus.rs), [USB](../crates/driver-usb/src/dma.rs) and [fan](../crates/driver-sensors/src/fan/rp1.rs) | Page boundaries, transfer direction, register ordering, PWM and tachometer timing |
| GPU conversion and submission headers, `gpu_host_test.cpp` | [Jobs](../crates/driver-gpu/src/tests/jobs.rs) | Slot identity, unaligned inputs, engine calls, queue failures and release |
| `command_decoder.c` and `device_mesa.c` | [Decoder](../crates/graphics-v3d/src/decoder.rs), [QPU](../crates/graphics-v3d/src/qpu.rs) and [NIR builder](../crates/graphics-v3d/src/nir_builder.rs) | Validation errors, counters, shader reporting and five fixture modes |
| `test_mfws.c` | [Window cases](../crates/graphics-compositor/src/drawing_ffi/window.rs) | All ten vector tables, layer comparisons, masks, video and error paths |
| `test_mfcs.c`, pipeline and clip adapters | [Compiler captures](../crates/graphics-compiler/src/mfcs_test.rs) and [clip](../crates/graphics-compiler/src/pipeline_test/clip.rs) | Kernel, Core Image, linked render, MSAA, texture type, swizzle and shadow cases |

At `30146a4f` the default, sanitizer and release Bazel builds each completed 358 targets on Linux ARM64.
Nightly Rust AddressSanitizer built 323 and the freestanding build completed 39. The
[LLVM review](rust-ffi.md#current-interfaces) covers all 55 packages. At `10c7539f` 20 affected hosted
targets built in all three profiles, both synthetic driver configurations linked and the descriptor calls
loaded the 26B131 slot in both drivers. At `96b915a6` EL1 still had 388 bytes free, EL2 used 8,721 bytes,
TF-A linked and the three synthetic Stage 1 images used 18,476, 19,492 and 19,700 bytes.
No tests ran. Complete signed images require `apple/vma2_raw.img` for 26B131. macOS integration and
hardware checks remain open.

### Block services and compiler captures

| Native source or interface | Rust owner | Preserved checks |
| --- | --- | --- |
| `test_mfcs.c` and unused comparison archive | [Compiler client](../crates/graphics-compiler/src/mfcs_test.rs) and [QuartzCore](../crates/graphics-compiler/src/mfcs_test/quartz.rs) | Command order, capture data, frame comparisons, refusals, timing counters and Darwin-specific arithmetic |
| `drivers/storage/media.hpp` and `media_host_test.cpp` | [NVMe methods](../crates/driver-nvme/src/ffi/media.rs) and [fixture](../crates/driver-nvme/src/ffi/media/tests.rs) | 20 installed slots, 16 media combinations, sentinel outputs, capacity above 32 bits and flush results |
| `sdhci_bcm2712.cpp` block reports | [SD methods](../crates/driver-sdhci/src/ffi/media.rs) | Terminated card identities, generation checks, lock ordering, power off and hot removal |
| `generation_sample.hpp` and `stream_transaction.hpp` | [Link](../crates/driver-audio/src/link.rs), [DMA](../crates/driver-audio/src/link/dma.rs) and [session](../crates/driver-audio/src/link/session.rs) | Bounded polling, store confirmation, descriptor ownership, startup, teardown and retry |
| Mesa and compositor callbacks | [Layer geometry](../crates/graphics-v3d/src/shader/nir/geometry.rs), [half precision](../crates/graphics-v3d/src/shader/nir/half.rs) and [flight](../crates/graphics-compositor/src/flight_ffi.rs) | Instruction order, shader widths, job waits, status and diagnostics |

At `843bd325` all three hosted profiles built 356 Linux ARM64 targets, nightly AddressSanitizer built 321
and the freestanding profile built 39. At `62521ff7` the six remaining ARM64 Darwin driver links had no
undefined symbols. The compiler client linked on both Darwin architectures with diagnostics on and off,
using dynamic lookup for external symbols. At `b785e3d1` both synthetic driver links passed, including
the SD controller changes. See the [callback review](rust-ffi.md#current-interfaces) and
[driver evidence](rust-driver-audit.md#block-services-and-audio).

At `2dd95007` EL1 used 15,616 body bytes and 40 dispatch bytes, with 388 bytes left in its reservation.
EL2 used 8,721 resident bytes and TF-A linked. Plain, static and dynamic synthetic Stage 1 images used
18,476, 19,492 and 19,700 bytes. Subsequent graphics changes have focused build checks.
No workloads ran. The private 26B131 kernelcache, macOS integration and final Pi checks are still pending.

### GPU services and compiler ownership

| Last native path or operation | Integrated Rust and removal |
| --- | --- |
| `kernel/runtime/vma2_kpi.hpp` and `tests/drivers/kpi.cpp` at `10f145cd` | [Metaclass construction](../crates/kernel-iokit/src/class.rs) and [MMIO](../crates/kernel-iokit/src/mmio.rs) cover the former fixture. SDHCI now reads and writes the mapping directly. The fixture left at `e0a9a99f`. |
| `drivers/gpu/service_class.hpp` and `tests/drivers/gpu_service_test.cpp` at `25bb6a18` | [Service lifecycle](../crates/driver-gpu/src/service.rs), [construction](../crates/driver-gpu/src/ffi/service.rs) and [failure cases](../crates/driver-gpu/src/ffi/service/tests.rs) replaced both at `b844ee0a`. The [linker check](../kernel/interfaces/build.py) verifies the nine transferred imports at `f23cd53f`. |
| `drivers/audio/hdmi_audio_bcm2712.cpp` and `tests/drivers/hdmi_audio_slot_test.cpp` | [Shared startup](../crates/driver-audio/src/link/session.rs), [events](../crates/driver-audio/src/link/tests/events.rs), [DMA](../crates/driver-audio/src/link/dma.rs) and [rings](../crates/driver-audio/src/link/tests/ring.rs) through `b836665d`. The lock and hardware callbacks still have native callers. |
| `crates/graphics-metal/native/nir.c` and `crates/graphics-air/native/air_nir_abi.c` | [Fixed programs](../crates/graphics-metal/src/nir.rs) at `f91ef24f` and [primitives](../crates/graphics-air/src/nir/primitives.rs) at `47f6b16a` replaced both translation units. [Graph storage](../crates/graphics-air/src/llvm/graph.rs) followed at `9b3f20af`. |
| `crates/graphics-v3d/native/mfv3d_job_abi.c` | [RGB9E5 packing](../crates/graphics-v3d/src/job/rgb9e5.rs) removed the last job wrapper at `25bb6a18`. [Packet checks](../tests/graphics/job_packets.h) independently use Mesa. |
| `graphics/compiler/mfcs_dispatch.h` and `crates/graphics-compiler/native/compiler_abi.c` | [Startup and cache placement](../crates/graphics-compiler/src/compiler_ffi/startup.rs) at `cc4a1e04` and [variant lifetime](../crates/graphics-compiler/src/compiler_ffi/cache.rs) at `be58736a`. |

Linux ARM64 built all 354 targets in each of default, sanitizer and release, 319 with nightly Rust
AddressSanitizer and 39 freestanding at `be58736a`. Both synthetic drivers linked at `f23cd53f`.
The seven remaining ARM64 Darwin driver fixtures linked without undefined symbols at `b844ee0a`.
Compiler and Mesa checks used dynamic lookup for external dependencies on both Darwin architectures.
The [interface review](rust-ffi.md#current-interfaces) distinguishes native calls and callbacks.
These are local build and static checks. Runtime comparisons, signed images, macOS integration and
the final Pi checks remain open. The complete image still needs the private 26B131 kernelcache.

### Activity LED, Ethernet and SDK checks

| Native source or operation | Rust replacement and retained checks |
| --- | --- |
| `drivers/ethernet/interface.hpp` and `tests/drivers/ethernet_interface_test.cpp` at `18b1e532` | [Packed requests](../crates/driver-ethernet/src/ffi/ioctl.rs) and [existing cases](../crates/driver-ethernet/src/ffi/ioctl/tests.rs) replaced both at `b28ba54c`. The [SDK build](../crates/driver-ethernet/src/ffi/ioctl/sdk.rs) verifies the independent values. |
| `tests/hevc/{kern,software}_layout.c` at `b28ba54c` | [Build checks](../crates/hevc-videotoolbox/test_support/layout.rs) derive the wire and timing expectations from [kernel records](../crates/hevc-videotoolbox/src/kern_ffi/records.rs) and [software timing](../crates/hevc-videotoolbox/src/software.rs). Both C fixtures left at `06b1c7f3`. |
| `tests/graphics/job_packets.c` at `1eafeb7a` | [Packet cases](../crates/graphics-v3d/src/device_test/packets.rs) and [Mesa assertions and addresses](../tests/graphics/job_packets.h) removed the last C fixture at `a7a38fee`. Original Mesa packers supply the comparison. |
| `crates/graphics-air/native/air_entry_abi.c` | [Block maps](../crates/graphics-air/src/llvm/graph.rs), [builder controls](../crates/graphics-air/src/nir/builder.rs) and [interface lowering](../crates/graphics-air/src/nir/interface.rs) replaced the entry adapter at `244e5981`. |
| `graphics/compiler/mfcs_dispatch.h` | [Creation](../crates/graphics-compiler/src/compiler_ffi/creation.rs) at `1aef7cd6` and [dispatch](../crates/graphics-compiler/src/compiler_ffi/submission.rs) at `efb5b28f` use AIR and V3D directly. |
| `drivers/audio/hdmi_audio_iokit.cpp` and `tests/drivers/hdmi_audio_slot_test.cpp` | [Clip and erase](../crates/driver-audio/src/ffi.rs), [mapped samples](../crates/driver-audio/src/ffi/mapped.rs) and [generation checks](../crates/driver-audio/src/ffi/link.rs) through `e2cc3ae1`. |
| `drivers/power/act_led.{cpp,hpp}` at `efb5b28f` | [ACT startup and worker](../crates/driver-power/src/led_ffi.rs) and the [shared activity record](../crates/platform-bcm2712/src/aon.rs) removed both at `b9aeb5d9`. The SD adapter retains the board mappings and shared lock slot. |

Linux ARM64 built 359 targets per profile, 324 under nightly Rust AddressSanitizer and 39 freestanding
at `1eafeb7a`. The [six LLVM scans](rust-ffi.md#current-interfaces) covered all 55 packages. At `b9aeb5d9`
both synthetic driver modes and six ARM64 Darwin driver fixtures linked. EL1 retained 388 bytes of headroom.
EL2 occupied 8,721 bytes. TF-A built and the three synthetic Stage 1 links occupied 18,476, 19,492 and
19,700 bytes. Local builds did not execute workloads. The full Apple SDK, private 26B131 kernelcache,
signed bundles, callback execution and final board verification remain open.

### Fan worker, HDMI and render completion

| Original path at `52d928b2` | Rust owner and integration | Remaining boundary |
| --- | --- | --- |
| `drivers/sensors/fan_rp1.cpp` and fan policy headers | [RP1 worker](../crates/driver-sensors/src/fan_driver.rs) and [SMC](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/crates/driver-sensors/src/smc_ffi.rs) at `909584ad` and `a6150c7b` | Native AppleSMC user clients, GPU statistics and board setup |
| `tests/drivers/platform_host_test.cpp` | [Pin revision](../crates/platform-bcm2712/src/identity/tests.rs) and [deadline checks](../crates/kernel-iokit/src/mmio/tests.rs) at `44da3cb0` | The [lock](../crates/kernel-keystore/src/nvstore_host/locks.rs) and [DMA layout](../crates/kernel-iokit/native/dma.hpp) checks still compile against the native types |
| HDMI session, sink and format headers | [Diagnostics](../crates/driver-audio/src/link/diagnostics.rs), [notifications](../crates/driver-audio/src/link/notifications.rs) and [slot checks](../crates/driver-audio/src/link/tests/packet.rs) through `ebfacc23` | Native pinning, delivery, logging and storage |
| `graphics/compositor/color_nir.h` and AIR arithmetic | [Color construction](../crates/graphics-compositor/src/color_nir.rs) and [AIR primitives](../crates/graphics-air/src/nir/primitives.rs) at `6f4d644b` and `c2840917` | Mesa inlines, packed fields and independent comparisons |
| `graphics/compiler/air_imageblock.h` and render callbacks | [Image formats](../crates/graphics-air/src/nir/imageblock.rs) and [render completion](../crates/graphics-compiler/src/pass_ffi/finish.rs) at `f7c43834` and `88fbcc93` | Native pass fields and asynchronous command retention |

The [DMA window](../crates/driver-audio/src/link/dma.rs) at `5e5ade2b` returns channel 10 for the firmware
mask and the 256-byte window at `0x1000010a00`. At `40c47d14` the compiler removed `mfcs_imageblock.h`.
[Pass creation](../crates/graphics-compiler/src/pass_ffi/record.rs) at `71fa671e` checks the 33,360-byte
record and 47 field offsets on both Darwin architectures. The [boot device fixture](../tests/drivers/BUILD.bazel)
and [local launcher](../tests/drivers/run_bootdev_tests.sh) now strip unreferenced kernel workers. Without
dead stripping the release archive brought in eight unresolved XNU imports. The ARM64 Darwin link at
`f6a49c39` has no unresolved symbols. Both synthetic drivers linked there as well.

At `a1c1ed4c` all 357 targets built per default, sanitizer and release profile, 323 under nightly Rust ASan
and 39 freestanding. Five ARM64 Darwin driver executables linked with no undefined symbols. EL1 used
15,616 body bytes and 40 dispatch bytes, leaving 388 bytes in the reserved layout. EL2 used 8,721 bytes.
TF-A built. The three synthetic Stage 1 links used 18,476, 19,492 and 19,700 bytes. At `ebfacc23` both
synthetic driver configurations linked. The [interface review](rust-ffi.md#current-interfaces) found a
periodic GPU callback to port. No workloads ran. Signed images, full SDK integration and Pi checks remain open.

### GPU and CPU reporting, storage and render tickets

At `df5a033a` the [cooling worker](../crates/driver-sensors/src/fan_driver.rs) took ownership of the
[GPU reporter](../crates/driver-gpu/src/report.rs). The [CPU provider](../crates/driver-power/src/cpu_report.rs)
at `685a80a8` replaces `drivers/power/cpu_report.cpp`. The [Apple block adapter](../crates/driver-storage/src/apple_block.rs)
at `f1030e27` replaces `drivers/storage/apple_block_raw.{cpp,hpp}`. For both deletions the last published
baseline is `f4c21022`. See the [driver audit](rust-driver-audit.md#reporters-block-io-and-hdmi-dma) for
ownership and release-specific inputs.

From `789c6344` through `e6bd98c5` HDMI polling, format publication, gain, descriptor setup and DMA pinning
moved into Rust. At `9c054338` and `3d5dd8f7` the compiler dropped `mfcs_sample.h` and `mfcs_tmu.h`.
The [graphics audit](rust-native-audit.md#texture-instructions-and-render-tickets) tracks the replacement
interfaces and the direct queue calls at `ce115019`.

At `3d5dd8f7` all 359 targets built in each of the default, sanitizer and release profiles, 325 under
nightly Rust ASan and 39 freestanding. At `e6bd98c5` both synthetic links passed, as did EL1 (15,616 bytes
plus 40 dispatch bytes, 388 spare), EL2 (8,721 resident), TF-A and three synthetic Stage 1 links (18,476,
19,492 and 19,700 bytes). Five ARM64 Darwin boot-device, startup and storage fixture links resolved all
symbols. See the [six LLVM scans and callback review](rust-ffi.md#current-interfaces). No tests or hardware
ran. The private 26B131 kernelcache, full macOS integration and signature checks remain open.

### RTC, NVRAM, HDMI and graphics storage

The [NVRAM](../crates/driver-nvram/README.md) and [RTC](../crates/driver-rtc/README.md) controllers at
`72cc51c0` and `2012a447` replace `drivers/nvram/nvram_controller.{cpp,hpp}` and `drivers/rtc/rtc_bcm2712.cpp`.
The two private bank and clock adapter headers also left the tree. The [driver record](rust-driver-audit.md#xnu-controller-registration-and-hdmi-callbacks)
covers generated method slots, field layouts and the retained sync behavior. HDMI changes through `99165f7d`
replace `platform/bcm2712/lifetime_mutex.hpp`, move the start request and register windows into Rust and
preserve the activation and reconnect checks. A nine-byte rate copy can still span a generation change.

At `9184d3b7`, `477a7761` and `3877f66b`, queue storage, release and shadow ownership moved under the
compiler lock. At `68d0c0e2`, `2c1b2a02`, `e2c69311` and `85c2e830`, [graphics fixtures and resource scans](rust-native-audit.md#mesa-fixtures-and-shadow-storage)
moved to Rust. This removes `crates/graphics-compiler/native/resource_pass.h` and `graphics/compiler/mfcs_shadow.h`.
The last shared published baseline before these removals is `d222ae28`.

At `85c2e830` all 360 targets built in each host profile, 326 under nightly Rust ASan and 39 freestanding.
The optimized build still emitted GCC warnings in legacy Wi-Fi sources. Both synthetic driver modes and
all five Darwin startup and storage fixture links passed at `3877f66b`. EL1 retained 388 bytes, EL2 used
8,721 bytes, TF-A built and the synthetic Stage 1 sizes were 18,476, 19,492 and 19,700 bytes. The
[LLVM and driver audits](rust-ffi.md#current-interfaces) are static evidence. No tests ran. The private
kernelcache, macOS checks, signature verification and reference Pi remain outstanding.

### UART, HDMI and Mesa passes

At `fc0a0f46` and `2a103aa8` Rust took over the UARTA worker, IOSerialFamily methods, HCD mapping,
pin control, power sequencing and boot transport. The [driver audit](rust-driver-audit.md#uart-and-hdmi)
records the service layout, test migration and remaining native owners. The HDMI slot fixture moved at
`852edf0a`. Through `7b7c7614` the display driver gained PHY and timing programming, ordered completion,
shutdown and HVS plane publication. [Mesa storage and passes](rust-native-audit.md#render-templates-and-compute-passes)
now share the V3D serializer and NIR builders.

At `6f63e730` all 356 targets built in default, sanitizer and release profiles. Nightly Rust ASan built
324 and freestanding ARM64 built 39. The five Darwin startup and storage workloads linked. The Bluetooth,
Wi-Fi, timer and fan targets rebuilt after the firmware move. At `7b7c7614` both synthetic driver links
passed the [static interface audit](rust-ffi.md#current-interfaces). No workloads ran. The kernelcache,
macOS integration, signature checks and reference Pi remain open.

### Bluetooth registration, Skywalk and compiler ownership

At `e10fc28b` the [Bluetooth service](../crates/driver-bluetooth/src/ffi/register.rs) replaced its last
native driver. At `559993aa` the [sysctl entry](../crates/kernel-runtime/src/ffi.rs) moved to Rust.
The [driver audit](rust-driver-audit.md#bluetooth-registration-and-network-queues) records the remaining
platform boundaries and the HDMI drive, clock, SCDC and register window changes through `521ceb41`.
At `f44f76ea` Rust replaced the Skywalk RX and TX implementations and their fixture. The
[compiler audit](rust-native-audit.md#pipeline-storage-and-air-stage-inputs) covers the platform-specific
pthread layouts, AIR handoff, image hoisting and the removal of two more native headers.

At `f44f76ea` the default, sanitizer and release builds each compiled 354 targets. Nightly Rust ASan
built 322 and freestanding ARM64 built 39. Five Darwin startup and storage harnesses linked. Both
synthetic driver configurations passed the [archive checks](rust-ffi.md#current-interfaces). EL1 retained
388 bytes and EL2 used 8,721 bytes. TF-A and the three synthetic Stage 1 layouts built. Stage 1 used
18,476, 19,492 and 19,700 bytes.
The private 26B131 kernelcache remains necessary for the native Wi-Fi registry and complete signed
images. macOS integration, signature verification, workload execution and Pi checks remain open.

### Radio handoff, HDMI modes and render jobs

The [driver audit](rust-driver-audit.md#radio-handoff-and-hdmi-modes) records the boot mappings, SDIO
workload and display paths. The [native audit](rust-native-audit.md#workgroup-traversal-and-render-jobs)
covers workgroup traversal, render queues, variant storage and readiness. The
[retirement checklist](rust-retirement.md#dependency-changes) separates deleted files from hardware sign-off.

At `51663b3b` both synthetic drivers linked and passed the [archive checks](rust-ffi.md#current-interfaces).
The complete Rust Wi-Fi object requires ten boot imports and fifteen Skywalk methods. Five ARM64 Darwin
startup and storage harnesses linked. EL1 retained 388 bytes. EL2 used 8,721 bytes. TF-A built and
the three synthetic Stage 1 layouts used 18,476, 19,492 and 19,700 bytes.

The Linux configuration build exposed a Darwin-only pointer declaration of `pthread_self` in the
priority workload. At `1f10978b` the fixture uses the renderer's platform type. The default, sanitizer
and release builds each compiled 351 targets. Nightly Rust ASan built 321 and freestanding ARM64 built 39.
The reduced counts reflect removal of separate comparison targets. All results here are build, link or
static checks. The private 26B131 kernelcache is still required for the full Wi-Fi registry and signed
images. macOS integration, signature verification, workload execution and Pi checks remain open.

### WCL, modeset admission and Mesa source order

The [display lock and WCL ports](rust-driver-audit.md#wcl-and-hdmi-admission) removed both C++ comparison
targets and their mock headers. At `84cc68d8` the default, sanitizer and release profiles each built
347 targets. Nightly Rust ASan built 318 and freestanding ARM64 built 39. All five ARM64 Darwin boot
and storage workloads linked. Both [synthetic driver modes](rust-ffi.md#current-interfaces) linked.
The native Wi-Fi object builds separately. Registration still needs the private 26B131 kernelcache.

At `1f10978b` both LLVM configurations covered 177 Linux ARM64, 177 Intel Darwin and 178 ARM64 Darwin
units across 55 packages. Each Darwin configuration linked 74 executables without undefined symbols.
No direct Rust calls through C exports surfaced. Fourteen indirect candidates involved Mesa operand
collection. One matched the four-byte `mock::YES` value. [Direct source enumeration and render jobs](rust-native-audit.md#nir-operands-and-render-workers)
followed the snapshot in `9cf326c0` and `efbc9121`. Repeat the scan after instruction traversal moves.
Builds and static inspection leave workload execution, signatures and Pi verification open.

The subsequent [HDMI register port](rust-driver-audit.md#hdmi-registers) at `89c628d3`
removed the native KMS implementation. The [instruction traversal and worker launch](rust-native-audit.md#nir-operands-and-render-workers)
at `3d660477` retired two more entry points.

### SDIO2, display and shader operations

At `3d660477` both LLVM configurations covered all 55 packages, with 177 Linux ARM64, 177 Intel Darwin
and 178 ARM64 Darwin units each. The 14 Mesa operand callback candidates disappeared. Both scans found
zero direct Rust calls through C exports. The sole indirect match was the four-byte `mock::YES` value.
All 74 Darwin executables linked without undefined symbols per architecture and feature configuration.

At `db5d1616` the default, sanitizer and release profiles each built 346 targets. Nightly Rust ASan
built 317, freestanding ARM64 built 39, and all five ARM64 Darwin startup and storage programs linked.
The [controller, DAT1 and display changes](rust-driver-audit.md#sdio2-dat1-and-monitor-access) linked
in both [driver configurations](rust-ffi.md#current-interfaces) through `23577acf`. The
[compiler changes](rust-native-audit.md#nir-operations-and-variables) through `6e7a21cc` removed
two pass headers. The checks cover compilation, linkage and static inspection. Runtime workloads,
the private kernelcache, signing and reference Pi checks remain open.

### Firmware joins and display publication

At `c348f3db` and `79e240bf` the default, sanitizer and release builds each compiled 346 targets, nightly Rust ASan
compiled 317 and freestanding ARM64 compiled 39. Both [synthetic driver images](rust-ffi.md#current-interfaces)
linked at each revision. Five ARM64 Darwin startup and storage executables linked at `c348f3db`. EL1 still uses 15,616 bytes for the body
and 40 for dispatch with 388 bytes free. EL2 used 8,721 resident bytes. TF-A and all three Stage 1
layouts linked at 18,476, 19,492 and 19,700 bytes for the plain, static and dynamic Stage 1 images.
The freestanding build still checks reserved x18 after compilation.

[Driver changes](rust-driver-audit.md#radio-image-and-hvs-publication) include matched beacon capture,
HVS list publication and boot selection. [Graphics changes](rust-native-audit.md#shader-traversal-and-output-damage)
include workgroup probes, AIR, color instructions and the shared Metal damage table. Build and link checks leave actual
WCL registration, authenticated kernel images, desktop hot-plug, graphics output and Pi boot pending.
No workloads ran for this group.

### Board identity, networking and compositor storage

After the two WPA2 comparison binaries left, `f64185cc` built 344 targets per default, sanitizer
and release profile, 315 with nightly Rust ASan and 39 freestanding. At `33de758c` and `7d20ba5a`
those counts were 340, 312 and 39. These builds include the migrated identity and association
cases. Both [synthetic driver links](rust-ffi.md#current-interfaces) passed. Four ARM64 Darwin
executables linked at `7d20ba5a` and `90a38f77` for boot media, both add-on slot layouts and the EAN
disk fixture. Retiring the Linux stream emulation target brought the counts at `90a38f77` to 339,
312 and 39. Both driver configurations linked again after the RP1 move.

At `f3b5c03d` the [half-precision pass](../crates/graphics-v3d/src/shader/nir/half.rs) walks uses
and [builds stores](../crates/graphics-v3d/src/shader/nir/intrinsics.rs) in Rust. The ARM64 Linux
Mesa comparison and texture executables linked, and Darwin Clippy covered production and both fixtures.
At `e719208e` the [V3D shader prefix](../crates/graphics-v3d/src/shader/nir.rs) also serves the compiler.
Comparison, attribute and variant executables linked on ARM64 Linux and both Darwin architectures.

[Driver changes](rust-driver-audit.md#board-identity-and-network-registration) include monitor
discovery, board requests, Ethernet classes and the radio supplicant. [Graphics changes](rust-native-audit.md#compositor-state-and-air-instructions)
cover fixture ownership, shader operations and stationary compositor storage. The installer still
excludes [all test-only sources](rust-host-tools.md#runtime-source-key). No workloads or hardware
checks ran. The private 26B131 kernelcache, full macOS integration and signature checks remain open.

### Darwin storage, startup and radio fixtures

| Source at `51025ba4` | Current owner | Interface still exercised |
| --- | --- | --- |
| `bootdev_host_test.cpp` and `sdhci_fixture.hpp` | [Boot media](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/crates/driver-sdhci/src/bootdev_host.rs) and [PIO card](../crates/driver-sdhci/src/pio_fixture.rs) | Real boot-device discovery and the same Rust GPT inspector as the controller |
| `startup_host_test.cpp` | [Startup workload](../crates/kernel-runtime/src/startup_host.rs) and [slot](../crates/kernel-runtime/src/startup_host/addon.rs) | Five scenarios, four searches apiece, empty and populated add-on slots |
| `nvstore_host_test.cpp` | [Disk](../crates/kernel-keystore/src/nvstore_host/disk.rs), [registry](../crates/kernel-keystore/src/nvstore_host/registry.rs) and [firmware](../crates/kernel-keystore/src/nvstore_host/firmware.rs) | EAN entry points, actual optional lock guard, incomplete writes, injected errors and provider selection |
| `test_wifi_link.cpp` | [Radio](../crates/driver-wifi/src/link_host/radio.rs) and [firmware](../crates/driver-wifi/src/link_host/firmware.rs) | Both controller profiles, native object construction, inline methods and layout checks |

At `764e1c99` the default, sanitizer and release profiles each built 346 targets, nightly Rust ASan
built 320 and the freestanding configuration built 39. Both synthetic driver configurations linked.
EL1 retained 388 bytes and EL2 used 8,721 resident bytes. TF-A linked. Stage 1 used 18,476, 19,492
and 19,700 bytes in the plain, static and dynamic layouts. All four ARM64 Darwin executables linked
with synthetic KPI slots. The startup comparison
matched 52 externally visible function signatures and the disk fixture kept 60. Static inspection found
the correct add-on branch and slot offsets. The [driver audit](rust-driver-audit.md#hosted-driver-workloads)
records the reserved-register correction. The [graphics audit](rust-native-audit.md#v3d-lowering-and-decoding)
covers the new shader and instruction paths. No executable or hardware workload ran.

### Shared startup and storage

| Previous owner | Current Rust owner | Integration and remaining callers |
| --- | --- | --- |
| `kernel/runtime/root_search.cpp`, `startup_policy.hpp` and `kept_sites.h` | [Root discovery](../crates/kernel-runtime/src/discovery.rs), [add-on slots](../crates/kernel-runtime/src/addon.rs) and [services](../crates/kernel-runtime/src/services.rs) | `ee8f3c23` shares eight Rust owners in one archive. Both startup fixtures link directly. |
| `platform/bcm2712/sysinfo_pi5.cpp` and `board_identity.hpp` | [Board publication](../crates/platform-bcm2712/src/sysinfo.rs) | `5b8e1906` adds the ninth owner and removes six exports. The power and Wi-Fi drivers still query D0. |
| `kernel/runtime/freeze_probe.cpp` and header | [Heartbeat](../crates/kernel-runtime/src/freeze_probe.rs) | `8711d147` preserves the opt-in diagnostic as a separate freestanding target with no production caller. |
| `kernel/runtime/nvstore_ean.cpp` | [Recovery and locked transactions](../crates/kernel-keystore/src/ffi/store.rs) | `3b971244` keeps service registration and device selection in C++. Journal state, image validation, write ordering and failure handling run in Rust. |
| `drivers/wifi/cyw43455_link.cpp` and control header | [Transport](../crates/driver-wifi/src/link_ffi.rs), [commands](../crates/driver-wifi/src/link_ffi/command.rs) and [station](../crates/driver-wifi/src/link_ffi/station.rs) | `2f62bdd9` through `3c52bbdb` cover mailbox and credit polling, FIFO framing, aggregates, setup and data delivery. The class still owns scan and interrupt handling. |
| `mfv3d_iokit_abi.c`, `mfv3d_device_abi.c` and `stream_abi.c` | [V3D](../crates/graphics-v3d/src/device_ffi.rs), [shader cache](../crates/graphics-v3d/src/shader/sys.rs) and [compositor](../crates/graphics-compositor/src/locks.rs) | Rust owns lock storage and typed trace formatting. SDK layout checks remain in the shader and compositor adapters. |

At `7e46ede7` the default, sanitizer and release builds each compiled 350 targets, nightly Rust ASan compiled
327 and freestanding ARM64 compiled 39. The [interface audit](rust-ffi.md#current-interfaces) covers all
55 packages. At `5b434c1a` both synthetic drivers and four ARM64 Darwin fixtures linked. EL1 used 15,616
body bytes and 40 dispatch bytes, leaving 388 bytes after the other reserved content. EL2 used 8,721 bytes.
TF-A and the plain, static and dynamic Stage 1 links succeeded at 18,476, 19,492 and 19,700 bytes for Stage 1.

The station change linked both Wi-Fi profiles with Linux sanitizer coverage. Shader synchronization linked
on Linux ARM64 and both Darwin architectures. These checks cover builds and static inspection only. The private
26B131 kernelcache, complete macOS integration, signatures and reference-board workloads remain open.

### Storage providers and serial publication

| Previous owner | Current Rust owner | Scope |
| --- | --- | --- |
| `drivers/gpio/header.cpp` bus helpers and `transaction.hpp` and `ssi.hpp` | [GPIO buses](../crates/driver-gpio/src/bus.rs) | `29bbbd5f` removes the separate I²C and SPI archives. Both synthetic links and 29 hosted and eight freestanding targets built. |
| `nvstore_ean.cpp` startup provider and GPT reads | [Selection and transfer](../crates/kernel-keystore/src/ffi/store/provider.rs) and [registry walk](../crates/kernel-keystore/src/ffi/store/registry.rs) | `7fc1ac74` and `1bee1c16` use direct Rust for USB and the file-backed fixture. NVMe and SD still implement their raw controller operations in C++. |
| `drivers/gpio/header.cpp` routing, `drivers/serial/pl011.cpp`, `stream.hpp` and `line.hpp` | [IRQ routing](../crates/driver-gpio/src/interrupts.rs) and [serial publication](../crates/driver-serial/src/service.rs) | `f5c9d2c5` and `a31741f9` share the RP1 acknowledgment and remove twelve serial exports. Keep [P124](issues/open/124-serial-startup.md) open. |
| `cyw43455_link.cpp` and station helpers | [Scan waits](../crates/driver-wifi/src/link_ffi/scan.rs), [events](../crates/driver-wifi/src/link_ffi/station/events.rs), [metrics](../crates/driver-wifi/src/link_ffi/station/metrics.rs) and [keys](../crates/driver-wifi/src/link_ffi/station/keys.rs) | `0b6a3ac8` through `e41c679f` retire the event callback and move the station state machine into Rust. The host fixture retains independent reference records. |
| V3D and compiler adapters | [Decoder](../crates/graphics-v3d/src/decoder/unpack.rs), [shader metadata](../crates/graphics-v3d/src/shader/files.rs) and [tiling](../crates/graphics-v3d/src/tiling.rs) | `ac685db8` through `72ed3a90` use direct libc metadata queries, Mesa unpackers and transfers. Layout checks remain native. |

At `7fc1ac74` all three standard build profiles compiled 354 targets each. Nightly Rust ASan compiled 331,
freestanding compiled 39 and both synthetic driver configurations linked. All four ARM64 Darwin fixtures,
EL1, EL2, TF-A and three Stage 1 variants linked. The sizes of the boot stages matched `5b434c1a`.
The subsequent registry port built 17 storage targets and linked both synthetic drivers and four Darwin
fixtures. The serial port built 25 hosted and six freestanding targets and linked both diagnostic modes.
The compiler warns about the reserve-x18 option. The kernel object inspection continues to reject x18
use independently. No test programs or hardware workloads ran.

### Startup storage, radio and rendering

| Original source or interface | Rust owner and build evidence |
| --- | --- |
| `drivers/gpio/header.cpp` | [Setup](../crates/driver-gpio/src/setup.rs) and [publication](../crates/driver-gpio/src/publication.rs) use four controller and six client entries. [Serial](../crates/driver-serial/src/service.rs) uses the same boot configuration. `7c25e93f` and `fc81d365`. |
| `kernel/runtime/nvstore_ean.cpp` | [Service](../crates/kernel-keystore/src/ffi/store/session.rs), [XNU entries](../crates/kernel-keystore/src/ffi/store/api.rs) and [Darwin fixture](../crates/kernel-keystore/src/nvstore_host.rs) at `fd1b33e3`. NVRAM calls the Rust journal directly. |
| `drivers/storage/boot_device.cpp` | [Temporary mapping](../crates/driver-storage/src/startup/tree.rs), [matching and APFS publication](../crates/driver-storage/src/startup/root.rs), [firmware borrow](../crates/platform-firmware/src/lib.rs) and [Darwin fixture](../crates/driver-storage/src/bootdev_host.rs) at `5784421e`. |
| `cyw43455_link.cpp` and `test_wifi_link.cpp` | [Join](../crates/driver-wifi/src/link_ffi/station/join.rs), [reference model](../crates/driver-wifi/src/link_host/reference.rs) and [two profiles](../tests/wifi/BUILD.bazel). `8b43f3b2`, `e6b4d293` and `93214c84`. |
| `cyw43455_firmware.cpp` and `wifi_cyw43455.cpp` | [Firmware and DAT1](../crates/driver-wifi/src/link_ffi/firmware.rs) and [probe](../crates/driver-wifi/src/link_ffi/probe.rs) at `0ef5b667` and `a5fffc73`. Both station profiles retain their native provider. |
| `vc_mailbox.cpp` and native display callbacks | [DDC](../crates/driver-display/src/edid_ffi.rs) and [mailbox I/O](../crates/platform-mailbox-channel/src/channel/device.rs) at `cea01a68` and `8d4bb486`. |
| `compiler_abi.c`, `mfcs_render.h`, `mfcs_dispatch.h` and `mfcs_texture.h` | [Draw](../crates/graphics-compiler/src/pass_ffi/draw.rs), [state and logging](../crates/graphics-compiler/src/compiler_ffi/startup.rs) and [lifetime](../crates/graphics-compiler/src/render_ffi/lifetime.rs) from `4dd28c96` through `588b2d41`. |
| Metal frame reports and `fixed.c` | [Metal](../crates/graphics-metal/README.md) records frame diagnostics and [builds shader instructions](../crates/graphics-metal/src/nir/mesa.rs) at `8e4b14a7` and `34d96eee`. |

At `a5fffc73` the default, sanitizer and release builds compiled 356 targets each. Nightly Rust ASan
compiled 336 and freestanding ARM64 compiled 39. Both synthetic configurations linked with 19 C++ units.
The ARM64 Darwin boot-media, EAN and two startup executables linked with the reduced SDK. The graphics group
also linked focused Darwin ARM64 and x86-64 builds and the Linux ARM64 Mesa comparison. No workloads ran.

The Ethernet address uses the bounded firmware copy and the HEVC open result is constructed in the caller.
The previous code generation introduced a `memcpy` using XNU's reserved `x18` after the libraries were combined.
Both builds passed the unchanged instruction and import checks. EAN retains the original sync failure handling
tracked in [P065](issues/open/065-nvram-sync-status.md). Frame diagnostics initialize the time fields before
`getrusage` so a failed call cannot expose uninitialized memory.

EL1 used 15,616 bytes plus 40 bytes of dispatch data, leaving 388 bytes. EL2 used 8,721 bytes.
TF-A built and the plain, static and dynamic stage-one images measured 18,400, 19,416 and 19,624 bytes.
[Six LLVM scans](rust-ffi.md#current-interfaces) found no direct Rust calls through C exports. Both Darwin
architectures linked 74 executables per profile. The runtime callback and hardware checks remain open.

### USB, HID, radio and render passes

| Former source or interface | Rust owner and verification |
| --- | --- |
| `platform/bcm2712/vc_mailbox.cpp` and `identity_guard.hpp` | [Mailbox setup](../crates/platform-mailbox-channel/src/channel/device/setup.rs) and [HEVC register access](../crates/platform-mailbox/src/ffi/hevc.rs) at `0e48919d` and `8f17b8e2`. Both profiles retained the same 23 imports, one boot channel and the original clock claim order. |
| `drivers/wifi/cyw43455_debug.cpp` and `cyw43455_debug_ioctl.h` | [Diagnostic station](../crates/driver-wifi/src/link_ffi/station/debug.rs) and [header generator](../crates/driver-wifi/tools/debug_header.rs) at `284415f8`. The Bazel output matched byte for byte. Clang checked the 1,624-byte record and generation offset 1,620. |
| `drivers/usb/apple_usb.cpp`, `apple_usb_dma.cpp` and both bridge headers | [Controller](../crates/driver-usb/src/controller.rs), [DMA](../crates/driver-usb/src/cache.rs) and [entries](../crates/driver-usb/src/entries.rs) at `81345eac`. Both links matched all 228 instruction bytes, 16 relocations and 4,096 MSI frame bytes. See [credits](apple-usb.md#source-and-credit). |
| `drivers/wifi/wifi_native_skywalk.hpp` and part of `wifi_native_boot.cpp` | [Skywalk](../crates/driver-wifi/src/skywalk.rs) and [endpoint settings](../crates/driver-wifi/src/link_ffi/station/settings.rs) at `120255f4` and `f7858d46`. The native registry still needs the release-specific kernelcache. |
| `pmic_policy.hpp`, `drivers/power/pwrbtn_bcm2712.cpp` and `button_policy.hpp` | [PMIC](../crates/driver-power/src/pmic_ffi.rs) at `be8add84` and [HID service](../crates/driver-power/src/button_service.rs) at `ca819eae`. The linked nine-word table matches the generated HID overrides and standard class slots. [P132](issues/fixed/132-button-mode-order.md) records argument evaluation order. |
| Fixed Metal renderer headers for resources, compute, passes, textures, drawing, geometry and mesh | [Renderer](../crates/graphics-metal/src/fixed_renderer.rs), [packets](../crates/graphics-metal/src/fixed_packets.rs) and [commands](../crates/graphics-metal/src/fixed_commands.rs) from `5c3e0bb2` through `7b1258d1`. The Linux ARM64 and both Darwin fixture builds retain the Mesa packet checks. |

At `7b1258d1` Bazel compiled 359 targets in each of the default, sanitizer and release profiles.
Nightly Rust ASan compiled 339 and freestanding ARM64 compiled 39. The four reduced-SDK Darwin startup,
storage and EAN fixtures linked. Both synthetic driver profiles linked with 15 C++ translation units and
eight Rust archive targets. EL1 retained 388 spare bytes. EL2 used 8,721 bytes and TF-A built.
Stage 1 linked at 18,400 bytes for plain, 19,416 for static and 19,624 for dynamic.
[Static call review](rust-ffi.md#current-interfaces) remains separate from
dynamic verification. No test executable ran. The full 26B131 image still requires `apple/vma2_raw.img`.

### Sensors, clocks and Metal fixtures

| Former source | Rust owner and verification |
| --- | --- |
| `drivers/sensors/smc_pi5.cpp`, `smc_pi5.hpp` and `smc_policy.hpp` | [AppleSMC service](../crates/driver-sensors/src/smc_service.rs), [client](../crates/driver-sensors/src/smc_service/client.rs), [thermal service](../crates/driver-sensors/src/smc_service/thermal.rs) and [shared IOKit arguments](../crates/kernel-iokit/src/arguments.rs) at `f175f8e5`. All 24 inspected table words match in each synthetic link. |
| Power and DVFS policy headers | [Clocks](../crates/driver-power/src/clocks.rs), [governor](../crates/driver-power/src/clocks/governor.rs), [output layout](../crates/driver-power/src/dvfs/layout.rs) and [transactions](../crates/platform-mailbox/src/clock.rs) at `6be6e51c` retain 83 power imports and 15 mailbox imports. |
| `platform/bcm2712/vc_mailbox.cpp` and `channel.hpp` | [Startup](../crates/kernel-runtime/src/services.rs) and the remaining native AES consumer share one initializer at `a40713f8`. Both objects retained their instructions and relocations after accounting for the renamed symbols. |
| `drivers/wifi/cyw43455_scan.hpp` and four startup adapters | [Scan records](../crates/driver-wifi/src/apple/scan.rs) and [station endpoint](../crates/driver-wifi/src/link_ffi/station/endpoint/scan.rs) at `ad5e0632` and `fc923d14`. The native archive retained 47 imports. The registry still requires the target kernelcache. |
| Metal `display.h`, `inline_data.h` and `textures.h` | [Display client](../crates/graphics-metal/src/fixed_client.rs), [inline storage](../crates/graphics-metal/src/recording_ffi/inline.rs), [encoder fixture](../crates/graphics-metal/src/encoder_test.rs) and [texture ownership](../crates/graphics-metal/src/encoder_ffi/textures.rs) at `1fa4c758`, `42922f3f` and `3e51b0ea`. Darwin ARM64 and x86-64 compiler output confirms the Objective-C ownership calls. |

At `3e51b0ea` the default, sanitizer and release Bazel builds each compiled 361 targets.
Nightly Rust ASan built 341 and freestanding ARM64 built 39. The four reduced-SDK Darwin startup,
storage and EAN links passed. Each synthetic driver configuration linked 13 C++ units with eight Rust archives.
The USB descriptor and both HID services retained their linked layouts. EL1 retained 388 spare bytes,
EL2 occupied 8,721 bytes and TF-A built. Plain, static and dynamic Stage 1 measured 18,400, 19,416 and
19,624 bytes respectively. No workload ran. The signed image still requires `apple/vma2_raw.img`.

The [subsequent provider port](../crates/hevc-videotoolbox/README.md) at `f93565da` and `9e4bc1b8`
removed four HEVC fixture headers. A separate [Metal link check](rust-ffi.md#current-interfaces) at
`24efdd51` replaced the unused display interposer. These changes follow the snapshot above.

### Remaining native work and hardware gates

These results cover individual decisions in mixed drivers. Track [Phase 22 dependency changes](rust-retirement.md)
throughout migration. Start the 8 GB Pi 5 checks only after all code migration and host integration are complete.
Record the 26B131 boot drive, firmware, RAM, peripherals and workload each time.

| Area | Native responsibility or further review | Reference board check |
| --- | --- | --- |
| CPU | Exception entry, instruction probes, register access and assembly | Check interrupts, faults, native and translated workloads and restart |
| Platform and buses | Register access, interrupt relay, memory mappings, critical sections and device publication | Cold boot, compare firmware identity, CPU residency and rail readings, check cooling, header loopbacks, DMA windows and interrupts |
| Media | DMA slot ownership, descriptors, clocks, native audio callbacks, decoder sessions and DMA | Stream CAM0 and [trace slot reuse](issues/open/076-camera-frame-ownership.md), change HDMI formats, play HEVC through seeks and teardown |
| Storage | Controller ownership, barriers, timer reads, persistence and IOKit completion | Boot SD, NVMe and USB, confirm root and journal recovery, check sustained I/O |
| Graphics | Display register sequence templates, swap and fence ownership, GPU MMIO and recovery sequencing | Test hot-plug, extended desktop, refresh changes, HDR, cursor, GPU submissions and recovery |
| Radio | Firmware transfer, timer delivery, link publication, native registration, pairing and authentication | Join and reconnect, check concurrent transmit and retry, pair Bluetooth input while Wi-Fi is active |
| Metal | Objective-C selectors, ownership, command submission and remaining device logic | Run WindowServer and apps, verify GPU copies, mips and synchronization |
| Installation | Prebuilt GPT and BOOT generation, write planning, publication and privileged writer | On a confirmed spare drive, verify the selected root, serial output, fan settings and boot after restart |
