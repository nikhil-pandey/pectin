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

## Inherited from C++

| ID | Issue | Area | Seen at | Host evidence | Pi 5 |
| --- | --- | --- | --- | --- | --- |
| P060 | [RTC calendar arithmetic overflows at extreme offsets](060-rtc-offset-limits.md) | Correctness | `56574c6` | Confirmed | Host only |
| P061 | [RTC writes may race if the lock allocation fails](061-rtc-write-lock.md) | Concurrency | `56574c6` | Inspected | Host only |

## Upstream integration

| ID | Issue | Area | Seen at | Host evidence | Pi 5 |
| --- | --- | --- | --- | --- | --- |
| P054 | [Rejected HDMI format may leave stale stream state](054-hdmi-format-refresh.md) | Audio | `d97d442` | Inspected | Pending |
| P056 | [Clang 18 emits an unresolved display copy](056-display-link.md) | Build | `5c1c86f` | Confirmed | Host only |
| P057 | [Missing association data may stall a WPA2 join](057-wifi-association-read.md) | Wi-Fi | `dbb7979` | Inspected | Pending |
