# Fixed issues and improvements

[Tracker and evidence definitions](../README.md) · [Open issues](../open/README.md) · [Memory and performance](../README.md#memory-and-performance)

The fix column records the revision that changed the behavior. A fix can be present in the source while a failure
case or its effect on the Pi still needs verification. Read the record for exactly what each check covered.

## Native interfaces for the Rust drivers

| ID | Change | Area | Fix | Host evidence | Pi 5 |
| --- | --- | --- | --- | --- | --- |
| P074 | [Initialize the whole camera control buffer](074-camera-control-buffer.md) | Camera | `909e3a9` | Inspected | Pending |
| P075 | [Synchronize the shared color inversion read](075-display-tint-reader.md) | Display | `909e3a9` | Inspected | Pending |
| P079 | [Validate texture view ranges before computing offsets](079-metal-view-ranges.md) | Metal | `2f3b252` | Inspected | Pending |
| P081 | [Check Metal blit ranges and buffer extents](081-metal-blit-ranges.md) | Metal | `7298e20` | Inspected | Pending |

## Hardware startup

| ID | Change | Area | Fix | Host evidence | Pi 5 |
| --- | --- | --- | --- | --- | --- |
| P059 | [Map USB controllers from the firmware PCI window](059-usb-capability-read.md) | USB | `936d255` | Confirmed | Boot verified on 4 GB, USB input and 8 GB pending |
| P072 | [Reject unaligned xHCI operational registers before handoff](072-usb-register-alignment.md) | USB | `9986537` | Confirmed | Pending |

## Findings from the Rust audit

These changes were identified by comparing implementations after the rewrite. P012 is part of the native AIR
adapter. P013 records less work in the texture path. Its effect on elapsed time remains unmeasured.

| ID | Change | Area | Fix | Host evidence | Pi 5 |
| --- | --- | --- | --- | --- | --- |
| P001 | [AIR translation leaked the main LLVM input buffer](001-air-input-buffer.md) | Memory | `b6d78d2` | Measured | Pending |
| P005 | [HEVC engine used unchecked pthread initialization results](005-hevc-engine-startup.md) | Reliability | `42f1d27` | Inspected | Pending |
| P006 | [HEVC calls now keep the engine alive during teardown](006-hevc-engine-lifetime.md) | Lifetime | `42f1d27` | Inspected | Pending |
| P007 | [GPU diagnostic leaked the first depth pipeline on partial failure](007-gpu-depth-pipeline.md) | Memory | `0ba96e3` | Inspected | Pending |
| P008 | [A partial AIR load leaked the surviving shader graph](008-gpu-air-deserialization.md) | Memory | `0ba96e3` | Inspected | Host only |
| P009 | [Compositor probes and statistics used unsynchronized reads](009-compositor-atomic-state.md) | Concurrency | `92bde56` | Inspected | Pending |
| P010 | [V3D uniform storage could wrap during sizing](010-v3d-uniform-size.md) | Memory | `ca71b5d` | Calculated | Host only |
| P011 | [V3D shader uploads now check rounded sizes and mappings](011-v3d-shader-upload.md) | Memory | `9d6b2a8` | Inspected | Pending |
| P012 | [AIR resource indices could wrap before validation](012-air-binding-indices.md) | Correctness | `b6d78d2` | Inspected | Host only |
| P013 | [Raster textures avoid an unnecessary layout callback](013-texture-pitch.md) | Performance | `72ea412` | Partial | Pending |

## Fixes made in the Rust ports

These include deliberate changes to error handling, initialization and ownership, as well as fixes to early ports.

| ID | Change | Area | Fix | Host evidence | Pi 5 |
| --- | --- | --- | --- | --- | --- |
| P014 | [Rosetta read before a short instruction history](014-rosetta-history.md) | Memory | `815aa3d` | Confirmed | Pending |
| P015 | [Null atomic loads reached Mesa with invalid shapes](015-air-null-atomic-load.md) | Correctness | `b6d78d2` | Confirmed | Host only |
| P039 | [A zero threadgroup axis could cause division by zero](039-zero-threadgroup-axis.md) | Correctness | `897cf8d` | Inspected | Host only |
| P041 | [The GPU diagnostic could use an unavailable buffer mapping](041-gpu-buffer-checks.md) | Memory | `0ba96e3` | Confirmed | Pending |
| P043 | [Concurrent GPU waits could return another job’s result](043-overlapping-gpu-waits.md) | Concurrency | `8995a54` | Confirmed | Pending |
| P044 | [Pipelines without geometry shaders copied unset fields](044-geometry-configuration.md) | Correctness | `9d6b2a8` | Inspected | Pending |
| P047 | [Concurrent device probes could select the wrong backend](047-device-probes.md) | Concurrency | `10a5fc7` | Confirmed | Pending |
| P048 | [HEVC reference counts could wrap with live owners](048-hevc-reference-counts.md) | Lifetime | `42f1d27` | Inspected | Host only |
| P049 | [HEVC provider used unchecked objects and plane pointers](049-hevc-provider-ownership.md) | Lifetime | `42f1d27` | Partial | Pending |
| P051 | [Software decoding could use partially initialized resources](051-software-decoder-startup.md) | Reliability | `35fe571` | Inspected | Pending |
| P099 | [AIR linking could reuse a replaced declaration](099-air-linked-declaration.md) | Lifetime | `685e7ff` | Confirmed | Host only |

## Corrections first made in native code

These fixes landed separately in C, Objective-C or the native interface. Compare a Rust port with its corrected
reference when evaluating the effect of the rewrite.

| ID | Change | Area | Fix | Host evidence | Pi 5 |
| --- | --- | --- | --- | --- | --- |
| P016 | [AIR memory operations could exceed builder limits](016-air-memory-shapes.md) | Memory | `7fcae42` | Confirmed | Host only |
| P017 | [OpenCL shuffle accepted mismatched element widths](017-opencl-shuffle-widths.md) | Correctness | `9e94fe7` | Confirmed | Host only |
| P018 | [Deferred shader flags could race with template inspection](018-pipeline-memory-flags.md) | Concurrency | `a3247ef` | Partial | Pending |
| P019 | [Render upload rounding could reserve too little space](019-render-upload-bounds.md) | Memory | `bf25001` | Calculated | Host only |
| P023 | [Compute uploads could wrap past the scratch buffer](023-compute-scratch-bounds.md) | Memory | `c4ebfd5` | Calculated | Host only |
| P024 | [Concurrent flushes could refresh the same diagnostic cache](024-compositor-diagnostic-cache.md) | Concurrency | `efa8924` | Confirmed | Host only |
| P025 | [AIR specialization could reuse operands or erase a call twice](025-air-specialization.md) | Correctness | `9ae9698` | Confirmed | Host only |
| P027 | [Moving an imageblock flush could invalidate live merge values](027-imageblock-merge.md) | Correctness | `49cc9f8` | Confirmed | Host only |
| P028 | [The C GPU diagnostic referenced a removed counter type](028-gpu-counter-type.md) | Build | `20bc2cf` | Confirmed | Host only |
| P029 | [Pass completion could read a shared receipt without synchronization](029-shared-receipt.md) | Concurrency | `b34a30f` | Inspected | Pending |
| P030 | [Shared Metal jobs used an incompatible callback signature](030-shared-callback.md) | Correctness | `132c6aa` | Confirmed | Pending |
| P031 | [Filtering accepted more than four texture coordinates](031-texture-coordinate-width.md) | Memory | `518203b` | Confirmed | Host only |
| P032 | [AIR imageblock stores could generate invalid instructions](032-air-imageblock-stores.md) | Correctness | `c85ca96` | Confirmed | Host only |
| P033 | [AIR SIMD lowering accepted incompatible operand widths](033-air-simd-widths.md) | Correctness | `934fb84` | Confirmed | Host only |
| P034 | [AIR texture lowering exceeded coordinate and texel limits](034-air-texture-shapes.md) | Memory | `eeec4e2` | Confirmed | Host only |
| P035 | [AIR casts and vector operations could build invalid graphs](035-air-numeric-shapes.md) | Memory | `b48fdca` | Confirmed | Host only |
| P036 | [Empty AIR phi lists caused null pointer arithmetic](036-empty-phi-lists.md) | Memory | `89854e2` | Confirmed | Host only |
| P037 | [Uninitialized loop history could hide a varying condition](037-air-loop-uniformity.md) | Correctness | `2c3d612` | Confirmed | Host only |
| P038 | [Rejected vertices left texture coordinates uninitialized](038-rejected-vertex-uv.md) | Memory | `1298950` | Inspected | Pending |
| P040 | [Threadgroup offset loads could overrun a temporary vector](040-threadgroup-offsets.md) | Memory | `3f65c62` | Confirmed | Host only |
| P046 | [AIR cache headers contained uninitialized padding](046-air-cache-padding.md) | Memory | `b17c658` | Confirmed | Host only |

## Real-time clock

| ID | Change | Area | Fix | Host evidence | Pi 5 |
| --- | --- | --- | --- | --- | --- |
| P060 | [RTC calendar arithmetic overflowed at extreme offsets](060-rtc-offset-limits.md) | Correctness | `ebd3d05` | Confirmed | Host only |
| P061 | [RTC reads and writes could publish inconsistent times](061-rtc-write-lock.md) | Concurrency | `49b6ed7` | Confirmed | Pending |

## Lab tools and recovery

| ID | Change | Area | Fix | Host evidence | Pi 5 |
| --- | --- | --- | --- | --- | --- |
| P062 | [An interrupted log write could break pctl JSON output](062-pctl-incomplete-records.md) | Diagnostics | `af1859b` | Confirmed | Host only |
| P063 | [UART capture could stall when a serial port name was reused](063-pctl-uart-path.md) | UART | `fe060d2` | Confirmed | Pending |
| P064 | [Recovery could miss a short carrier loss and keep a stale lease](064-recovery-carrier.md) | Networking | `2e8f059` | Confirmed | Pending |

## Upstream integration

| ID | Change | Area | Fix | Host evidence | Pi 5 |
| --- | --- | --- | --- | --- | --- |
| P053 | [Storage fixture called through an incompatible function type](053-storage-callback.md) | Test | Import of `4df8cad` | Confirmed | Host only |
| P055 | [Unaligned emulation fixture overran its expected bytes](055-emulation-buffer.md) | Test | Import of `03ea77b` | Confirmed | Host only |

## Linux host verification

| ID | Change | Area | Fix | Host evidence | Pi 5 |
| --- | --- | --- | --- | --- | --- |
| P093 | [Read scanout pixels from aligned byte storage](093-scanout-pixel-readback.md) | Test | `ed26652` | Confirmed | Host only |
| P094 | [Keep HDMI divider checks constant under GCC sanitizers](094-hdmi-rate-assertion.md) | Test | `9a49003` | Confirmed | Host only |
| P096 | [Match the HEVC provider’s scripted software callbacks to the engine table](096-hevc-provider-callbacks.md) | Test | `54d7555` | Confirmed | Host only |
| P100 | [Tag NVMe submissions without a copy that uses x18](100-nvme-command-copy.md) | Build | `7891679` | Confirmed | Host only |
| P101 | [Check vertex count and validity before logging](101-vertex-diagnostics.md) | Metal | `5e98037` | Confirmed | Pending |
| P102 | [Check the offset before reading blur exposure](102-blur-exposure.md) | Metal | `4d2a62c` | Confirmed | Pending |
| P105 | [Initialize NVMe polled state in place](105-nvme-polled-copy.md) | Build | `ce4d164` | Confirmed | Host only |
| P106 | [Use one pointer for a deferred translation job](106-translation-borrow.md) | Compiler | `239ca26` | Inspected | Host only |
| P107 | [Check AIR arena storage before borrowing it](107-air-entry-allocation.md) | Compiler | `90ad1bd` | Inspected | Host only |
| P108 | [Collect imageblock stores in Rust before editing](108-imageblock-snapshot.md) | Compiler | `549d74b` | Inspected | Host only |
| P111 | [Link the renderer fixtures against the required operations](111-renderer-fixture-links.md) | Build | `7352d68` | Confirmed | Host only |
| P112 | [Read the Metal heap count under the cache lock](112-heap-trace-count.md) | Metal | `fb6ade3` | Inspected | Host only |
| P113 | [Restore the compositor fixture’s job capacity query](113-compositor-capacity.md) | Build | `929545a` | Confirmed | Host only |
| P114 | [Publish the Metal library mapping and length together](114-library-publication.md) | Metal | `9d969cd` | Inspected | Pending |
| P116 | [Check the Metal event listener list under its lock](116-metal-event-lock.md) | Metal | `41eaa75` | Inspected | Pending |
| P119 | [Restore the ASTC query to the standalone GPU diagnostic](119-gpu-block-link.md) | Build | `58f8b5a` | Confirmed | Host only |
| P120 | [Match the manual split-pass fixture to the renderer comparison ABI](120-split-pass.md) | Build | `4418589` | Inspected | Host only |
| P121 | [Serialize Ethernet worker ring probes](121-ethernet-ring-locks.md) | Ethernet | `944d09b`, `c414c65` | Inspected | Pending |
| P126 | [Keep Bluetooth replies out of a copy that uses x18](126-bluetooth-copy.md) | Build | `9929916` | Confirmed | Host only |
| P128 | [Run recorded commands between Rust calls](128-metal-recording-reentry.md) | Metal | `f7a7db80`, `c0288bd8` | Inspected | Pending |
| P129 | [Keep connector identity copies out of x18](129-display-identity-copy.md) | Display | `daa0e309` | Confirmed | Host only |
| P132 | [Evaluate the power-button mode after parsing](132-button-mode-order.md) | Power | `ca819eae` | Inspected | Pending |

## macOS host verification

| ID | Change | Area | Fix | Host evidence | Pi 5 |
| --- | --- | --- | --- | --- | --- |
| P058 | [HEVC engine comparison linked two register writers under one name](058-hevc-reference-link.md) | Test | `2216efe` | Confirmed | Host only |
| P077 | [Initialize the SDR peak field in two HDMI timings](077-hdmi-sdr-timings.md) | Test | `5230ff8` | Confirmed | Host only |
| P078 | [Check native Wi-Fi Rust code in the synthetic build](078-wifi-object-coverage.md) | Build | `07b91af` | Confirmed | Host only |
| P080 | [Count only retained device tree values against the boot image slot](080-tree-placeholder-budget.md) | Build | `338cbcf` | Confirmed | Host only |
| P084 | [Include the native Wi-Fi linker script generator in the installer cache key](084-wifi-generator-key.md) | Build | `2eb1cd0` | Confirmed | Host only |
| P085 | [Keep the HDMI AVI packet builder from using x18](085-display-copy.md) | Build | `2d23b15` | Confirmed | Host only |
| P087 | [Keep camera UVC copies from using x18](087-camera-copy.md) | Build | `746b260` | Confirmed | Host only |
| P088 | [Keep panic calls and x18 out of the display hotplug driver](088-display-client.md) | Build | `6201eaf` | Confirmed | Host only |
| P089 | [Keep the division panic handler out of the NVMe revision formatter](089-nvme-revision.md) | Build | `5450b71` | Confirmed | Host only |
| P090 | [Keep Wi-Fi station copies from using x18](090-wifi-copy.md) | Build | `09bc6e2` | Confirmed | Host only |
| P091 | [Isolate shared graphics layout from the V3D panic handler](091-graphics-layout-panic.md) | Build | `ed59744` | Confirmed | Host only |
| P092 | [Keep each standalone HEVC archive’s panic handler](092-hevc-cargo-abort.md) | Build | `a7016c8` | Confirmed | Host only |
| P095 | [Keep the HEVC buffer layout from using x18](095-hevc-layout-copy.md) | Build | `577ec4d` | Confirmed | Host only |
