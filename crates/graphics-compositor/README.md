# Pectin compositor

The [Metal build](../../graphics/build.sh) packs the compositor, [compiler](../graphics-compiler/README.md)
and their native adapters in `libmfv3d.a`. Both renderers use the same [V3D](../graphics-v3d/src/compositor.rs)
library, IOKit writer tracker and performance counters. The compiler supplies the hosted runtime.
The standalone compositor archive retains its own V3D abort handler on optimized macOS builds.
The standalone GPU diagnostic links its own hosted V3D backend.

The first draw or hardware clear [starts the device](src/runtime_ffi.rs) under the compositor lock. Rust marks
the attempt before opening the native log, attaches the borrowed IOKit connection and tries the user's shader
cache. An unavailable user cache still allows startup. Offline workloads install the backend directly in Rust.
They exercise the production layout with a replacement backend that bypasses the environment switch and
requires its explicit cache directory to work. Both paths allocate the compact, vertex and parameter
buffers in order, completing all three attempts in a slot before deciding whether to continue.
The [startup flag](../../docs/issues/open/020-compositor-initialization.md) can be probed before locking.
Production uses a shared atomic byte with relaxed accesses. The mutex continues to protect the device.
The [stream adapter](src/storage_ffi.rs) uses the explicit startup index while Rust owns the queue indices.
Drawing, blur transfers and submission read the current index again after any wait or clear replay.

The [thread startup code](src/stream_ffi/startup.rs) calls libdispatch and pthreads directly. The once
callback allocates the ring and semaphore and publishes the detached worker only after successful creation.
If startup fails, later calls observe that result. The Metal tint thread uses the same 8 MiB stack and
inherits the caller’s fixed priority. Rust [queries Mach](src/stream_ffi/startup/priority.rs) for the caller’s
round-robin priority and adjusts each new thread after disabling timesharing. The [stream](src/stream_ffi.rs)
keeps the wake semaphore for the life of the process. Rust owns the [lock and condition variable storage](src/locks.rs).
The [SDK checks](native/compositor_abi.c) verify their initializers, the stream header and the Mach thread policy
fields. The standalone workload compiles these checks without Mesa. The [Linux fixture](src/stream_ffi/linux.rs) runs startup
once under a pthread mutex and waits on a POSIX semaphore. Mach priority and suspension checks stay on Darwin.

The [display tint wait](src/tint.rs) keeps a separate connection so a sleeping thread cannot
block memory mapping on the drawing connection. The [native pthread entry](../../graphics/metal/device.m)
takes its retained device, draws each requested update inside an autorelease pool and closes the waiting
connection when the kernel ends the loop. Rust retries interrupted waits, tracks failed changes separately
for each display and returns the buffer under the scanout lock. An open compositor job leaves its
conversion history intact. The [native boundary](src/stream_ffi/tint.rs) issues the scalar method and
calls the Objective-C draw function synchronously. Keeping the loop in Rust removes the shared wait record.

The [two-connection workload](src/tint_test.rs) checks both the Rust implementation and the independent
[reference](https://github.com/nikhil-pandey/pectin/blob/d1d7cff2/graphics/metal/renderer/tint.h).
Each simulated connection holds a shared lock across the wait. Mapping a new buffer requires exclusive
access. A dedicated test process preserves the interrupted waits, retries, failure tracking and 200
handoffs from the [original workload](https://github.com/nikhil-pandey/pectin/blob/d1d7cff2/tests/graphics/test_tint_wait.c).

The [WindowServer command worker](src/stream_ffi/replay.rs) uses the same [ring](src/stream_ffi.rs) as the
standalone stream workload. At a held commit it scans published commands for the next encoder or commit on
the recording thread before querying the swap. An unanswered query leaves the current record in place for
up to 4 ms unless another thread needs it. The [native pthread entry](../../graphics/metal/device.m) pulls
one action at a time. Each Objective-C encoder or commit call runs after Rust returns, on the same thread
under the stream lock. The next pull completes a held swap after the command buffer reference is released,
then records slow calls, unlocks and advances the tail.

The [stream workload](src/stream_ffi/tests.rs) runs a private consumer on the production ring. It checks
lookahead, retry and wake behavior, payload alignment, wraparound and per-thread ordering for four producers.
The [Darwin checks](src/stream_ffi/tests/darwin.rs) also verify the worker name, fixed priority inheritance
and progress with a suspended lock waiter. The launch argument and the pthread entry stay paired from
the synchronous once callback through thread creation. There is no separate comparison callback.

The stable Bazel target is `//crates/graphics-compositor:stream_test`. The [macOS runner](../../tests/graphics.sh)
also requires `nightly-2026-12-21` with the `rust-src` component. It rebuilds the standard library with the
workload for ThreadSanitizer and AddressSanitizer. Clang instruments the native lock adapter in both builds
and adds UndefinedBehaviorSanitizer to the address check.

The [session](src/runtime_ffi.rs) checks GPU availability before reading client data. An expired pause needs
a second clock check under the native mutex. Only the thread that clears the pause logs the recovery.
Standalone draws zero their sequence before the probe and publish the result before unlocking.

The [production entries](src/entry_ffi.rs) export the draw, clear, scanout and submission functions from
[`mfws.h`](../../graphics/compositor/mfws.h) directly. Rust owns the [stationary storage](src/entry_ffi/storage.rs)
for the device, uploads, batches, pipeline cache and queue. Immutable views point into that storage. All recording
changes hold the compositor mutex. Startup state is atomic and display waits can retain the published backend
after unlocking. The [native adapter](native/compositor_abi.c) supplies the pthread initializer, build setting,
caller addresses and Mesa inline operations. [Layout checks](../../graphics/compositor/drawing.h) cover Metal
and V3D records at the boundary.

Submission, end encoding, flush and held-clear queries check startup before taking the mutex. Scanout detachment,
copy, presentation and render-pass attachment check it after locking. Pairing, write notifications and backend
installation always take the mutex.

The [render-pass compiler](../graphics-compiler/src/pass_ffi/finish.rs) calls the same attachment and
submission functions directly. It enters with the compiler lock held and the compositor mutex free on that
thread. The compositor must never re-enter the compiler while holding its mutex. Pass damage updates share
the [damage table](src/damage_ffi.rs) with draw recording and scanout conversion. Its immutable descriptor
holds the table address, the [process-lifetime unfair lock](src/locks.rs) and Darwin's two lock operations.
A conversion rejects untrackable sizes before locking. Every table update holds the lock until it finishes.

The [damage tracker](src/damage.rs) records 128 × 64 cells and coalesces matching rows into rectangles.
Untracked writes, a new IOSurface seed or a change in dimensions force a full conversion. The
[scanout fixture](src/damage_ffi/tests.rs) uses a private table and the same strided triangle reader as
the plug-in. It checks edge clipping, combined draw and store damage, reset between conversions and
invalidation. The [unit target](src/unit.rs) shares [geometry types](src/geometry/primitives.rs) with the
renderer. Its only V3D input is the [compiler target enum](../graphics-v3d/src/compositor/target.rs).
This keeps the IOKit callback tables out of the portable test link under AddressSanitizer.

The [WindowServer AIR encoder](../graphics-compiler/src/pass_ffi/window.rs) enters the compositor before drawing,
with both locks free. A shared target keeps its recording open. A draw that writes memory submits earlier work,
and a read-only draw lends its ordered list of surfaces through the locked dependency check. The
[shared-job workload](../graphics-compiler/src/pipeline_test/shared.rs) uses the same Rust functions.

Rust selects the startup, cache, pipeline, allocation and recovery diagnostics. It snapshots a failed wait
or submission before releasing receipts. Synchronous failures read the original IOKit client. Asynchronous
failures and waits read the active backend. [Display completion](src/entry_ffi.rs) waits without the
compositor lock and reports the fault returned by that wait, even if another job updates the shared status.
[Statistics](src/runtime/report.rs) sample the counters before checking availability and retain the 255-byte text
limit. The [encoder counters](src/runtime/draws.rs) record both accepted and declined draws outside the compositor
mutex. The former unsynchronized arrays could be updated by concurrent encoders. Relaxed atomics keep each
individual access valid in Rust without changing the GPU lock order. A report still samples counters and detail
keys independently and can include overlapping updates. The reporting interval remains 270 million Mach ticks.
The [writer](src/runtime_ffi/draws.rs) preserves the diagnostic labels, field widths and 160-byte detail buffer.
Rust publishes the optional log once opened and flushes each line. It reads diagnostic switches and formats
the decline and blur messages. The adapter retains the pthread initializer. Rust reads `CLOCK_MONOTONIC` for
microsecond timings. V3D's nanosecond performance clock uses `CLOCK_UPTIME_RAW` on macOS.

The [surface adapter](src/drawing_ffi/surface.rs) reads both complete layouts only after
the display table accepts a scanout pair. An empty [clear](src/drawing_ffi/render.rs) skips
the color read. A replacement clear updates only the active V3D job's load action, bounding-box flag and color.
The hardware attempt releases the mutex before the fallback draw probes availability again. Rust copies the
destination into a zeroed [draw frame](src/drawing_ffi/frame.rs), preserving uninitialized fields, and lends
the six vertices to the same submission function used by the public draw entries.

The [draw and surface layouts](src/drawing_ffi/descriptor.rs) match the checks in
[drawing.h](../../graphics/compositor/drawing.h). The [client adapter](src/drawing_ffi/client.rs) reads
active fields through raw pointers because clients may leave unused fields uninitialized. Rust
[resolves the texture slots](src/stage.rs) before reading the blend mode,
[validates the destination](src/validation.rs), then reads the full target key. The Rust encoder
keeps the normalized stages through recording.

Texture validation reads mip layout only for a GPU buffer with a positive mix. A CPU image supplies integer
addresses for snapshot identity and the original pointers for pixel comparisons and uploads. The snapshot
keeps the second plane's pitch even when the pointer is null. A copy uses zero pitch for an absent plane.
The [row copy](src/upload_ffi/planes.rs) preserves padding when the source and destination pitches match.
Only active bytes count when comparing the current image with a cached copy.

[Target switching](src/order_ffi.rs) runs under the same lock for draws, hardware clears and independent GPU
work. Rust checks a parked job first, resolves its inline BO addresses against the saved copy and finishes
all dependency checks before moving a job. Independent work has no resumable target and still submits the open
job after parking. Rust copies the whole 8,272-byte batch between two stationary records. The saved
copy retains its original BO pointers. A read query uses the selected job's BO list and the open job's status
flags. Only inline BO lookups use the saved copy's address. The job moves back before submission.

Image and blur draws track the first texture's [read rectangle](src/geometry_ffi.rs) only for base-level BO
reads. Tracking uses every vertex's UVs, including vertices outside the valid set. The blur crop uses only
valid vertices, retains the native floating-point contraction for the halo and gets the tiled RGBA16F size
directly from [V3D](../graphics-v3d/src/compositor.rs).

Vertex positions, blur halos and the display contrast offset use the same [Rust multiply-add](src/geometry_ffi.rs).
The original ARM64 Clang build uses one rounding step at both `-O0` and `-O2`. The Intel build rounds the
product separately. The production render table no longer contains a scale callback. The
[geometry workload](src/geometry/tests.rs) compares 11,412 vertex lists, strips, validity masks and
viewport sizes. It checks the full vertex reservation, scissor, texture reads, crop and coverage rectangles.
ARM64 Linux debug builds preserve the two rounding steps of the unoptimized GCC reference. The optimized
ARM64 and both ARM64 Mac profiles use a fused operation. The size probe keeps the original eight bytes
per pixel for the RGBA16F crop. Production vertices and blur crops also run in the offline compositor workload.

The [draw fields](src/drawing_ffi/inputs.rs) also supply the active shader settings. Rust reads only the
parameters required by the selected stages, including the copy rectangle and two-plane video matrix.
The [parameter projection](src/drawing_ffi/parameters.rs) borrows partially initialized arrays as opaque
words until the [writer](src/params.rs) copies them into the reserved blocks.
The [pipeline cache](src/pipeline.rs) assigns color program IDs before lookup. Both draws and scanout use
the same locked cache, including cached compilation failures. The [Metal adapter](../../graphics/compositor/mfws_glue.inc)
lends the six opcode bytes to [Rust](src/color.rs) for packing and validation. A wide opcode or an unsupported
step returns `UINT32_MAX` so the adapter can still distinguish a valid empty program for logging.
The [shader workload](src/color_nir/test_ffi/cases.rs) calls the same validator directly and checks all
32 opcodes in every slot against an independent list.

The [display color planner](src/color/display.rs) decodes the direct scanout reply and builds the
contrast, inversion, matrix and transfer steps for SDR or HDR10. It also builds the three Y′CbCr
conversion rows for the stored video range, full range or raw packed samples. The
[Metal adapter](../../graphics/metal/device.m) lends ten initialized words and keeps the decoded tint live
through submission. [The compositor header](../../graphics/compositor/mfws.h) attaches the caller's
parameter array to the source surface.

The ARM64 compiler combines the multiply and add in each video row offset and the contrast offset.
The [matrix boundary](src/color_ffi.rs) uses the ARM64 intrinsics for this single rounding because scalar
`mul_add` is unavailable in `no_std`. The Intel build keeps two rounding steps. Target assembly confirmed
three double-precision and one single-precision fused operation on ARM64 and separate operations on Intel.
A temporary replay matched 1,048,576 tint decodes, display programs and video matrices per profile.
The existing [offline compositor workload](src/drawing_ffi/window.rs) matched its baseline, including
the tinted desktop and Y′CbCr cases. Live video, display color and conversion checks remain open.

On a cache miss, [Rust](src/pipeline_ffi.rs) times both shader builds and compilation into the corresponding
slot of the stationary V3D pipeline array. The [V3D builder](../graphics-v3d/src/shader/builder.rs)
creates the Mesa shader roots. [Rust](src/color_nir.rs) chooses the input and output bindings, checks
predicate and vector shapes, and reads uniform offsets from the [draw layout](src/params.rs).
[Texture reads](src/color_nir/texture.rs) use the generated UBO and tile-buffer index records and
the live texture instruction layout. The [Mesa adapter](native/compositor_abi.c) checks these layouts
and exposes opcode values and inline functions. Rust calls the [vertex](src/vertex.rs)
and [fragment](src/fragment/output.rs) builders directly. The vertex borrow ends before the fragment stage
reuses the slot and reads the program words selected by the key.
[V3D](../graphics-v3d/src/shader/ffi.rs) consumes both shader roots even on failure.

Draws, hardware clears, deferred clear replay and standalone scanout share the
[Rust pool](src/pool.rs) under the compositor lock. Rust copies the full surface descriptor between distinct
active and deferred-clear records without reading any unused fields. Replay can rotate the queue, so the pool
waits for the current slot after replay. Rust then selects its stationary V3D pool, installs the batch's
inline BO wrappers, configures both render targets and attaches AIR passes through
[V3D](../graphics-v3d/src/compositor.rs). Only accepted passes receive a receipt. The job copies each surface
descriptor and retains the BO address. A parked job must move back before it can use those addresses again.

[Scanout](src/scanout_ffi.rs) reads the active output flags after restoring any parked job. It uses the same
BGRA wrapper for a second target, an additional store or a standalone copy. The compiler and compositor
share the Rust [TFU encoder](../graphics-layout/src/transfer.rs).

The [encoder](src/drawing_ffi/render.rs) writes vertices and parameters to the slot selected after binding.
An empty or fully clipped draw stops before Rust reads the parameter fields. The encoder borrows partially
initialized arrays as opaque words and reads program pointers only for assigned color program IDs. It
keeps the mapped addresses through a tiled blur transfer, updating the crop only on success. The cropped
UIF descriptor lives through encoding. The slot retains its BO even after a failed TFU submission. The picture
hash covers the emitted vertices and the whole parameter reservation, including unwritten program tails.
Scanout conversions use the same mapped buffer access to copy a six-vertex quad.

For ordinary draws and scanout conversions, [V3D](../graphics-v3d/src/compositor.rs) clears the entire
`mf_draw` and lends its 1,008-byte 2D prefix to the [record writer](src/draw_plan_ffi.rs). Ordinary draws
update the picture hash before encoding. After a successful encode, Rust records
[tile coverage](src/geometry_ffi.rs) or stores the converted scanout. If encoding fails, Rust returns
pending AIR receipts before destroying the recording.

The [picture hash](src/picture.rs) mixes the draw header, custom blend factors and GPU source identities
in Rust. Closing an eligible recording mixes the target shape and clear color separately, preserving the
four-byte tail of the shape and all float bits. Each range retains its own zero check. The native
[`pectin_mapped_hash`](native/compositor_abi.c) still reads each active upload row, the vertices and the
parameter reservation because texels, unused attributes and program tails can be unwritten.

The Rust scheduler owns the encoded command list. It releases the recording after each encoding attempt, then
checks matching BOs for CPU sync and waits for their sequences as needed. A failed wait can return shared passes
to their owners, so submission stops when recovery changes the recording. Successful submissions publish receipts
before slot rotation. The slot keeps its storage until the GPU finishes and any post-sync completes.

The public flush entries capture the native caller address used for profiling. [Rust](src/order_ffi.rs)
times the full or selective flush from before lock acquisition through unlock. The optional `clearkeep`
diagnostic runs under a separate lock before timing begins. When selected, it still calls the ordinary
native flush entry so the profiler attributes the wait to the same caller.

Run `bazel test --config=ci //crates/graphics-compositor:tests` for the portable workloads and native stream
checks. The [graphics runner](../../tests/graphics.sh) links the shader, failure and end-to-end workloads
against the local Mesa build.

Run `bazel test //crates/graphics-compositor:unit` for the portable Rust workloads. Alongside scanout damage,
they check [picture history](src/picture/tests.rs) across colliding handles, [ring reservations](src/rings/tests.rs)
and cache boundaries, [target switches and held clears](src/schedule/tests.rs), and
[submission order and failure recovery](src/submission/tests.rs). They also check [batch dependencies and
sync history](src/batch/tests.rs), [buffer reuse and snapshots](src/storage/tests.rs),
[plane sizes](src/compositor/tests.rs) and [copied bytes](src/upload_ffi/planes/tests.rs).

The [stage workload](src/stage/tests.rs) checks explicit inputs and fragment shorthands, texture slots,
blend factors, write masks and clipping. The [bounds workload](src/validation/tests.rs) checks which decline
reason the client sees first. The [presentation workload](src/validation/presentation/tests.rs) compares
every float bit in clear colors and vertex arrays. The [display workload](src/display/tests.rs) drives
native surface descriptors through pairing, replacement, eviction and removal, checks copy and conversion
decisions, and counts the distinct stream buffers needed to fit each job.

The [draw planner workload](src/draw_plan/tests.rs) checks staging limits, cache misses, queue decisions
and blur reach. The [record workload](src/draw_plan/records_test.rs) checks every byte of the 1,360-byte
V3D draw, including the unused 3D tail, then checks picture hashes and stream accounting across 26,112 draws.
The [scanout workload](src/scanout/tests.rs) compares standalone tile copies, in-job copies, conversions
and detach across 288 sequences. It changes the damage list during submission and encoding, so the check
covers when each path reads the list. The [job projection](src/draw_plan_ffi/job.rs) supplies the same
command limits and buffer prefix as the renderer.

The [drawing workload](src/drawing/tests.rs) checks cache hits and evictions, failed uploads, generation
tracking and producer waits that also retire a later slot. Its [render cases](src/drawing/render_test.rs)
compare 64 clear combinations with the original selection rules and check eight blur draw outcomes, including
the second draw after a successful transfer. The workload exercises the same [blur allocation](src/drawing_ffi/blur.rs),
raster and pipeline settings as the renderer.

The [key workload](src/drawing_ffi/keys_test.rs) projects real [draw descriptors](src/drawing_ffi/descriptor.rs)
and checks the bit fields, program IDs and block counts against the original key layout. The
[cache workload](src/pipeline/tests.rs) checks every slot after each lookup, including collisions across
slot zero and failed compilations in a full table. The [parameter workload](src/drawing_ffi/parameters_test.rs)
checks the entire reservation against the original byte offsets, including blur crop updates, unwritten
program tails and a fourth guard block. For partially initialized draws it checks only defined words.

The [order workload](src/order/tests.rs) compares 28,672 submission sequences, including failed
replays, parked jobs and timed waits. The [access workload](src/order_ffi/access/tests.rs) runs
1,024 read and write combinations through the [native buffer projection](src/order_ffi/access.rs).
The [pool workload](src/pool/tests.rs) compares 12,288 begin, join and submit-others sequences,
including clear color bits, callback order and receipt publication. These workloads share a test
lock with recovery because they read or change the process-wide backend state.

The [recording workload](src/recording/tests.rs) checks picture hashes, upload accounting and all open
and parked pass counts from zero through twelve. It uses the same [release store](src/receipt_ffi.rs)
as the renderer and checks each receipt with an acquire load. The [flight workload](src/flight/tests.rs)
checks every slot across 96 submissions with each possible parked slot or none. The
[runtime workload](src/runtime/tests.rs) checks switch refresh boundaries, pause deadlines and the
counters after each draw. It keeps recovery and accounting in one test because they share the failure count.

The [end-to-end workload](src/drawing_ffi/window.rs) links `//crates/graphics-compositor:window_test`.
The [frame](src/drawing_ffi/window/frame.rs) owns the original seven draws and the final pixel dump.
[Layer cases](src/drawing_ffi/window/layers.rs) keep the asynchronous render order and compare the completed
images against a separate [scalar reference](src/drawing_ffi/window/reference.rs). The [video cases](src/drawing_ffi/window/video.rs)
cover packed and two-plane YCbCr formats and invalid chroma ranges. The offline workload uses the same device for
allocation and job tracking. It checks cache replay, the sparse texture snapshot and the batched submission count.

The [shared-job client](src/drawing_ffi/shared.rs) links `//crates/graphics-compiler:shared_jobs`. Its two devices
use separate clients on one [simulated V3D connection](../graphics-v3d/src/iokit/sys/shared.rs). The Rust client
draws the same strip, presents the display copy and waits for the standalone job directly.

The [failure workload](src/drawing_ffi/failure_test.rs) links the production compositor adapter with the
[offline V3D submission hook](../graphics-v3d/src/offline_ffi/failures.rs). The
[graphics runner](../../tests/graphics.sh) links `//crates/graphics-compositor:failure_test` against the same
Mesa libraries as the end-to-end workload. Each picture draws a four-vertex strip to a mapped target and
flushes the job. The workload checks the submission count, isolated and consecutive failures, the nanosecond
before each retry, the one-minute cap and cancellation of a held clear. Only this executable supplies the
scripted clock and command-list failures.

## Comparison sources

The production library, shared-job and failure workloads share the same
[Rust storage](src/entry_ffi/storage.rs). The test-only `//crates/graphics-compositor:color_test`
archive supplies the [shader runner](src/color_nir/test_ffi.rs). It calls the production builders directly
for individual expressions, fragment stages and complete shaders.
The [independent references](src/color_nir/test_ffi/reference.rs) decode their own keys and keep separate
program tables, parameter offsets, texture reads, bindings and instruction order.
Both sides use the same primitive [Mesa operations](src/color_nir/primitives.rs) and
[V3D variable accessors](../graphics-v3d/src/shader/nir/variables.rs). The
[reference builders](src/color_nir/texture.rs) independently emit texture sources and tile-buffer indices.
The runner builds `compositor_abi.c` with `PECTIN_COLOR_NIR_TEST` for Mesa's inline functions. Rust validates
and serializes both shaders before optimization, compares the nonempty byte streams and releases both roots.
The fixed renderer checks its Rust grid through `//crates/graphics-v3d:prepared_test`.

Device waits, scanout and rendering still need final Pi verification before hardware-dependent retirement.
