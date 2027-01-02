# Pectin issue tracker

[Open issues](open/README.md) · [Fixed issues and improvements](fixed/README.md) · [Hardware checks](#hardware-checks) · [How to update](#updating-the-tracker)

This tracker lives in Git and works offline. Each issue has a permanent P number, a short evidence record and
a way to check the result. **Open** includes both confirmed problems and leads that still need investigation.
**Fixed** means a correction or improvement has landed. Host evidence and hardware verification are separate.

The first review covers the [Rust migration](../rust-migration.md) from `2aef36e` through `815aa3d`. It combines
the 39 findings from the migration record with 13 findings from the follow-up review. Earlier native corrections
are listed separately so they do not count as benefits of Rust. The review used a Linux ARM64 host. No finding
in that review was verified on a Raspberry Pi with the migrated build.

| Index | Records | Pi check pending |
| --- | ---: | ---: |
| [Open](open/README.md) | 44 | 33 |
| [Fixed and improved](fixed/README.md) | 90 | 34 |

## Apple silicon findings

On December 27, 2026, focused probes at `67db4c3` reproduced six open issues on macOS 27.3 (26C62).
The [standard host suites](../rust-migration.md#apple-silicon-host-verification) passed after the
[HEVC comparison link fix](fixed/058-hevc-reference-link.md). The probes exercised additional failure cases.

- [P002](open/002-gpu-output-failure.md) reproduced a Rust regression when the GPU diagnostic could not write
  to stdout. [P026](open/026-operand-bundles.md) showed both AIR implementations replacing an unrelated call.
- Allocation failures broke [V3D pool retries (P042)](open/042-job-pool-retry.md) and left
  [shader buffers allocated (P045)](open/045-layered-program-cleanup.md). The counts below come from offline probes.
- [P050](open/050-hevc-format-reentry.md) deadlocked both HEVC engines when a callback reentered the parser
  during a format change. Check whether VideoToolbox produces that ordering on the Pi. Measure
  [queue contention](open/003-hevc-queue-lock.md) separately.
- [P052](open/052-hevc-timestamp-limits.md) triggered signed overflow in the C reference at both timestamp
  limits. Rust preserved the one-second threshold.

On December 28, 2026, [P084](fixed/084-wifi-generator-key.md) confirmed that changing the native Wi-Fi linker
script generator alone left the installer cache key unchanged. The fix covers both Intel app settings.

Kernel object checks caught uses of XNU's reserved x18 register in the
[HDMI AVI packet builder](fixed/085-display-copy.md), [camera UVC copies](fixed/087-camera-copy.md)
and [Wi-Fi station copies](fixed/090-wifi-copy.md). The [display hotplug port](fixed/088-display-client.md)
also retained a copy routine that used x18. Both the hotplug driver and the
[NVMe revision formatter](fixed/089-nvme-revision.md) pulled in a Rust panic handler during development.
The full and synthetic driver builds passed after the corrections.

During the Metal stencil pitch port, Cargo found
[two panic handlers in the hosted graphics compiler](fixed/091-graphics-layout-panic.md) with
`panic=abort`. The compiler, Metal device and V3D now share the layout calculations in a separate library.
Forcing that flag across the entire Cargo workspace separately reproduced
[missing HEVC panic handlers](fixed/092-hevc-cargo-abort.md) before and after the layout change.
The shared HEVC libraries now build separately from the native archives. Both Cargo configurations pass.
The [HEVC kernel layout fix](fixed/095-hevc-layout-copy.md) keeps a copy routine that uses x18
out of the freestanding driver after that split. The same check caught a copy when
[NVMe assigned command tags](fixed/100-nvme-command-copy.md). Each submission now lends its own command.

An extra UBSan run found a [signed shift in Mesa’s command decoder](open/086-mesa-packet-shift.md)
when both GPU launchers validated the first clear pass. The normal offline comparisons still matched.

## Memory and performance

| Finding | Result | Evidence |
| --- | --- | --- |
| [Pi 5 boot memory layout](open/066-boot-memory-layout.md) | XNU manages 2,999 of 4,096 MiB. The amount safe to reclaim is unknown. | Packed boot arguments, live device tree and macOS memory totals |
| [CPU boost duration](open/067-cpu-boost-duration.md) | At 8.5% average CPU use, the governor accounted for 45 of 61.8 seconds at 2.4 GHz. Energy cost unknown. | One 4 GB Pi 5 desktop recording |
| [Thermal clock limits](open/068-thermal-clock-feedback.md) | At 83.15°C Pectin reported 2,400/800 MHz limits. Actual throttling at that instant is unknown. | UART and watchdog inspection |
| [Login window CPU use](open/069-login-window-cpu.md) | Two services together used more than one core in four pre-login samples. | 4 GB Pi 5, sign-in timestamps and process CPU times |
| [AIR bitcode buffers](fixed/001-air-input-buffer.md) | 16 leaked allocations totaling 129,744 bytes in C, zero leaks reported in Rust | LeakSanitizer across two host workloads |
| [Depth pipeline](fixed/007-gpu-depth-pipeline.md) and [AIR shader cleanup](fixed/008-gpu-air-deserialization.md) | Partial failures now release the first successful allocation | Source inspection, no byte count measured |
| [V3D job pool](open/042-job-pool-retry.md) | Retrying after the first command buffer allocation failed left two buffers live after cleanup | Offline allocation failure injection |
| [Layered pipeline](open/045-layered-program-cleanup.md) | Destruction left one or two buffers live after geometry compilation failed | Offline buffer counts, retained bytes unknown |
| [Texture pitch](fixed/013-texture-pitch.md) | Metal now uses [shared Rust layout](../rust-migration.md#metal-stencil-pitch) for stencil textures as well | Matching host output, time saved unknown |
| [HEVC probing](open/004-hevc-probe-allocation.md) | 173,888 to 239,552 bytes requested per probe, an increase of 65,664 bytes | Compiled allocation arguments, resident cost unknown |
| [HEVC frame pacing](open/003-hevc-queue-lock.md) | The queue lock covers more work | Contention and dropped frames need measurement |

No frame-rate, throughput or latency improvement was established in the initial review. For a performance change,
record the two revisions, exact workload, device, build mode, cache state, metric, units and repeated results.
Keep allocation size, retained memory and peak resident memory distinct.

## Evidence definitions

| Host evidence | Meaning |
| --- | --- |
| Measured | A direct comparison quantifies the stated change. |
| Confirmed | A reproducer, diagnostic or focused check demonstrated the stated behavior. |
| Partial | A related path passed or some cases were checked. The record identifies the gap. |
| Calculated | A boundary follows from the arithmetic. The corresponding operation may never have run. |
| Inspected | Source comparison establishes a code change or suggests a risk. The failure was not reproduced. |

**Pending** in the Pi column means a target check is still needed. **Host only** means the specific question can
be answered on the host, even when the wider component still needs device testing. Use **Verified** only with a
dated result for the affected build and workload. An offline command dump, simulated driver or cross-link does
not establish hardware behavior.

## Hardware checks

Start with the [Pi 5 bring-up guide](../../tests/pi/README.md). The links group pending checks that can share a workload.
Record each result separately, including passes that leave a suspected failure unconfirmed.

| Workload | Pending issues |
| --- | --- |
| Compare firmware and XNU memory ranges on 4 GB and 8 GB boards with and without HDMI | [P066](open/066-boot-memory-layout.md) |
| Compare CPU boost duration, energy and responsiveness under matched desktop workloads | [P067](open/067-cpu-boost-duration.md) |
| Compare thermal limits with firmware replies and measured clocks | [P068](open/068-thermal-clock-feedback.md) |
| Compare CPU use at the login window, signed-in desktop and lock screen | [P069](open/069-login-window-cpu.md) |
| Compare UART clock summaries with IORegistry counters | [P070](open/070-uart-clock-summary.md) |
| USB input on the 4 GB Pi 5 and SD boot, controllers and input on the 8 GB Pi 5 | [P059](fixed/059-usb-capability-read.md) |
| Verify both RP1 USB handoffs, input and storage after cold boot and restart on the 8 GB Pi 5 | [P072](fixed/072-usb-register-alignment.md) |
| Compare polled and interrupt-driven NVMe completion ownership | [P073](open/073-nvme-polled-completions.md) |
| Check SD write contents after a speed change on disposable test media | [P103](open/103-sd-recovery-buffer.md) |
| Check that timed-out NVMe requests retain DMA mappings until the controller is idle | [P104](open/104-nvme-timeout-mapping.md) |
| Camera control requests and streaming after format changes | [P074](fixed/074-camera-control-buffer.md) |
| Query color inversion during display updates from multiple clients | [P075](fixed/075-display-tint-reader.md) |
| Trace CAM0 capture slot reuse during full and half resolution conversion | [P076](open/076-camera-frame-ownership.md) |
| [RTC](../rust-migration.md#phase-11-real-time-clock) initialization, time correction and warm restart | [P061](fixed/061-rtc-write-lock.md) |
| [Debug Probe](../../crates/tools-lab/README.md#choose-the-reader) reconnection after port reuse | [P063](fixed/063-pctl-uart-path.md) |
| [Recovery](../../crates/tools-lab/README.md#optional-recovery-wi-fi) DHCP after a brief Ethernet or Wi-Fi interruption | [P064](fixed/064-recovery-carrier.md) |
| NVRAM sync status and retries after an EAN write failure | [P065](open/065-nvram-sync-status.md) |
| Check nested Metal views, array slices, buffer blits and rejected ranges | [P079](fixed/079-metal-view-ranges.md), [P081](fixed/081-metal-blit-ranges.md), [P083](open/083-metal-attachment-layers.md) |
| Compare inline and bound blur exposure in WindowServer | [P102](fixed/102-blur-exposure.md) |
| Shader compilation, uploads and texture setup | [P001](fixed/001-air-input-buffer.md), [P011](fixed/011-v3d-shader-upload.md), [P013](fixed/013-texture-pitch.md), [P044](fixed/044-geometry-configuration.md) |
| WindowServer startup, concurrent draws and recovery | [P009](fixed/009-compositor-atomic-state.md), [P018](fixed/018-pipeline-memory-flags.md), [P020](open/020-compositor-initialization.md), [P022](open/022-duplicate-variants.md), [P029](fixed/029-shared-receipt.md), [P030](fixed/030-shared-callback.md), [P038](fixed/038-rejected-vertex-uv.md), [P043](fixed/043-overlapping-gpu-waits.md), [P047](fixed/047-device-probes.md) |
| GPU diagnostic and allocation failures | [P007](fixed/007-gpu-depth-pipeline.md), [P041](fixed/041-gpu-buffer-checks.md), [P042](open/042-job-pool-retry.md) |
| Direct GPU submissions during queued job failure and recovery | [P109](open/109-gpu-fault-ownership.md) |
| WindowServer diagnostic capture with simultaneous commits | [P110](open/110-frame-report-order.md) |
| Concurrent first lookup of QuartzCore and SkyLight shaders | [P114](fixed/114-library-publication.md) |
| Concurrent compute pipeline descriptor failures | [P131](open/131-metal-compute-diagnostics.md) |
| Power-button boot mode selection | [P132](fixed/132-button-mode-order.md) |
| HDMI probe and mode change on the same port | [P133](open/133-hdmi-ddc-ownership.md) |
| Desktop placement during a hot-plug framebuffer switch | [P134](open/134-desktop-placement.md) |
| Metal event delivery and parked queue wakeup after allocation failure | [P115](open/115-metal-event-delivery.md) |
| Concurrent Metal listener registration and signaling | [P116](fixed/116-metal-event-lock.md) |
| Metal signals beyond sixteen pending events and concurrent wait logging | [P117](open/117-metal-signal-capacity.md), [P118](open/118-metal-wait-logging.md) |
| Ethernet completion, polling mode switches and copies of fragmented packets | [P121](fixed/121-ethernet-ring-locks.md), [P122](open/122-ethernet-copy.md) |
| Ethernet filter changes and link snapshots during renegotiation | [P123](open/123-ethernet-link-state.md) |
| UART interrupt delivery while the first port reset runs | [P124](open/124-serial-startup.md) |
| Bluetooth HCI command timeout between consecutive clock samples | [P125](open/125-bluetooth-deadline.md) |
| Bluetooth port logging during close and immediate reopen | [P127](open/127-bluetooth-session-log.md) |
| Deferred and parallel Metal replay, event waits and teardown | [P128](fixed/128-metal-recording-reentry.md) |
| HEVC probing, playback, fallback and teardown | [P003](open/003-hevc-queue-lock.md), [P004](open/004-hevc-probe-allocation.md), [P005](fixed/005-hevc-engine-startup.md), [P006](fixed/006-hevc-engine-lifetime.md), [P049](fixed/049-hevc-provider-ownership.md), [P050](open/050-hevc-format-reentry.md), [P051](fixed/051-software-decoder-startup.md) |
| Rosetta and Intel applications | [P014](fixed/014-rosetta-history.md) |
| HDMI mode changes during playback and concurrent HDR white updates | [P054](open/054-hdmi-format-refresh.md), [P130](open/130-hdr-white-access.md) |
| First WPA2 join after firmware startup | [P057](open/057-wifi-association-read.md) |

The [hardware results](../status.md) describe particular builds and boards. Keep the
[migration checklist](../rust-migration.md#verification-checklist-for-each-port) for whole-component verification.

## Updating the tracker

1. Search both indexes before filing. Pick the next unused number across both folders. For P053, use a filename
   such as `053-short-description.md`. Keep the ID and filename when the issue moves.
2. Start in `open/` for a new finding or `fixed/` for a change already in the code. Copy the format below.
   Link the record from that folder’s `README.md` and update the counts and relevant tables here.
3. When a correction lands, move the file to `fixed/`, record the fixing revision and keep the original evidence.
   Update both indexes, the record’s navigation and links to the old path. Keep pending hardware work visible.
   Reopen the same ID if the problem returns.
4. Append a dated verification result with the revision, OS build, hardware or host, workload, expected and observed
   outcomes and remaining uncertainty. Use relative links to checked-in sources and tests. Summarize observations
   without committing private inputs, machine-specific paths or lab logs.

```markdown
# PNNN · Short description

[Tracker](../README.md) / [Open](README.md) · Area · Origin · Seen at `revision`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

Describe the trigger, expected result, observed result or suspected failure, and impact.
Include the affected function and comparison revision. Record the fix and its revision when available.

## Next check

Describe the workload, what to measure and how to recognize success or failure.

## Code and checks

- [Implementation](../../../path/to/source)
- [Existing check](../../../path/to/check)
```
