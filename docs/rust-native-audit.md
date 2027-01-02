# Native code in graphics, media, tools and crate adapters

Through `3e51b0ea` the [Metal storage and display changes](rust-migration.md#sensors-clocks-and-metal-fixtures)
removed the display mapping, inline data and texture headers. Hosted clients call Rust fixtures directly.
The real display path calls IOKit. The device still needs Objective-C ARC and the full Metal SDK.

At `f93565da` the [provider class records](../crates/hevc-videotoolbox/src/provider_ffi/classes.rs)
matched the original provider's ten base and eleven decoder words on both Darwin targets. The comparison
used the pinned WebKit headers with reduced framework declarations. The 13 literals matched, including the
system log format. Both hosted Mach-O binaries linked with an initializer. The framework fixture retains
independent class prefixes. At `9e4bc1b8` the Linux software decoder stopped shadowing the VideoToolbox
header. [Timing and status checks](../crates/hevc-videotoolbox/src/software.rs) now build directly in Rust.
The full SDK still owns the platform declarations, CFSTR and os_log macro expansion.

From `5c3e0bb2` through `7b1258d1` the [fixed renderer](../crates/graphics-metal/src/fixed_renderer.rs)
moved stage configuration, buffer submission, passes, textures, geometry and mesh handling into Rust.
The [fixture](../crates/graphics-metal/src/fixed_test/resources.rs) now supplies Rust functions directly.
The [desktop batch](../crates/graphics-metal/src/fixed_desktop.rs) followed at `f481b7f9`. The host builds
retain checked Mesa writers. Darwin device links still require IOKit for actual GPU access.

Through `a5fffc73` the [compiler](../crates/graphics-compiler/README.md) owns draw encoding, the stride
observation in the comparison fixture, pending queues, worker lifetime and diagnostics. Clang still checks
shared layouts and supplies Mesa inline addresses. Both Darwin architectures linked the production and
comparison paths. The [fixed shader workload](../crates/graphics-metal/src/fixed_test/draw.rs) dropped its
C SAXPY adapter, and six builders use the checked Mesa instruction layouts. The Linux ARM64 comparison
linked with sanitizers. These are compile and link checks only.

At `72ed3a90` the [tiling operations](../crates/graphics-v3d/src/tiling.rs) serve Metal and diagnostics.
The [decoder](../crates/graphics-v3d/src/decoder/unpack.rs) reads 19 independent generated Mesa records
using checked layouts. The compiler fixtures read clip and variant fields directly. Shader file operations
retained all nine platform-specific libc imports in Linux ARM64 and both Darwin objects.

At `9c0f78a4` Rust owns the [V3D trace records](../crates/graphics-v3d/src/device_ffi.rs),
[writer lifetime](../crates/graphics-v3d/src/shader/sys.rs) and
[compositor locks](../crates/graphics-compositor/src/locks.rs). The V3D fixture ports at `2d04d93a`
and `8a733429` construct instructions, textures and register allocation inputs directly. Mesa inline
addresses and header layout assertions still require native compilation. Both Darwin object builds import
three typed trace functions with diagnostics enabled and none with diagnostics disabled. The object checks
omitted two unsupported selector-stub flags. Full Metal integration remains open.

At `78de17a`, three mixed C files supply **464 definitions** to the graphics build.
[air2nir.c](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c), [mfcs.c](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) and
[mfws.c](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/compositor/mfws.c) all call Rust. They also implement parts of shader translation,
rendering and composition. The [38-path migration map](rust-migration.md#migration-order-and-file-map) tracks the
switch to Rust in each path. It cannot tell us which functions remain.

Since this snapshot, [V3D and Metal](rust-migration.md#integration-and-test-record) have switched to the same
Rust grid calculation. Metal uses Rust for texture allocation, descriptor checks and texture views.
[Surface damage](../crates/graphics-compositor/src/damage.rs) now runs under the caller’s lock.
The [transfer planner](../crates/graphics-metal/README.md#texture-transfers)
checks blit regions, strides and mip selection. [Render-pass setup](../crates/graphics-metal/README.md#application-render-pass-attachments)
now selects images and initial store and resolve actions, checks sample counts and bounds the render area.
The [Metal device](#metal-headers) also calls Rust for late stores and WindowServer draw decisions.
At `dcb8082b` the [EL1 adapter](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/kernel-el1/native/el1_bindings.c) became a set of
comparison checks. The [production linker](../kernel/translation/el1.py) takes the Rust object and
five assembly sources. The host converter uses [libc](../crates/tools-cpu-translate/src/ffi.rs) directly.
Both C files remain at their original paths.
At `bea2754e` the [V3D coverage queries](../crates/graphics-v3d/src/job_ffi/render.rs) also compile
for the hosted test configuration. Only standalone builds and tests expose those names. The
[C fixture](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tests/graphics/job_parity.c) still consumes both.

The tables retain the counts at `78de17a` for macOS 27.2.1 (26B131). See the
[current comparison consumers](#current-comparison-consumers),
[host integration after `3d268fa`](rust-migration.md#host-integration-after-3d268fa),
[storage, networking and graphics after `fb64a6e`](rust-migration.md#storage-networking-and-graphics-after-fb64a6e)
and [graphics layout and display inputs](rust-migration.md#graphics-layout-and-display-inputs) for later changes.
The [current interfaces](rust-ffi.md#current-interfaces) track calls across the native boundary.
Defer the [final Pi pass](rust-migration.md#final-pi-verification) until the code migration and host integration
are complete. Keep hardware-dependent retirement open.

## V3D lowering and decoding

At `d0df7ac9` [Rust](../crates/graphics-v3d/src/shader/nir/optimization.rs) drives 14 Mesa lowering
passes, retaining validation, pass order and the slot count and width callbacks. The [geometry
builder](../crates/graphics-v3d/src/shader/nir/geometry.rs) supplies stream zero directly.
At `ad388c55` the [QPU reader](../crates/graphics-v3d/src/qpu.rs) projects only the arm initialized by
the Mesa unpacker. At `764e1c99` the immutable options pointer replaces `mf_nir_options`, eliminating
unused device arguments across AIR, V3D, compiler, compositor and GPU workloads. Linux ARM64 Mesa
comparisons and Intel and ARM64 Darwin cross-links covered these changes. GPU execution remains open.

## Compositor state and AIR instructions

At `87efd6a6` [draw statistics](../crates/graphics-compositor/src/runtime/draws.rs) moved to Rust.
Both native recording sites run outside the compositor mutex. Relaxed counters preserve the unlocked
path without a Rust data race. Concurrent reports remain approximate. One interval winner samples
the counters. At `3be84c0a` [stationary storage](../crates/graphics-compositor/src/entry_ffi/storage.rs)
replaced 16 private headers. The SDK still supplies the pthread initializer. Mesa inline operations,
unwritten mapping access and native caller capture still have native clients. At `1e5423d8` Linux
stream synchronization uses [POSIX operations](../crates/graphics-compositor/src/stream_ffi/linux.rs)
without the dispatch, Mach and unfair-lock emulation headers.

From `78b49273` through `ad9fce62` [AIR](../crates/graphics-air/src/nir/) moved fixture ownership,
serialization, private and SSBO stores, memory, OpenCL dimensions, reductions, atomic operations
and packed texture fields into Rust. The [sampler](../crates/graphics-compiler/src/sampling_nir/instruction.rs)
shares the component getter. Three Clang layout dumps agreed on the pinned Mesa fields. The remaining
AIR C function expands `NIR_PASS`. The adapter also retains compile-time checks and inline addresses.
Seven standalone links passed on Linux ARM64 and both Darwin architectures.

## Shader traversal and output damage

At `02ac6cfa` the [workgroup fixture](../crates/graphics-compiler/src/pipeline_test/partial_groups/mesa.rs)
walks blocks, phi nodes, barriers and atomics without six native graph visitors. At `9116ad37` direct
pass and draw calls replaced the variant and creation tables. At `6d8e3a70` [AIR traversal](../crates/graphics-air/src/nir/instruction.rs)
preserves Mesa 26.3.2 function order, skips declarations and saves each successor before replacing
the current instruction. The module and unordered probes share this traversal. Six standalone
workloads linked on Linux ARM64 and both Darwin targets, including the LLVM cleanup adapter.

At `79e240bf` the [compositor](../crates/graphics-compositor/src/damage_ffi.rs) owns the shared damage
table. The [compiler](../crates/graphics-compiler/src/pass_ffi/pending.rs) calls its Rust region method.
Metal retains the same descriptor layout, unfair lock and strided vertex input. The Apple SDK lock
initializer remains in `stream_abi.c`. Both Darwin architectures linked production, shared, MFCS,
mip and split configurations. The Objective-C object check resolved the damage symbols but lacked
the production selector-stub options. Full macOS integration and runtime comparisons remain open.

At `6583b29e` the [color fixture](../crates/graphics-compositor/src/color_nir/texture.rs) constructs
texture and tile-buffer instructions independently. Four function bodies left `compositor_abi.c`.
Pinned Mesa inline addresses and layout checks remain. The Linux ARM64 sanitizer link and both
Darwin builds covered the standalone fixture.

## NIR operations and variables

At `fb62514e` the [shared optimization dispatch](../crates/graphics-v3d/src/shader/nir/optimization.rs)
replaced the native compute and fragment switches. At `59a2309a` the
[variable walks](../crates/graphics-v3d/src/shader/nir/variables.rs) replaced the native cursor and
four exports. Template operations call Rust directly. At `a0a00731` the
[attribute builder](../crates/graphics-compiler/src/render_ffi/variants/attributes.rs) removed twelve
callbacks and the per-job builder. At `6e7a21cc` [render instructions](../crates/graphics-compiler/src/render_ffi/variants/instructions.rs)
replaced the second pass header. Independent reference arithmetic remains in the comparison target.
The production and attribute programs linked on both Darwin architectures. The Linux ARM64 links
included the compiler harness and the pinned Mesa attribute, pipeline and coarsening workloads.
At `b4e4770e` the [attribute comparison](../crates/graphics-compiler/src/render_ffi/variants/attribute_test.rs)
kept all 808 scheduled cases while replacing thirteen native graph helpers. Both Darwin architectures
and the Linux ARM64 comparison linked.

## NIR operands and render workers

At `3d660477` [Rust](../crates/graphics-v3d/src/shader/nir/traversal.rs) saves instruction successors
before edits and retains Mesa debug validation. Both instruction and intrinsic visitors call Rust directly.
The external `nir_lower_bit_size` API still takes a width callback. [Thread startup](../crates/graphics-compiler/src/render_ffi/thread.rs),
QoS and waits moved alongside the Rust job owner. Seven traversal modes linked on both Darwin architectures,
plus four Linux Mesa and LLVM modes. Both Darwin debug objects still import the Mesa validation hooks.

At `32be37be` the 144-byte cursor and compute operation table left the build. Rust owns fragment cloning
and specialization, retaining the production threshold of 250 and the fixture threshold of zero.
Mesa still applies pass validation and metadata changes. At `9cf326c0` the
[operand walk](../crates/graphics-compiler/src/coarsen_ffi/edges.rs) follows the pinned Mesa 26.3.2 order
across all ten instruction kinds without a source callback. At `efbc9121` [render jobs](../crates/graphics-compiler/src/render_ffi.rs)
shrank from 600 to 232 bytes as Rust took over setup, prediction, bindings, joins and timing.
Both Darwin architectures linked production and comparison variants. Linux ARM64 used pinned Mesa
and LLVM stubs for the compiler and pipeline links. The thread configuration fixture requires Darwin.

## Workgroup traversal and render jobs

From `d0399064` through `6e2c7d1b` the workgroup table fell from 58 operations to seven. Rust collects
[SSA edges](../crates/graphics-compiler/src/coarsen_ffi/edges.rs), walks the
[control graph](../crates/graphics-compiler/src/coarsen_ffi/nodes.rs) and validates and reinserts
[extracted ranges](../crates/graphics-compiler/src/coarsen_ffi/ranges.rs). Mesa supplies the source
iterator and owns graph storage. The branch-end case now lives with the Rust workload.
At `05096f50` the last seven callbacks and the coarsening header were removed. Local and phi lowering
and pass invocation now use the [Rust workgroup module](../crates/graphics-compiler/src/coarsen_ffi.rs).
Pinned Mesa builds covered both Darwin architectures and the Linux ARM64 texture, coarsening and variant workloads.

At `511181db` the queue, worker and unsampled texture query moved into Rust. At `09e25606` the
[variant storage](../crates/graphics-compiler/src/render_ffi/pipeline.rs) gained matching size,
alignment and field checks on both sides. At `f692e58d` the
[draw poll](../crates/graphics-compiler/src/render_ffi/variants.rs) reads its bindings and translated
AIR records directly. It can enqueue a missing key without waiting for compilation. The priority
workload shares the platform thread type at `1f10978b`. Darwin production and specialized compiler
links covered both architectures, with the pinned Mesa pipeline and comparison links on Linux ARM64.

## Pipeline storage and AIR stage inputs

At `813ed293` [render pipeline storage](../crates/graphics-compiler/src/render_ffi/pipeline.rs)
moved into Rust. The checked glibc ARM64 mutex occupies 48 bytes and both Darwin mutexes occupy
64 bytes. All three condition variables occupy 48 bytes. The native layout checks cover the following
fields as well. Rust also owns compute requests, variants and [AIR stage inputs](../crates/graphics-compiler/src/render_ffi/translation/stages.rs).
At `99e1330a` and `50f55e45` the template and hoist headers left the build. Through `4caf9b7b` registry
and pipeline locking use the existing pthread storage directly. Both Darwin architectures and Linux
ARM64 linked the affected Mesa workloads. Thread behavior remains unverified.

## Render templates and compute passes

Through `6f63e730` direct Rust calls handle pipeline creation, cancellation, release, visibility counters,
render bounds and deferred flush traversal. The [template owner](../crates/graphics-compiler/src/render_ffi/translation/storage.rs)
uses the [V3D serializer](../crates/graphics-v3d/src/shader/serialization.rs). A failed serialization
retains the shader and its compiler options. Fragment remaps and [compute control flow](../crates/graphics-compiler/src/coarsen_ffi/passes.rs)
use Rust builders. This removes `fragment_pass.h`, `compute_pass.h` and the native template storage table.
Mesa-generated operations, NIR pass dispatch and SDK layout checks remain in the native compiler.
Both Darwin architectures linked the affected workloads. Runtime graph comparisons remain deferred.

## Mesa fixtures and shadow storage

[Shader fixtures](../crates/graphics-compiler/src/sampling_nir/fixture.rs) now own creation, cloning,
builtins, shared memory, barriers, arrays and teardown. The [resource scan](../crates/graphics-compiler/src/coarsen_ffi/analysis.rs)
traverses Mesa directly. The [pipeline probes](../crates/graphics-compiler/src/pipeline_test/nir.rs)
use the same checked layouts while keeping their independent assertions. Linux ARM64 harnesses linked
with Mesa and LLVM. The shared-size export still serves Metal.

The [queue](../crates/graphics-compiler/src/pass_ffi/pending.rs) owns the 15 pending slots. Only the
count has unlocked readers. The compiler mutex protects [shadow storage](../crates/graphics-compiler/src/shadow_ffi/storage.rs),
the job pools, acquisition, invalidation and release. The scripted mip workload still publishes its own
slots. Nine configurations linked on both Darwin architectures at the shadow storage milestone. No
workload executed.

## Texture instructions and render tickets

[Sampler primitives](../crates/graphics-compiler/src/sampling_nir/primitives.rs) replace the 98-operation
table. AIR and the compiler share the [texture instruction](../crates/graphics-air/src/nir/texture.rs).
[Rust lowering](../crates/graphics-compiler/src/sampling_nir/lower/intrinsic.rs) consumes checked Mesa
tags and inline functions from the target headers. The texture, coarsening, variant and attribute
fixtures linked with Mesa and LLVM. Both Darwin architectures compiled the production and diagnostic
selectors. The existing Mesa notices include the generated index helpers.

[Attachment handling](../crates/graphics-layout/src/transfer.rs) and [pass records](../crates/graphics-compiler/src/pass_ffi/record.rs)
serve the late store, split and mip paths. [Tickets](../crates/graphics-compiler/src/pass_ffi/pending/tickets.rs)
publish an outstanding reference before exposing a slot and retire it after reporting failure. The
pending wait, idle and drain exports and completion callback table are gone. Both Darwin architectures
linked production, depth, mip, shared and MFCS configurations. No render workload ran.

## Compositor, AIR and render submissions

At `6f4d644b` the [compositor](../crates/graphics-compositor/src/color_nir.rs) removed the 94-entry operation
table, the C header and test setup. Direct Mesa arithmetic, control flow and texture creation replaced the
corresponding AIR wrappers. The [slice table](../crates/graphics-air/src/nir/imageblock.rs) has 16 entries.
Independent Mesa names cover those formats plus the unsupported value. At `7ab99046` both Darwin
architectures lost 22 unused V3D exports without removing any imported name. The
[completion path](../crates/graphics-compiler/src/pass_ffi/finish.rs) uses typed command storage, the real
queue, the compiler mutex and direct split handling. Eight compiler configurations linked per architecture.
The subsequent `40c47d14` and `71fa671e` ports removed the imageblock wrappers, pass creation and abort
callbacks and two mip helpers. Native Mesa metadata and the independent pre-optimization reference still
need review.

## Mesa packets, AIR interfaces and HEVC layouts

At `a7a38fee` the [packet header](../tests/graphics/job_packets.h) supplies 69 original packer addresses
and six scalar helper addresses to the Rust fixture. The [test build](../third_party/mesa/mesa.BUILD.bazel)
extracts the pinned helpers with their notices. All three device profiles built. Clang and the Rust
workload linked on Linux and both Darwin partial links resolved the project symbols.

The [AIR interface](../crates/graphics-air/src/nir/interface.rs) replaces the entry adapter.
[Graph access](../crates/graphics-air/src/llvm/graph.rs) checks table allocation before entering Mesa
or writing a block. It preserves termination for required allocations and skips absent phi predecessors.
The [LLVM pass](../graphics/compiler/air2nir_passes.cpp) checks the C discriminants. Creation and dispatch
use the direct Rust compiler interfaces. Both Darwin architectures linked with external dynamic lookup.

The [HEVC layout generator](../crates/hevc-videotoolbox/test_support/layout.rs) retains the target
pthread initializer for comparison with the resolver. Linux data and relocations matched the earlier objects.
The local Darwin sysroot lacked IOKit and VideoToolbox framework headers. With the repository's framework
declarations and Darwin pthread headers, both replacement objects were byte-identical to their predecessors
for ARM64 and Intel. Verification with the frameworks in a complete Apple SDK remains open.

## Builders and compiler state

At `d9791e32` dropping `rings.h`, `validation.h`, `geometry.h` and `stage.h` preserved identical compositor
libraries in all four Darwin builds. The renderer source list followed at `3ed04540`.
The [Metal builder](../crates/graphics-metal/src/nir.rs) and [AIR primitives](../crates/graphics-air/src/nir/primitives.rs)
use 26 and 15 verified Mesa ALU opcode values respectively. Packed fields and generated inline operations still
need the native headers. The [RGB9E5 packer](../crates/graphics-v3d/src/job/rgb9e5.rs) preserves the Mesa
bit clamps, exponent carry and tie handling. The original reference remains a test-only input.
The [Mesa runtime notices](../third_party/licenses/mesa-runtime.txt) contain the header authors' credits.
Packaged notice execution and signed bundle verification remain open.

The [compiler](../crates/graphics-compiler/src/compiler_ffi/startup.rs) locks the original stationary device
and owns cache setup. Both Darwin layouts place the program at byte 576 of a 696-byte variant. The pipeline
occupies 896 bytes. Production, configuration, capture and variant links had no unresolved project symbols
at `be58736a`. The variant workload retains its independent cache order.

## Compiler client and compositor interfaces

At `b8243b0d` [the Rust client](../crates/graphics-compiler/src/mfcs_test.rs) took over the remaining
QuartzCore comparisons and the compiler test archive lost its final C consumer. The production build
no longer publishes six comparison-only names. Four links covered Intel and ARM64 Darwin with and
without diagnostics. They used dynamic lookup for the external SDK and Mesa interfaces.

The [geometry pass](../crates/graphics-v3d/src/shader/nir/geometry.rs) preserves the 64-entry limit,
provoking vertex and forwarding order. Rust calls Mesa's bit-size pass with a private width callback
in [half.rs](../crates/graphics-v3d/src/shader/nir/half.rs). The
[compositor](../crates/graphics-compositor/src/flight_ffi.rs) uses the V3D wait and status interfaces
directly. It retains the native mutex storage, first environment byte and per-read clock truncation.
At `9325baf2` the switch path appeared only in diagnostic links on both Darwin architectures.
The Darwin extended file-open symbol and variadic logger remain external interfaces.

## Window, compiler and decoder workloads

At `b0d1f0e1` the [window workload](../crates/graphics-compositor/src/drawing_ffi/window.rs)
replaced `test_mfws.c` and eleven comparison exports. The 79 cases in ten tables retain sparse edits
in the 2048 × 1408 capture, HDR, distance fields, asynchronous dependencies, four and sixteen taps,
packed and two-plane video, x420 and invalid ranges. All three Linux sanitizer links and both Darwin
architecture links had one main and no project imports left. The Darwin links used dynamic lookup
for external interfaces. These checks establish linkage only.

The [compiler cases](../crates/graphics-compiler/src/mfcs_test.rs) keep the original random stream,
capture order, both render replay orders, barriers, non-finite bit comparisons, the 257-layer rejection,
split MSAA passes and 22 sampler presets. Two unused size fields in the 32-byte sampling argument now
start at zero instead of carrying indeterminate bytes. Core Image replay picks the first matching
capture in byte order without spawning a shell. At `38f9115f` the
[WindowServer storm](../crates/graphics-compiler/src/mfcs_test/quartz/storm.rs) kept the application mode,
cancellation, pipeline status and Mach footprint checks with SDK assertions for both Darwin targets.

The [decoder](../crates/graphics-v3d/src/decoder.rs) returns errors and statistics directly to Rust.
Mesa's generated unpackers and verified bitfields remain native. The [QPU reader](../crates/graphics-v3d/src/qpu.rs)
uses 92 bytes aligned to four. The three [stage records](../crates/graphics-v3d/src/job/draw/records.rs)
use 344, 152 and 168 bytes aligned to eight. Independent C layout assertions remain. At `10bce2c9`
[serialization](../crates/graphics-v3d/src/shader/serialization.rs) moved to Rust with the original Mesa
options, memory ownership and cache behavior. The six Linux diagnostic links used Mesa, LLVM and platform
stubs. ARM64 Darwin links kept external lookup enabled and had no unresolved project symbols.

## Render checks and the window pixel reference

Through `4b020a27` the [compiler suite](../crates/graphics-compiler/BUILD.bazel) absorbed dispatch, render and
pass comparisons. The [coarsening reference](../crates/graphics-compiler/src/coarsen_ffi/reference/transform.rs)
operates on Mesa graphs. The [window reference](../crates/graphics-compositor/src/drawing_ffi/window/reference.rs)
retains separate scalar sampling and blend calculations. Rust cases call these directly. The remaining native
window cases still need their test-only entry points. Darwin workload links use platform dynamic lookup.
See the [file map](rust-migration.md#storage-gpu-and-graphics-comparisons) for build coverage.

## Compositor client and compiler references

The [compositor client](../crates/graphics-compositor/src/drawing_ffi/window.rs) preserves offline,
cold and warm cache modes, hardware options and the probe exit. It exercises the same wait predicate as the
queue, including an exempt alias followed by a CPU-visible alias and slots 63 and 64. Six clear cases,
three synchronization checks across two generations, mip bounds and BGRA8 and RGBA16F scanout comparisons now call Rust directly.
Validation reads only the published command fields before buffer reuse. The C draw vectors remain linked.
Both revisions built in three ARM64 Linux profiles with sanitized native objects and local Mesa and LLVM.
Both also linked for ARM64 and Intel Darwin with platform lookup and no unresolved project symbols.

The [split client](../crates/graphics-compiler/src/pipeline_test/split.rs) keeps 48 stencil draws with four
distinct texture allocations and 96 three-instance layered draws. It validates before recording reuse and
retains the first 64 validation logs and CLIF files. Hoist comparisons cover 9,450 shader pairs. Variant
comparisons retain 4,015 cases, cache failures and hits and all 65,536 format masks. A shared Rust builder
constructs 160 shaders across ten workgroup sizes, eight nested loop cases and 21 uniform checks.
The independent [scan](../crates/graphics-compiler/src/coarsen_ffi/analysis/reference.rs) and control-flow
walk still use a separate clone. The final workgroup transformation remains a native reference at `844f3439`.

Texture and shadow comparisons share a hosted Rust test target. The shadow vectors retain 7,200 pool
decisions, 12,480 cache plans, 20,160 view lookups, 2,520 mip stores and 202,752 job lookups.
The comparison archive still linked the native dispatch and pass consumers. No comparison ran.

## Texture operations and the shared queue

The `:texture_nir` archive dispatches on the existing executable names. Rust independently builds the
texel, sampling, TMU and imageblock references. The TMU comparison covers 2,245 shader pairs, both
rejection cases and 4,352 access configurations. The attribute workload compares 808 graphs, including
point size, stencil and XR. The mip cache comparison retains the 28 ASTC and ten ETC2 and EAC formats,
queued retirement, TFU addresses and copy deferral while a reader holds a pin. Mesa still supplies
private inline operations, serialization and validation.

The [shared-job scenarios](../crates/graphics-compiler/src/pipeline_test/shared/cases.rs) retain the two
clients on one simulated connection. The queue rechecks pending command lists on completion, detects
duplicate handles, and records render and texture copy order. It checks nine repeated pictures, 60 small
jobs, 40 shared passes, display copies, rejected submissions and recovery. The dedicated compiler archive
selects `:renderer_shared` in both renderer dependencies. Only that archive substitutes IOKit operations.

Linux ARM64 links used Mesa, LLVM, native sanitizer instrumentation and substitutes for platform calls.
The shared job archive linked in each profile and cross-linked on ARM64 and Intel Darwin with external
platform lookup. Attribute and mip workloads also cross-linked. Texture workloads built Darwin release
archives and instrumented adapters. The attribute runner selection added at `73cda322` gained its matching
Bazel target and adapter at `cedec7d2`. No shader comparison ran.

## Rendering workloads and shared jobs

At `74bc40ed` the final AIR reflection texture checks moved into Rust. LLVM layout checks moved to the
entry adapter at `41ae39be`. At `d685d46b` Rust records the 46 partial dispatches, including 16-lane
barriers, all three result vectors, and untouched positions in each 65,536-element range. The previous
`mf_compute_run` and submit shim are gone. The private capture in `parity.c` remains.

At `25ba7658` Rust constructs the seven offline V3D jobs, including layered, clipped, resolve and point
draws, and checks TFU layout, sampler fields, shader disassembly, truncated input and missing textures.
The Rust decoder accepts the 14 ASTC block sizes directly. Setup failures stop before touching uninitialized
job state. Mesa packet builders stay native. At `af085eaa` one Rust survey handles both original input
modes. It writes the same six artifacts, including the version 1 MFAP header and serialized NIR, and stops
on a failed begin, draw or end. LLVM transformations still use C++.

At `c908691f` Rust records six S8 moves, 27 combined transfers, two splits, layers, D16 and standalone
stencil. At `4f584496` the compiler calls the compositor's Rust join and submission functions in the
comparison archive. The [workload](../crates/graphics-compiler/src/pass_ffi/finish.rs) no longer registers
job callbacks. The independent retirement comparison still observes queue steps.

Local ARM64 Linux links used Mesa and LLVM with host substitutions for unavailable platform services.
The command list and shared jobs linked in three profiles. Partial groups, command lists, depth/stencil
and shared jobs cross-linked on ARM64 and Intel Darwin with external lookup for host dependencies.
The survey also built optimized Darwin archives. These checks did not run GPU commands or validate output.

## Compiler and preparation workloads

The [AIR references](../crates/graphics-air/src/nir/reflection.rs) compare nine imageblock modes, including
the unstructured shader, and keep separate arithmetic and SIMD expectations. Specialization, flow and
pointer comparisons use LLVM directly. The arithmetic reference checks the order and identity of operands,
including shared stores. The [clip workload](../crates/graphics-compiler/src/pipeline_test/clip.rs) also
takes the existing compiler lock before releasing two idle passes, as required by the Rust owner.

The [V3D workloads](../crates/graphics-v3d/README.md#native-consumers) include 64 trials with 128 temporaries
and a sparse graph beyond 8,192 nodes, 28 packed dot cases and three scheduled signedness modes. The
prepared-cache workload counts six preparation calls across uncached runs, reuse, damage and compute.
The [Mesa fixture](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/graphics/device_mesa.c) exposes inline or file-local operations in separate
test builds. Keep the same `NDEBUG` setting as the linked Mesa library for shader validation.

All three ARM64 Linux profiles linked the V3D workloads against Mesa with ASan and UBSan native adapters.
The compiler and AIR comparison links used LLVM and Mesa with host substitutes for platform services.
The ARM64 and Intel Darwin graphics cross-links allow external imports by dynamic lookup. No unresolved
Pectin imports remained. These link checks do not exercise disk repair, command submission or rendering.

## Fixed scene and module fixtures

At `698d70e2` the [packet and texture checks](../crates/graphics-metal/src/fixed_test/encoders.rs) use the
freestanding Mesa packers and shared BC and PVRTC decoders. Rust owns the five Apple GPU fingerprints,
4,096 blocks per BC format and both PVRTC widths. The unordered AIR comparison keeps the V3D optimizer.
At `d9e3ec39` the [tint workload](../crates/graphics-compositor/src/tint_test.rs) linked with the rebuilt
Rust standard library under both thread and address sanitizers. Both Darwin slices linked the fixture.
The separate Objective-C caller used dynamic lookup for IOKit.

At `36aaa3e2` Rust retained 12 integer kernels, two rounding kernels, 14 read cases and OpenCL checks.
The Linux link used LLVM 23, Mesa and the real pass adapter. At `74b0318d` and `b86840be` the compiler
fixtures kept the production and comparison selections separate. Both cross-links resolved Pectin symbols
with dynamic lookup for external libraries. Twelve focused Bazel targets built in all three profiles.
The reflection runner calls the remaining native comparisons until those sections move.

At `9a339f87` both Darwin architectures retained all 205 production Metal exports. The [Rust scene](../crates/graphics-metal/src/fixed_test/scene.rs)
and original C probe import the same nine IOKit names. The cross-link allowed only those names to be resolved
by the missing framework. The [normal build](../tests/pi/build-fixed.sh) still links IOKit and CoreFoundation.
Both mock and hardware archives built among seven focused Bazel targets in each profile. No scene or workload ran.

## Offline references and shared compiler

At `509ea608` the independent GPU reference retained 13 jobs and 11 programs. The Linux ARM64 binaries
linked Mesa and the IOKit mock with native sanitizers. ARM64 Darwin linked both diagnostics modes with dynamic
lookup for external libraries. The V3D cases at `83634774`, `da5541d7` and `19b4ae67` cover 4,096 signed half
values, 66,248 layouts, 509,214 transfers, 416 render lists and five setup refusals. The old job oracle and
backend target are gone. Linux sanitizer and both Darwin links passed.

At `ddac0463` the color reference retained the order of 2,624 operations. Seven native imports still provide
Mesa primitives. Linux linked the instrumented compositor separately. Instrumenting the V3D Rust archive
in the same supplementary link retained unresolved Darwin IOKit tables. Both Darwin slices compiled.

At `e221780c` 20 compiler fixtures and production shared the same C adapter. All 21 ARM64 objects retained
their undefined name sets. Normalizing Mesa source locations and restoring only the removed private scratch
fields and comparison layout in temporary preprocessed inputs reproduced the prior objects byte for byte.
Both Darwin architectures linked all 20 fixtures using dynamic lookup. At `7553c576` the Rust pass workload
exercised by those builds replaced the C pool driver. It checks eight sequential passes, 16 open at once,
refusal of the next one and recovery. All three Linux configurations and both Darwin links passed.

At `97cb1a9b` and `fde71bfa` the AIR block decoder and independent loop traversal share serialization with
the arithmetic fixture. At `a6b5d726` and `56068412` fixed Metal drawing and resource mocks moved to Rust.
The native comparison still uses the inline writers, generated program table and CommonCrypto. Both Darwin
architectures linked with the Rust IOKit mocks. The Pi comparison archive still exports the vertex entry.
At `f0c38987` AIR lowering retained all 62 float, 20 integer and 11 format rows, 107 operation names and
five pointer diagnostics. The four AIR workloads linked with the sanitized native adapter on Linux. Both
Darwin slices compiled. The [display case](../crates/graphics-metal/src/fixed_test/display.rs) linked for
both Darwin architectures using the local IOKit declarations and mocked calls.
These are build and static inspection results only.

## Shader and packet comparisons

At `4137c958` the standalone compositor dropped its alternate backend. The 86 production definitions and 68
imports stayed fixed. The compute reference contains 651 calls including 638 submissions. At `3f0d780c`
all 59 binary32 coefficients in nine [AIR reference tables](../crates/graphics-air/src/nir/math/reference/float.rs)
and [range reductions](../crates/graphics-air/src/nir/math/reference/trig.rs) matched `72311229`. Linux ARM64
linked default, sanitizer and optimized math fixtures with Mesa. ARM64 and Intel Darwin links resolved all
Pectin names but used dynamic lookup for platform and Mesa libraries.

At `ff327f39` the color driver selects 1,590 color, 365 texture, 465 stage, one vertex and 302 complete
fragment cases plus 192 opcode checks. The Linux sanitizer link included real Mesa. At `ec0c4894` the
vertex reference selected attributes and varyings independently. Both Darwin slices compiled.

At `948b6424` the draw workload covers 1,838 encodings, 512 two-draw inputs, 100 binning limits and 700
indirect limits. The [generator](../crates/graphics-v3d/test_support/packet_bindings.rs) imports field layouts
from the pinned Mesa header. Both sides check record layouts. Seven focused Bazel targets built, including
the remaining native job comparison. The Linux sanitizer and both Darwin draw links passed. No workload ran.

## Device and reflection workloads

January 2, 2027. The following evidence comes from local compilation, linking and static inspection.

- At `d25e6d4c` [Rust framework replies](../crates/hevc-videotoolbox/src/provider_test/framework.rs)
  supplied 28 named functions and eight key globals. The class, constructor and factory checks retain the
  [real SPI adapter](../crates/hevc-videotoolbox/native/provider_spi.c). The two Darwin comparison links
  used test declarations and a reduced SDK. Confirm the framework and signed bundle on macOS.
- At `2fb17044` [scripted LLVM](../crates/graphics-air/src/llvm/scripted.rs) replaced the native mock.
  The combined workload contains 277 reflection comparisons including 130 diagnostic capacities.
  The [assembled module fixture](https://github.com/nikhil-pandey/pectin/blob/800585803f207126a06aea142f9aa0c46bccb38a/tests/graphics/reflect/fixtures.c) linked on ARM64 and Intel Darwin.
  Dynamic lookup left 198 system, Mesa and LLVM names per slice, with no unresolved Pectin references.
- At `212e2eec` [Metal logging](../crates/graphics-metal/src/diagnostics.rs) kept the existing paths,
  permissions, lazy process checks and truncation. Relaxed atomics replace unsynchronized shared counters.
  Concurrent first writers close any redundant descriptor. Both architectures compiled the native device
  with and without diagnostics. The device used 203 and 205 Rust archive names respectively. The two extra
  calls select flag-file requests and blur consumers. No diagnostic writes were performed.
- At `eab17821` the [drawing workload](../crates/graphics-compositor/src/drawing/render_test.rs) replaced the
  final standalone C drawing comparison. Eleven fixture exports left the comparison archive. Both Darwin
  slices resolved the 62 Pectin names referenced by the inspected native compositor clients.
- At `db575946` [device checks](../crates/graphics-v3d/README.md#device-and-frame-counters) kept the actual Mesa
  device probe. The 632-byte performance record has explicit initialized padding. Through `820cc334`
  [shader cases](../crates/graphics-v3d/src/shader/tests.rs) construct independent 296-byte keys at checked
  Mesa offsets. Static review matched all 59 format entries and 18 logic operations. Default, sanitized and
  release links included the remaining compute, draw and job comparisons.
- At `b19981a9` the [compute texture workload](../crates/graphics-compiler/src/texture/access/tests.rs)
  uses the same masked handle selection as production. The Rust workload and the native texture comparison
  built in all three host profiles. At `4ccae234` [offline failures](../crates/graphics-v3d/src/offline_ffi/failures.rs)
  and a test clock replaced the native recovery workload. The Linux partial link resolved Pectin, V3D and
  NIR symbols. The macOS final executable still requires Apple frameworks and Mach.

## BC and decoder workloads through 7fe014b1

At `8d8e538c` the [scanout workload](../crates/graphics-compositor/src/scanout/tests.rs) preserves 288 cases
including damage timing, absent damage on failure, full V3D records and recovery after a failed draw.
The comparison archive dropped from 106 to 93 exports. Only drawing and geometry remain as native clients
of the standalone comparison group.

The [BC reference](../crates/graphics-air/src/bc_reference.rs) and [Rust recorder](../crates/graphics-air/src/bc_test.rs)
replace `air_bc.c` and the C recorder. Specializing the original source and both Rust builders for each format
and sign yielded 57, 56, 84, 43, 47, 81 and 89 calls. The normalized LLVM operands, immediate bits, dependencies
and return nodes matched. [Real Mesa serialization](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tests/graphics/test_bc_nir.c) uses the same inline
adapter for both builders. Its standalone inspection links resolved every project name on ARM64 and Intel Darwin.

[Compositor draw records](../crates/graphics-compositor/src/draw_plan/records_test.rs) check all 1,360 bytes.
The order and pool workloads retain 28,672 sequences, 1,024 pointer and overlap checks and 12,288 pool cases.
The private comparison archive went from 131 to 106 exports. Production retained 91 project definitions and
68 imports on both Mac architectures.

The HEVC decoder and driver dropped the duplicate front-end and wire headers. The kernel's four shared records
keep offset and size assertions on both sides. The [software mock](../crates/hevc-videotoolbox/src/software_test/framework.rs)
retains factory thread keys, packed callbacks, timing bytes and ownership expectations. Static checks verified
the twelve symbol lookups and comparisons. Cross-links used the repository's VideoToolbox declarations and
real Darwin pthread and clock headers. Full SDK compilation and runtime results remain pending.

## HEVC and compositor workloads through df9f083f

The [provider workload](../crates/hevc-videotoolbox/src/provider_test.rs) replaces the C provider and constructor
comparison with 22 independently derived report values, 192 plane bytes including padding and five registration
names. The [framework fixture](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/tests/hevc/provider_framework.c) checks native allocation, class records and
logging. The ELF link retained its initializer and nine lookup symbols. Real VideoToolbox registration, callbacks
and playback remain open.

[Compositor coverage](../crates/graphics-compositor/src/unit.rs) now includes batch and storage operations,
plane uploads, 1,667,952 stage and validation combinations, 98,352 pipeline keys, 4,121 cache calls and
98,304 parameter variants. The next three clients moved 2,400 publications, 119 pictures, 48 uploads,
338 receipt cases, 121 delimiters, 40 failures and 128 snapshots. [Receipt delivery](../crates/graphics-compositor/src/receipt_ffi.rs)
keeps the release store paired with the AIR owner's acquire load. These counts describe compiled cases.
The ten removed clients accounted for 38 comparison exports. Seven still linked at `df9f083f`. The Darwin
standalone compositor preserved 91 project definitions and 68 imports.

At `6c7d2658` the ARM64 and Intel renderer inspection links in both modes referenced 294 of 314 project names.
The restricted bundles exported only the principal device class. Dynamic lookup leaves Apple framework binding
and the full macOS build open.

## Metal and compositor workloads through 3af8a84c

The [Apple AIR checker](../crates/graphics-air/src/test_air_stitch.rs) reads the original capture format.
A Rust-only [inspection module](../crates/graphics-air/src/stitch/ffi/inspection.rs) replaces two C exports.
The system runtime still enters the executable through `main`. Capturing fresh data requires Metal on a Mac.

The [binary16 blend](../crates/graphics-metal/src/fragment/blend.rs) rounds each product and addition
at the original conversion points. The peak includes masked color components. The three component operations
and source-over predicate have [native rasterizer callers](../graphics/metal/device.m). The last
`PECTIN_METAL_RENDER_REFERENCE` branches and the fragment comparison selector are gone. The draw workload
still checks both grid variants and the [fixed Pi probe](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/pi/fixed.c) still uses the pass interface.
The inspection links resolved all 191 Metal-prefixed imports. Native display, draw and resource fixture links
used the existing IOKit declarations because the cross SDK lacks the framework. Neither device was exercised.

The [compositor unit target](../crates/graphics-compositor/src/unit.rs) checks picture eligibility, collisions,
ring reservations, pass scheduling and recovery directly. The comparison archive dropped four picture, two ring,
five scheduling and seven submission exports. The other 17 native compositor workloads linked on Linux ARM64
and both Darwin architectures. Their outstanding dependencies still require review.

## Decoder and graphics workloads through e74cdd40

[HEVC bitstream](../crates/hevc-bitstream/) owns the context emitter, 1,536 scalar context comparisons
and decoder state checks. The twelve scripted inputs retain all 214 bytes. CABAC still uses the shared
HM table. The native headers keep ABI layout checks. The [provider](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/tests/hevc/provider_reference.c)
compared the two remaining HEVC originals until `23f21195`.

[VideoToolbox](../crates/hevc-videotoolbox/) now owns the V3D client, software and guarded SAND workloads.
Keep the [native software mock](https://github.com/nikhil-pandey/pectin/blob/b1e39a75bf783c7daffacfa4320c67d1e6a874fc/tests/hevc/software_framework.c) for process symbol lookup and real
pthread callbacks. The macOS timing tool still needs the CoreVideo link. No timing or image comparison
has run since the move.

The [damage workload](../crates/graphics-compositor/src/damage_ffi/tests.rs) uses a private table and the
production geometry. It does not check the device lock. The [command stream](../crates/graphics-compositor/src/stream_ffi/tests.rs)
retains four recording threads and native lock and semaphore storage. The macOS graphics runner needs
`nightly-2026-12-21` with `rust-src` to rebuild the standard library for sanitizer instrumentation.
The Linux ARM64 TSan and ASan/UBSan links succeeded. The Darwin inspection links used Rust target
sanitizer runtimes. Native Xcode sanitizer links remain unverified.

[Integral image checks](../crates/graphics-metal/src/integral_ffi/tests.rs) and
[stitching](../crates/graphics-air/src/stitch/ffi/tests.rs) now live beside their Rust implementations.
The synthetic stitch workload keeps a native LLVM mock and independent expected metadata and reply records.
The remaining NIR and reflection comparisons still need their independent outputs.

## Source removal after 8b9bac3b

Through `93653ac9`, the [revised inventory](rust-migration.md#native-source-removal-and-direct-rust-workloads)
separates source removal from platform verification. Earlier comparisons refer to the revisions that supplied them.

- The compiler, renderer and graphics adapters lost 366 disabled blocks in 14 files, including
  [mfcs.c](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c). Preprocessing matched apart from whitespace and locations, including
  the generated V3D formats. The [device](../graphics/metal/device.m) lost another 3,970 lines of dormant code.
  Its preprocessed production source matched before moving texture operations.
- [Rust](../crates/graphics-metal/src/encoder.rs) now publishes textures, looks up their generations and
  retires matching pointers under the caller’s lock. The device still owns Objective-C retention and synchronization.
  [Record writes](../crates/graphics-metal/src/encoder_ffi.rs) must support unaligned destinations.
  [Vertex](../crates/graphics-metal/src/vertex_ffi/tests.rs) and
  [transfer](../crates/graphics-metal/src/transfer/tests.rs) workloads use the crate directly.
- [Offline V3D](../crates/graphics-v3d/src/offline_ffi/tests.rs) keeps byte-level comparisons.
  The [queue script](../crates/graphics-v3d/src/iokit/sys/tests.rs) exercises the IOKit boundary.
  [zstd stubs](../crates/graphics-air/src/zstd_stubs/tests.rs) keep their LLVM-facing exports.
  The [slice fixture](../crates/graphics-metal/src/slice/tests.rs) uses the 11 recorded SDK words.
  A future SDK bitfield change needs an explicit layout review.
- [HEVC commands](../crates/hevc-bitstream/src/commands.rs) and [layout](../crates/hevc-layout/src/lib.rs)
  replace the old command archive. The [engine workload](../crates/hevc-videotoolbox/src/engine/tests.rs)
  checks exact mapping counts as well as balanced releases. The kernel, software and provider comparisons
  remain separate at this revision.

## AIR storage and Metal surfaces after 0eccb923

The [build record](rust-migration.md#firmware-commands-driver-workers-and-iosurface-textures) covers ARM64
and Intel Darwin inspection links with both graphics diagnostic settings.

| Original operation | Rust implementation | Native responsibility |
| --- | --- | --- |
| [AIR translation](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c) | [Typed arena allocations](../crates/graphics-air/src/storage.rs), [phi destinations](../crates/graphics-air/src/air2nir/flow.rs) and [stage bindings](../crates/graphics-air/src/air2nir/interface/bindings.rs) | LLVM and Mesa objects, NIR constructors and arena allocation |
| [Resource scan](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) | [Intrinsic index source](../crates/graphics-compiler/src/compiler.rs) | [Mesa cursor](https://github.com/nikhil-pandey/pectin/blob/d222ae2891e86ef7a13910bee47f2d0695843040/crates/graphics-compiler/native/resource_pass.h) supplies the current instruction and reads the chosen operand before advancing |
| [Framebuffer](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/graphics/metal/renderer/display.h) and [presentation](../graphics/metal/device.m) | [Mode validation, CPU and GPU mapping readiness, change detection and aspect fit](../crates/graphics-metal/src/display.rs) | IOKit calls, map and unmap, retain objects and submit display jobs |
| [IOSurface textures](../graphics/metal/device.m) | [Padded x420 bounds, crop, alpha, chroma, component order, range and matrix](../crates/graphics-metal/src/texture/iosurface.rs) | Retain and lock surfaces, read plane descriptors and matrix values, publish pointers, rate-limit diagnostics and release objects |

The Metal texture retains the original surface while Rust compares numeric addresses. Descriptor crops change
the sampling extent. The full row pitch and backing size still apply. Both x420 views check the complete
padded plane against the allocation. An absent matrix keeps BT.601 without logging. An unknown name keeps
the same coefficients and triggers the existing diagnostic.

## Graphics records and transfers after fb070438

The [device and program records](../crates/graphics-v3d/src/abi.rs) expose the fields used by dispatch,
draw, prefetch and spill allocation. Both languages check the layouts against Mesa 26.3.2. Private
stage shapes, inline texture packing, instruction unpacking and platform initializers remain native.
The [XR conversion](../crates/graphics-v3d/src/job_ffi/finish.rs) preserves rounding on ARM64 and Intel.

[Compiler metadata](../crates/graphics-compiler/src/compiler_ffi/metadata.rs) borrows an immutable
872-byte prefix. The sampling override and variant list are outside that borrow. Rust now checks pipeline
creation, draw readiness, barriers and color stores and forwards errors using the caller's capacity.
Native code owns the locks and exposes pass fields, render stage AIR addresses and Mesa shared memory size.

The [Metal device](../graphics/metal/device.m) lends retained objects and their current mappings to Rust.
[Mirror writeback](../crates/graphics-metal/src/recording_ffi/resources/mirrors.rs) compares complete and
partial 4 KiB ranges before copying changes. Application and WindowServer draws share the fragment prefix
check. Out-of-bounds mapped prefixes return zero bytes. The split hook and compiler bounds lookup still
need the current native mapping. The [interface audit](rust-ffi.md#current-interfaces) covers both targets.

## Renderer changes after 1d9bf3dc

The [compiler](../crates/graphics-compiler/README.md) moved constant packing into creation, walks the
variant cache in Rust and records dispatch timing after readback. Render preflight and pass cleanup use
the same Rust operations as the retained compiler fixtures. [Shadow storage](../crates/graphics-compiler/src/shadow_ffi/storage.rs)
borrows the table through one native view. Earlier readers still require a native receipt before inspection.
Mesa private layouts, locks, thread creation and atomic receipts remain native. The [subsequent pass](#graphics-records-and-transfers-after-fb070438) moved the render guards, error
forwarding and metadata queries.

The [Metal device](../crates/graphics-metal/README.md#device-source-map) uses Rust to store inline bytes,
decode reflected resource records, establish draw defaults and build direct commands. Objective-C supplies
the Metal properties, access to mapped objects, ownership changes and GPU waits. The 16 object builds
preserved the 894 method names. The native reference builds remained byte-identical.

The [V3D reporter](../crates/graphics-v3d/README.md#shader-diagnostics) reads program metadata once and
counts signals in decoded instruction order. Only an ALU instruction initializes the signal fields.
The direct libc stream bindings replace the native standard error getter. The
[interface review](rust-ffi.md#current-interfaces) records the remaining native consumers and worker entries.

## Graphics operations after 3b4a9627

The [compiler](../crates/graphics-compiler/README.md) now selects sampler and TMU operands, workgroup and
imageblock operations, scalar guards, cleanup steps and render attribute decisions in Rust.
The [template driver](../crates/graphics-compiler/src/render_ffi/translation/storage.rs) handles stage
packing, restore, reset and cache publication. The [resource writer](issues/fixed/046-air-cache-padding.md)
keeps the initialized padding consumed by the cache. Rust also selects disabled-rasterization positions,
pipeline input errors, compute submission and render completion diagnostics and draw cleanup order.
The eight input messages and four completion messages match the retained format strings. Native code
still reads Mesa objects and calls the generated builders. Eight native fixtures linked against local
platform shims. Nineteen direct consumers of the original compiler passed syntax checks.

[Compute creation](../crates/graphics-compiler/src/compiler_ffi/creation.rs) and
[variant insertion](../crates/graphics-compiler/src/compiler_ffi/cache.rs) keep failure records in the cache.
The [render pipeline](../crates/graphics-compiler/src/render_ffi/lifetime.rs) distinguishes creators
from queued references. The last creator unlinks the pipeline before dropping its claim. Both
[translation](../crates/graphics-compiler/src/render_ffi/translation.rs) and
[variant compilation](../crates/graphics-compiler/src/render_ffi/variants.rs) publish results and
diagnostics before waking waiters. The native worker still provides the thread and priority operations.
[Draw binding](../crates/graphics-compiler/src/pass_ffi/draw.rs) formats missing vertex and changed
texture errors. Compute binding reports unsupported texture formats before installation. A join reads
both atomic flags under the lock, then Rust combines them with the texture masks and fixed position.
Review the unchanged early release of unpublished pipelines after mutex and condition initialization.

The [Metal selector map](../crates/graphics-metal/README.md#device-source-map) now includes feature and
memory limits, pipeline eligibility, stage inputs, resource registration and attachment slice selection.
The [shared layout](../crates/graphics-layout/src/binding.rs) owns the 184-byte texture record and plane
transformations. The Objective-C bridge keeps descriptor reads, GPU mappings, object lifetimes and errors.
Track [concurrent compute diagnostics](issues/open/131-metal-compute-diagnostics.md) separately.

The [transfer planner](../crates/graphics-metal/src/transfer.rs) selects compressed rows and mips,
calculates TFU requests and splits copy and fill grids. Both the compiler and Metal use the
[same 49 render formats](../crates/graphics-layout/src/image.rs). The vertex and glass decoders each
consume both input ranges in a single call. The native methods still synchronize mappings, issue
GPU work and preserve the first command error.

The [fixed shader tool](../crates/graphics-metal/src/nir/compiler.rs) selects the stage keys, manages
the compiler and translates ten uniform kinds. The [adapter](../crates/graphics-metal/native/fixed.c)
keeps the private Mesa fields, generated builders and VPM layout. Check all 29 shader pins again on
the build Mac. The [renderer](../crates/graphics-metal/src/renderer.rs) uses three freestanding headers
and five TAPI stubs directly. Both Darwin architectures, with and without diagnostics, linked with
`_OBJC_CLASS_$_PectinV3DDevice` as the only public definition. External libraries still used dynamic lookup.

The [shader cache](../crates/graphics-v3d/src/shader/files.rs) checks the effective owner, file type and
permissions, keeps the same descriptor through the read and publishes only after both writes and close
succeed. Failed writes, closes and renames remove the temporary file. The SDK still selects the inode ABI
and no-follow flags. [Rust](../crates/graphics-v3d/src/shader/sys.rs) reads the first UUID command from
the loaded image and drains the writer before freeing the stationary lock and queue storage.

[Stream scheduling](../crates/graphics-compositor/src/stream_ffi/startup/priority.rs) preserves best-effort
Mach policy updates. Rust manages the semaphore, clock and completion waits. The native entries run the
[replay and tint loops](rust-ffi.md#current-interfaces). Both Darwin architectures retained all 14 system
imports for the moved stream operations. The C and Rust stream comparison links each used 40 external names.

The [GPU diagnostic backend](../crates/graphics-v3d/src/diagnostic/device.rs) keeps allocation, teardown
and the live and offline clients together. C retains reporting and the fault probe. The Rust launcher no
longer needs nine C exports used by the independent C comparison.
See the [interface inventory](rust-ffi.md#current-interfaces).

## Scope and counts

| Source at `78de17a` | Files | Selected definitions | Retained comparisons | Other definitions | Total |
| --- | ---: | ---: | ---: | ---: | ---: |
| [Compiler](../graphics/compiler/) | 40 | 449 | 97 | 4 | 550 |
| [Compositor](../graphics/compositor/) | 33 | 199 | 22 | 0 | 221 |
| [Metal](../graphics/metal/) headers and C++ tools | 36 | 168 | 36 | 0 | 204 |
| [V3D](../graphics/v3d/) | 11 | 4 | 172 | 0 | 176 |
| [HEVC](../media/hevc/) | 25 | 0 | 192 | 0 | 192 |
| [GPU diagnostic](https://github.com/nikhil-pandey/pectin/tree/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tools/graphics/gpu_test) and [Rosetta](../tools/rosetta/) | 2 | 0 | 39 | 0 | 39 |
| Crate C adapters | 14 | 493 | 0 | 0 | 493 |
| Crate C++ headers | 62 | 340 | 0 | 7 | 347 |
| **Total** | **223** | **1,653** | **558** | **11** | **2,222** |

**Selected** includes definitions seen by the runtime, driver configurations, build tools or standalone diagnostics.
A function may be unused, inlined, removed at link time or already delegating to Rust. The numbers count definitions
before linking. They cannot measure remaining effort. **Other** covers four shared shader helpers and seven host
wrappers. The [Metal device map](../crates/graphics-metal/README.md) covers `device.m` separately. Its included
headers and fragments count here, once, in the directory that defines them.

### Reproducing the inventory

Run the file inventory from the repository root. The [assembly inventory](#assembly) is independent of the C count.

```sh
git ls-tree -r --name-only 78de17a -- graphics media tools crates |
  rg '\.(c|cpp|h|hpp|inc)$' | awk -F. '{print $NF}' | sort | uniq -c
git ls-tree -r --name-only 78de17a | rg '\.S$'
```

1. Parse all 43 C and three C++ translation units. Also parse `device.m` to collect the definitions in its includes.
   Use Apple Clang 21 on ARM64 with the [graphics flags](../graphics/flags.sh), diagnostics off,
   [Mesa and LLVM include paths](../graphics/build.sh),
   [plug-in includes](../crates/graphics-metal/native/renderer/include/) and
   [pinned WebKit headers](../media/hevc/spi/HEADERS.sha).
   Use C++17 for LLVM passes and C++20 for the retained Metal tools. Select the native inputs named by the
   [graphics build](../graphics/build.sh), [bundle link](../graphics/metal/build.py),
   [GPU tool](../crates/tools-gpu-test/native/build.sh), [CPU tool](../crates/tools-cpu-translate/BUILD.bazel)
   and [EL1 link](../kernel/translation/el1.py). Include both Wi-Fi configurations from the
   [driver build](../kernel/interfaces/build.py) for the crate headers.
2. Include [PVRTC](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/graphics/test_pvrtc.c), [DVFS](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/drivers/cpu_dvfs_host_test.cpp) with
   `PECTIN_RUST_POWER` and [hosted identity](https://github.com/nikhil-pandey/pectin/blob/d80e0da6c32e43a00eb50856c12c8e110236c158/tests/drivers/keystore_identity_test.cpp) with the Rust adapter.
   Count only files in the first command. Give selected definitions precedence over comparisons.
3. Walk libclang cursors for named function, function template, method, constructor and destructor definitions.
   Deduplicate by normalized expansion path, line and name. Count macro-generated functions at their invocation,
   and templates once. Exclude declarations, lambdas, implicit methods, statement macros and generated data.
   The cross-check by extension gives 1,466 in `.c`, 11 in `.cpp`, 339 in `.h`, 374 in `.hpp` and 32 in `.inc`.
   Of the 223 files, 158 define functions. Layout assertions, callback tables, packet macros and embedded data
   still require a consumer check even in the other 65 files.

## Shader translation and compilation

At `b127a489`, [AIR sampler binding](../crates/graphics-metal/src/encoder.rs) covers both direct
samplers and IDs in argument buffers. The six assertions from [the C fixture](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/graphics/test_arguments.c)
also compile in Rust. Both color encoders share the check for a mip chain on an owned 2D root texture.

At `edcbc319`, [the mirror planner](../crates/graphics-metal/src/sampling.rs) began separating reuse
from upload. The latter needs a connected device and enough space for one image. WindowServer checks
the generation again before reading, including immediately after an upload. Objective-C retains mapping,
waits, copies and synchronization. Verify invalidated and reused surfaces on the final signed build.

At `e36ad396`, [compute and render](../crates/graphics-metal/src/sampling.rs) bind the same texture
record. The native encoder maps the object and reads the surface and generation before calling Rust.
Compute can bind a host mirror. Render preserves the attachment layout for depth and stencil. Check
buffer-backed views, array layers, mip offsets and the second plane of an x420 surface independently.

At `3691cb2a`, [Metal buffer bindings](../crates/graphics-metal/src/recording.rs) cover compute,
application render and WindowServer AIR commands. The [device](../graphics/metal/device.m) keeps the
mapping and owns inline storage. A failed application index mapping still submits the range without
tracking a mirror. WindowServer rejects that failure and uses a zero size for a successful index binding.
The two setters have different effects. A plain offset clears the dynamic stride and retains the
previous 32-bit end. The stride setter interprets the platform sentinel before clamping a large value.

At `2c44b19a`, [fragment installation](../crates/graphics-compiler/src/render_ffi/variants/fragment.rs)
started calling [the binding function](../crates/graphics-compiler/src/pass/bindings.rs) for each
constant buffer index. The [Mesa cursor](https://github.com/nikhil-pandey/pectin/blob/8d64de05b2184b63e153554768d0a9f736dae17c/crates/graphics-compiler/native/fragment_pass.h) also
serves field discovery. Only discovery requires a constant byte offset. Installation advances Mesa
metadata for every function even if no index changed. Keep the parameter block at slot 31.

At `bf42bab`, [compute properties](../crates/graphics-compiler/src/compiler/pipeline.rs) distinguish
the C query for a missing pipeline (256 threads) from Metal's built-in kernels (up to 1,024 threads).
AIR imageblock alignment uses the original 32-bit mask. The [native pipeline](../crates/graphics-compiler/native/compiler_abi.c)
supplies a borrowed usage record. The [dispatch fixture](https://github.com/nikhil-pandey/pectin/blob/844f343917ed950db0ee229b1a8a35eac318ea21/tests/graphics/dispatch/parity.c) checks both
limits through the same Rust entry point.

Through `3ef41bd`, the [compute planner](../crates/graphics-metal/src/kernel/dispatch.rs) collects up to
47 handles in order, stops on a possible alias and checks texture completion one slot at a time.
[WindowServer](../crates/graphics-compiler/src/pass/window.rs) treats the first 16 buffers per stage as
possible aliases and reads all 31 for dependency submission. The native draw still owns the autorelease
pool, render locks and synchronous GPU submission. The [tint worker](../graphics/metal/renderer/tint.h)
has its own waiting connection and returns control to Objective-C before each draw.

At `6a50233` the [GPU tool](../crates/tools-gpu-test/src/ffi/nir/stages.rs) and
[compositor](../crates/graphics-compositor/src/pipeline_ffi.rs) each lend local builder storage to Mesa.
Each shader owns a separate allocation tree. Check the builder size and alignment on each target and
keep every SSA handle within its shader construction scope. The [V3D pass](../crates/graphics-v3d/src/shader/nir.rs)
shares the [compiler cursor](https://github.com/nikhil-pandey/pectin/blob/873a302e276faf3eb7f3113f8415e2f6d4eadbe4/crates/graphics-v3d/native/nir_cursor.h). The native width callback reads
the live Mesa operand graph using Rust's opcode table. It calls no Rust code.

At `750e2e9` the [native compiler](../crates/graphics-compiler/native/compiler_abi.c) supplies the built entry
points. The [original](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) supplies comparisons. Audit the remaining Mesa layout
access, compilation workers, cache locks, backend calls, diagnostics and shared headers by operation.
[Object comparison](rust-migration.md#all-original-c-paths-outside-production) establishes source equivalence
for the switch. It gives no coverage of shader execution or concurrency.

At `dc9c740` the [shared renderer](rust-migration.md#air-cache-and-metal-libraries) calls AIR and V3D
directly for translation, block samples, predicted fragment inputs, timing and cache access. The native
compiler still has production consumers. Track [remaining callbacks](rust-ffi.md#current-interfaces)
through object ownership and backend dispatch before moving the production entry points.

The [expanded callback check](rust-ffi.md#native-function-arguments) follows arguments to Mesa
passes as well as calls from Pectin adapters. Since `9dd5442`, the [Rust texture pass](../crates/graphics-compiler/src/sampling_nir/lower.rs)
drives traversal with a single-use cursor and bounded native source collection.

At `02acd31`, the [shared job and damage checks](rust-migration.md#shared-jobs-and-render-pass-state)
covered publication, submission, retirement and the earlier reader path. The native device still owns
the unfair lock and retained surface. Color validation runs before the compiler mutex is acquired.
The depth and stencil setters retain exclusive encoder ownership. Keep the shader, upload and native
object boundaries in the compiler inventory until every production consumer is accounted for.

Through `0a40c38`, the [pipeline worker, compute bindings and graphics traces](rust-migration.md#pipeline-workers-and-graphics-tracing)
use Rust. The [half-width and conversion callbacks](../crates/graphics-v3d/src/shader/nir.rs) enter Rust
from Mesa. Review [cross-file callbacks](rust-ffi.md#cross-file-callbacks) separately from native
imports within a single object. Trace job submission, receipt retirement and damage marking even when the
calling and registering functions belong to different translation units.

At `4ff6d3b`, [held commits](../crates/graphics-compositor/src/stream_ffi/replay.rs) moved into the
stream consumer. It looks ahead before the swap query, checks the waiter before a retry and releases
each command once. At `d4ca4b8`, the [render job starter](../crates/graphics-compiler/src/pass_ffi/start.rs)
began installing attachments and handling splits through Rust V3D. At `25e9c49` Rust took over the loop
that collects [shader inputs](../crates/graphics-v3d/src/shader/nir.rs) from a Mesa cursor.

At `572f1ee`, the [remaining compiler callback candidates](rust-ffi.md#current-interfaces) lead to
render target setup. Vertex and compute stages, scratch and counter buffers, draw uploads, job teardown,
pool reservation and coverage now call the Rust V3D library. Keep the shader capture callbacks
in [comparison builds](../tests/graphics.sh) so the NIR and partial workgroup fixtures retain their
own compiler and submitter. The original compiler supplied production code until `750e2e9`.

At `53b9fb2`, the [compiler queue](../crates/graphics-v3d/src/iokit/compiler.rs) stopped using six
IOKit forwarding functions in production. The three AIR adapters had no imports from Rust in the host
objects. The [Objective-C worker](../graphics/metal/device.m) still calls `mf_stream_next` and
`mf_stream_awaited` from the Rust consumer callback. Preserve the order of the lookahead, swap query
and four-millisecond wait when moving the decision.

At `bb10e90` and `7f620c4`, the [compute cache](../crates/graphics-compiler/src/compiler_ffi/cache.rs)
began driving resource and divergence scans, hoisting, workgroup preparation and imageblock stores.
At `549d74b` [snapshot ownership](issues/fixed/108-imageblock-snapshot.md) moved to Rust. Mesa owns the
instructions. At `5ef1f12`, V3D began invoking the [vertex prediction callback](rust-ffi.md#current-interfaces)
without a native forwarding function. At `cb2c523`, a [Rust closure](../crates/graphics-compiler/src/render_ffi/variants/lender.rs)
replaced the C ABI across both crates. [Draw admission](../crates/graphics-compiler/src/pass_ffi/draw.rs)
and shadow transfer timing now use the same V3D library. Reacquire the current job at each step because
a pass split can replace it in place.

At `99eef0a`, [Rust](../crates/graphics-air/src/llvm/translate.rs) took both public entries and the
[shader lifetime](../crates/graphics-air/src/llvm/ir/entry.rs). Mesa graph and arena access stay in the
[entry adapter](https://github.com/nikhil-pandey/pectin/blob/18b1e532f91c0fc2e38042fb37770782132b15b3/crates/graphics-air/native/air_entry_abi.c). The original `air2nir.c` is dormant.
At `62f2b36`, both entries began using the same private Rust function. At `90ad1bd`, the adapter began
checking nonempty allocations before [lending them to Rust](issues/fixed/107-air-entry-allocation.md).

At `0af9b88`, [pipeline translation](../crates/graphics-compiler/src/render_ffi/translation.rs) brought
constant packing, template checks, cache records and texture scans together. The worker keeps one
[pointer to its diagnostic storage](issues/fixed/106-translation-borrow.md). At `d0e4610` and `8c618a4`,
[fragment specialization](../crates/graphics-compiler/src/render_ffi/variants/fragment.rs) and
[output lowering](../crates/graphics-compiler/src/render_ffi/variants/attributes.rs) took over field
collection, remapping, point size and stencil. The native compiler still builds and owns Mesa objects.

At `50ca185`, [pass creation](../crates/graphics-compiler/src/pass_ffi/start.rs) began reserving a job and
building its [buffer wrappers](../crates/graphics-compiler/src/pass_ffi/wrappers.rs) under the compiler lock.
[WindowServer coverage](../crates/graphics-compiler/src/pass_ffi/bounds.rs) reads positions from uploads or
their mirrors and preserves previous tile updates when the next position is unavailable. Keep the first error,
lock lifetime and cleanup order observable through the existing render workloads.

At `b3f657a`, [shared V3D transfer encoding](../crates/graphics-layout/src/transfer.rs) replaced
calls through the surface and texture format unit (TFU) interfaces. The
[compiler loop](../crates/graphics-compiler/src/shadow_ffi/transfer.rs) synchronizes the source once
for a mip chain. It records the original byte counts before suppressing redundant synchronization.
Failed submissions write a zero receipt. Rejected encodings leave the receipt alone. The V3D backend
owns the shared counters, the mapping and the actual submission.

At `28024b1`, compute and render began using the same [texture binding](../crates/graphics-compiler/src/texture/tmu.rs)
and [acquisition](../crates/graphics-compiler/src/shadow_ffi/acquisition.rs) code. Estimate missing render
units before splitting a job. Enforce the format match when binding. Compute needs each copy before use.
Render can defer it. Pin the actual pooled buffer size and release exactly the successful acquisitions
on a partial failure. Keep GPU objects, native events and compilation under the existing lock.

At `ed5d2c5`, [compute dispatch](../crates/graphics-compiler/src/compiler_ffi/cache.rs) began
resolving each box under the compiler lock. Retain failed nodes. Hoist before reading shared memory
requirements and placing the image block. Resolve every variant before changing scratch storage.
The C adapter still manipulates Mesa objects, submits work and reports errors. The
[variant fixture](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/graphics/test_variant_nir.c) now selects the comparison archive.

At `038f707`, [vertex reuse](../crates/graphics-compiler/src/render_ffi/variants/lender.rs)
began searching the locked variant list directly. Only completed, successful variants can lend a
vertex program. The first search checks the fragment inputs, the final search checks the compiled
program. Native V3D reports the input event, clones shader objects and compares their layouts.
The [native functions](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) from `ee579de` remain for upstream comparison.

At `326ed9a`, Rust took over [variant lookup and compilation](../crates/graphics-compiler/src/render_ffi/variants.rs).
Polls can enqueue a missing key. Only a worker, prediction or draw can claim compilation. Keep the
native job alive outside the pipeline lock through both nested joins, including fragment failure.
Publish the result and diagnostic before waking waiters. The native adapter owns pthread operations,
translation and V3D compilation. Preserve the clip, configuration and argument-buffer probes.

At `70203b4`, [pipeline ownership](../crates/graphics-compiler/src/render_ffi/lifetime.rs) began
retaining a job before publishing it and detaching cancelled jobs before inspecting their pipelines.
The registry lock covers unlinking. Drop that lock before the final release takes the device lock.
Drain pending work before destroying the first live variant.

At `bed5201`, Rust began publishing [shader bindings](../crates/graphics-air/src/air2nir/interface/bindings.rs)
in metadata order. Preserve holes, partially completed signatures and earlier resource masks on failure.
At `e0c0164`, Rust took over pointer phi publication, instruction counts, fast math and terminator errors.
Resolve conditions even when both successors coincide. Preserve both NaN and infinity controls according
to LLVM's flags. Native code still owns Mesa graph mutations and the lifetime of the translation arena.

At `a723d2e`, [cache ownership](../crates/graphics-compiler/src/shadow_ffi/storage.rs) moved under the
same Rust controller for dispatch, cancellation, split, completion and retirement. Remove a cached entry
before recycling it. A detached texture can still have readers. Release its buffer only after the
last pin. Backend replacement discards eligible buffers in table order.

At `ea2d29c`, [AIR call emission](../crates/graphics-air/src/air2nir/emit/calls.rs) began
reading the current interface's integer width mode and applying effects after resolving operands.
At `036b129`, [the entry owner](../crates/graphics-air/src/llvm/ir/entry.rs) took over signature
binding, block traversal, imageblock placement and final lowering. Publish partial interface results
even on failure. End the arena once on every path. The adapters still create the shader, apply Mesa
graph changes, validate it and release storage. Rebuild all [archive inputs](../crates/graphics-air/)
together when changing their shared layout.

At `669d62f`, [completion](../crates/graphics-compiler/src/pass_ffi/finish.rs) began sharing direct
Rust calls across the final job, barriers and both draw splits. Keep each wrapper chunk live across
waits. Process at most 128 initialized entries per chunk and preserve duplicate handles. Publish an
asynchronous receipt only after recording all writes. Native callbacks retain the pinned buffers, queue
access and timestamps.

At `01ea78f`, the [pending pass controller](../crates/graphics-compiler/src/pass_ffi/pending.rs)
began sharing admission, storage conflicts, writer waits, partial stores and retirement across render
and compute. Preserve the pins for copies made before a blit. Keep receipt publication, display damage
and retirement under the existing lock. Native callbacks retain queues, tickets and atomic operations.

At `685e7ff`, the [visible function linker](../crates/graphics-air/src/llvm/translate/link.rs)
began refreshing metadata after each edit and verifying that the original destination declaration
survived the link. See [P099](issues/fixed/099-air-linked-declaration.md) for a same-name definition
that replaces it. Check the calling convention and fixed arguments only after revalidating the handle.

At `e00e009`, [fragment configuration](../crates/graphics-metal/src/fragment.rs) began selecting
at most two active image slots, preserving pipeline blend precedence. Read the configuration again
for late binding. Ignore inactive records and short buffers. Clear the second input for a single image.

At `6ef7242`, [memory](../crates/graphics-air/src/air2nir/emit/memory.rs) and
[aggregate emission](../crates/graphics-air/src/air2nir/emit/aggregate.rs) took over non-call instructions
and return selection. Preserve allocation rounding and limits, first errors and the publication order of
partially filled aggregates. Read only initialized resource slots and output variables. Mesa owns the
private array and final output stores.

At `938a480`, the [draw frame](../crates/graphics-compiler/src/pass_ffi/draw/state.rs) took over color
targets, viewport, visibility, depth, stencil, raster state and bounds. Keep the variant and UBO tables
live until the final draw step. Skip inactive scissor, stencil and index fields. An empty viewport
suppresses visibility work. The mip cache workload still uses the private clip helper for mixed coverage.

At `d8f74af`, [AIR instruction dispatch](../crates/graphics-air/src/air2nir/emit.rs) took over
arithmetic, comparisons, casts, selections, vectors and freeze. Apply the floating-point flags and count
each instruction once. Preserve operand order, skip the inactive pointer arm for constant selects and
keep the first error. At `0c05c51`, [control flow](../crates/graphics-air/src/llvm/ir/flow.rs) began
resolving the condition even when the successors match. Skip unreachable incoming blocks and restore
the Mesa cursor after each phi store.

At `ed15bce`, [draw encoding](../crates/graphics-compiler/src/pass_ffi/draw.rs) took over parameter
packing, stage binding, vertex uploads and arena growth. Attempt the parameter upload even when one of
the two native table allocations fails. Publish only initialized parameters and completed attributes.
Keep reuse under the compiler lock and release both tables before unlocking.

At `3c7466d`, the [value resolver](../crates/graphics-air/src/air2nir/values.rs) took over constants,
aggregate members and GEP offsets. Five call emitters now consume the same resolver. Each shader owns
its cache entries through Mesa. Restore the builder cursor after constants and insert derived offsets
after the base definition. Preserve a partially populated aggregate when a member fails.

At `e2e2877`, [AIR globals](../crates/graphics-air/src/air2nir/constants.rs) began sharing one
resolver for threadgroup allocation, inline sampler slots and private tables. The temporary bytes live
through the synchronous Mesa call. C retains the builder cursor, cache insertion and shader flags.

At `29260ee`, [arithmetic lowering](../crates/graphics-air/src/air2nir/call.rs) began using the first
operand lookup for secondary writes by `modf`, `sincos`, `lgamma` and `remquo`. The result carries the
address-write flag and first store diagnostic. The native translator still owns the LLVM value cache.

At `e9f2aea`, [interface preparation](../crates/graphics-air/src/air2nir/interface.rs) began using the LLVM
entry directly for 64-bit integer analysis and vertex writes. Native instruction emission still needs a
thread-local copy of the width decision. The input and output callbacks consume the Rust interface fields.

The [Rust block emitter](../crates/graphics-air/src/llvm/ir/flow.rs) handles pointer PHIs through
[pointer analysis](../crates/graphics-air/src/air2nir/pointer.rs). It selects a common root or candidate set,
handles all-null inputs and requests offset, candidate and non-null locals as needed.
[`air2nir.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c) owns the value cache, creates a fresh visited set per query,
records the PHI and emits the loads at the current NIR cursor.

Since `f9582e1`, the block emitter also writes [pointer PHI stores](https://github.com/nikhil-pandey/pectin/blob/800585803f207126a06aea142f9aa0c46bccb38a/crates/graphics-air/src/nir/pointer.rs)
directly. For each reachable predecessor, C positions the builder and resolves the incoming value. Rust
emits the stores before the next edge can move the cursor. C still handles scalar and aggregate stores.
Only the [comparison archive](../crates/graphics-air/BUILD.bazel) exports `mf_air_query_pointer` and
`mf_air_store_pointer_phi`. The latter serves the [lowering workload](https://github.com/nikhil-pandey/pectin/blob/56068412b1ddce7e0dd77783f92b1f70c801d3d2/tests/graphics/test_air_lower.c).

At `dc76fb7`, [`mf_air_bind_interface`](../crates/graphics-air/src/llvm/ir/interface.rs) took over shader
input and output decisions. It walks argument and return metadata in order. The
[Rust planner](../crates/graphics-air/src/air2nir/interface.rs) resolves absent bindings, resource and
varying slots, interpolation, imageblock members and clip counts.
It also caches [tile thread coordinates](../crates/graphics-air/src/air2nir/compute.rs) for the entry block.
For each emitted binding, [`air2nir.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c) applies the
[operation and layout](https://github.com/nikhil-pandey/pectin/blob/800585803f207126a06aea142f9aa0c46bccb38a/graphics/compiler/air_analysis.h) to Mesa variables and the value cache before
Rust inspects the next record. C still formats the first error. The old binding decisions remain under `#if 0`.
On ARM64, 70 complete NIR graphs serialized just before SSA conversion matched byte for byte, including
the SkyLight survey and both [`fc_null_fragment` options](https://github.com/nikhil-pandey/pectin/blob/800585803f207126a06aea142f9aa0c46bccb38a/tests/graphics/test_air2nir_fc.c). A separate
comparison with native ASan and UBSan matched 5,010 signatures, including 1,783 accepted inputs with
serialized NIR and 3,227 rejections with the same diagnostics.

At `9af5dbc`, [inline sampler decoding](../crates/graphics-compiler/src/texture_ffi.rs) started calling
Mesa directly for both half-float conversions. [Pipeline creation](../crates/graphics-compiler/src/render/templates.rs)
selects the effective fragment state after applying the rasterization flag. Only the color step borrows the
attachment plan, and only after allocation. The native callback copies the plan or formats a diagnostic.

At `c9dd03b`, [Rust](../crates/graphics-compiler/src/tmu_ffi.rs) began filling the compute parameter
block and selecting texture bindings after compilation. The scratch borrow ends before inline writes.
Native code still provides buffer and shadow handles, data transfer and diagnostics.

For render-pass shadow uploads, [Rust](../crates/graphics-compiler/src/shadow.rs) checks earlier readers of
the same destination, requests their submission receipts and decides whether to queue the transfer or wait.
A wait can retire earlier passes. The [adapter](../crates/graphics-compiler/src/shadow_ffi.rs) reads the pinned
entry's dirty levels after that wait and updates them only after a successful fill.
[`mfcs.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) owns the lock, storage pins, atomic receipt reads, storage waits and
TFU submissions. At `062db75`, the original `rp_copy_step` callback returned to the same file under `#if 0`.
At `c7b45bc` the separate `shadow_acquire_step` callback also became dormant. The
[Rust acquisition code](../crates/graphics-compiler/src/shadow_ffi/acquisition.rs) uses the shared
[image layout](../crates/graphics-layout/src/image.rs) to plan allocation and reuse. The
[compiler lock and wait order](../crates/graphics-compiler/README.md) still apply.

The following ranges identify consecutive groups of definitions in source order at the baseline. They include
both the remaining decisions and the native code that applies decisions already made by Rust.

| Source and owner | Definitions | Next review and boundary |
| --- | ---: | --- |
| [AIR translation](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c) → [graphics-air](../crates/graphics-air/src/air2nir/) | 18 | `is_mem_ptr` through `io_store` cover values and types (16). The original `pectin_air_input` and `pectin_air_output` (2) mixed binding decisions with Mesa variable creation. Keep the current callbacks for graph and cache updates. |
| AIR lowering and linking in the same file | 45 | Review `store_ptr` through `store_math_result` (21), `emit_call` through `emit_inst` (3), `visit_block` through `pectin_air_write_phi` (10) and `pectin_air_specialize` through `pectin_air_emit` (11). Move remaining opcode selection, result handling and errors alongside Rust lowering. Keep builder cursors, hash entries and graph mutations inside native callbacks. Rust owns the module lifetime. |
| [AIR header](../graphics/compiler/air2nir.h) and [LLVM passes](../graphics/compiler/air2nir_passes.cpp) → `graphics-air` | 4 | Audit both `mf_air_constant_*` bit operations against Rust specialization. Keep `keep_inf_nan_semantics` and `mf_air_run_cleanup_passes` in C++ for LLVM flag removal and typed pass registration. Preserve the restricted pass list and infinity checks. |
| [Compute](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) → [graphics-compiler](../crates/graphics-compiler/src/) | 85 | `rp_last_kr` through `mfcs_dispatch`. Review `scan_template`, `lower_instr`, `cs_bind_unit` and failure handling in `cs_finish_step`. Preserve callback order, live shadow references and resource masks. Rust already plans dispatch boxes and variants. |
| Render pipelines in the same file | 94 | `rp_lower_base_vertex` through `rp_predict_key`. Review `rp_validate_inputs`, `rp_restore_template`, `rp_compile_worker` and `rp_enqueue`. Move decisions on copied inputs. Keep Mesa mutations, pthread locks, wakeups and reference releases ordered around Rust scheduling. |
| Render passes in the same file | 122 | `rp_window_server` through `mfrp_pass_end_mip`. Inspect `rp_pool_get`, `shadow_acquire_step`, `rp_submit_async`, `rp_draw_step` and `rp_cover_draw`. Preserve submission receipts, store marks on failure, copy completion and the distinction between uploaded and live vertex data. |
| Compiler headers used by `mfcs.c`, excluding shared AIR and V3D | 63 | [Coarsening](https://github.com/nikhil-pandey/pectin/blob/1f10978b0bce3bd46f723ad30f2e8ce5d9471d4b/graphics/compiler/mfcs_coarsen.h) (35), [hoisting](https://github.com/nikhil-pandey/pectin/blob/e055d43d2b646c06758216031cec670494fa7287/graphics/compiler/mfcs_hoist.h) (9), [imageblocks](https://github.com/nikhil-pandey/pectin/blob/ebfacc236c6a00dcb442e0adf6eda501c1d5ed2f/graphics/compiler/mfcs_imageblock.h) (3), [sampling](https://github.com/nikhil-pandey/pectin/blob/f4c2102241bc7b5ffa1d71e93749c5acb64bc16b/graphics/compiler/mfcs_sample.h) (12) and [TMU](https://github.com/nikhil-pandey/pectin/blob/f4c2102241bc7b5ffa1d71e93749c5acb64bc16b/graphics/compiler/mfcs_tmu.h) (4) expose Mesa operations. Check whether `wg_kind`, `ib_detail` and `texture_op` can return classifications by value. Keep private graph handles in callbacks. |
| Other `mfcs.c` headers | 10 | [Dispatch](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/graphics/compiler/mfcs_dispatch.h) (2), [render](../graphics/compiler/mfcs_render.h) (3), [fetch](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/graphics/compiler/texel_fetch.h) (1) and [access](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/graphics/compiler/texture_access.h) (4). `base_copy_only` must read only active handles. Keep `cs_decay` under the existing compiler flags until slice traces match each architecture’s original rounding. ARM64 can fuse the multiply-add. Intel rounds twice. |

The remaining eight selected compiler definitions are in [bc67.h](../graphics/compiler/bc67.h). Both Metal and the
plug-in consume `bc_texel` and its helpers. The four [PVRTC helpers](../graphics/compiler/pvrtc.h) appear via
[Metal](../graphics/compiler/mfcs_texels.metal) and the C fixture. Keep the shared shader language intact.
Six `.metal` files supply eight kernels. Their eight `mfcs_*_air.h` arrays are data consumed by the plug-in.
Trace the [AIR generator](../tests/graphics/mfcs/mip_air_gen.m) before moving any of them.

## V3D and the compositor

At `dfb7704` the [V3D recorder](../crates/graphics-v3d/src/device/report.rs) took over trace activation,
file lifetime and line selection. The compiler supplies the clock, file and address callbacks. The
[report lock](issues/open/110-frame-report-order.md) protects the session while producers still use the
counter lock. Check concurrent samples independently.

At `b2f5a42`, [picture hashing](../crates/graphics-compositor/src/picture.rs) began reading initialized
fields directly. Mapped texture rows, vertices and parameter tails can contain unwritten bytes. Keep
those reads native. At `e2368fe`, [the compositor](../crates/graphics-compositor/src/entry_ffi.rs)
took 17 more public entries. The [native adapter](../crates/graphics-compositor/native/compositor_abi.c)
supplies platform storage, mutexes, clock reads, caller addresses and NIR builders. Only color and failure
fixtures include the original `mfws.c`.

At `f264b6e`, [the entry adapter](../crates/graphics-compositor/src/entry_ffi.rs) began checking
startup before locking for submission and after locking for scanout. Selective flush still releases
the diagnostic lock before the native caller captures the return address for a full flush. Keep
`mfws_init_backend` for the offline jobs that exercise the production ABI. At that revision the original C file supplied
native storage, mutex operations, the public ABI, return addresses, environment and clock reads, log
formatting, byte hashing and scoped Mesa builders.

At `c5806f2`, [fragment selection](../crates/graphics-metal/src/window.rs) and
[sampling](../crates/graphics-metal/src/sampling.rs) began resolving texture slots and filters for a
WindowServer draw. Objective-C retains the objects, checks dirty resources and dispatches the encoder.
The reference device objects matched on ARM64 and Intel with diagnostics off and on.

At `4d2a62c`, [blur and glass](../crates/graphics-metal/src/blur.rs) began using a
[Rust integral image](../crates/graphics-metal/src/integral.rs) after native synchronization.
[P102](issues/fixed/102-blur-exposure.md) covers the bound exposure offset. At `9f76064`, the
[raster plan](../crates/graphics-metal/src/window.rs) began limiting the destination to complete
rows and pixels before clipping. At `d543941`, [vertex preparation](../crates/graphics-metal/src/vertex.rs)
took over index width and count, source selection, matrix flags and generic geometry. Keep the slot 1
lookup after the matrix checks. Log shape layout before rejecting a missing record.

At `a5020c2`, the [uniform decoder](../crates/graphics-metal/src/uniform.rs) took over fragment slot 1.
Use the all-float layout only for inline data of at least 384 bytes. A bound buffer of the same size
keeps its half fields. The native adapter locates only active bindings and copies unaligned trace
data into aligned storage before color setup.

At `057a8de`, [projection](../crates/graphics-metal/src/vertex/project.rs) took over indexed
vertex reads, transforms, validity and expansion to triangles. Rejected vertices supply only the
first UV pair. At `5e98037`, [the logger](issues/fixed/101-vertex-diagnostics.md) began respecting
that contract. The inherited [stride calculation](issues/open/097-vertex-attribute-offset.md)
remains unchanged. Both native and Rust paths retain the original bounds checks on the selected record.

At `288b9aa`, Rust began selecting [texture levels](../crates/graphics-metal/src/sampling.rs)
for transfers, views, WindowServer surfaces and both AIR encoders. Level zero can exist without
a mip table. AIR can bind an allocation without a CPU mapping. Alpha planes exclude mip filtering.
The density calculation uses both UV sets and the first triangle with greatest absolute area.
Preserve inactive AIR entries and skip invalid vertices. The [diagnostic fix](issues/fixed/101-vertex-diagnostics.md)
checks both count and validity before logging.

At `326e738`, [WindowServer kernels](../crates/graphics-metal/src/kernel.rs) began planning capture,
downsampling, HDR backdrop and blur. Preserve the second availability check for ordinary capture and
the dirty destination check for HDR. Copy the complete blur taps before binding can wait. The device
still owns texture lifetimes, submission and marking writes.
Production [geometry](../crates/graphics-compositor/src/geometry_ffi.rs)
shares the target-specific rounding used by display contrast. Only the C comparison uses the host
compiler's arithmetic callback. GCC on ARM64 contracts the original expression at `-O2` but not at `-O0`.

At `82e4070`, [display color programs](../crates/graphics-compositor/src/color/display.rs)
began consuming ten initialized words per scanout tint. The
[target arithmetic](../crates/graphics-compositor/src/color_ffi.rs)
uses fused offsets on ARM64 with NEON and separate operations on Intel. Match the original rounding
of all three YCC rows and the tone offset before changing these operations.

At `d11b3e3`, [surface validation](../crates/graphics-metal/src/surface.rs) began checking extra
planes, aliases, mapping alignment and view bounds. An import can change the texture handle. Read
the backing after the address query. An invalid root view leaves the refusal code untouched.
At `00a5ce1`, [copy planning](../crates/graphics-metal/src/copy.rs) preserved successful empty blits,
the second availability probe and the separate receipt for whole-display jobs.

At `3635872`, [WindowServer decisions](../crates/graphics-metal/README.md#windowserver-draw-planning)
moved to Rust. Determine destination and texture reads before querying dirty state. Choose the operation
and blend after binding. Preserve the first rejection, the selection of raw half-float input and the
order of logging and fallback. Objective-C keeps texture ownership, mapping and command submission.
The [color helper](../crates/graphics-compositor/src/color.rs) rejects a step wider than five bits before packing.

At `211aa1c`, [stream selection](../crates/graphics-compositor/src/storage_ffi.rs) began reading
the active slot again after waits and replay. [Parking](../crates/graphics-compositor/src/order_ffi.rs)
copies 8,272 bytes without interpreting inactive fields. Preserve pointers into the open batch. Read
buffer handles from the selected batch but status flags from the open job. A parked copy cannot be
submitted in place.

At `316d703`, the setup flag became an atomic byte for production callers that can check it before
locking. The early publication point and mutex order are unchanged. [P020](issues/open/020-compositor-initialization.md)
tracks whether real WindowServer callers overlap and whether any early return loses work.

At `2b055a5`, [surface access](../crates/graphics-compositor/src/drawing_ffi/surface.rs) replaced
nine callbacks. Distinguish client, saved and held surface addresses. Copy raw descriptor storage without
reading inactive fields. Reacquire the current slot after retirement before selecting scanout storage.

At `9051c75`, [draw frames](../crates/graphics-compositor/src/drawing_ffi/frame.rs) took over raster,
parameter, coverage, blur and clear inputs. The local clear frame preserves uninitialized fields when
copying the destination and lives through the fallback draw. Native code retains diagnostics and
the original floating-point contraction for scale and add.

At `f7bb45f`, [client field reads](../crates/graphics-compositor/src/drawing_ffi/client.rs) replaced
six native callbacks. The draw and surface layouts are checked at 1,344 and 184 bytes. Only initialized
fields of active inputs can be read. Preserve CPU pointer identity for reuse and the original pointer
for upload. Only the comparison archive needs the old validation and stage interfaces.

At `7dbceb6`, [session management](../crates/graphics-compositor/src/runtime_ffi.rs) preserved separate
critical sections for the recovery recheck, hardware clear and ordinary draw. A declined selective flush
releases its lock before the ordinary flush. The timing interval includes lock contention and unlock.
C supplies the native mutex, diagnostics and caller address.

At `a9051bd`, [pipeline compilation](../crates/graphics-compositor/src/pipeline_ffi.rs) began handing
both shaders directly to V3D. Native code lends a fresh stack builder to each synchronous emitter to
keep Mesa's private layout in C. The lock protects the program table, cache metadata and stable native
slots. V3D consumes both roots on success and failure. A failed slot stays cached.

The [combined archive](rust-ffi.md#combined-compositor-and-v3d) handles the job lifetime in Rust.
At `41fabb1`, the [scheduler](../crates/graphics-compositor/src/flight.rs) measures the job before encoding,
releases the recording on success or failure and passes the encoded descriptor to the correct backend.
At `3f22b00`, [upload matching and copies](../crates/graphics-compositor/src/storage_ffi.rs) moved behind
the same Rust operation. At `e006f9d`, [failed waits and submissions](../crates/graphics-compositor/src/flight_ffi.rs)
began entering recovery directly. Native callbacks still supply diagnostics.
At `95d3cf0`, [draw admission](../crates/graphics-compositor/src/drawing_ffi.rs) began calling stage and
target checks, rendering and pool setup directly. [V3D](../crates/graphics-v3d/src/compositor.rs) attaches
the job while the caller retains its storage. The C fixture still supplies scripted callbacks.
At `26f7c84`, [draw inputs](../crates/graphics-compositor/src/drawing_ffi/inputs.rs) and
[pipeline lookup](../crates/graphics-compositor/src/pipeline_ffi.rs) moved into the locked Rust operations.
Assign color programs before compiling. The compiler may read them while populating a separate pipeline
array. Native code retains the NIR builders, compiler and stable pipeline addresses.

The [draw recorder](../crates/graphics-compositor/src/draw_plan_ffi.rs) handles tile coverage and failed-job
cleanup in Rust. [Target selection](../crates/graphics-compositor/src/order_ffi.rs) can query a parked job before
moving it. [Read footprints and blur](../crates/graphics-compositor/src/geometry_ffi.rs) retain distinct validity
rules. The native adapter keeps the client and job storage alive for each projection.
At `f6c6511`, [draw emission](../crates/graphics-compositor/src/drawing_ffi/render.rs) took over mapped
vertex and parameter writes. At `3a24ab7`, [pooled targets](../crates/graphics-compositor/src/pool_ffi.rs)
and [scanout copies](../crates/graphics-compositor/src/scanout_ffi.rs) began calling V3D directly. Keep buffer
addresses stationary through retirement. The temporary UIF descriptor need only survive draw encoding.
At `cf01bba`, [setup](../crates/graphics-compositor/src/runtime_ffi.rs) began publishing the first attempt
before attaching the client and allocating all three streams per slot. The user cache remains optional.
An explicitly supplied cache must succeed. Native code owns the lock, log files and stable slot addresses.
The [stream adapter](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/crates/graphics-compositor/native/stream_abi.c) retains initialized lock storage.
The native submit trace borrows the measurements. The scripted clock and finish callback remain in comparisons.

At `9e941f7`, the [two built-in backends](../crates/graphics-v3d/src/abi.rs) gained direct Rust dispatch.
Calls through native tables still support overrides in the graphics fixtures. Compare the full job sequence
and the first failed operation, including the case where a caller overrides just one table entry.

Since `9054e2b`, [device operations](../crates/graphics-v3d/src/device_ffi.rs) format compute, shadow TFU
and flush events through [Rust](../crates/graphics-v3d/src/device/report.rs). The
[C formatter](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/crates/graphics-v3d/native/mfv3d_device_abi.c) still accepts variadic calls from
[`mfcs.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) and [`mfws.c`](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/compositor/mfws.c). Keep
`mf_perf_tracing` and `pectin_v3d_trace_append` for those callers. The
[original device](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/graphics/v3d/mfv3d_device.c) and Rust matched on 24,008 trace and counter cases,
including 299 snapshots at lock release.

At `8858e67`, [draw preparation](../crates/graphics-compositor/src/drawing.rs) began taking a snapshot of the
upload slot after admission and clear replay. [The allocator](../crates/graphics-compositor/src/storage_ffi.rs)
now calls [the slot wait](../crates/graphics-compositor/src/flight_ffi.rs) directly in Rust. A wait can change
the recording, so queue and recording borrows end before it starts. [`mfws.c`](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/compositor/mfws.c)
retains the lock, buffer creation and destruction, and the native wait entry for pooled jobs and blur.

Draws and scanout now share a [snapshot of the current recording](../crates/graphics-compositor/src/draw_plan.rs).
The [Rust adapter](../crates/graphics-compositor/src/draw_plan_ffi.rs) reads native stream and buffer details
only for an active job. An inactive recording can still require a cache flush.

For blur, [Rust](../crates/graphics-compositor/src/drawing/render.rs) sequences buffer replacement, TFU
preparation and submission. The [adapter](../crates/graphics-compositor/src/drawing_ffi/render.rs) reacquires
the buffer slot after waits and sets `no_sync` on a new buffer because only the GPU writes it. Rust updates
the [crop](../crates/graphics-compositor/src/params.rs) only after successful submission. C owns the V3D
surfaces and command storage. Its old `blur_capacity` and `copy_blur` remain dormant. The
[parameter workload](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/tests/graphics/params_parity.c) still calls `pectin_blur_crop`.

At `016c216`, [batch completion](../crates/graphics-compositor/src/flight.rs) moved the picture check and
upload accounting into Rust. It updates picture history and emits any requested trace before skipping a repeat.
The [Rust adapter](../crates/graphics-compositor/src/flight_ffi.rs) checks
[five upload buffers](../crates/graphics-compositor/src/storage.rs) in order before `mf_job_end`. It skips
missing buffers and marks zero bytes as one. [`mfws.c`](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/compositor/mfws.c) keeps `same_picture_locked`,
`ring_usage` and `encode_batch` under `#if 0`. It still holds the lock, reads client bytes in `hash_bytes`,
and provides trace and failure reporting callbacks. Only the
[recording](https://github.com/nikhil-pandey/pectin/blob/6c7d26588ef18f67694303b5bfefc2f0f904dc55/tests/graphics/recording_parity.c) and [ring](https://github.com/nikhil-pandey/pectin/blob/b7ba5dcbca54c9bb5bf7fb3261a636d1e081bab8/tests/graphics/rings_parity.c) comparisons
call `pectin_remember_picture` and `pectin_compact_used`. A replay with a simulated device and encoder
matched the original on 86,016 batches across all 24 slots. Each run destroyed the recording exactly once.

| Source and owner | Definitions | Work and existing checks |
| --- | ---: | --- |
| [Grid](../graphics/v3d/grid.h) and [buffer metadata](../graphics/v3d/mfv3d.h) → `graphics-v3d` | 4 | [V3D](../crates/graphics-v3d/src/job/render.rs) calls `Grid::new` directly with budget 255. [Metal](../crates/graphics-metal/src/fixed_pass.rs) calls the same [layout code](../crates/graphics-layout/src/lib.rs) directly with 256. Both Rust comparisons use the layout crate directly. Preserve height-first ties and byte-sized dimensions in [draw tests](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tests/graphics/test_draw.c). Preserve `mf_bo_wrote` mapping zero bytes to one and the 64-bit mask limit in `mf_skip_pre_sync` and `mf_render_needs_wait`. Replay [wait checks](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/graphics/test_mfws.c). |
| [mfws.c](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/compositor/mfws.c) → [graphics-compositor](../crates/graphics-compositor/src/) | 100 | Initialization through `go_dead` (16), shader creation and waits (10), held targets through `flush_locked` (19), pooled surfaces and uploads (17), draws through `mfws_onepass_pair` (13), scanout and clears (15), submission and stats (10). Replay [failed submissions](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/tests/graphics/test_compositor_failures.c) against `submission_failed`. Keep client reads in `hash_bytes` native where texels can be unwritten. |
| Headers included by `mfws.c` in its directory | 56 | [Color builders](https://github.com/nikhil-pandey/pectin/blob/52d928b246d40f49f6d92a7e8b60c626a6ea7a7b/graphics/compositor/color_nir.h) (17) expose inline Mesa operations. Review `pipeline_settings`, `copy_surface_planes`, `blur_region` and `normalise` across `pipeline.h`, `upload.h`, `geometry.h` and `stage.h`. The remaining headers are `display.h`, `draw_plan.h`, `mfws.h`, `params.h`, `storage.h` and `validation.h`. Preserve optional-field reads and the existing [parity workloads](../tests/graphics/BUILD.bazel). |
| [Damage](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/graphics/compositor/stage_damage.inc) → `graphics-compositor` | 6 | The [Rust state machine](../crates/graphics-compositor/src/damage.rs) handles lookup, invalidation, recording, regions, triangle draws and consumption. Both paths passed the [damage workload](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/graphics/test_damage.c) for clipping, seed changes, full conversion and resetting before conversion. The fixture does not exhaust the 96-rectangle limit. |
| [WindowServer glue](../graphics/compositor/mfws_glue.inc) and four headers used by `device.m` | 37 | Split the 26 glue functions at `rv_gpu_fmt`, `rv_cprog_pack`, `rv_gpu_area` and `rv_gpu_try`. Move format, color and eligibility rules with the 11 helpers in `fragment_blend.h`, `fragment_inputs.h`, `image_inputs.h` and `hdr_backdrop_match.h`. Keep Objective-C texture ownership in `graphics-metal` and preserve flush order when a draw leaves the GPU path. |

## Metal headers

[Recorded Metal commands](issues/fixed/128-metal-recording-reentry.md) now run between Rust calls.
Trace deferred invocation, WindowServer encoding and commit, and final releases that invoke a destructor.

At `374082a` both Metal encoders use the [tile planner](../crates/graphics-compiler/src/compiler/tile.rs).
The encoder checks pass compatibility before flushing. The planner then reads just the referenced
textures, checks level, slice and format, and returns the bindings and group counts. The application
encoder reloads every attached color after the tile pass. At `59b3f021` pipeline creation rejects
unsupported imageblocks and high target bits before the first descriptor read. Only the native owner
destroys a rejected pipeline.

At `8fc0bfb` the [encoder](../crates/graphics-metal/src/encoder.rs) searches a borrowed tree for
reflected fields. At `66683d3` the [AIR renderer](../crates/graphics-air/src/reflect/metal.rs) builds the
Metal bindings and indexes the private OpenCL list in insertion order. This requires immutable reflection
properties and synchronous, nonthrowing [native constructors](../graphics/metal/reflection.h). The
comparison still uses the original traversal and native fast enumeration. Verify retention and release
with the framework on the target build.

At `63f7599`, [buffer placement and texture reuse](../crates/graphics-metal/src/heap.rs) moved to Rust.
The [heap header](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/graphics/metal/heap_cache.h) remains for comparison. At `8cd2e6c` the
[library reader](../crates/graphics-metal/src/metallib.rs) owned archive parsing, shader name and origin
checks. The native device still maps system libraries, calls selectors and keeps texture lifetimes.

At `fb0dcd2` and `eb095d3`, [recording](../crates/graphics-metal/src/recording_ffi.rs) took over
argument copies, parallel replay, wait and signal sequencing and distinct IOSurface holds.
[Objective-C](../graphics/metal/device.m) registers observers and owns the autorelease pool, dispatch,
render tickets and encoder messages. Recheck synchronous wakeups and command abandonment.

The [Metal device](../crates/graphics-metal/README.md#vertex-pulls-and-deferred-commands) defaults to Rust
render and texture planning. Native code still reads invocation arguments, owns resources and locates the
vertex buffers. Rust chooses attributes, decodes the values and plans deferred copies. Check the existing
[large vertex offset issue](issues/open/097-vertex-attribute-offset.md) separately.

At the baseline, the [plug-in](../graphics/metal/device.m) saw 227 header and fragment definitions.
The 168 below belong to `graphics-metal`. The other 59 are the grid, eight BC helpers and 50 compositor
definitions, including seven from `mfws.h`. Count these at their source paths only.

- **Stencil pitch.** Since `ed59744`, [texture creation](../graphics/metal/device.m) passes the pixel format to
  [Rust](../crates/graphics-metal/src/texture.rs) for the base image and mip chain. It no longer supplies
  `mfrp_s8_pitch` or `mfrp_zs_pitch` callbacks. Metal and the [V3D job encoder](../crates/graphics-v3d/src/job.rs)
  share [UIF geometry](../crates/graphics-layout/src/lib.rs). [Render passes](../crates/graphics-compiler/src/pass.rs)
  reuse the pitch calculation with their existing S8 size callback. The separate layout crate keeps V3D
  exports and its [panic handler](issues/fixed/091-graphics-layout-panic.md) out of the compiler archive.
  Keep the [public pitch functions](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) for the Objective-C comparison and
  [depth and stencil workload](https://github.com/nikhil-pandey/pectin/blob/800585803f207126a06aea142f9aa0c46bccb38a/tests/graphics/test_depth_stencil.c). The
  [pass fixture](https://github.com/nikhil-pandey/pectin/blob/844f343917ed950db0ee229b1a8a35eac318ea21/tests/graphics/pass/parity.c) calls `pectin_pass_pitch` directly. The comparison using
  the original and revised V3D, Metal and compiler archives matched 47,096 base images and 70,644 mip chains.
- **Late store actions.** [Rust](../crates/graphics-metal/src/attachment.rs) decides whether to ignore, reject
  or apply color, depth and stencil actions. It distinguishes shader and tile-buffer resolves. Objective-C
  retains the attachment objects, applies the changes to the live pass and reports errors. Check
  [layer-count arithmetic](issues/open/083-metal-attachment-layers.md) independently.
- **WindowServer draws.** [Rust](../crates/graphics-metal/src/draw.rs) classifies shader names, interprets
  QuartzCore fragment names and decides which draws may use AIR, join a pass or use a built-in path.
  [The encoder](../graphics/metal/device.m) still owns pipeline creation, the final readiness check, resource
  lifetimes and submission. Review command encoding and application render passes separately.
- **Encoder bindings.** At `7173b29`, [Rust](../crates/graphics-metal/src/encoder.rs) took over argument and
  array offsets, field and vertex bounds, sampler packing and decoding, texture IDs and texture range clipping.
  Fixed offsets saturate on overflow. Reflected arrays retain the original wrapping arithmetic.
  Rust also chooses vertex layouts and when to reuse or grow inline storage.
  [Native callers](https://github.com/nikhil-pandey/pectin/tree/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/graphics/metal/encoder) retain allocation, memory access and texture ownership.
  [`device.m`](../graphics/metal/device.m) still walks reflected types and nested members. The
  [offline suite](../tests/graphics.sh) exercises both implementations with the same
  [argument](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/graphics/test_arguments.c) and [geometry](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/graphics/test_geometry.c) workloads.

| Headers under [graphics/metal](../graphics/metal/) | Definitions | Portable operation and native constraint |
| --- | ---: | --- |
| `pixels.h`, `blit.h`, `integral.h`, `raster.h`, `transfer.h` | 41 | Rust handles the transfer planner, [pixel conversion, clipping, sampling, fills and triangle rasterization](../crates/graphics-metal/README.md#pixel-conversion-and-cpu-drawing). The native device retains the mapped rows and allocates depth. Compare edge weights, partial rows, half conversion and depth against the original. |
| `desktop.h`, `desktop_gpu.h`, `layer.h`, `texture_choice.h`, `heap_cache.h` | 26 | Rust owns [layer sampling, placement and desktop actions](rust-migration.md#desktop-layer-selection-and-placement) and [heap reuse](../crates/graphics-metal/src/heap.rs). [Desktop pass planning](../crates/graphics-metal/src/desktop/pass.rs) handles clipping, dependency capacity and pass reuse. Native code owns retained objects, maps and release timing. |
| [`arguments.h`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/metal/arguments.h), `diagnostics.h`, `opengl.h`, `reflection.h` and `encoder/*.h` | 45 | Check unaligned argument reads and writes, texture table generations and lock order. Retain selector calls in `reflect_binding`, library handles in `rv_gld_load` and texture retain/release operations. |
| `renderer/*.h` and `freestanding/cle/v3d_packet_helpers.h` | 56 | [Display snapshots](../crates/graphics-metal/src/display.rs) now use Rust. Native code owns IOKit mappings. [Rust](../crates/graphics-metal/README.md#fixed-function-render-lists) plans fixed draws, textures, geometry, compute, clip windows, tiles and batch synchronization. Check encoded bytes, render-list order and fence ownership. Keep Mesa's generated packers and the [packet macro](../graphics/metal/renderer/packets.h) until every caller moves. |

Run the existing [offline graphics suite](../tests/graphics.sh) against replacements, including the header-only
workloads. Check the [Metal host suite](../tests/metal.sh) against the signed bundle. Offline command validation
does not exercise cache visibility, WindowServer timing, hot-plug or the rendered pixels on the reference board.

## Native code inside crates

Moving an adapter changes its owner. Its contents still need review. The 14 C files under `crates/*/native/`
at the baseline included these distinct interfaces.

| Owner | Definitions | Keep at the interface and inspect separately |
| --- | ---: | --- |
| [graphics-air](../crates/graphics-air/native/) | 242 | At the baseline `air_math_abi.c` (208) and `air_nir_abi.c` (34) exposed builders and opcodes. The latter left at `47f6b16a`. At `6d8e3a70` Rust owns child traversal and 64-bit definition checks. Review remaining optimization calls. Compare serialized NIR before optimization. |
| [graphics-v3d](../crates/graphics-v3d/native/) | 94 | Baseline device (5), job (8), shader (81) and IOKit (0, layout checks). The job adapter left at `25bb6a18`. At `f4190e5c` [Rust](../crates/graphics-v3d/src/job/draw/records.rs) replaced `pectin_v3d_draw_info`. Preserve [per-architecture rounding](rust-migration.md#v3d-verification-evidence) in `pectin_v3d_xr_scale`. [Rust file checks](../crates/graphics-v3d/src/shader/files.rs) now cover permissions, symlink handling and atomic rename. Check concurrent writers and teardown. |
| [graphics-compositor](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/crates/graphics-compositor/native/stream_abi.c) | 19 | Keep native lock initializers. Rust handles scheduling, startup and synchronization. Check [stream behavior](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/graphics/test_stream.c) and priority on a live desktop. |
| [graphics-metal](../crates/graphics-metal/native/) | 56 | Host compiler (9) and NIR builders (47) at the baseline. Rust now selects stage keys and maps uniform IDs. Keep private Mesa field access and generated builders native. Preserve the [29 program hashes](../graphics/metal/shaders/programs.sha256). |
| [hevc-videotoolbox](../crates/hevc-videotoolbox/native/provider_spi.c) | 3 | `mhp_image_name`, `log_note` and `install` use dyld, the SDK log encoder and constructor. Preserve the pinned class records, constants and callback layouts. Session logic is in Rust. The Intel slice omits this provider. |
| [kernel-el1](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/kernel-el1/native/el1_bindings.c) and [tools-cpu-translate](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/tools-cpu-translate/native/host_abi.c) | 23 | At the baseline, EL1 (18) and host (5) both called [a76.h](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/a76.h) through `el1_instruction` and `a76_kernel_instruction`. Both now call [kernel-a76](../crates/kernel-a76/src/lib.rs) directly. Neither C file contributes code to the production links. Keep the [platform comparison](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/cpu/platform.c) and [CPU harness](../tests/cpu/run.py). |
| [tools-gpu-test](../crates/tools-gpu-test/native/) | 56 | NIR (27) and device (29). Inspect draw defaults in `pectin_gpu_draw_init` and see [Rust validation](../crates/tools-gpu-test/src/ffi/device.rs), which replaced `pectin_gpu_validate`. Keep `probe_bo_memory` signal recovery wholly native. The [build](../crates/tools-gpu-test/native/build.sh) links [command_decoder.c](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/graphics/command_decoder.c) from the test tree. Keep that consumer when retiring comparisons. |

### C++ headers in crates

At the baseline, the driver configurations selected 316 definitions under `driver-*`, 21 under `platform-*` and
three under `kernel-*`. Of these 340, 297 contained a `pectin_*` call, counting matches to `\bpectin_\w+\s*\(` inside
the function body. Many wrappers still perform work around that call. Review those operations with the crate owner.

| Starting points | Remaining decision or constraint |
| --- | --- |
| [Camera](../crates/driver-camera/native/rp1.hpp), [audio](https://github.com/nikhil-pandey/pectin/blob/52d928b246d40f49f6d92a7e8b60c626a6ea7a7b/crates/driver-audio/native/record_loan.hpp), [RTC](https://github.com/nikhil-pandey/pectin/blob/d222ae2891e86ef7a13910bee47f2d0695843040/crates/driver-rtc/native/rtc_policy.hpp) | At `ccd8cfe`, [direct Rust tests](../crates/driver-camera/src/tests.rs) replaced the migration-only register wrappers. The [original master](../drivers/camera/cam_rp1_regs.hpp) retains both byte orders. `RecordLoan::capture` copies fixed native arrays under the display lock. `MailboxClock` retains write history and passes it to [Rust](../crates/driver-rtc/src/clock.rs) for updates. |
| [NVMe](../crates/driver-nvme/native/nvme.hpp), [SDHCI](../crates/driver-sdhci/native/card_layout.hpp) | Inspect `run_io` reset and retry order, `Cursor::reap` and `Cursor::execute`. Preserve volatile completion reads before the doorbell. The [SD inspector](../crates/driver-block/src/gpt/card.rs) leaves the 512-byte verified header copy in the native transfer callback while the freestanding helper uses reserved x18. |
| [GPU](../crates/driver-gpu/native/memory.hpp), [mailbox](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/crates/platform-mailbox/native/mailbox.hpp), [USB](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/crates/driver-usb/native/usb.hpp) | Check `PageTable::populate` callbacks and `single` against mapping and lock lifetimes. At the baseline, `config_read` and `config_write` still walk shared configuration bytes in C++. Preserve byte order and mask semantics through any port. |

At `78de17a`, the seven extra definitions included `default_params`, `cap_index`, `collapse_to_endpoints` and
`append_dec` in [DVFS](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/crates/driver-power/native/dvfs_policy.hpp). At `2ee8a6b`, the
[native fixture](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/drivers/cpu_dvfs_host_test.cpp) and [Rust cases](../crates/driver-power/src/tests.rs)
stopped needing these four wrappers. The [identity workload](https://github.com/nikhil-pandey/pectin/blob/d80e0da6c32e43a00eb50856c12c8e110236c158/tests/drivers/keystore_identity_test.cpp)
dropped the other three wrappers. The [Rust unit test](../crates/kernel-keystore/src/sha256.rs)
retains the three fixed vectors and [identity cases](../crates/kernel-keystore/src/identity/tests.rs)
use the same Rust derivation as startup. Only the result layout crosses the native boundary.

At `8c2e527`, [camera](../crates/driver-camera/src/tests.rs) and [SDHCI](../crates/driver-sdhci/src/tests.rs)
cases moved to five direct Rust tests. The [native driver audit](rust-driver-audit.md#capture-decode-and-gpu)
tracks the remaining camera and GPU boundaries. See [storage and networking](rust-driver-audit.md#storage-and-networking)
for the NVMe and SDHCI decisions and the Ethernet, Bluetooth and Wi-Fi callers selected after `fb64a6e`.

For [RTC](rust-driver-audit.md#firmware-power-and-expansion), Rust calls the mailbox transport directly.
At `e0cfc4c`, [direct Rust tests](../crates/driver-rtc/src/tests.rs) replaced the register validation, request
construction and write evaluation exports. The [host fixture](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/drivers/rtc_rust.hpp) has since dropped
`pectin_rtc_response` too. It now supplies replies through the production sample and update operations.

## Retained comparisons

These 558 definitions fall outside the selected translation units. Some are consumed only through tests that
include a source file or extract part of it. Check those consumers before retirement.

| Source | Definitions | Rust owner and retirement dependency |
| --- | ---: | --- |
| Compiler `air_bc.c`, `air_math.c`, `air_reflect.c`, `air_stitch.c`, `air_metadata.h`, `mfcs_zstd_stubs.c` | 97 | `graphics-air` and `graphics-compiler`. Preserve [reflection and stitching fixtures](../graphics/compiler/BUILD.bazel) and compare the compatibility exports. |
| Compositor `stream.c` | 22 | `graphics-compositor`. The offline suite still runs ThreadSanitizer on the C implementation. |
| Metal `packaging/slice.*`, `shaders/compile.cpp`, `shaders/recipes.hpp` | 36 | `graphics-metal`. Preserve the original tools and headers for [shader and slice comparisons](#current-comparison-consumers). |
| V3D `mfv3d_*.c` and `mfv3d_cl.h` | 172 | `graphics-v3d`. [Bazel](../graphics/v3d/BUILD.bazel) extracts shader reference fragments and exposes the job source. [Queue tests](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/graphics/test_queue.c) inspect internal state. |
| HEVC `lib/` (68), `src/` (122) and `plugin/` (2) | 192 | `hevc-commands`, `hevc-decoder`, `hevc-videotoolbox`. Keep the duplicate `hfe_check_fifo` source accounted for under both consumers. [Contexts](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/hevc/contexts.c) includes `emit.c` directly. [The Makefile](../Makefile) still compares headers and runs C fixtures. |
| GPU `gpu_test.c` (27) and Rosetta `hook.c` (12) | 39 | `tools-gpu-test` and `rosetta-hook`. Compare offline logs and command dumps, then live GPU results. Verify the optional translator image and translated applications when the Apple package is available. |

### Current comparison consumers

These changes follow `9c4c52b`. The counts above stay tied to the original audit. Track
[final retirement](rust-retirement.md) and hardware verification separately.

- **Fixed shaders.** The retained [C++ compiler](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/metal/shaders/compile.cpp) and
  [recipes](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/metal/shaders/recipes.hpp) matched the [Rust recipes](../crates/graphics-metal/src/recipes.rs)
  with the [V3D adapter](../crates/graphics-metal/native/fixed.c) and [Rust NIR builder](../crates/graphics-metal/src/nir.rs).
  All 11 JSON records (31,056 bytes) and the 42,701-byte generated header matched byte for byte. The
  [Python linker](../graphics/metal/shaders/link.py) checked [29 program hashes](../graphics/metal/shaders/programs.sha256)
  for 11,296 resident bytes. All seven [shader checks](../tests/graphics/test_shaders.py) and both notice checks passed.
  At `65b540a` the [Rust linker](rust-host-tools.md#fixed-metal-programs) produced the same header. The
  Python script remains available as a reference.
- **Metal slice conversion.** At `967b21c` the [C++ SDK workload](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/metal/test_slice.cpp) retained
  its assertions and checked [11 shared words](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/metal/slice_words.inc) against native bitfields. The
  [Rust fixture](../crates/graphics-metal/src/slice/tests.rs) uses those words to call the converter directly,
  covering offsets, bindings, rebases, empty pages and invalid records. The
  [former test adapter](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/metal/slice_rust.hpp) from `4c4a4e6` was dormant. `make test-slice` passed. All six
  Metal targets passed uncached in default, optimized and native sanitizer builds. The Rust command,
  [original C++ tool](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/metal/packaging/slice.cpp) and existing arm64e output matched across all
  32,090,352 bytes.
- **V3D half precision.** [Rust](../crates/graphics-v3d/src/shader/nir.rs) follows uses of a widened value
  through up to three absolute value, negate, saturate or move operations to find a comparison. The
  [Mesa adapter](../crates/graphics-v3d/native/mfv3d_shader_abi.c) exposes one ALU use at a time through
  `pectin_half_next_use`. It retains opcode names, use lists and exact flag updates. The
  [prepared shader](https://github.com/nikhil-pandey/pectin/blob/2380d8a49de09b0d23792dacfe4c5f9d0801a72c/tests/graphics/test_prepared.c), [compositor](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/graphics/test_mfws.c)
  and offline diagnostic runs reached no qualifying traversal. A separate trace of 1,920 graphs matched
  [the retained C implementation](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/graphics/v3d/mfv3d_shader.c) on serialized NIR and 8,320 ordered visits
  across 1,280 qualifying traversals. Check live rounding and cache reuse in the final Pi pass.
- **V3D teardown.** At `39e83ec`, [`mf_device_finish`](../crates/graphics-v3d/src/device_ffi.rs) began calling
  [`free_cache`](../crates/graphics-v3d/src/shader/sys.rs) directly in Rust. After GPU use and compilation end,
  teardown drains the cache queue and frees the cache before destroying the compiler. The production ABI dropped
  `mf_shader_cache_free`. The [host stub](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/graphics/device_mesa.c) still checks this ordering.
- **V3D cache tests.** Only [the prepared shader workload](https://github.com/nikhil-pandey/pectin/blob/2380d8a49de09b0d23792dacfe4c5f9d0801a72c/tests/graphics/test_prepared.c) needs
  `pectin_prepare_render`, `pectin_prepare_kernel`, `pectin_prepare_stored` and `pectin_shader_is_entry`.
  [Its test adapter](../crates/graphics-v3d/src/shader/nir/prepared_test.rs) now builds in
  [`//crates/graphics-v3d:prepared_test`](../crates/graphics-v3d/BUILD.bazel). Swapping only the V3D archive
  removed those four local symbols from both signed ARM slices. Each still exported only `PectinV3DDevice`.
  Signature and notice checks passed, as did the native workload with ASan and UBSan.
- **HEVC layout.** The [VideoToolbox session](../crates/hevc-videotoolbox/src/engine_kernel.rs) now uses
  [`hevc-layout`](../crates/hevc-layout/BUILD.bazel) directly. The [Metal build](../graphics/metal/build.py)
  links the provider without a separate command archive. The [kernel service](../drivers/video/hevc_service.cpp)
  also calls the layout and register libraries through [driver-hevc](../crates/driver-hevc/).
  The [engine comparison](../tests/hevc/BUILD.bazel) links the original C layout for the C engine. [Direct Rust cases](../crates/hevc-layout/src/tests.rs) exercise stripe and
  row boundaries alongside the existing C, Rust ABI and parity targets.
- **HEVC contexts.** At `861b610`, [separate processes](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/hevc/contexts_parity.sh) replaced the
  `pectin_test_contexts` bridge. The [C fixture](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/hevc/contexts.c) and
  [Rust emitter](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/crates/hevc-decoder/src/contexts.rs) matched all 491,520 bytes from 1,536 CABAC cases.
  [Make](../Makefile) checks the Rust output against the existing digest.

## Assembly

The counts below cover standalone assembly files. The [Stage 1 templates](../crates/tools-image-builder/native/)
moved from Python strings at `4bdb1a2` and `ced038d`. Their assembled prefix still declares `_start` once.
The [Rust generator](../crates/tools-image-builder/src/stage1.rs) selects instructions and payload addresses.

Eight files outside the tests declare 21 globals. The three test files declare another 21. Count operands of
`.global` and `.globl` per file, splitting on commas. The count includes aliases, range boundaries and
vector tables. Inline assembly in C, C++ or Rust is outside this file inventory.

| Source | Global names | Owner and reason for assembly |
| --- | ---: | --- |
| [cpu.S](../kernel/shim/cpu.S) | 4 | `kernel-el2`. `_start`, `el2_secondary_trampoline`, `enter_el1_kernel` and `el2_vectors` establish stacks, save register frames and implement exception return. Preserve vector slot spacing and the [image layout](../kernel/pack.py). |
| [interrupts.S](../kernel/translation/interrupts.S) and [fast_path.S](../kernel/translation/fast_path.S) | 5 | `kernel-el1`. The FIQ and IRQ routes carry XNU register state. `platform_el0_sync` uses live EL0 registers. Preserve its instruction emulation, `platform_float` call and return to XNU for unhandled cases. Check fixed dispatch slots and [release-specific continuation addresses](../kernel/translation/el1.py). |
| [unaligned.S](../kernel/translation/unaligned.S) | 5 | `kernel-el1`. `user_read` and `user_swap` sit in a bounded fault-recovery interval. Preserve `platform_kernel_fault`, frame layout and atomic instruction boundaries. |
| [complex_float.S](../kernel/translation/complex_float.S) and [x86_float.S](../kernel/translation/x86_float.S) | 4 | `kernel-el1`. `vector_run` and `x86_run` each have a second spelling with a leading underscore. Keep FPCR, FPSR, register preservation and the instruction table strides together. |
| [hook.S](../tools/rosetta/hook.S) | 2 | `rosetta-hook`. `hook_entry` transfers control to Rust. `append` replays the displaced prologue and resumes the translator. Check the [hook link](../tools/rosetta/adapt.py) against both translators. |
| [tryboot.S](../crates/tools-lab/recovery/tryboot.S) | 1 | `tools-lab`. The [recovery image](../crates/tools-lab/prepare.py) needs a Linux ARM64 `RESTART2` call carrying `0 tryboot`. Preserve its no-libc entry and exit on failure. |
| [entry.S](../tests/cpu/entry.S), [fast_path_entry.S](../tests/cpu/fast_path_entry.S), [emulation_entry.S](../tests/cpu/emulation_entry.S) | 5 + 3 + 13 | [QEMU CPU suite](../tests/cpu/run.py). These supply synthetic entry points, register frames, fault continuations and atomic workloads. Preserve them as independent callers. |

The CPU suite does not exercise the live 26B131 interrupt routes. Check interrupt delivery, user faults, translated
applications and release image limits on the 8 GB Pi 5. Verify recovery separately on an authorized lab setup.
