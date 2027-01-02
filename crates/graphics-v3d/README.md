# Pectin V3D backend

The [Rust backend](src/lib.rs) provides the device, compiler, command lists, IOKit client and offline renderer.
The Metal compiler and the [GPU diagnostic](../tools-gpu-test/README.md) use the Rust interfaces directly.
Each executable links one copy of the backend. The [Bazel targets](BUILD.bazel) also provide the C interfaces
needed by the retained [native workloads](../../tests/graphics.sh).

## Offline backend

The [offline workload](src/offline_ffi/tests.rs) in `//crates/graphics-v3d:offline_unit` follows the
[original fixture](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/graphics/offline_parity.c).
It initializes the [backend](src/offline_ffi.rs) in place, checks callback registration and calls the
Rust operations for both simulated revisions. It checks 1,024 live buffer slots, counter wraparound, mapping alignment,
zeroed allocations and removal order. Each submission queue accepts 2,048 records and rejects one more.

The test compares complete records including padding. A typed copy of `MaybeUninit<T>` only guarantees
preservation of the non-padding bytes of `T`. The log therefore copies opaque byte arrays while retaining
the native field types, alignment and stride. The [device adapter](native/mfv3d_shader_abi.c) checks the
native layouts and Mesa parameter IDs at compile time.

## Device and frame counters

The [device workload](src/device_test.rs) in `//crates/graphics-v3d:device_test` runs the pinned
[Mesa probe](../../tests/graphics/BUILD.bazel) against the offline registers. Four threads each issue
256 probes for V3D 4.2. The workload checks compiler rejection and [cache teardown](src/device_test/compiler.rs),
then verifies V3D 7.1 revisions 7 through 10, mapping requests and the legacy allocator. Copied tables use Rust
callbacks for allocation, release and parameter queries. The native Mesa ioctl callback remains in the probe.

The [frame workload](src/device_test/counters.rs) checks 2,048 concurrent allocations and shadow hits, every
byte of the 632-byte frame and all 8,192 trace bytes. The expected totals, truncated names, flush callers
and trace strings follow the [original comparison](https://github.com/nikhil-pandey/pectin/blob/8d8e538c/tests/graphics/device_parity.c)
and [device implementation](https://github.com/nikhil-pandey/pectin/blob/8d8e538c/graphics/v3d/mfv3d_device.c).
Explicit padding in the Rust counters keeps the full record initialized. The [Rust event recorder](src/device_ffi.rs)
uses the same 160-byte buffer for the plug-in and for checks of oversized fields and embedded NUL bytes.

The [frame logger](src/device_ffi/frames.rs) shares the shader cache’s image lookup. It serializes thread
and process CPU samples separately from the counter producers. The native compiler build includes the
flag and log paths only with diagnostics enabled. The [report session](src/device/report.rs) still checks
the flag every 16 frames and stops writing after 20,000 lines.

## Fragment keys

The [shader workload](src/shader/tests.rs) in `//crates/graphics-v3d:device_test` checks all 97,020 cases
from the [original comparison](https://github.com/nikhil-pandey/pectin/blob/8d8e538c/tests/graphics/shader_parity.c).
It builds the expected bytes directly from the
[original format and blend mappings](https://github.com/nikhil-pandey/pectin/blob/8d8e538c/graphics/v3d/mfv3d_shader.c)
and checks the RGB10A2 clamp mask separately. The disk cache hashes all 296 bytes, including padding.
The [native checks](../../tests/graphics/job_packets.h) verify the field offsets against Mesa 26.3.2
and the [shader adapter](native/mfv3d_shader_abi.c) checks the format IDs against Mesa's generated enums.

## Compute dispatch

The [dispatch workload](src/device_test/compute.rs) follows the
[original inputs](https://github.com/nikhil-pandey/pectin/blob/820cc334/tests/graphics/compute_parity.c)
and [CSD reference](https://github.com/nikhil-pandey/pectin/blob/820cc334/tests/graphics/compute_reference.inc).
Its 651 calls include 638 submissions. It checks both scratch buffers, every uniform page, queue registers,
buffer order, synchronization masks and byte totals. Dispatches follow the device workload in
`//crates/graphics-v3d:device_test` because both reset the same process-wide counters.

The [expected texture and sampler records](src/device_test/compute_packets.rs) follow Mesa 26.3.2
`src/broadcom/cle/v3d_packet.xml` and `src/broadcom/vulkan/v3dvx_device.c`.
The [host declarations](../../tests/graphics/job_packets.h) check their layouts and publish the addresses of
the generated V3D 7.1 packers. The reference also uses Mesa's workgroup selection and the existing UIF padding query.
See the [Mesa license](../../third_party/licenses/mesa.txt).

## Mesa packet bindings

The [build tool](test_support/packet_bindings.rs) reads the V3D 7.1 packer header generated from Mesa 26.3.2
`src/broadcom/cle/v3d_packet.xml`. Bazel builds `//crates/graphics-v3d:mesa_packets` from `@mesa//:job_packets`
for the comparison workloads. The generated [Rust records](src/device_test/packets.rs) call the packers
directly. The [host declarations](../../tests/graphics/job_packets.h) expose the addresses of the original
inline functions when compiling Mesa's `src/broadcom/common/v3d_device_info.c`. Both languages check the size,
alignment and field offsets of every record. Packet defaults retain the native opcodes and sub-IDs.
The comparison supplies resolved GPU addresses and checks buffer residency separately.

The [test build](../../third_party/mesa/mesa.BUILD.bazel) extracts Mesa 26.3.2's integer and fixed-point
packers from `src/util/bitpack_helpers.h` with their dependencies in `src/util/macros.h` and `src/util/u_math.h`.
It preserves each source notice. Rust also checks the fixture's exact LOD increments, zero bias and viewport
range before invoking the packers. The generated files stay in Bazel's output tree.
See the [Mesa license](../../third_party/licenses/mesa.txt).

## Draw commands

The [draw workload](src/device_test/draw.rs) in `//crates/graphics-v3d:device_test` follows the
[original inputs](https://github.com/nikhil-pandey/pectin/blob/cbfb63c9/tests/graphics/draw_parity.c)
and [draw encoder](https://github.com/nikhil-pandey/pectin/blob/cbfb63c9/graphics/v3d/mfv3d_job.c).
It checks 1,838 encodings, including two draws for each of 512 combinations, both shader record revisions,
inline and extended uniforms, command buffer limits, missing bindings and incompatible pipelines.
The [binning](src/device_test/draw_binning.rs) and [indirect](src/device_test/draw_records.rs) references
use Mesa's packers. The workload compares both complete mappings, including partially written lists and
untouched bytes, plus preflight counts, buffer order, bounds and counter state. The workload supplies
independent Mesa records to the production [stage metadata reader](src/job_ffi/draw.rs).

## Image layout and texture transfers

The [layout workload](src/device_test/layout.rs) follows the [original format and transfer cases](https://github.com/nikhil-pandey/pectin/blob/948b6424/tests/graphics/job_parity.c)
and [native reference](https://github.com/nikhil-pandey/pectin/blob/948b6424/tests/graphics/job_reference.inc).
It checks 4,096 binary16 inputs, 66,248 mip layouts and 509,214 TFU requests. Independent format tables and
Mesa's inline microtile dimensions determine the expected sizes, strides, UIF padding and addresses. It compares
every mip and submission word, including untouched words on refusal. Each transfer drains the frame counters
to check both synchronized and skipped bytes. The workload shares the same Rust operations as the compiler's
[mip-cache check](../graphics-compiler/src/pass_ffi/mip_cache.rs) and the standalone TFU fixture.

## Supertile coverage and submissions

The [coverage workload](src/device_test/coverage.rs) compares the original [grid](https://github.com/nikhil-pandey/pectin/blob/83634774/graphics/v3d/grid.h)
and [job cases](https://github.com/nikhil-pandey/pectin/blob/83634774/tests/graphics/job_parity.c).
It checks all 256 × 256 input pairs with both budgets and computes pixel intersections for 20 combinations of
frame size and tile width. It verifies copy bounds, both coverage masks, part merges, the two command-space
limits, depth attachment, buffer aliases and pool cleanup. Two 64-buffer submissions check the complete
568-byte record and combined synchronization totals. The [fixed-function workload](../graphics-metal/src/fixed_test/draw.rs)
also uses the layout crate directly. Native packet writers still use the grid record.

## Render lists

The [render workload](src/device_test/render.rs) follows the
[job inputs](https://github.com/nikhil-pandey/pectin/blob/da5541d7/tests/graphics/job_parity.c) and
[reference encoder](https://github.com/nikhil-pandey/pectin/blob/da5541d7/tests/graphics/job_reference.inc).
It checks 416 completions and five rejected setups, including a called sublist, pooled storage reuse,
multisample resolves, layered depth and stencil, sparse tiles, copies and three list overflows.
Independent [clear conversions](src/device_test/render_clear.rs) and
[packet sequences](src/device_test/render_packets.rs) use Mesa's tile sizing and V3D 7.1 packers.
The workload checks the three command lists, buffer order, upload lengths, synchronization totals and
all 568 submission bytes, including the zeroed output on failure.

## Queue ordering

The [queue workload](src/iokit/sys/tests.rs) in `//crates/graphics-v3d:iokit_test` ports the
[scripted kernel](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/graphics/test_queue.c).
The test calls the [Rust client](src/iokit.rs) directly and intercepts the two IOKit methods after
the client selects a method and packs its arguments. It retains the pthread locks, clocks and performance
counters. The [device adapter](native/mfv3d_shader_abi.c) checks the selectors, fault codes, native layouts,
clock identifiers and mutex storage. [Rust](src/device_ffi.rs) supplies the process-lifetime locks and
reads the monotonic clock for the client and MFCS workload. The Darwin device timer still uses raw uptime
because the two clocks account for sleep differently.

The script checks render and copy ordering, CPU synchronization, writer eviction, queue retries, timeouts
and fault reporting. A second thread completes a display timeout during a writer's fault lookup. The
writer still reports the original page fault. The test needs no GPU or IOKit framework.

## Shader diagnostics

The [reporter](src/shader/mesa/report.rs) follows the Pectin
[shader adapter](native/mfv3d_shader_abi.c) at `1d9bf3dc`. It prints the instruction hash before upload
and the shader log after the upload attempt. The native diagnostic setting still selects the extra
`QSTATS` line and flush. The [QPU interface](src/qpu.rs) calls Mesa's unpacker with a checked
92-byte instruction record. Rust reads only the active arm of its union, following the
[original projection](https://github.com/nikhil-pandey/pectin/blob/d0df7ac9/crates/graphics-v3d/native/mfv3d_shader_abi.c)
for ALU operations and branches.
Rust keeps the original word index, totals the instruction classes, records first use
and prints the uniforms. Each disassembly string goes back to Mesa's allocator after printing.
The compiler lends its optional log to Mesa's synchronous debug callback.

Mesa 26.3.2's `src/broadcom/qpu/qpu_pack.c` initializes signal fields only for ALU instructions.
The old fragment logger examined those fields after a successful branch decode. Rust skips
signal reads on branches, keeping their instruction indices in the log. This correction affects diagnostic
counts and positions only. It leaves generated code, shader identity and cache contents unchanged.

## Device and program records

The [Rust records](src/abi.rs) follow Mesa 26.3.2 `src/broadcom/common/v3d_device_info.h` and
`src/broadcom/compiler/v3d_compiler.h`. The [device](native/mfv3d_shader_abi.c) and
[program layout](native/program_layout.h) checks cover the 36-byte device record, 24-byte uniform list and
56-byte program prefix. The full vertex, geometry, fragment and compute records occupy 344, 152, 168
and 72 bytes respectively. Both languages check sizes, alignments and field offsets. Unused ranges
remain opaque. Every input slot and uniform array stays with its owner.

Device initialization still accepts V3D 7.1 only. Draw index records start at revision 10. Compute
dispatch uses exact batch counts from revision 6 and the count minus one on earlier revisions.
Tile setup reads the CLE prefetch distance in bytes. Render and compute spill sizing use the QPU count
in the same device. The restored shader cache reconstructs both uniform pointers before any draw reads
them. Rust borrows the active program records for draw encoding, input prediction and shader reporting.

The [cache owner](src/shader/sys.rs) gets the loaded image UUID from dyld. The mutex and condition
stay in one allocation until the last compiler returns and the serial writer drains. A failed writer
queue leaves the memory cache available. The [SDK checks](native/mfv3d_shader_abi.c) cover the Mach-O
header, pthread storage and utility queue attributes. The Linux comparison supplies its image and
dispatch operations through header macros.

[Cache files](src/shader/files.rs) use the SDK’s inode functions. The Intel slice calls the Darwin
`$INODE64` symbols and the Linux comparison calls glibc’s large-file symbols. The native headers supply
file flags, `stat` and directory entry offsets and check field widths. Rust checks ownership and permissions
on the original directory entry and opened descriptor. Trimming still skips symlinks and failed lookups.

The [layer geometry pass](src/shader/nir/geometry.rs) moves the vertex shader's layer output to the
highest free generic varying. It forwards other outputs in declaration order and restores the flat
layer output once per vertex. Odd triangles in a strip take the layer from input 1. Other primitives
use input 0. The [builder storage](src/shader/builder.rs) is shared with offline shader construction.
The [variable walk](src/shader/nir/variables.rs) shares Mesa's declaration order across fragment input prediction,
layer forwarding and the compiler's output passes. The [native adapter](native/mfv3d_shader_abi.c) checks variable
offsets and exposes Mesa's inline GLSL accessors and generated builders. Rust supplies stream zero to
both geometry operations. The [pass driver](src/shader/nir/optimization.rs) uses Mesa's pass names and
the [shared validation hooks](src/shader/nir/traversal.rs) for every
[original V3D lowering call](https://github.com/nikhil-pandey/pectin/blob/e719208e/crates/graphics-v3d/native/mfv3d_shader_abi.c).
Mesa calls Rust directly for the varying slot count and half-precision width selection.

The [half conversion pass](src/shader/nir/half.rs) follows each use in Mesa list order, including repeated
operands of the same instruction. It skips branch conditions and filters exactness flags through the opcode table.
The [output rewrites](src/shader/nir/intrinsics.rs) read the first source and use Mesa's generated accessors for
its target, component and mask. Both passes preserve the [original traversal and builder order](https://github.com/nikhil-pandey/pectin/blob/ad9fce62/crates/graphics-v3d/native/mfv3d_shader_abi.c).

V3D and the [Metal compiler](../graphics-compiler/src/nir_ffi.rs) share a [checked shader prefix](src/shader/nir.rs).
The stage, workgroup dimensions, shared-memory flags and output mask follow the
[original preparation order](https://github.com/nikhil-pandey/pectin/blob/f3b5c03d/crates/graphics-v3d/native/mfv3d_shader_abi.c).
Input locations are assigned before outputs. Compute shaders with a fixed, nonzero workgroup size round
nonempty shared storage to 16 bytes before Mesa emits the GPU clear.

The [XR clear conversion](src/job_ffi/finish.rs) preserves the rounding in
[the native implementation](https://github.com/nikhil-pandey/pectin/blob/fb070438/crates/graphics-v3d/native/mfv3d_job_abi.c)
at `fb070438`. ARM64 uses one fused multiply-add
for `value * 510 + 384`. Intel rounds the product and sum separately. Both then add 0.5 before conversion.
The two forms can yield different codes at half steps. The [RGB9E5 packer](src/job/rgb9e5.rs)
preserves Mesa's unsigned clamps, shared exponent carry and upward rounding at half steps.
The [host workload](src/device_test/render_clear.rs) uses the original Mesa inline packer for its expected words.

### Existing diagnostic concurrency concern

With `MF_DUMP_NIR` enabled, [Mesa 26.3.2](../../third_party/mesa/build.sh) refreshes the process-wide
`v3d_mesa_debug` value in `src/broadcom/common/v3d_debug.c`. This non-atomic write can coincide with reads
by other compiler workers. The native adapter retains the existing debug readout. The shader port leaves
this separate synchronization issue open.

## Native consumers

The [offline command lists](src/command_list.rs) cover clear, a textured quad, multisample resolve,
layered rendering, point size, depth bias and sampler state. The [staged pipeline inputs](src/command_list/quad.rs)
use Rust compilation directly, including separate fragment and vertex stages. The shared
[decoder](src/decoder.rs) preserves the [original validator](https://github.com/nikhil-pandey/pectin/blob/ddd41393/tests/graphics/command_decoder.c).
It checks [packet order and buffer residency](src/decoder/lists.rs) and walks
[QPU instructions, uniforms and texture state](src/decoder/shader.rs) independently of the encoder.
The [Mesa interface](src/decoder/mesa.rs) registers the job buffers and writes CLIF using the seven
initialized command and tile fields. The [native adapter](native/decoder_abi.c) checks the external
layouts and exposes Mesa's generated packet unpackers. [Rust](src/decoder/unpack.rs) selects the packet
and reads the checked fields from each unpacked record, preserving the bits of the depth limits and
sampler LODs. The decoder and byte-dot workload share the QPU interface with the reporter and apply
their own checks to each instruction.
Metal and the offline workloads [copy UIF regions](src/tiling.rs) through Mesa. Stencil transfers use
one byte per sample and the actual region origin. The diagnostic copies a whole four-byte image.
The offline TFU records the submission. Mesa tiles
the pixels before any draw reads them, as in the C workload at `80058580`.

The [prepared shader workload](src/shader/nir/prepared_test.rs) counts misses in the same Rust
closure that runs each preparation pass. It compares serialized fragments across two devices,
overwrites seven bytes at payload offset eight and checks the repaired shader.
The [NIR serializer](src/shader/serialization.rs) transfers Mesa's detached buffer to the same
owner used by the shader cache. The AIR survey and compiler comparisons borrow those bytes before
releasing the buffer. Cache hits and newly prepared shaders both deserialize with the original
shader's compiler options before replacing its contents.
The [V3D builder](src/shader/builder.rs), [AIR builder](../graphics-air/src/nir/builder.rs) and
[cached templates](../graphics-compiler/src/render_ffi/translation/storage.rs) all borrow the
[same V3D 7.1 options](../../graphics/v3d/nir_options.h). The
[original lookup](https://github.com/nikhil-pandey/pectin/blob/ad388c55/crates/graphics-v3d/native/mfv3d_shader_abi.c)
used that record for every device.

The compute case clones its NIR before either copy is prepared. The [shared builder](src/nir_builder.rs)
creates Mesa shader roots directly for this workload, the offline command lists, byte-dot selection and
the GPU diagnostic. Rust selects each workgroup size, varying location and interpolation mode.
The diagnostic and command lists share the float4 sampler. The command-list workload checks the
explicit level on a detached texture instruction before any lowering.
The [native fixture](native/fixture_abi.c) checks the returned builder and the index records passed by
value to Mesa's generated buffer and barrier operations. Shader validation uses the same flags as the driver.

The [packed byte-dot workload](src/byte_dot.rs) builds the 28 selection cases and checks the three
scheduled signedness modes against the uploaded instructions. The [instruction walk](src/shader/nir/traversal.rs)
calls the [patched fold](../../third_party/mesa/compat/include/pectin_packed_dot.h) on each ALU instruction
and preserves control flow, as in the [original fixture](https://github.com/nikhil-pandey/pectin/blob/764e1c99/crates/graphics-v3d/native/fixture_abi.c).
The [interval workload](src/register_intervals.rs) compares the patched register allocator with
an independent pairwise overlap check. Rust supplies the live ranges, reads the graph's dense table
pointer and counts neighbors after each resize. The [Mesa fixture](native/fixture_abi.c) checks those
private layouts and includes Mesa's patched allocator sources to expose two file-local functions.
Neither workload is linked into the driver.

The renderer, GPU diagnostic and comparison workloads call the Rust device, queue and job operations
directly. The [native adapter](native/mfv3d_shader_abi.c) checks the shared layouts in the renderer and in
standalone device and queue builds. The Rust archive exposes typed Metal heap, window and specialization
trace recorders, the compiler and plug-in frame counters and the ioctl hook for Mesa's
[DRM compatibility header](../../third_party/mesa/compat/include/xf86drm.h).
