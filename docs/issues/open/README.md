# Open issues

[Tracker and evidence definitions](../README.md) · [Fixed issues](../fixed/README.md) · [File an issue](../README.md#updating-the-tracker)

Open records include reproduced failures, measurable costs and suspected problems. Each record states what would
establish or rule out the problem. The revision identifies where the behavior was observed or the code changed.

## Changes found in the Rust audit

| ID | Issue | Area | Seen at | Host evidence | Pi 5 |
| --- | --- | --- | --- | --- | --- |
| P002 | [GPU diagnostic aborts when stdout is full](002-gpu-output-failure.md) | Diagnostics | `0ba96e3` | Confirmed | Host only |
| P003 | [HEVC queue contention could distort frame pacing](003-hevc-queue-lock.md) | Performance | `42f1d27` | Inspected | Pending |
| P004 | [HEVC format probing requests 65,664 extra bytes](004-hevc-probe-allocation.md) | Memory | `42f1d27` | Measured | Pending |
| P082 | [Rust warns that the x18 reservation flag will stop working](082-reserved-register.md) | Toolchain | `a3ce293` | Confirmed | Host only |
| P132 | [Power-button mode can read the default before parsing](132-button-mode-order.md) | Power | `8b9bac3b` | Inspected | Pending |
| P133 | [HDMI probe and mode change may share a DDC controller](133-hdmi-ddc-ownership.md) | Display | `ab472389` | Inspected | Pending |
| P134 | [A hot-plug reset may overlap desktop placement](134-desktop-placement.md) | Display | `143a8a5f` | Inspected | Pending |

## Inherited from C

These findings originate in the C reference. For P052, the C comparison overflows at the timestamp limits.
Rust follows the one-second threshold at both limits.

| ID | Issue | Area | Seen at | Host evidence | Pi 5 |
| --- | --- | --- | --- | --- | --- |
| P020 | [Compositor callers may observe setup before publication](020-compositor-initialization.md) | Concurrency | `203d427` | Inspected | Pending |
| P021 | [Overlong shader names are reported as out of memory](021-pipeline-name-diagnostic.md) | Diagnostics | `6fa0bb5` | Confirmed | Host only |
| P022 | [Concurrent draw polls may queue the same shader twice](022-duplicate-variants.md) | Concurrency | `1ff2872` | Inspected | Pending |
| P026 | [AIR normalization can replace an unrelated call](026-operand-bundles.md) | Correctness | `1172e4d` | Confirmed | Host only |
| P042 | [A partially allocated V3D job pool can break retries](042-job-pool-retry.md) | Memory | `8995a54` | Confirmed | Pending |
| P045 | [Failed geometry compilation leaves shader buffers allocated](045-layered-program-cleanup.md) | Memory | `ab88ef7` | Confirmed | Host only |
| P050 | [Reentering the HEVC parser during a format switch deadlocks](050-hevc-format-reentry.md) | Concurrency | `35fe571` | Confirmed | Pending |
| P052 | [The C HEVC pacing comparison overflows at timestamp limits](052-hevc-timestamp-limits.md) | Correctness | `9811a22` | Confirmed | Host only |
| P097 | [A large vertex start can select the first attribute](097-vertex-attribute-offset.md) | Metal | `3f22b00` | Confirmed | Host only |

## Upstream integration

| ID | Issue | Area | Seen at | Host evidence | Pi 5 |
| --- | --- | --- | --- | --- | --- |
| P054 | [Rejected HDMI format may leave stale stream state](054-hdmi-format-refresh.md) | Audio | `d97d442` | Inspected | Pending |
| P056 | [Clang 18 emits an unresolved display copy](056-display-link.md) | Build | `5c1c86f` | Confirmed | Host only |
| P057 | [Missing association data may stall a WPA2 join](057-wifi-association-read.md) | Wi-Fi | `dbb7979` | Inspected | Pending |
| P065 | [NVRAM sync reports success after a failed store write](065-nvram-sync-status.md) | NVRAM | `74ba3e3` | Confirmed | Pending |
| P066 | [Boot layout excludes 1,097 MiB from XNU](066-boot-memory-layout.md) | Memory | `936d255` | Confirmed | 4 GB verified, 8 GB pending |
| P067 | [CPU spends much of a light workload at the maximum clock](067-cpu-boost-duration.md) | Power | `936d255` | Inspected | 4 GB observed, comparison pending |
| P073 | [Polled NVMe and interrupt completion ownership](073-nvme-polled-completions.md) | Storage | `fa7c578` | Inspected | Pending |
| P076 | [Camera capture slot ownership during conversion](076-camera-frame-ownership.md) | Camera | `78de17a` | Inspected | Pending |
| P083 | [Metal attachment layer count can wrap](083-metal-attachment-layers.md) | Metal | `1c256e0` | Inspected | Pending |
| P086 | [Mesa shifts a packet byte past the signed integer limit](086-mesa-packet-shift.md) | GPU diagnostic | `ee0ab1a` | Confirmed | Host only |
| P098 | [Wi-Fi image verification expects an older boot layout](098-wifi-image-layout.md) | Wi-Fi | `cc34ed2` | Confirmed | Host only |
| P103 | [SD recovery can overwrite a pending write](103-sd-recovery-buffer.md) | Storage | `d62631b` | Confirmed | Pending |
| P104 | [NVMe timeout and DMA mapping lifetime](104-nvme-timeout-mapping.md) | Storage | `077932b` | Inspected | Pending |
| P109 | [Shared GPU fault can change before retirement](109-gpu-fault-ownership.md) | GPU | `3e0a65b` | Inspected | Pending |
| P110 | [Concurrent frame snapshots could reach the trace out of order](110-frame-report-order.md) | Graphics | `dfb7704` | Inspected | Pending |
| P115 | [A failed notification allocation can leave a Metal waiter parked](115-metal-event-delivery.md) | Metal | `6a21f52` | Inspected | Pending |
| P117 | [A seventeenth Metal signal can run before commit](117-metal-signal-capacity.md) | Metal | `a1a976a` | Inspected | Pending |
| P118 | [Metal wait logging counters can race across queues](118-metal-wait-logging.md) | Metal | `a1a976a` | Inspected | Pending |
| P122 | [A transmit copy error could leave stale Ethernet bytes](122-ethernet-copy.md) | Ethernet | `61b7dea` | Inspected | Pending |
| P123 | [Ethernet link and filter changes may race](123-ethernet-link-state.md) | Ethernet | `c9a3b77` | Inspected | Pending |
| P124 | [An early UART interrupt might overlap the first reset](124-serial-startup.md) | Serial | `e9b4180` | Inspected | Pending |
| P125 | [A Bluetooth command can wait past its deadline](125-bluetooth-deadline.md) | Bluetooth | `5a88006` | Inspected | Pending |
| P127 | [Bluetooth port logs may read another session's state](127-bluetooth-session-log.md) | Bluetooth | `9929916` | Inspected | Pending |
| P130 | [An HDR white update may overlap a mode request](130-hdr-white-access.md) | Display | `34a6d31` | Inspected | Pending |
| P131 | [Compute pipeline refusals share a diagnostic buffer](131-metal-compute-diagnostics.md) | Metal | `3b4a9627` | Inspected | Pending |

## Raspberry Pi investigations

| ID | Issue | Area | Seen at | Host evidence | Pi 5 |
| --- | --- | --- | --- | --- | --- |
| P068 | [Thermal watchdog discards the clock request result](068-thermal-clock-feedback.md) | Cooling | `936d255` | Inspected | Transition observed, clock verification pending |
| P069 | [Login window keeps two services busy](069-login-window-cpu.md) | Performance | `936d255` | Partial | 4 GB observed, sustained check pending |
| P070 | [UART clock summary loses the highest frequency counter](070-uart-clock-summary.md) | Diagnostics | `936d255` | Confirmed | 4 GB reproduced, correction pending |

## Lab tools

| ID | Issue | Area | Seen at | Host evidence | Pi 5 |
| --- | --- | --- | --- | --- | --- |
| P071 | [Concurrent monitors produce indistinguishable history](071-monitor-session-history.md) | Diagnostics | `eadc5e7` | Confirmed | Host only |
