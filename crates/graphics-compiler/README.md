# Metal compiler

The Rust compiler plans dispatches, prepares render passes and manages texture reuse. Its
[native adapter](native/compiler_abi.c) owns the compiler locks, Mesa objects, SDK constants and
diagnostic sinks. These operations share one translation unit and device. The production build links the
adapter from `libair2nir.a`. Tests that inspect private state include the adapter directly. They used to
include another copy in `graphics/compiler/mfcs.c` at `0666e381`. The independent shader references,
capture hooks and comparison queries stay under `PECTIN_COMPILER_COMPARISON`.

The [offline pipeline workloads](src/pipeline_test.rs) each start with a fresh device and one assembled
AIR module. Their adapter uses `PECTIN_PIPELINE_TEST` to expose the private templates, scratch words and
Mesa inline accessors while preserving the production compiler and queue paths. Rust checks the grid
loads and dispatch results, inferred address spaces, vertex amplification and RG11B10Float drawing.
The [argument buffer fixture](src/pipeline_test/argument_buffer.rs) adds the comparison hooks for native
variant compilation. It checks the actual offline submission logs and the
[AIR reflection tree](../graphics-air/src/reflect/argument_buffer.rs). The [clip fixture](src/pipeline_test/clip.rs)
compiles paired vertex and fragment stages, examines visibility commands and simulates GPU counter updates.
It reads the published pipeline directly and asks Mesa to pack each expected clip-distance slot. Compute
and render samplers share [V3D’s Mesa conversion](../graphics-v3d/src/shader/nir/half.rs) for half-float LODs.
The [configuration fixture](src/pipeline_test/config.rs) sets the Rust specialization threshold to zero
and observes priority changes on a real detached Darwin utility thread. The compiler adapter checks the
Mach thread info layout and the SDK's pthread storage.

[Device initialization](src/compiler_ffi/startup.rs) drains old jobs and clears shadows before replacing an explicit
backend. Rust owns the device, default IOKit client, active client slot and scratch buffer at stable addresses.
The compiler fixtures install a backend and configure a private shader cache directly in Rust.
A borrowed IOKit connection caches the first setup result. Under the compiler lock, Rust opens the
optional append log, identifies the IOKit client by its native operations table and publishes the scratch buffer
before reporting readiness. Only a successful borrowed connection setup enables the user cache.
The compiler publishes the open stream atomically for background workers and Metal failure reports.
Each log call uses stdio's original format, followed by a separate newline and flush.

The [Metal renderer archive](../../graphics/build.sh) links AIR, the compiler, compositor and one shared V3D backend.
The compiler already uses the hosted runtime. Its AIR and V3D dependencies use the same runtime to avoid a second
[panic handler](../../docs/issues/fixed/091-graphics-layout-panic.md). The standalone compositor and command-list
workloads retain their separate archives.
The [depth and stencil fixture](src/pass/creation/depth_stencil.rs) uses the shared Rust layout directly.
It compares independent UIF sample addresses with Mesa's tiled transfers. The
[native adapter](src/pass_ffi/depth_stencil.rs) checks the submitted lists with the independent command
decoder and reads each requested load and store through Mesa's V3D 7.1 packet unpackers.

[Compute creation](src/compiler_ffi/creation.rs) borrows a packed AIR constant table or packs the selected raw
rows. The [packing comparison](src/compiler_ffi/creation/parity.rs) still checks both scalar words and raw rows.
Rust checks backend readiness before opening an exclusive dump or allocating a template. Regular, linked and
OpenCL kernels share one [AIR translation](../graphics-air/src/llvm/translate.rs) under the compiler lock.
Rust rejects a non-kernel before scanning resources and releases its shader before freeing the private allocation.
The native adapter checks the Mesa layouts used by the resource scan.
Rust calls Mesa directly to print a shader when requested.

[Compute dispatch](src/compiler_ffi.rs) waits for conflicting render work before resolving each planned box
through the [variant cache](src/compiler_ffi/cache.rs). A cache miss inserts the full key before lowering.
Rust publishes the result in that same record. A repeat request reports a previous failure without retrying it.
Rust allocates and walks the locked list directly. It clones the template and lends the key and
texture outputs to the [lowering context](src/sampling_nir/lower.rs). It selects the texture mask, runs the cleanup
passes before hoisting and reads the resulting shared size before placing threadgroup buffers. V3D takes
the clone directly from Rust on both success and failure. Teardown saves the next node before releasing any
compiled program and freeing the current record. Only after unlocking does it release the template and pipeline.
The [variant workload](src/compiler_ffi/variant_test.rs) uses the same cache request with a Rust closure
that consumes each private clone before hardware compilation. It compares the serialized shaders, texture
units, fetch masks, loop divergence, diagnostics and cache hits for all 4,015
[original inputs](https://github.com/nikhil-pandey/pectin/blob/678702a4/tests/graphics/test_variant_nir.c).
It also checks 65,536 format masks. Its [reference cache](src/compiler_ffi/cache/reference.rs) follows
the [original lookup and pass order](https://github.com/nikhil-pandey/pectin/blob/7f3d61e7/tests/graphics/variant_reference.inc).
The [instruction visitors](src/coarsen_ffi/instructions/reference.rs) derive partial IDs, buffer placement and
shared-memory packing from raw Mesa operands. The [Rust fixture](src/sampling_nir/fixture.rs) owns each
Mesa shader and its builder, creates independent clones and serializes them before releasing their roots.
The texture probes visit instructions directly and report progress for each function. They preserve
the original successor before each rewrite, even when the visitor removes an instruction or splits a block.

The [dispatch workload](src/compiler/parity.rs) runs in `:compiler_test`. It compares creation, variant lifetime,
preparation and completion traces, resource binding and threadgroup storage with the
[original expectations](https://github.com/nikhil-pandey/pectin/blob/05e619e8/tests/graphics/dispatch/parity.c).
Its [independent planner and scheduler](src/compiler/parity/plans.rs) preserve the
[original loops](https://github.com/nikhil-pandey/pectin/blob/05e619e8/tests/graphics/dispatch/reference.inc)
for all 6,336 plans and 284 scheduler runs, including failure timing and per-axis limits.

The [partial-group workload](src/pipeline_test/partial_groups.rs) captures each lowered shader before V3D consumes it.
The [interpreter](src/pipeline_test/partial_groups/mesa.rs) reads control flow, SSA indices and active ALU
swizzles from the clone. Each dispatch slice advances in lockstep using Mesa's constant evaluator before
the offline submission. Rust checks barrier participation in each set of 16 lanes
and compares the contents and write counts of each output vector against the requested grid.

Rust keeps the planned grid and boxes through submission. Each selected program lends its two timing fields
until the box finishes, including on failure. Rust reads the last device status and formats the failing slice
and group estimate before stopping the timer. It releases the acquired texture pins and temporary arrays
before writing dispatch, texture or failure details to the compiler log.

The [resource scan](src/coarsen_ffi/analysis.rs) reads Mesa opcodes and intrinsic names. The
[classifier](src/compiler.rs) selects source one for an SSBO store and source zero for buffer reads,
atomics and image stores. The [intrinsic reader](src/sampling_nir/lower/intrinsic.rs) checks the
generated source count before reading a constant. A dynamic buffer index marks every buffer. Only
sampling instructions read the sampler index. The [shader walk](src/nir_ffi.rs) visits each function
with an implementation in Mesa's control-flow order.
The [texture access workload](src/texture/access/tests.rs) covers aliasing through active bindings, fetch
order and sparse dispatch thresholds using the [same selection rules](src/texture/access.rs) as the compiler.
The same `:compiler_test` target runs the [key comparisons](src/texture/parity.rs) against the
[original 105-entry catalog](src/texture/format/parity.rs) and [sampler calculations](src/texture/parity/samplers.rs).
It checks every 16-bit inline sampler pattern, 65,536 compute masks and 256 fragment masks per format.
The [sparse input adapter](src/texture_ffi/parity.rs) writes only selected slots, leaving the rest of an
unbound descriptor uninitialized. The native texture adapter checks V3D format tags at compile time.
A query-only texture contributes dimensions to the parameter block.
Only storage textures need byte spans. Each [texture scan](src/tmu_ffi.rs) starts with a fresh copy of
the read-only shader cursor. [Workgroup analysis](src/coarsen_ffi.rs) collects sites and use links before
editing the graph. The [control-flow walk](src/coarsen_ffi/nodes.rs) visits sibling lists in order.
It reads loop divergence only after analysis on the private clone.
The [operand walk](src/coarsen_ffi/edges.rs) follows Mesa's source order twice over the unchanged
graph, first to count the operands and then to record their addresses. The use list includes
branch conditions as well as instruction operands. Before [extracting a range](src/coarsen_ffi/ranges.rs),
Rust checks that its endpoints belong to the same sibling list and appear in order. The extracted list
stays at a fixed address until Mesa reinserts it inside the new loop. For [phi lowering](src/coarsen_ffi/locals.rs),
each predecessor stores its value before a terminating jump. The merge block reloads the temporary after
the complete run of phi instructions.
The [workgroup inputs](src/sampling_nir/fixture/workgroup.rs) supply the same 16 shader shapes to
`:coarsen_nir` and `:variant_nir`. The [coarsening workload](src/coarsen_ffi/workload.rs) compares every
usage field, loop divergence, success or failure and the serialized graph across ten workgroup sizes.
It also retains the [eight nested-control cases](https://github.com/nikhil-pandey/pectin/blob/0a16c0d1/tests/graphics/test_coarsen_nir.c)
with explicit expectations for barriers, jumps and divergent loop exits.
The [reference scan](src/coarsen_ffi/analysis/reference.rs) reads raw bindings and repeats the original cleanup
on a separate clone. Its [control-flow walk](src/coarsen_ffi/reference/flow.rs) checks both arms of each
conditional and inspects the final Mesa block directly for jumps.
The [reference transformation](src/coarsen_ffi/reference/transform.rs) follows the
[original workgroup pass](https://github.com/nikhil-pandey/pectin/blob/b2dfc3e7/tests/graphics/coarsen_reference.inc).
It walks Mesa's live lists after each structural edit, assigns barrier-free segments and carries values
between rounds independently of the production planner. Both sides use the same Mesa builders and run the
original cleanup passes on separate shaders. The comparison includes the serialized graph on rejection.

The [workgroup classifier](src/coarsen.rs) uses Mesa instruction kinds, intrinsic names and the
execution scope of each barrier. The [hoist planner](src/coarsen/hoist.rs) distinguishes deferred
imageblock stores from stores already promoted for parallel execution. The guard matcher and flush
lowering share a [scalar reader](src/coarsen_ffi/hoist.rs) and V3D's checked
[ALU input view](../graphics-v3d/src/shader/nir/half.rs). Vector constructors select the operand by channel.
Other supported operations select the swizzle on each input. The [guard edits](src/coarsen_ffi/hoist/edits.rs)
verify that a branch's values stay in its block before unwrapping it. A guarded mailbox read starts after
the merge block's phi instructions. The
[pass driver](src/coarsen_ffi/passes.rs) visits the original stores in order and stops on the first missing
format or unsupported slice. Only a completed, nonempty flush invalidates metadata and runs final cleanup.
The [Rust imageblock builder](src/sampling_nir/imageblock.rs) emits the shared load, widens narrow lanes and
constructs each pixel loop. Rust reads the five original operands on demand and preserves the access flags
that select parallel execution. The driver runs each cleanup pass between walks so no instruction handles
survive dead code elimination.
The [hoist workload](src/sampling_nir/lower/workload/hoist.rs) compares 9,450 pairs of compute shaders.
Its [reference traversal](src/coarsen_ffi/hoist/reference.rs) reads the live graph after each edit. It
checks serialized control flow and shared memory size, with separate checks for both incoming values of
the original merge phi when a value escapes a branch.
The [flush workload](src/sampling_nir/lower/workload/flush.rs) compares cloned shaders with an
[independent reference](src/texture/format/reference/flush.rs) for all sixteen slice formats. It checks
partial replacements, failure flags and diagnostics as well as the serialized store and loop instructions.

[Pipeline queries](src/compiler_ffi/metadata.rs) borrow the immutable prefix of the compute pipeline.
Rust owns the entire pipeline and variant records. Mesa lends each instruction to its
[shader and lowering context](src/coarsen_ffi/passes.rs) during a traversal. Rust reads the published
[AIR record](../graphics-air/src/nir/interface.rs) and usage scan directly for properties, threadgroup buffers,
tile planning and argument bindings. A missing binding leaves the caller's output untouched. Render stages
share the same lookup using their published AIR records. Mesa still supplies the live shader's
static shared size and texture instructions. Rust sets the sampling override outside this borrow before dispatch.

The standalone [compute and render workload](src/mfcs_test.rs) uses `:mfcs_test`. Link its archive
with the [compiler adapter](native/compiler_abi.c) built with `PECTIN_COMPILER_COMPARISON`, the
[packet decoder](../graphics-v3d/src/decoder.rs) and the same renderer libraries as the other
compiler fixtures. The [device](../../graphics/metal/device.m) reads the aggregate properties and layouts.
The [capture pipeline owner](src/mfcs_test/render.rs) and [pipeline fixtures](src/pipeline_test.rs) call
the same [Rust creation and release functions](src/render_ffi/lifetime.rs) as Metal. Rust reads the
compiler's readiness flag and the published pipeline key directly. The
last creator unlinks shared pipelines before releasing its reference. Background cancellation detaches
the queue under its lock and reports the count after processing the detached jobs.
The [threadgroup workload](src/mfcs_test/threadgroup.rs) reads the advertised thread count and argument
sizes directly and checks all four dispatches at the dynamic memory limits. The
[tile workload](src/mfcs_test/tile.rs) checks render target zero for the 13 QuartzCore kernels and compares
downsampled textures, blurred attachments and luminance sums against the Apple captures on hardware.

`test_mfcs [--hw] [--cache directory] [air-directory]` uses `out/test/mfcs` when the directory is omitted.
The other modes are `--rg16`, `--ci-replay directory`, `--rp directory` and `--rp-all [directory]`.
The [WindowServer workload](src/mfcs_test/quartz/storm.rs) runs before other cases can start compiler
threads. It loads up to 160 pipeline descriptions, checks shared references and cancellation, then
requests the missing variants again and checks that polling does not repeat completed work. The two
creation rounds measure the process footprint through Mach. `MF_TEST_APP_CREATE` selects the separate
application sequence that requests only the first variant.
The [QuartzCore replays](src/mfcs_test/quartz/draws.rs) bind captured vertex, fragment and index buffers,
then poll the selected variant before and after each draw. The [pixel comparison](src/mfcs_test/quartz/compare.rs)
regenerates the target and texture patterns from the [capture tool](../../tests/graphics/mfcs/qcrp_pattern.h).
For extended-range Color blends with a constant source, it measures both GPUs against an independent
double-precision blend.
The [AIR kernels](src/mfcs_test/kernels.rs) share a deterministic stream of buffer and texture inputs
through CoreImage and MPS. Their [CPU reference](src/mfcs_test/kernels/texture.rs) models Apple chroma
reconstruction and edge handling. The [integral kernels](src/mfcs_test/kernels/integral.rs) compare
columns first, then build the row reference from the actual intermediate texture.
The [VideoToolbox transfer](src/mfcs_test/kernels/transfer.rs) checks captured luma and chroma planes.
The [backdrop captures](src/mfcs_test/kernels/backdrop.rs) and [render cases](src/mfcs_test/constants.rs)
resolve named and indexed constants directly against the AIR module for each stage.
The [CoreImage replay](src/mfcs_test/kernels/replay.rs) reads the captured dispatches in order, creates
each requested pipeline once and keeps upload slots across pipeline changes. It selects the first matching
`pNNN_*.bc` in filename byte order and compares the captured destination bytes on hardware.
The [application capture reader](src/mfcs_test/application.rs) accepts up to 256 descriptors with eight
linked functions each. `--rp` requests a draw immediately after each creation. `--rp-all` requests all draws
after the final creation. `RP_NO_LINKED` suppresses the linked function count in either mode.
The [RG16Uint case](src/mfcs_test/render.rs) checks both halves of all 4,096 jump-flood seeds on hardware.
The [depth-bounds cases](src/mfcs_test/depth.rs) compare pixels on hardware and validate the submitted
packets offline, including the count and limits of bounded draws.
The [geometry captures](src/mfcs_test/geometry.rs) read the emitted vertex stride and the number of jobs
ended by barriers, including a barrier with no intervening draw. The private-array and non-finite cases
compare RGBA32Float pixels bit for bit. The depth-state comparison retains the one-row slope exception.
The [swizzle cases](src/mfcs_test/textures/swizzle.rs) check reads and compute and fragment samples using
the formats and samplers in [swz_cases.h](../../tests/graphics/mfcs/swz_cases.h). The same fragment pipeline
draws 32 textures in three frames. The last frame must miss the cache only for the changed generation.
The [texture types](src/mfcs_test/textures/types.rs) use the sampler order from
[tt_cases.h](../../tests/graphics/mfcs/tt_cases.h) and pack tight captures into 64-byte rows with 256-byte
level alignment. The [comparison](src/mfcs_test/textures/types/compare.rs) checks written texels, read and
sample tolerances and whether V3D's anisotropic taps are closer to Apple's anisotropic or isotropic result.
The [multisample captures](src/mfcs_test/geometry/multisample.rs) check each stored sample, the hardware
resolve and a fragment shader's weighted sum. Their [comparison](src/mfcs_test/geometry/multisample/compare.rs)
allows 0.25% of samples or pixels at triangle edges and 8% variation in alpha-to-coverage counts. Five
invalid configurations must produce the expected diagnostics.
The [layered and point cases](src/mfcs_test/geometry/layers.rs) check the viewport and every array slice.
Pixels outside the active layers must remain byte-identical. Within the pass the comparison accounts for
vertex snapping at triangle edges and one-pixel rasterization differences for lines and points.
The [blit workload](src/mfcs_test/blit.rs) checks 126 fill ranges and 206 copy layouts, including padding
around the destination. The [embedded modules](src/mfcs_test/embedded.rs) read the plug-in's generated
AIR headers at compile time. The [linked and quad cases](src/mfcs_test/linked.rs) check the missing
function diagnostic, exact floating-point output, lane order and both shuffle axes.
The [mip workload](src/mfcs_test/mip.rs) dispatches one level at a time, with an exact sampler on the
2D kernel. It compares all channels and planes using the original per-format tolerances. The 2D cases
retain their buffers until exit and can dump pitched output rows under `MFCS_DUMP_DIR`.

[Compute properties](src/compiler/pipeline.rs) preserve the separate C and Metal limits. The C API reports
256 threads for a null pipeline. Metal's built-in kernels instead allow 1024 threads with execution width 32
and eight bytes per imageblock pixel. AIR pipelines use width 16. A descriptor limit clamps against the largest
runnable group, which can exceed the advertised size for subgroup kernels. Compiled imageblocks use dispatch's
wrapping 32-bit alignment, matching the original `~15u` mask even for wider Metal dimensions.

[Pipeline creation](src/compiler/tile.rs) checks the compiled kernel before Metal publishes either kind of
pipeline. A compute pipeline rejects tile targets. A tile pipeline rejects an explicit imageblock and an
out-of-range target mask before querying the descriptor. Its native readers lend the color attachment list
and copy each pixel format in slot order until a required slot is missing. Objective-C releases a rejected
pipeline after Rust returns.

[Tile dispatch](src/compiler/tile.rs) checks pass compatibility before either encoder flushes its draws. Only
the single-attachment encoder requires color attachment zero at this point. The application encoder keeps its
attachment formats for the entire pass, so Rust can identify all colors to reload when the pass resumes.
After the flush, Rust checks the kernel's thread dimensions and requests only the attachments named by its
target mask. The [reader](native/tile_pass.h) copies retained texture fields without messaging the encoder.
Objective-C saves the selected texture slots, dispatches the kernel and restores them in the same order.

The [submission](src/compiler_ffi/submission.rs) owns one variant slot per box and a shared shadow table.
[Binding](src/compiler_ffi/bindings.rs) starts after all boxes compile. The first variant supplies the
common sampler and texture fields. Each selected variant supplies its physical workgroup size and receives
its own timing update, including after a failed slice. Rust clears the parameter area and initializes the
[V3D dispatch](../graphics-v3d/src/compute_ffi.rs) under the compiler lock. A nonempty `setBytes` upload
uses scratch without reading a client handle. Missing read slots share the first cleared range. Both
temporary `useResource` arrays stay live through the last slice and shadow release. Even a partial
allocation follows the same cleanup order. The timing estimate uses a fused multiply-add on ARM64 and
separate operations on Intel to match the native slice schedule.

The [render workload](src/render/parity.rs) in `:compiler_test` preserves the
[original inputs](https://github.com/nikhil-pandey/pectin/blob/6fd38cb8/tests/graphics/render/parity.c) and
[independent calculations](https://github.com/nikhil-pandey/pectin/blob/6fd38cb8/tests/graphics/render/reference.inc).
The [scheduler](src/schedule/parity.rs) checks compiler callbacks, queue ownership and failure order. The
[key comparison](src/render_ffi/parity.rs) checks bytes and capacities for 512 local and disk key pairs.
The [raster comparison](src/render/raster/parity.rs) compares complete zeroed draw records after applying the
selected state. The [native Mesa fixture](../../tests/graphics/job_packets.h) checks the draw offsets and
the blend factor and operation numbers used by the [color comparison](src/render/parity/colors.rs).

[Render creation](src/render_ffi/lifetime.rs) rejects an unavailable backend before borrowing the descriptor.
With rasterization disabled, the [stage planner](src/render/templates.rs) removes the fragment stage from a
private copy. It checks sample count before allocation and validates the color attachments afterward, preserving
the original error order. The [pipeline owner](src/render_ffi/pipeline.rs) initializes the Darwin mutex and
condition variable in place. The native adapter checks both SDK layouts. Rust checks the offsets of each pipeline field.

[Pipeline lifetime](src/render_ffi/lifetime.rs) separates creator claims from references held by queued translation
and variant jobs. Rust owns the registry head and queue. The SDK initializes the registry and queue locks
and the worker condition variable. A matching deferred pipeline gains a creator under the registry lock.
A new pipeline keeps its own names and constant tables. The compiler publishes it before queuing translation.
Each accepted job takes a reference under the pipeline lock and releases that lock before publication to
the worker queue.

The [compile queue](src/schedule_ffi.rs) holds the list, thread count and idle count under one pthread mutex.
Rust signals the condition while holding the mutex, including after a failed worker start. A worker releases
the mutex before freeing its job or locking a pipeline. The [thread setup](src/render_ffi/thread.rs) gives
each compiler thread an 8 MiB stack for recursive shader processing. Detached workers run at utility
priority. Joinable helpers inherit the compiling thread's QoS. The SDK supplies the QoS classes and
detached state. Each [variant compilation](src/render_ffi/variants/lender.rs) owns both shader pointers
through the last helper join. Each shader gets a temporary [lowering context](src/sampling_nir/lower.rs)
that borrows its key and the variant's writable outputs. Fragment and vertex passes share the mip mask.
Only the fragment pass allocates combined texture and sampler units.

Cancellation detaches the queue before inspecting the jobs. A draw may already have taken over compilation.
Each detached job still drops its reference. The last creator unlinks the pipeline before dropping its own
reference. When the final reference goes away, the compiler drains pending GPU work if the pipeline has variants,
then releases those variants, the shader templates and the registry key.

[Shader translation](src/render_ffi/translation.rs) uses the same stage sequence for immediate creation and
deferred work. It packs the selected constant rows before starting the timer. Disk keys omit module addresses.
Mesa hashes the key and both bitcode modules. Rust reads the V3D cache directly and retains the allocation
through restoration. The specialized fragment path uses the same cache interface. A failed copy or
clone resets both stages before the frontend lock is taken for translation. Fresh and restored shaders pass
the same input checks and texture scans before release or packing. Only the worker publishes a deferred result.
Input diagnostics pass the original shader or pipeline name directly to `snprintf` with the caller's byte
capacity. A rejected attribute reads its format only when reporting an unsupported format or buffer index.
Compute and render stages call [AIR](../graphics-air/src/llvm/translate.rs) directly. Both render stages share
the varying table under the frontend lock. Compute retains the device lock through setup timing. The
[texture builder](src/sampling_nir.rs) uses the AIR block decoder after checking the component counts.
For raw [texture reads](src/texture/texel.rs), Rust selects each stage's uniform buffer or the compute
storage buffer. It calculates both the binding index and the parameter byte offset from copied base values.
The two Mesa load operations receive only the selected index, address, width and alignment.

The [stage translator](src/render_ffi/translation/stages.rs) lends both stages the same AIR varying table.
It reads linked-function pointers only for stages with a nonzero link count. The disk key uses the
[V3D cache digest](../graphics-v3d/src/shader/mesa.rs) over the serialized key, vertex module and fragment
module in that order. A depth-only pipeline gets a real Mesa fragment shader with no outputs. Each stage
publishes its read-only flag independently before the translator scans the private texture and sampler masks.

With rasterization disabled, translation reuses the vertex position output or creates it before writing
`(-3, -3, -3, 1)`. This preserves vertex buffer writes while keeping the primitives outside the view volume.
The [specializer](src/render_ffi/variants/fragment.rs) uses a 250-instruction threshold for production
field discovery. Each compiler owns a private clone of the immutable template. Cache keys include the
configuration prefix and the original pipeline digest. The native adapter supplies Mesa's pass macros.
The [template driver](src/render_ffi/translation/storage.rs) packs both render stages and specialized fragments
through the [V3D serializer](../graphics-v3d/src/shader/serialization.rs). Each stage embeds its own Mesa blob
and retains the original shader's compiler options. A failed serialization retains the live shader.
Restoration attempts both stage copies before checking allocation status and both clones before checking
the pair. Rust stops the translation timer before reading the two live shader slots. It sets the vertex-only
flag after both stages are ready and reports a packing failure to the creator or worker.
A reset releases the graphs before finishing and reinitializing both blobs. Cache writes retain
the complete native AIR records, including padding, followed by the vertex and fragment payloads in order.

[Variant selection](src/render_ffi/variants.rs) uses the published pipeline for polls, predictions and draws.
Rust inserts each variant under the pipeline mutex. Its key and serial stay fixed while the compiling
thread fills its [V3D program storage](../graphics-v3d/src/shader/ffi.rs). The same mutex guards the runner
identity, completion and any diagnostic. Only successful variants release initialized V3D programs.
A poll rejects a missing pipeline before locking. It reads the [draw bindings](src/pass_ffi/draw/state.rs)
and translated AIR metadata directly, checks existing keys, and can enqueue a copy of a missing key.
The poll uses only the scheduling operations and never waits for compilation.
A draw checks for an already compiled fragment specialization before requesting the general key. A draw or
prediction can claim queued work under the pipeline lock. The owner releases the lock before compiling and
keeps the private shader and program slots alive until both the coordinate and vertex workers have joined, including when
fragment compilation fails. Rust publishes translation and variant results under the pipeline lock. Publication
wakes waiters only after the result and any diagnostic are ready. While waiting on the pipeline condition,
Rust requests the caller's QoS for the compiling thread and ends a successful override on wakeup. A caller
without a QoS class requests user-interactive priority, preserving WindowServer's fixed-priority path.

[Vertex shader reuse](src/render_ffi/variants/lender.rs) searches that same list twice. When V3D predicts
fragment inputs, it lends the slots to a synchronous Rust closure before compiling. A matching vertex program
can avoid starting a worker. Each worker takes its own shader clone and a separate program slot.
Rust prepares the render bindings, passes its worker entry to the pthread launcher and joins each started
thread. If the coordinate thread cannot start, the compiler runs its task after the fragment compile.
If the vertex helper cannot start, the caller releases its unused clone before finishing the fragment.
V3D then checks the actual fragment programs for compatibility. Only successful completed variants with
matching vertex bindings and point mode can lend a shader. Layered variants and borrowers cannot lend.
Rust reports the selected mode and instruction counts after the workers join. A predicted vertex program
that matches the actual inputs uses its worker's elapsed time. Other nonlayered variants report the time
spent borrowing or compiling the final vertex program on the calling thread.

The [Rust shader pass](src/nir_ffi.rs) and V3D share one [instruction walk](../graphics-v3d/src/shader/nir/traversal.rs).
Each function gets its own builder. Rust saves the next block before entering the current block and the next instruction
before each edit. Rust reports progress and preserved metadata per function. Each pass retains Mesa's validation,
debug printing, clone and serialization hooks, including passes that make no changes.
The [native adapter](../graphics-v3d/native/mfv3d_shader_abi.c) exposes Mesa's inline functions and checks the
instruction tags, debug masks and print state.

[Fragment specialization](src/render_ffi/variants/fragment.rs) revisits constant buffer loads after each
folding round. Partial replacements preserve the access flags, range and scalar alignment of unknown lanes.
After installing the private clone, Rust maps constant fragment buffer indices to their slots in the shared
draw table even when the byte offset is dynamic. Dynamic indices and the parameter block keep their slots.
The [Rust builders](src/sampling_nir/primitives.rs) insert each immediate before its load. The remap
reports progress to Mesa for every function, including those without a replacement.
[Render instructions](src/render_ffi/variants/instructions.rs) replace base vertex reads, flip point coordinates
and reuse one output for all valid XR stores. An invalid XR store fails the variant after the traversal.
These passes use the [shared Mesa variable accessors](../graphics-v3d/src/shader/nir/variables.rs) and
[intrinsic operands](src/sampling_nir/lower/intrinsic.rs). They check the variable mode before reading its
location and read the tile component only for a constant target of zero. The
[attribute passes](src/render_ffi/variants/attributes.rs) check both point outputs before
loading the size, then restore its width before storing it and reading the position. Stencil lowering visits
each output in list order and preserves the sample mask in the shader's written-output bits. The
[shader variable walk](../graphics-v3d/src/shader/nir/variables.rs) keeps each output linked through the last mode change.
The [attribute workload](src/render_ffi/variants/attribute_test.rs) compares all 808
[original shaders](https://github.com/nikhil-pandey/pectin/blob/1666b124/tests/graphics/test_attributes_nir.c)
before optimization. Separate Rust references for [outputs](src/render_ffi/variants/attributes/reference.rs)
and [system values and XR](src/render_ffi/variants/instructions/reference.rs) build the expected instructions.
It compares the serialized Mesa graphs, written-output masks, discard flags and both XR state flags.

The [compute pass driver](src/coarsen_ffi/passes.rs) keeps the original body stationary while Mesa
extracts its control flow. Rust emits the grid guard, reinserts the body and invalidates the metadata.
[Compute instructions](src/coarsen_ffi/instructions.rs) use the pass cursor to recover whole-group IDs,
replace threadgroup buffer offsets and pack aligned shared loads and stores. A partially covered offset
range leaves the load intact. Rust finishes inspecting the shader before reporting an unresolved offset.
The [shared-memory builders](src/sampling_nir/imageblock.rs) preserve the original base, address and alignment.

[Texture lowering](src/sampling_nir/lower.rs) shares the same instruction visitor across compute, vertex
and fragment programs. Rust selects formats and inline samplers, assigns each combined unit and records
whether a compute fetch uses the base level alone. Adding an explicit LOD can relocate Mesa's sources.
The [texture builder](src/sampling_nir/instruction.rs) looks them up again for each rewrite. A size query
sees the combined unit and final sampler dimension. Only ordinary bound stores read the texel operands.
An imageblock store stays in place for the later collective flush.

The [texel workload](src/sampling_nir/lower/workload/texel.rs) compares serialized Mesa shaders and
render mip masks against an [independent memory reference](src/texture/format/reference.rs). It covers
fetches, multisample reads, stores, direct imageblock writes and size and level queries before optimization.

The [texture opcode decoder](src/texture/tmu.rs) supplies the resource scan, TMU planner and
[memory sampler](src/texture/sampling.rs). The [Mesa source reader](src/sampling_nir/instruction.rs)
looks up the comparator only for shadow operations and the level or bias only for the matching opcode.
The [Rust builders](src/sampling_nir/primitives.rs) emit ALU operations, parameter reads, tile loads
and texture loads and stores. The [native adapter](native/compiler_abi.c) supplies Mesa's generated
opcodes and inline addresses and checks the layouts of the load and store indices.
The [detached sampling workload](src/sampling_nir/lower/workload/sample.rs) uses the same decoder as the
full texture pass. It checks the shader and mip mask against the [sampling reference](src/texture/format/reference/sample.rs)
across address modes, filtering, cube edges, gathers and LOD queries.

The [TMU workload](src/sampling_nir/lower/workload/tmu.rs) compares the shader and binding state with an
[independent selection and rounding reference](src/texture/tmu/workload.rs). It also checks
[base copies and sparse reads](src/texture/access/workload.rs) and the diagnostic for unsupported coordinate
widths. The graphics suite runs each workload in a separate process linked from `:texture_nir`.

[Texture binding](src/texture/tmu.rs) selects the sampler, format and mip count before looking up a copy.
The render pass estimates space before a split by counting each missing unit without checking format.
When binding a unit, it checks format against the copies still in the current job. Compute units share a
completed copy within the dispatch. Each unit keeps its own sampler state. Both paths report the original
texture slot on format failure. The render trace uses the original sampler before acquiring the shadow.

Both paths call [shadow acquisition](src/shadow_ffi/acquisition.rs) under the compiler lock. Rust selects
an entry, runs the [reservation](src/shadow.rs) and publishes any new pin using the actual pooled buffer size.
Rust records a miss before allocation and counts a reused entry only after pinning succeeds. The native pass
retains the V3D surfaces and GPU buffer handles. Render can defer a copy until the job needs it. Compute finishes
the copy before binding its surface and releases only the acquired slots if a later unit fails.

The [shadow workload](src/shadow/parity.rs) replays the original pool and cache removal order, including
the oldest eligible entry and pinned entries. The [view comparisons](src/shadow/parity/views.rs) cover
all mip levels, dirty masks, shared base views and the initialized prefixes used to budget copies.

[Shadow copies](src/shadow_ffi/transfer.rs) use the same [image layout](../graphics-layout/src/image.rs)
and [TFU encoder](../graphics-layout/src/transfer.rs) as V3D. The [render shadow table](src/shadow_ffi/binding.rs)
supplies the active slots and the count of completed copies for filling, checking receipts and releasing pins.
A clean hit needs no raster source. For a dirty slot, the compiler acquires each earlier reader's receipt before
inspecting unpublished views. A storage wait can retire earlier passes, so Rust reads the pinned entry's dirty
levels after that wait. A mip chain synchronizes its source once when required, then submits selected levels in
order. A failed queued submission stores a zero receipt. An encoding failure leaves that receipt untouched.
Both stop the copy at the first failed level. Rust reports the error before recording elapsed time.

[Buffer and shadow lifetime](src/shadow_ffi/storage.rs) is shared by compute, render and pending jobs.
An eviction immediately removes the entry from lookup. The last reader returns its buffer to the pool.
Abandoning a deferred copy also removes an invalid entry when its last pin goes away. Pass destruction
returns depth and stencil scratch first, then releases the shadows, job pool and upload arenas in order.
A backend change drains the pending queue and clears the cache and buffer pool while the old device is still
available. Rust owns the shadow entries, clock, transient BOs and job pool slots in one stationary table.
The compiler mutex protects all accesses, including invalidation by Metal. The isolated offline fixtures own
the same storage on one thread. Cache and pool operations borrow only their active fields so no table borrow
spans a device operation.

[Pass creation](src/pass_ffi/start.rs) validates the descriptor and allocates the
[recording](src/pass_ffi/record.rs) before taking the compiler lock. Rust checks each field offset. The
[compiler layout checks](native/compiler_abi.c) cover the embedded V3D types. The recording stays at its
allocated address through cancellation, synchronous completion or queue retirement.
Rust binds each color and its resolve before reserving a job pool.
When the pool is full, Rust retires one pending pass and takes a fresh snapshot before trying again.
Depth and stencil follow reservation. Only stencil uses a tiled surface. The first job keeps the requested
load actions. Later jobs reload stored samples from the [retained targets](src/pass/targets.rs). A rejected
allocation needs no unlock. If setup fails after allocation, Rust releases the pass under the compiler lock,
then unlocks before logging the caller's bounded diagnostic.

The [pass workload](src/pass/parity.rs) in `:compiler_test` checks the full attachment records and diagnostics
against the [original geometry rules](https://github.com/nikhil-pandey/pectin/blob/50aab865/tests/graphics/pass/reference.inc).
It compares every word of the compute and render parameter blocks against the
[original packing loops](https://github.com/nikhil-pandey/pectin/blob/50aab865/tests/graphics/pass/params_reference.inc).
The [resource traces](src/resources/parity.rs) cover pool reuse, complete buffer wrappers, render retirement,
failed copies and waits. The [adapter checks](src/pass_ffi/parity.rs) retain the unaligned counter output.

The [open-pass workload](src/pass_ffi/open_passes.rs) uses an [offline allocation](../graphics-v3d/src/offline_ffi/compiler.rs)
and the compiler device, Rust pool table and compiler mutex. Eight sequential passes reuse one pool. Sixteen
simultaneous passes exhaust the table, the next one fails with the original diagnostic and the first pass
after release succeeds. The workload reads the three-job application limit directly from Rust.

Attachments, deferred texture copies and draws share the pass's [buffer wrappers](src/pass_ffi/wrappers.rs).
The pass owns stable chunks of 128 wrappers. A full head requires a fresh chunk even when a later lookup
finds the same handle and GPU address. Merging preserves the largest known extent, and any writer or
required synchronization takes precedence over earlier read-only or unsynchronized uses.

[Draw encoding](src/pass_ffi/draw.rs) waits for translation before reading published shader fields. Enabled
stencil output uses one private copy of the draw state, preserving inactive fields and the original client data.
Rust updates both faces for each subdraw and repeats the translation check during variant selection before
taking the compiler lock. Parameter blocks, [stage bindings](src/pass/bindings.rs) and vertex data share the same
[upload arena](src/resources.rs). Rust selects a mapped buffer from the pool only when the arena needs another one.
The encoder allocates both UBO tables and attempts the parameter upload even if either allocation failed.
It publishes the parameter binding after packing and uses the observed attachment and buffer counts in diagnostics.
Each subdraw that reached parameter setup releases its tables before recording a failure and unlocking.
The encoder fills the [V3D draw](../graphics-v3d/src/job/draw.rs) directly, including each sampler, target and
the completed prefix of vertex bindings even on failure. Rust reports the first missing buffer, upload failure
or slot overflow. Client wrappers and GPU mappings stay with the pass. The Metal workload reads the last
primary stride through a test-only Rust counter.

[Draw state](src/pass_ffi/draw/state.rs) reads only the active fields of the locked subdraw. An empty scissor
publishes the viewport and ends encoding before depth, stencil, visibility and vertex setup. Visibility queries
and draws use the same [counter layout](src/pass.rs). Fixed-position bounds read the published UBO table and
vertex stride after encoding. Other read-only draws can record a partial scissor. The
[offline geometry cases](src/pass_ffi/bounds/mip.rs) use that clip rule and the native upload lookup to check
the V3D render lists for disjoint, mixed and conservative coverage.

The [WindowServer AIR planner](src/pass/window.rs) reads the Metal encoder's fully initialized stage tables.
It selects the QuartzCore backdrop and SkyLight pixel-copy masks before the readiness check. A dirty IOSurface
or pending texture mirror requires a flush. The encoder ends a pass at a target change or after 256 draws and
takes a held clear before asking whether the next draw can share an open compositor job. Sharing checks the
first 16 buffers in each stage for aliases by handle or IOSurface ID. An independent submission collects all
31 buffer slots, preserving duplicate references and visiting textures before buffers in each stage.

The [submission adapter](src/pass_ffi/window.rs) calls the compositor directly with both locks free.
Objective-C retains the textures, asks for live diagnostic settings, projects the current GPU surface and
performs full flushes at the original call site for timing. The [native declarations](native/window_pass.h)
check the layouts used by the [encoder](../../graphics/metal/device.m).

[WindowServer draw bounds](src/pass_ffi/bounds.rs) resolve uploaded positions, matrices and indices at submission.
Rust reads only the four position floats in each referenced vertex. A partial scissor needs no vertex lookup.
Each completed draw updates V3D tile coverage in order. A missing mapping or an invalid position disables
coverage for the job, preserving the previous draws' updates and the original conservative render bounds.

[Late stores](src/pass/targets.rs) update the retained attachments and the active job. Color requests
validate the attachment and its resolve texture before taking the compiler lock. Disabling resolve clears
only the selected target and preserves the texture for a later request. The encoder owns the depth and
stencil update exclusively. A transient scratch aspect can be discarded but cannot become a final store.
Rust rejects a missing pass before acquiring the barrier lock. Only a successful nonempty barrier increments
the count of jobs split by barriers. Barrier and color store failures preserve the caller's diagnostic limit,
including space for the terminating NUL. Both operations publish any state changes before unlocking.

[Pass completion](src/pass_ffi/finish.rs) runs final jobs, barriers and draw-triggered splits through the same
submission and shadow-copy code. A split preserves targets before mirror preparation and reloads the retained
colors only after the previous job has been destroyed. A final job checks visibility after successful submission
and publishes timing and cache updates only after readback. Rust holds the compiler lock and owns the
[V3D submission](../graphics-v3d/src/job_ffi/finish.rs) while encoding. The
[queue](../graphics-v3d/src/iokit/compiler.rs) reads the active client's timings and status directly.
The [pass record](src/pass_ffi/record.rs) retains a copy of each accepted asynchronous submission.
Split diagnostics use the draw and buffer counts saved before mirror preparation. Final encoding failures
use the current buffer count. Only a failed submission reads the backend status for its error message.
Rust logs the final job with the pass still live, then releases an unqueued pass under the lock. A shared pass
remains queued even while the compositor has yet to publish its receipt.

The [pending queue](src/pass_ffi/pending.rs) applies the same [dependency rules](src/resources/retirement.rs)
to render and compute work. Rust caches the first exact `getprogname()` match against `WindowServer` and
reserves one pool for the next recording. Only the queue count can be read outside the compiler lock.
A storage wait finds the newest conflict before retiring jobs in submission order through that pass.
Each retirement checks all queued copies, resolves the render receipt and publishes any fault
before removing the pass and releasing its storage. The [command buffer ticket](src/pass_ffi/pending/tickets.rs)
records the first fault and publishes failure before dropping the last outstanding reference. A ticket wait stops
when that ticket has no outstanding jobs.

WindowServer passes join [compositor jobs](../graphics-compositor/src/entry_ffi.rs) directly under the compiler
lock. When checking eligibility, the native pipeline lock gates access to the translated stages. Rust combines
both atomic read-only flags with the fixed-position flag and texture masks in one call.
A declined join still flushes earlier work before the pass waits for its inputs. An accepted part keeps
its job and receipt until retirement. Retirement and shadow copies both acquire the receipt, force submission
if needed and acquire it again. The compositor can publish a receipt while another thread holds the compiler lock.
The compiler skips the shadow views of a reader whose receipt has already been published. The compiler lock
keeps each reader alive through the acquire load of its receipt.

Output registration assigns a surface ID only to a matching first attachment. Queueing checks the current
job target against the tracked output. Submission and completion mark scanout damage under the same Metal
lock, using the job's bounds only for a successful partial store. Empty bounds invalidate the record.
The [mip-cache workload](src/pass_ffi/mip_cache.rs) records damage in Rust. Its
[queue script](../graphics-v3d/src/iokit/compiler/mip.rs) supplies the six IOKit replies while the real
submission and retirement paths retain tickets and report failures. The [transfer cases](src/pass_ffi/mip_cache/transfers.rs)
check TFU source addresses, eviction through another import and copies deferred by pinned or aborted readers.

The recording pass retains its wrapper chunks through these waits. A chunk preserves binding order, including
duplicate handles. Each required storage wait precedes its writer wait. A failed writer wait stops submission.
Accepted asynchronous jobs publish writes to the backend's existing writer table, skipping only proven shared reads.

Run `bazel test //crates/graphics-compiler:tests` for the host checks. The offline
`:mip_cache`, `:depth_stencil` and `:open_passes` archives use the compiler's private storage directly.
The [depth and stencil fixture](src/pass_ffi/depth_stencil.rs) reads the two attachments and the indirect
list from the recording job. Its [packet checks](../graphics-v3d/src/decoder/unpack.rs) use Mesa’s generated
unpackers. The fixture and Metal share the same [stencil transfer](../graphics-v3d/src/tiling.rs).
The [mip-cache cases](https://github.com/nikhil-pandey/pectin/blob/c908691f/tests/graphics/test_mip_cache.c)
check packed sampling order, all 28 ASTC formats and ten ETC2 and EAC formats against independent data.
The compute variant fixture uses the same cache request as dispatch with a private entry for its synthetic key.
The clip and argument-buffer fixtures use `:pipeline_comparison` to acquire a variant by key. The separate
`:config_test` archive also probes prediction, configuration bytes and fragment specialization. All three
call the Rust variant selector with the production compiler queue. The grid, address-space
and target fixtures link `:pipeline_test` with the production compiler settings.

The [manual split-pass workload](src/pipeline_test/split.rs) uses `//crates/graphics-compiler:split_pass`.
The [graphics runner](../../tests/graphics.sh) links `split_pass` alongside the pipeline fixtures. It leaves
the captured shader inputs and output directory to the caller. Run `split_pass CASEDIR N OUTDIR` for the
48-draw stencil workload or `split_pass --layered LAYDIR OUTDIR` for the 96-draw, three-layer depth workload.
The output directory must already exist. Each submission produces `jobN_validate.txt` and `jobN.clif`.
The [offline recorder](../graphics-v3d/src/offline_ffi/capture.rs) reads the BOs before their next use and
then records the ordinary offline submission. Only the capture build enables it.
