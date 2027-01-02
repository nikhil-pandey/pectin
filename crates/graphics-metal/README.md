# Metal device and build tools

## Device source map

The [Metal plug-in](../../graphics/metal/device.m) serves WindowServer and application clients.
The linked operations run in Rust. Native selectors and resource owners remain in the plug-in.

| Source in `device.m` | Portable operation | Native responsibility |
| --- | --- | --- |
| Desktop diagnostics and stub reports | [Process and trace selection, frame sizing, log limits and truncation](src/diagnostics.rs) | Format variadic draw arguments lazily and flush the frame at present |
| `rvNewTexture:heap:` | [Texture layout and GPU allocation policy](src/texture.rs) | Read Metal descriptors, own texture objects, heaps and IOKit mappings |
| `newTextureWithDescriptor:iosurface:plane:`, `rv_x420_layout` and `rv_ycc_describe` | [x420 bounds, plane layout, crop, chroma and alpha geometry, Y′CbCr order, range and matrix](src/texture/iosurface.rs) | Retain and lock the IOSurface, read plane metadata and descriptors, publish CPU pointers, log unknown matrices |
| `rv_texel`, `composite_texture`, `fill_texture` and diagnostic rows | [Pixel formats and conversion](src/pixels.rs), [CPU composition](src/bitmap.rs) | Own the mappings and diagnostic file |
| `drawPrimitives:vertexStart:vertexCount:` and render clears | [Compact triangles, lighting, coverage, depth and color](src/raster.rs) | Retain buffers and own the separate depth allocation |
| [Fixed renderer](../../graphics/metal/renderer/) and `_pectinComposite2D:count:` | [Pass decisions](src/desktop/pass.rs), [draw and compute inputs, command recording and submission](#fixed-function-render-lists) | Retain Metal resources and supply generated Mesa packers |
| `choose_texture`, `_pectinComposite2D:count:` and `pectin_desktop_input` | [Sample counts and binding ranking](src/texture/choice.rs), [layer geometry and color](src/layer.rs), [desktop action and quad uniforms](src/desktop.rs) | Walk retained bindings, resolve texture handles, collect argument pointers and submit the selected draw |
| `pectin_tex_level`, `rv_tex_from`, `rv_tex_filter`, `rv_bind_texture` and [`rv_gpu_levels`](../../graphics/compositor/mfws_glue.inc) | [Level lookup, AIR texture bindings, draw scale, sampler filtering and GPU mip offsets](src/sampling.rs) | Retain textures and samplers, map GPU storage, lend immutable level tables and publish surface fields |
| `rv_tex_desc_refusal`, `rv_tex_size_refusal`, `rvViewWithPixelFormat:…` | [Descriptor checks](src/descriptor.rs), [view compatibility, ranges and offsets](src/view.rs) | Read selectors, log refusals, retain the root and share its mapping |
| `transfer_texture`, `rv_tex_mem`, blit encoders and scanout | [CPU row copies, strides, TFU requests and GPU copy and fill batches](src/transfer.rs) | Own the mappings, manage mirrors, issue GPU jobs and record errors |
| `rv_app_att_image`, `rv_app_attachment` and application pass setup | [Image selection, initial stores and resolves, sample compatibility and render area](src/attachment.rs) | Read descriptors, retain and map textures, validate resolve formats and bind backing storage |
| `pectin_rv_classify`, `rv_qc_frag_grammar`, `_rvDraw:` and `rv_ws_air_allows` | [Shader classification and draw routing](src/draw.rs), [generic fragment configuration](src/fragment.rs) | Lend names and image records, compile AIR, check pass readiness and keep barriers in order |
| `_rvDraw:` raster setup | [Target bounds, viewport and scissor clipping, unbounded output, glass blending, uniform fields and texture slots](src/window.rs) | Hold color and alpha storage, supply pipeline fields and look up the selected bindings |
| `_rvDraw:` and [`rv_gpu_try`](../../graphics/compositor/mfws_glue.inc) | [WindowServer texture reads, SDF output, input and blend selection and clipped area](src/window.rs) | Hold texture objects, copy selected uniforms, publish damage and flush before CPU drawing |
| `_rvDraw:` fragment buffer 1 | [Image arguments, glass shape, color matrices and SDF scale](src/uniform.rs) | Locate the active binding and trace raw glass values before color setup |
| `_rvDraw:` blur and glass | [Blur kernels and glass face](src/blur.rs), [summed-area tables](src/integral.rs) | Locate active fields, synchronize the source, own the table allocation and issue the draw |
| [`rv_gpu_try` and `rv_gpu_describe`](../../graphics/compositor/mfws_glue.inc) | [Source and target formats, aliases, plane geometry, backing selection and offsets](src/surface.rs) | Inspect objects, import IOSurfaces, refresh generations and wait for prior work |
| [Display queries and publication](src/display_ffi.rs) | [Display snapshots, mapping sizes, buffer selection and aspect fit](src/display.rs) | Retain the display record and present the selected mapping |
| `rv_tint_read` and [display and video colors](../../graphics/compositor/mfws.h) | [Fixed-point display reply, SDR and HDR10 programs and Y′CbCr matrices](../graphics-compositor/src/color/display.rs) | Supply the scanout reply, hold the tint and bind the parameter array |
| [`rv_gpu_blit_tex`, `rv_gpu_copy_quad_ex` and `rv_gpu_copy_same_place`](../../graphics/compositor/mfws_glue.inc) | [Blit clipping, raw copies and display damage geometry](src/copy.rs) | Bind the destination first, submit the copy or independent job, update the destination generation |
| `rvFlushForDispatch`, `rvDispatchAir:`, `dispatchThreads:` and `dispatchThreadgroups:` | [Flush selection, grids, AIR texture actions and built-in launches](src/kernel/dispatch.rs) | Read retained objects, map GPU resources, issue commands and apply texture actions in order |
| `dispatchThreadgroups:threadsPerThreadgroup:` and [`rv_gpu_kernel`](../../graphics/compositor/mfws_glue.inc) | [WindowServer capture, downsampling, HDR and blur commands](src/kernel.rs) | Hold the uniform bindings, check dirty textures, copy opaque tap bytes and submit draws |
| `setColorStoreAction:atIndex:` and `rvZsStoreAction:stencil:` | [Late store and resolve decisions](src/attachment.rs) | Update the encoder and pass, preserve the first error and submit shader resolves |
| `PectinV3DArgumentEncoder`, `rv_arg_word` and `rv_arg_sampler` | [Argument reflection, record bounds, sampler and texture IDs](src/encoder.rs), [unaligned resource reads](src/encoder_ffi.rs) | Read Metal properties, map storage, write fields and retain textures under the lock |
| WindowServer encoder headers and `_rvDraw:` | [Index clipping, vertex input selection and decoding](src/vertex.rs), [projection and point and line expansion](src/vertex/project.rs), [record bounds and texture ranges](src/encoder.rs) | Locate bindings, allocate vertex arrays and retain and release each bound object |
| Compute, application render and WindowServer AIR encoders | [Shader and index buffer bindings](src/recording.rs), [inline copies](src/recording_ffi/bytes.rs), [mirror and allocation tracking](src/recording_ffi/resources.rs) | Retain resources, map storage, free the final copies and submit work against the compositor and AIR interfaces |
| Compute dispatch and render pass completion | [Mirror uploads and store order](src/recording/mirrors.rs), [registration and writeback](src/recording_ffi/resources/mirrors.rs) | Hold each buffer, wait for GPU work, lock mappings, synchronize uploads and service compiler callbacks |
| Application and WindowServer AIR draws | [Depth and stencil defaults](src/pipeline.rs), [render area, fragment configuration and direct draw commands](src/recording/render.rs) | Read descriptor properties, reset native slots, map index buffers, preserve selector order and call the render compiler |
| `rv_ws_air_draw`, `rv_ws_air_shares` and `rv_ws_air_submit_before` | [AIR raster masks, pass boundaries, aliases and ordered reads](../graphics-compiler/src/pass/window.rs) | Query shader readiness, take held clears, describe live GPU surfaces and preserve full-flush timing |
| `PectinV3DRecEncoder` and parallel render passes | [Argument sizes and replay order](src/recording.rs), [copy ownership, object retention, merging and cleanup](src/recording_ffi.rs) | Project NSInvocation arguments, send object messages and construct the real encoder |
| `useResource:`, `useHeap:`, indirect draws and dispatches | [Buffer ownership and argument decoding](src/recording.rs), [resource and mirror sets](src/recording_ffi/resources.rs) | Identify Metal objects, wait for GPU writes, map and copy buffer bytes, upload mirrors and send direct commands |
| Deferred command buffers and queues | [Scheduling, operation order and barriers](src/recording.rs), [queue links](src/recording_ffi/queue.rs), [event and IOSurface ownership](src/recording_ffi/commands.rs) | Register event listeners, hold locks, finish render tickets, dispatch work and present drawables |
| `rv_ev_fire`, `rv_event_when` and `notifyListener:` | [Listener order and shared watcher decisions](src/recording_ffi/events.rs) | Own event words and objects, hold the event lock, wait and wake by address, post notifications |
| `rv_qc_air`, `rv_ws_fn_air` and pipeline creation | [Metal library selection, AIR lookup and shader names](src/metallib.rs) | Map system libraries, retain function names and resolve function constants |
| `PectinV3DDevice` and render encoders | [Feature profile, caller exceptions, memory and texture limits, sample positions and views](src/capabilities.rs) | Read system RAM, resolve the caller, inspect view mappings and fill client storage |
| Pipeline creation and `rv_ws_air_mode` | [Function routes, archive option, descriptor restrictions, AIR levels, vertex formats, OpenGL, depth and stencil state and constant storage](src/pipeline.rs) | Read selectors, check archive objects, retain functions and constants, call the compiler, report errors and deliver completions |

### Pixel conversion and CPU drawing

[Pixel formats](src/pixels.rs) reproduce [pixels.h](https://github.com/nikhil-pandey/pectin/blob/1082000a74cef8009ee25251be881f7df33f4fa4/graphics/metal/pixels.h).
The format record reports texel or block size and the formats used for conversion. The
[accessors](src/pixels_ffi.rs) load and store single unaligned pixels. Texture choice, blits and
diagnostic rows use the same Rust decoder. XR coverage is optional and only applies to the two
planar formats. Conversion preserves the original half-float mantissa truncation and XR black threshold.

[Composition](src/bitmap.rs) follows [blit.h](https://github.com/nikhil-pandey/pectin/blob/1082000a74cef8009ee25251be881f7df33f4fa4/graphics/metal/blit.h).
A source blit requires
complete rows. A fill can include the final partial row when its full clipped span fits. Filtering
keeps 16.16 pixel centers and truncates each weight separately even when both taps use one edge texel.
A missing coverage row leaves the pixel reader without a mask. The [adapter](src/bitmap_ffi.rs) avoids
overlapping Rust slice borrows when two views share a mapping. The direct BGRA path copies one row at a time.

The [rasterizer](src/raster.rs) follows [raster.h](https://github.com/nikhil-pandey/pectin/blob/1082000a74cef8009ee25251be881f7df33f4fa4/graphics/metal/raster.h).
ARM64 uses the original
multiply-add contractions and Intel uses separate products. The flat-color check compares both red
differences, one green and one blue. Depth uses a strict less-than comparison and an unpadded stride.
Color uses the texture pitch. Only an absent lighting binding selects the identity transform.

To bound the [Rust accesses](src/raster_ffi.rs), the encoder retains the depth allocation size alongside
its pointer and lends the color length and remaining vertex and lighting byte counts. An incomplete
record or undersized mapping stops the draw before any out-of-bounds access. Fresh depth is initialized
even if that draw is rejected. The original implementation assumed those buffers fit.

The [device unit target](BUILD.bazel) exercises the original workloads directly in Rust. The
[pixel tests](src/pixels_ffi/tests.rs) cover every half encoding, unaligned access, XR coverage and
all 257 × 257 bilinear weight pairs. The [blit tests](src/bitmap_ffi/tests.rs) check clipped and
truncated rows, scaled diagnostic output and all 256³ opacity and channel combinations. The
[triangle test](src/raster/tests.rs) checks padded rows, depth, culling, projection and lighting.
The [transfer tests](src/transfer/tests.rs) use the same [pixel formats](src/pixels.rs) for compressed blocks.

### Desktop layers

The [texture collector](native/texture_choice.h) passes a bounded image and optional coverage
plane to Rust. Sampling includes the extra right-edge icon probe. A black binding stays available if no
later group supplies visible content. Equal fragment scores keep the first texture. IOSurface backing
adds the same weight as in the original collector.

[Layer placement](src/layer.rs) tries vertex strides in the original order. Only complete
records are read, including unaligned arguments. Positive-only unit coordinates may be texture coordinates,
so the normalized quad path requires a negative edge. Menu glyphs keep top-down placement. Rust also
chooses whether to skip, fill or draw an image and prepares the [quad uniforms](src/fixed_desktop.rs).
The [pass planner](src/desktop/pass.rs) clips solid layers and selects when to flush or reuse a target.
An empty clip succeeds before GPU address checks. A target change or 24 dependencies ends a shared pass.
A full-screen quad skips the initial load and blends only over previous draws in a reused pass.
The Metal encoder retains the surfaces and their GPU addresses. Rust records the quads, submits the batch
and adds the elapsed time for successful submissions.

The [layer workload](src/layer_ffi/tests.rs) exercises the [Rust sampler](src/texture/choice.rs), binding
order, inline masks, color selection, unaligned quads and placement. The [desktop workload](src/desktop_ffi/tests.rs)
checks fills, banners, widget edges and offscreen placement. The [graphics suite](../../tests/graphics.sh)
also builds native draw and resource cases with generated Metal programs and the Rust fixed renderer.
Compare desktop fills, icon placement, widgets and planar XR on the reference Pi.

[Device admission](src/startup.rs) preserves the WindowServer and application opt-outs. WindowServer
checks the shared add-on bundle directly. Applications check the list path first. Both pass the accelerator
port to the factory from the [kernel add-on contract](../../kernel/runtime/addon_slot.h).
Before admission, the first device request checks QuartzCore's option names before selecting GPU tone mapping
for HDR video. A name mismatch keeps QuartzCore's existing settings and emits the original log message.

### Display mappings

The [display planner](src/display.rs) checks one BGRA8 or BGR10A2 word per pixel and permits row padding.
It validates both mappings against pitch times height. A missing or invalid GPU reply clears the handle and
address on replacement. A failed CPU map or changed second snapshot leaves all existing fields intact. A change
to desktop white alone keeps both buffers. Presentation centers the image and rounds the scaled dimension
to the nearest pixel before clipping it to the display.

The [Rust boundary](src/display_ffi.rs) queries IOKit and publishes the CPU pointer without accessing
its contents. The [display header](native/display.h) checks the record and SDK signatures.
The kernel can reuse an existing mapping for the same
memory type. Unmapping a rejected result could revoke a buffer another presenter still uses.
The [display workload](src/fixed_test/display.rs) supplies IOKit substitutes for the
[original mapping cases](https://github.com/nikhil-pandey/pectin/blob/56068412/tests/graphics/test_display.c).
It checks publication of mode and mapping changes, including short replies, a mode change during
acquisition, retained buffers and the second display. Before running the fixture, the
[graphics build](../../tests/graphics.sh) also rejects any definition or import of
`IOConnectUnmapMemory64` in the linked fixed renderer. Live changes remain open for Pi verification.

### Device capabilities and pipeline creation

The [device profile](src/capabilities.rs) preserves the answers in [device.m](../../graphics/metal/device.m)
at `3b4a9627`. Common1 is the ordinary application family. Only WebKit’s GPU process gets the Mac2 exception.
The Apple7 check uses the calling image. Apple1 and Apple2 additionally distinguish Metal’s pixel format lookup
from other calls into Metal. Objective-C resolves the original selector’s return address and tries ANGLE only
after the Metal lookup fails. The [interface](native/capabilities.h) returns immutable names owned by the plug-in.

The buffer limit changes from 512 MiB to 1 GiB above 6 GiB of RAM. The working set uses three quarters of RAM,
capped at 4 GiB. A failed or zero reading uses the existing 4 GiB memory profile. Texture size checks and device
queries consume the same limits. The render pass checks the four fixed positions byte for byte. A view count of
zero is ignored by the encoder, but the device advertises only one and the pipeline refuses counts above one.

The [pipeline interface](native/pipeline.h) takes copied values. A function with its own compute AIR uses that
code even in WindowServer. A built-in WindowServer function can try QuartzCore before dispatch by name.
Application pipelines require a known built-in kernel or AIR. Render pipelines check for missing bitcode,
tessellation, amplification, dynamic libraries and linked-function errors in that order. Public and private
functions share one 16-entry array per stage. A missing name or empty bitcode takes priority over a full array.
The device still reads binary archives only when requested by an application and stops at the first filled one.
Only a decrease in the WindowServer AIR level cancels queued compilation.

Metal function constants keep their packed size, including sizes above the 16-byte value slot. The separate
128-entry index cache keeps the low word even if saving the full value failed. Objective-C owns allocation,
all byte copies and the descriptor methods.
Check [capabilities](../../tests/metal/caps_host_test.m), [pipeline errors](../../tests/metal/p4_host_test.m),
[archives](../../tests/metal/reflection_host_test.m) and [specialization](../../tests/metal/ws_fn_test.m)
against a signed bundle. Caller-specific behavior and live rendering remain open on the reference Pi.

### WindowServer Metal libraries

The [library reader](src/metallib.rs) uses the first MTLB slice of a universal binary or the complete standalone
archive. It scans the tagged function list in order. A matching name must include the terminating NUL. The first
match decides the result, including a miss for missing or invalid bitcode. Checked subslices also reject offsets
and sizes that would wrap when added. Known origins select exactly one library. Untagged render functions try
QuartzCore first, then SkyLight. Compute, tile and named fragment constant lookups use QuartzCore directly.

Library paths select the source tag and the system libraries handled by Apple's front end. Compute pipeline
creation and dispatch use the same SAXPY and fill aliases. Other WindowServer kernels still try QuartzCore AIR,
including names outside the known list. Render names determine which passes compile immediately and which
can use a generic fragment configuration. Objective-C checks function constant zero after resolving the selected
AIR. Application pipelines use the [vertex prefix and fragment grammar](src/draw.rs) together.

The [native mapper](../../graphics/metal/device.m) leaves read-only mappings in place for the lifetime of the plug-in.
Deferred pipeline workers can still hold their bitcode after lookup returns. The [Rust adapter](src/metallib_ffi.rs)
replaces the unsynchronized native cache fields with one atomic claim per library. The claim precedes opening the
file, so an overlapping lookup can still miss immediately. Failed opens remain final. Publishing the pointer with
release ordering after the length lets acquiring readers observe a complete archive.

[OpenGL functions](src/metallib_ffi/opengl.rs) keep the driver's in-process translation path.
AppleMetalOpenGLRenderer can supply packed AIR or fixed-function state. The first OpenGL request opens
the matching GLD plug-in and GPUCompiler LLVM libraries under the existing unfair lock. Success and
failure are both final. The library handles stay open because other threads can call the loaded functions
after the lock is released. Each request copies LLVM's output to an NSData before releasing its buffer,
module and context. The [Objective-C host](../../graphics/metal/reflection.h) supplies the registered
selectors. Ordinary AIR functions keep their original bitcode object.

### Texture allocation

The [graphics build](../../graphics/build.sh) builds `//crates/graphics-metal:device` separately for arm64 and
optional x86_64. The [plug-in build](../../graphics/metal/build.py) uses Rust texture planning and links the
matching archive before deriving arm64e from arm64. The [device crate root](src/device.rs) keeps the hosted
compiler and its thread-local storage out of the plug-in.

The [native interface](native/texture.h) passes block geometry and the Metal pixel format by value.
Rust uses the [shared V3D layout](../graphics-layout/README.md) for Stencil8 and Depth32Float_Stencil8.
It returns the size of **one** level-zero image before the device allocates the texture object.
If the descriptor requests mipmaps, Rust also returns the level count, pitches, offsets and full allocation size.
Each level holds every array slice or cube face. Depth shrinks at each level for 3D textures.
The [ABI adapter](src/texture_ffi.rs) has no access to object memory or pixel storage.

The device still requests a GPU buffer when forced or when the format is compressed. Rust decides the remaining
cases from the image count, WindowServer role, render-target usage, dimensions, format and size. Heap reuse,
mapping and allocation failure handling stay in Objective-C.

The [IOSurface planner](src/texture/iosurface.rs) checks the padded raster for R16Unorm and RG16Unorm views of
x420. AIR fetches aligned words using a 32-bit byte offset into the entire surface. The native owner supplies
integer addresses for the range check and keeps both pointers. A descriptor can crop a pooled surface while
retaining the full pitch and storage length. The chroma extent rounds the same fraction of plane one up to
whole samples. For RGB10A8, plane one must match the uncropped raster. Compare the
[two-plane fixture](../../tests/metal/ycc2p_ivars.m) with the signed device bundle.

For Y′CbCr, the Metal format and x420 surface code select component order and raw sampling. Only non-raw
Y′CbCr surfaces supply a range and matrix. The native owner holds the copied value while Rust reads the
matrix name. Absent or unrecognized names keep the BT.601 coefficients. Only unrecognized names trigger
the existing rate-limited diagnostic.

The [Metal suite](../../tests/metal.sh) checks the signed bundle, including [array and block layout](../../tests/metal/tt_host_test.m),
[multisample storage](../../tests/metal/ms_host_test.m) and [mip selection](../../tests/metal/caps_host_test.m).
Verify uploads, sampling, rendering and heap reuse on the 8 GB Pi 5.

### Texture sampling

The [level selector](src/sampling.rs) uses the base pitch even when a buffer or IOSurface has no mip
table. The device lends [two immutable arrays](native/sampling.h) from the retained texture and keeps
the pixel storage mapped. Rust offsets the CPU pointer without reading pixels. For AIR, level zero uses the
binding's offset and pitch. Each later level is relative to the binding's start. WindowServer's paired
level description uses a second offset relative to the first.

Compute and render share the [AIR binding](src/sampling.rs) for image counts, view offsets, generation,
ownership and synchronization. Objective-C maps the buffer or texture, performs any host mirror upload and
looks up the IOSurface identity. It reads the generation before the clean flag because each read can refresh
the surface seed. Compute binds mip chains except on host mirrors and requires the x420 plane for format 543.
Render binds chains only for textures with a backing handle and no parent buffer or IOSurface. Attachments
keep their full pitch. Shader bindings use the [shared plane transforms](../graphics-layout/src/binding.rs)
with the original texture's root format and allocation, even when the bound image is a decoded copy.
The compiler comparison archive still exposes the two plane operations separately. Both render encoders
use the same ownership check when taking a snapshot of a 2D color mip chain before a store.

The [mirror plan](native/sampling.h) checks host memory eligibility before WindowServer flushes. A current
mirror can be sampled immediately. An upload checks the device connection, single image and block-row byte count.
Objective-C allocates or reuses the mapping, waits for readers, copies and synchronizes the bytes, then records
the generation. Rust publishes only the mapping for compute. WindowServer checks the generation again before
marking a read-only mirror clean and owned, including immediately after uploading it.

The [draw adapter](src/sampling_ffi.rs) checks all three validity bytes before borrowing any vertex in
a triangle. The first triangle of greatest absolute area sets the scale. Its denser axis drives both
minification and mip selection. The [arithmetic adapter](src/math_ffi.rs) keeps the original libSystem
`log2f` call and the fused first product of each cross product and squared gradient on ARM64. The Intel
slice rounds the products separately.

A temporary replay under AddressSanitizer and UndefinedBehaviorSanitizer matched 524,288 calls per
profile, including 44,289 non-base selections and 21,368 fractional blends. It compared every byte
of the CPU texture, surface and both AIR bindings, including the untouched tails of the mip arrays.
The original native device objects matched `326e738` on ARM64 and Intel with
diagnostics on and off. Live sampling and the signed Metal suite remain open.

### Descriptor checks and texture views

The [descriptor policy](src/descriptor.rs) uses Metal texture type numbers and the limits published by the device.
The compositor's single-sample rule uses `gDev.isWindowServer`. The IOSurface exception for format 505 uses
`gIsWindowServer`. Rust tells Objective-C when to read the PVRTC dimensions and swizzle. The native selector
sequence checks the PVRTC square and power-of-two requirement with the original short-circuit reads. This keeps
the first refusal and avoids querying optional properties after a prior failure.

The [view planner](src/view.rs) receives separate copies of the parent and root metadata. A request selects
levels and slices relative to the parent. Each mip offset uses the absolute slice in the root, measured from
the first byte of the view. Buffer and IOSurface roots can omit their mip tables, so the adapter supplies
the root pitch and offset zero for level zero. Rust checks ranges and byte arithmetic before native code
forms a pointer, including [ranges that wrap NSUInteger](../../docs/issues/fixed/079-metal-view-ranges.md).
Objective-C retains an identical texture directly. For a new view it imports GPU storage under the existing
lock, retains the root and creates the corresponding decoded view when needed.

The original native and Rust texture paths passed all 34 [Metal host checks](../../tests/metal.sh).
Temporary traces matched 763 descriptor calls and 384 size checks across 21 workloads. The 25 view requests
included eight refusals, three retained textures and 14 new views spanning 22 levels. The comparison covered
refusal text, [swizzles](../../tests/metal/swz_host_test.m), dimensions, image counts, pointer offsets, lengths
and all returned mip offsets and pitches. The overflowing ranges were identified by inspection.

### Texture transfers

The [transfer planner](src/transfer.rs) translates [CPU geometry](https://github.com/nikhil-pandey/pectin/blob/a97cc211fcafb07570b26b72aa0352469f038e51/graphics/metal/transfer.h) and
[blit decisions](../../graphics/metal/device.m) from `a97cc21` and `3b4a9627`. Compressed copies must cover whole
blocks except at the edge of a mip. Each image of an array or cube starts on a new block row. A volume's plane
count shrinks with the mip level.

CPU uploads and reads infer packed rows and, for multiple planes, a missing image stride. The
[device interface](native/blit.h) lends two immutable mip arrays during each call. Rust selects the level,
converts compressed coordinates and checks the caller's span and root allocation in one pass. The blit planner
uses the same level lookup to locate GPU rows. A [buffer blit](native/transfer.h) checks texture geometry before
buffer bounds and requires an explicit image stride for multiple planes. Whole-texture copies advance the
wider texture to a matching width, then compare heights.

For linear CPU transfers, Objective-C lends the root allocation and the caller's mapping after synchronization.
Rust walks planes and rows in order and coalesces adjacent rows only when both strides equal the copy width.
The [adapter](src/transfer_ffi.rs) keeps raw pointers because one row's destination may overlap another row's
source. Each individual copy requires disjoint byte ranges, as in the original `memcpy`. Stencil8 transfers
that use UIF storage keep their separate tiled path.

Rust builds raster-to-raster TFU jobs for buffer copies, eligible texture copies and scanout. Texture jobs
require a 64-byte aligned GPU address and a copy from the origin of each base image. Buffer jobs retain the
original word alignment and 32-bit address sums. A declined or unsuccessful blit still uses the existing
[copy kernel](../../graphics/compiler/mfcs_copy_bytes.metal). Rust splits row copies and
[fills](../../graphics/compiler/mfcs_fill_buffer.metal) at the dispatch limits, including partial first and
last words. Objective-C checks object classes, flushes work before reading GPU mappings, retains the buffers,
issues each dispatch and stops on a new command error. It owns mirrors, completion and presentation.

The [transfer fixture](src/transfer/tests.rs) calls the block checks, planner and row traversal directly in
`device_unit`. It copies between bounded arrays and computes expected bytes independently for every nonempty
box in a three-plane view with a nine-byte offset. It checks packed and padded strides in both directions,
untouched padding, partial compressed blocks, overflow and contiguous copies.

The original change making Rust the default for textures preserved all 16 cross-compiled `device.m` objects byte for byte.
The comparison covered ARM64 and Intel, diagnostics on and off, and all four combinations of native
and Rust render and texture code. Both production objects then imported 36 Metal operations.

Both planners passed the [original 3,360 texture boxes and stride checks](https://github.com/nikhil-pandey/pectin/blob/3ed2fff8845dfe1c33e7e51049ca1557d75c09bb/tests/graphics/test_transfer.c) and all
34 [Metal host checks](../../tests/metal.sh). Across seven workloads, 259 ordered trace records matched, including
190 CPU plans, six CPU refusals, 28 blit regions, 22 memory spans, five buffer layouts, six range checks and two
matched mip runs. [P081](../../docs/issues/fixed/081-metal-blit-ranges.md) covers checked mip, slice and
buffer ranges. Host blit tests check failure and unchanged destinations without V3D. Successful GPU copies
and synchronization still need verification on the 8 GB Pi 5.

### Application render-pass attachments

The [plug-in build](../../graphics/metal/build.py) uses Rust for render commands. The
[attachment planner](src/attachment.rs) takes [copied values](native/attachment.h) from the application
render encoder in [device.m](../../graphics/metal/device.m) at `1c256e0`. Array slices and cube faces retain
their numbering across mips. The [depth calculation](src/texture.rs) shared with blits shrinks 3D volumes
at each mip. The encoder rejects invalid images before mapping, checks the requested mip, then reports
insufficient layers. [P083](../../docs/issues/open/083-metal-attachment-layers.md) tracks the existing
unsigned layer-count comparison.

Rust chooses which samples and resolve images to store initially. An unknown action reserves backing for
a later store. The pass planner uses the shared [Metal target mapping](../graphics-layout/src/image.rs)
to identify formats requiring a shader resolve. It returns separate bits for eligible and initially active
slots. Objective-C retains the resolve texture before publishing either bit and querying its level and slice.
Depth and stencil textures must match the color sample count. Their sizes constrain the render area only
after both pass validation. Objective-C manages buffer mirrors, checks matching formats and sizes, and applies
the planner's decisions.

Both branches passed all 34 [Metal host checks](../../tests/metal.sh). Temporary traces matched 366 records
across ten workloads, including [layered passes](../../tests/metal/lay_host_test.m) and
[multisampling](../../tests/metal/ms_host_test.m). They covered 293 attachment slots (38 populated),
39 image selections and 34 pass descriptors. The host stops at the unavailable V3D backend. Verify actual
stores, resolves and layered output on the 8 GB Pi 5.

### Draw classification and late stores

The encoder uses the draw decisions translated from
[device.m](../../graphics/metal/device.m) at `3d268fa`. The [draw adapter](src/draw_ffi.rs) borrows shader names
for one call. The [classifier](src/draw.rs) reads QuartzCore stage tokens and maps the
[image names and blend tokens](src/fragment.rs) to the [native rasterizer codes](native/fragment.h).
Application pipelines use the same grammar to identify generic fragments.

WindowServer offers eligible draws to AIR first. If AIR declines, the encoder ends the pass before following the
planned built-in, skip or legacy path. A solid fill or procedural rim can join a pass on the same target while it
has fewer than 16 draws. Objective-C reads the current AIR mode, checks compilation and calls `mfrp_can_join`.
The [draw interface](native/draw.h) passes no Metal objects to Rust.

The [generic fragment decoder](src/fragment.rs) uses the same image and blend tables as specialized shader
names. For AIR routing, the [adapter](src/draw_ffi.rs) reads only the count and the first byte of each active
image record, up to two. It leaves short configurations and inactive slots untouched. If the built-in path
runs, Objective-C reads the configuration again and copies the selected function codes into the planner.
Rust resolves image inputs, vertex color, texture operations and Porter-Duff factors. Objective-C still owns
the color opcode bytes and optional clamp and unbounded flags.

The [fragment workloads](src/draw_ffi/tests.rs) call Rust directly with the macOS 27.2.1 image codes,
shader tokens, active image records, blend factors and expected pixel values. The CPU rasterizer lends
the matrix and pixel storage to [Rust](src/fragment/blend.rs) for additive blending and RGBA transforms.
The pinned stable compiler lacks a stable binary16 type. The conversion uses the rounding algorithm from
[V3D](../graphics-v3d/src/job/target.rs) and retains high NaN payload bits for the native half conversions.
Products, running sums and bias each round to binary16. Masked channels still contribute to the peak.
A temporary replay matched 1,048,576 draw routes and configurations, including 75,960 requiring AIR.

The [late store planner](src/attachment.rs) distinguishes an unknown action in the descriptor from one set after
the pass starts. A late unknown color action keeps the samples and clears the resolve. An unknown depth or
stencil action leaves the current choice intact. A shader resolve stores the samples and disables the tile
resolve. The encoder updates color state before calling the pass. It updates depth or stencil only after the
pass accepts the change.

Both signed bundles passed all 34 [Metal host checks](../../tests/metal.sh). Temporary comparisons used the
[102 WindowServer records](../../tests/graphics/mfcs/qcrp_pi_constants.txt) with and without a vertex descriptor.
All 1,632 classifications across eight environment settings and 2,506,752 draw routes matched. Another 400
classifications matched across eight SkyLight vertex and 25 fragment names. The original image and blend workloads
also passed with name lookup routed through Rust. Simulated pass calls matched 10,240 color, 256 depth and 256 stencil
changes, including errors and state before and after each call. A relocatable Intel link resolved all 23 Metal
imports. Intel execution, live pass ordering and rendered output on the 8 GB Pi 5 remain open.

### WindowServer draw planning

The [initial raster calculation](src/window.rs) translates `_rvDraw:` in
[device.m](../../graphics/metal/device.m) at `4d2a62c`. It limits the destination to complete rows
and pixels, truncates the near viewport edges and rounds the far edges before intersecting the
scissor. Empty and inverted clips pass through unchanged. Only RGBA16Float permits unbounded
output. Glass starts with source-over blending before any generic fragment overrides.

A temporary replay of the two encoder branches under AddressSanitizer and UndefinedBehaviorSanitizer
matched all initial raster fields for 1,048,576 draws per host profile, including 692,512 empty or
inverted clips. The ARM64 and Intel reference objects remained byte-identical with diagnostics on
and off. Live clipping and glass rendering on the 8 GB Pi 5 remain open.

The [raster planner](src/window.rs) checks destination reads before disabling the SDF union blend on a
non-SDF target. Its first pass identifies the texture slots used by the compute dependency check. After
the encoder binds textures, the second pass chooses the GPU operation, inputs, blend state and unclamped
half-float reads. A missing textured input normally selects white. An omitted second input of a
single-image mix selects transparent black.

The [fragment stage](src/fragment.rs) translates the remaining generic selection in
[`_rvDraw:`](../../graphics/metal/device.m) at `d62631b`. Without a complete configuration, a generic
fragment samples the first mapped texture only if its width or height exceeds one. A four-channel
matrix operation requires a complete matrix. Rust plans the texture reads and bindings from the
resolved stage in the same call. The encoder still handles skip diagnostics and dirty storage.

The [sampling plan](src/sampling.rs) distinguishes required inputs from optional masks. Variable
blur can bind its second input even if a skipped kernel marked it dirty. Glass requires its second
input and can use a clean background. The [adapter](src/sampling_ffi.rs) borrows both active sources
and the projected vertices in one call. It initializes coordinates and selects the sampler filters
and mip levels before returning. Neither operation reads vertex colors or pixel contents.

The two new entries replace the separate generic fragment, read, texture setup and filter entries.
Local ARM64 and Intel device objects requested the same 63 Metal exports as their Rust archives
with diagnostics on and off. The retained native render objects matched the prior build byte for
byte. The signed Metal suite and rendered output remain open for this binding change.

The [adapter](native/window.h) copies scalar state from a zero-initialized raster. The compositor
[packs and validates](../graphics-compositor/src/color.rs) the six color opcodes. For the clipped pixel
count, [Rust](src/window_ffi.rs) reads only the first two coordinates of each valid vertex. The
[native glue](../../graphics/compositor/mfws_glue.inc) copies selected uniforms, binds surfaces in order,
records damage around queueing and flushes before CPU access if the draw is declined.

A temporary replay under AddressSanitizer and UndefinedBehaviorSanitizer matched the retained C decisions
for 1,048,576 draws. It compared the first refusal and detail or all bytes of the 389,085 accepted
descriptors with simulated surface bindings. It also matched 262,144 pixel format queries, 131,072 color
programs and 65,536 clipped areas. The ARM64 and Intel reference objects stayed byte-identical with
diagnostics on and off. The signed macOS workloads and live WindowServer rendering remain open.

### WindowServer blur and glass

The [blur decoder](src/blur.rs) selects offsets and weights for six layouts. It validates only active
fields and shares the exposure conversion with variable blur. The adapter uses a complete inline half
when available. Otherwise it checks the bound offset before subtracting it from the buffer length.
An absent or short binding leaves exposure at 1.0.

For a glass background the encoder lends the face and its extension in [one call](native/blur.h).
The inputs may share storage. The output matrix must be separate and zeroed. Rust reads only the
12 half values at byte 80 and opacity at byte 182 of a complete face. It checks the extension independently,
so the float at byte 16 can still supply the luminance complement when the face is absent or invalid.

Both GPU and CPU variable blur read a [summed-area table](src/integral.rs) prepared on the CPU.
Flush and synchronize the source before reading it. Each row accumulates complete pixels from left to
right and carries its sum across missing pixels. The top and left borders are zero. The
[table fixture](src/integral_ffi/tests.rs) compares each channel's bits against an independent scalar
calculation for padded and truncated 19 × 23 images in BGRA8 and RGBA16F. The same target checks all
65,536 half encodings, including signed zero. Run `bazel test //crates/graphics-metal:device_unit` for both.

### WindowServer fragment uniforms

The [initial raster plan](src/window.rs) in `_rvDraw:` at `d543941` calls the [uniform decoder](src/uniform.rs)
directly. It chooses texture slots 3 and 4 for both QuartzCore vertex shaders and 0 and 1 otherwise.
The projection traces use the first slot before fragment setup. Only the QuartzCore pair enables
video color programs. All nonzero glass tints select source-over blending, but only mode 2 reads
analytic glass dimensions.

The encoder looks up fragment buffer 1 only when the plan requests uniforms.
Generic shaders request all image and color fields. The
[adapter](src/uniform_ffi.rs) reads complete stage words and the three active glass shape values.
The native trace copies its 48 bytes to aligned storage because both fragment offset setters accept
arbitrary byte offsets. The [color stage](native/uniform.h) runs after that trace.

A temporary sanitized replay matched 1,048,576 draws per host profile, including 232,017 QuartzCore
draws and 174,515 with no uniform lookup. It compared the initial raster, selected fields, both trace
slots, draw slots, decoded uniforms and trace order. The ARM64 and Intel reference objects remained
byte-identical with diagnostics on and off. The separate uniform selection export is retired.

Only inline bindings of at least 384 bytes use the all-float layout. Other bindings keep half values
at offsets 96 and 208. The texture function accepts a complete 12-element argument even when the
20-element color matrix is missing. Invalid optional terms after the first 20 are zeroed without
invalidating the matrix. Missing image and blend matrices keep their distinct identity and zero defaults.

Temporary AddressSanitizer and UndefinedBehaviorSanitizer comparisons matched 524,288 draws per profile,
including 255,193 log messages and 36,594 skipped inline reads. Another 65,664 calls placed the end
of each binding at a protected page, covering lengths 0 through 512 and unaligned traces. The signed
Metal workload and WindowServer output on the 8 GB Pi 5 remain open.

### WindowServer surface bindings

The [surface planner](src/surface.rs) checks extra planes, aliases and unsupported formats in the order
used by the encoder. Valid layouts request either a parent buffer or the texture mapping. A source may
stage data when a mapping cannot supply both planes at aligned offsets. A target needs writable GPU
storage. An out-of-range root view still fails without overwriting the caller's refusal code.

The [adapter](native/surface.h) exchanges copied fields. Rust uses integer addresses only to compare
plane locations and calculate offsets. [Objective-C](../../graphics/compositor/mfws_glue.inc) performs the
IOSurface queries and imports, assigns pointers, checks GPU ownership before refreshing the generation
and waits before CPU access. The [compositor](../graphics-compositor/src/color/display.rs) supplies
the Y′CbCr matrix and keeps the floating-point evaluation order of each target.

A temporary host replay matched 524,288 surface and draw attempts per profile, including 34,929 imports
and 431,298 waits at simulated platform boundaries. It checked descriptor bytes, refusals, object state
and call order with the native helpers under AddressSanitizer and UndefinedBehaviorSanitizer. ARM64 and
Intel reference objects stayed byte-identical with diagnostics on and off. Actual IOSurface imports,
GPU ownership and presentation on the 8 GB Pi 5 remain open.

### WindowServer texture and display copies

The [copy planner](src/copy.rs) clips a texture blit to both surfaces before narrowing coordinates to
the encoder's signed fields. It distinguishes incompatible formats from empty blits. The first case
declines the request and the second succeeds without binding either surface. A nonempty blit goes through
the same compositor availability check as the other quad copies a second time.

The [native adapter](native/copy.h) lends storage for six vertices per rectangle. For stage damage,
Rust emits the same coordinates for the texture and destination and clips to the full surface. It sends
half-float samples through unchanged and requests display colors for BGR10A2 or a tinted display.
[Objective-C](../../graphics/compositor/mfws_glue.inc) keeps vertices and color parameters live until
submission returns. Whole-display copies use an isolated job and return its sequence to the worker.

A temporary replay matched 262,144 copy attempts per profile, 16,150 submissions and all 1,474,470
vertices under AddressSanitizer and UndefinedBehaviorSanitizer. It checked double availability probes,
empty copies, the 96-rectangle limit, sequence returns, generation changes and damage calls. ARM64 and
Intel reference objects stayed byte-identical with diagnostics on and off. Live blits, display colors
and damage tracking on the 8 GB Pi 5 remain open.

### Compute dispatch

The [dispatch planner](src/kernel/dispatch.rs) visits texture roots before buffers and stops at the first possible
alias. Indirect resources, IOSurfaces, buffer-backed textures, textures without a handle and no-copy buffers force
a full flush. Inline bytes hide a buffer. Otherwise the compositor receives the original handle order, including
duplicates. The [adapter](src/kernel_ffi/dispatch.rs) borrows live bindings for one call. Both native projections
only read fields. GPU work and resource waits happen after the planner returns.

The pipeline limit uses the original threadgroup dimensions. Submitted dimensions replace zero with one before
conversion to 32 bits. The grid uses the selector's unsigned arithmetic and explicit memory lengths saturate at
32 bits. For fill and SAXPY the planner reads the selected binding's element count and requests the original
prefix of up to 16 bytes. Objective-C copies that prefix into zeroed uniform storage so its unused bytes stay opaque.

The [completion actions](native/dispatch.h) distinguish GPU writes, host mirror writes, read-only seed checks and
stale outputs after a failed WindowServer launch. The encoder checks each IOSurface seed as it applies that slot's
action. An earlier slot may already have written through another view of the same root.

### WindowServer compute kernels

The [kernel planner](src/kernel.rs) recognizes the hand-encoded QuartzCore compute names. The
variable-blur pyramid still requires its AIR pipeline. A rejected kernel leaves the command encoder's
existing dirty-output handling in place. Ordinary capture repeats the availability and target-lock
check before accepting an empty copy. A [quarter-weight HDR capture](src/kernel/backdrop.rs) can replace
a dirty destination only when it zeroes the full surface. The measured match checks the dispatch,
quarter taps, interior bounds and sampling error at both ends of each axis.

The [uniform adapter](src/kernel_ffi.rs) reads just the [active unaligned fields](native/kernel.h).
The encoder copies the 96 opaque blur tap bytes before a surface bind can wait. A downsample with
invalid optional weights still copies those values and disables filtering. The blur transform uses
the original multiply-add rounding for each target. The order of the second multiply also matters on
ARM64 when both multipliers carry different NaN payloads.

A temporary replay under AddressSanitizer and UndefinedBehaviorSanitizer matched 524,288 dispatches
per profile, including 104,537 GPU submissions at a simulated boundary. Another 65,536 blur commands
matched the reference vertex bytes with competing quiet and signaling NaNs, infinities and zeros.
Live captures, blur rendering and dirty-output recovery on the 8 GB Pi 5 remain open.

### Buffer placement and texture reuse

The [heap planner](src/heap.rs) ports the buffer ranges in [device.m](../../graphics/metal/device.m)
and the texture cache in `graphics/metal/heap_cache.h` at `cb2c523`. An automatic buffer takes the first
256-byte-aligned gap. A placement request checks the supplied length at its original offset and leaves the
automatic ranges untouched. A zero-length request still creates a four-byte buffer. The
[storage adapter](src/heap_ffi.rs) grows only the locked range array and keeps its old allocation on failure.

WindowServer retains at most 256 texture allocations. The cache prefers the previous frame's allocation
sequence among matching shapes. It then considers the oldest matching shape and the smallest suitable
allocation, keeping the older entry on a tie. A reused mapping carries the CPU and GPU cache flags.
Only matching single-level textures inherit the old content generation.

The [native adapter](native/heap.h) keeps the original heap layout. Objective-C holds the heap lock for
each mutation, including the diagnostic count snapshot. It unlocks before submitting outstanding work,
invalidating the buffer and freeing the mapping. After each eviction the planner recomputes the budget.
The [cache workload](src/heap/tests.rs) checks page rounding, mapping and cache state, resizing,
byte and entry limits, peak frame usage and handle reuse with two overlapping frames.

### Argument buffers and vertex records

The [encoder rules](src/encoder.rs) translate [argument records](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/metal/arguments.h) and the
[device](../../graphics/metal/device.m) at `fb64a6e`. The [adapter](src/encoder_ffi.rs) receives copied
values and short-lived borrows through the [encoder](native/encoder.h) and [sampler](native/sampler.h) interfaces.
Objective-C retains the buffers and owns their mappings.

Fixed 512-byte records return `SIZE_MAX` on overflow and reserve a full eight-byte slot even for constant data.
For reflected buffers, the encoder retains its immutable Metal structure. The [property readers](src/encoder_ffi/reflection.rs)
borrow that tree only for one synchronous lookup. The native adapter returns the list and count together,
then each member with its immutable ID. Rust selects the last member with the greatest eligible ID and
requests its offset and children together. Counting IDs in nested types requires no byte offsets.
Only an in-range array element needs the stride, which defaults to eight bytes for resources without one.
ID counts and byte offsets preserve wrapping `NSUInteger` arithmetic. Rust checks the field against the
buffer length. Objective-C checks the mapping and lends the chosen field to Rust for one unaligned write.

When a shader reads a resource, Objective-C finishes any wait for mapped writes before lending the buffer.
Inline bytes require no wait and start at offset zero. Rust adds the field offset, checks the resulting
eight-byte range and reads only that initialized word. The same call decodes an argument sampler into a
separate slot or returns the ID. Rust checks the table under the device lock, and Objective-C retains the
returned object before releasing that lock.

Direct and argument-buffer samplers share one [AIR binding](src/encoder.rs). Objective-C checks the class
and snapshots the direct sampler, whose floating-point LOD clamps can both be replaced by an encoder setter.
Sampler IDs store two 12-bit LOD clamps in units of 1/256. An invalid tag clears the entire binding.
The [sampler assertions](src/encoder.rs) run through `encoder::samplers` in `device_unit`. They check
the descriptor fields, both LOD clamps and rejection of zero, one and a texture ID.

Texture IDs retain the existing 20-bit generation and 12-bit slot layout, with zero mapped to one in either
field. Rust publishes, looks up and retires non-owning pointers while the native device holds its lock.
Retirement compares the original pointer because two sequential IDs can alias one slot. The
[texture bindings](src/encoder_ffi/textures.rs) clip each range before touching the caller's array.
Direct slots retain replacements before releasing the old texture. The first 32 distinct indirect
textures stay live through encoder teardown. Both slices use the same [Objective-C runtime calls](src/objc.rs)
that Clang emits for the original retain and release messages. The [vertex reader](src/vertex.rs) uses the same range check as argument
slots and reads only complete records.

The [byte setters](src/recording_ffi/bytes.rs) follow the three encoder paths at `12d33d03`.
Each encoder lends exclusive, initially zeroed pointer and capacity fields. The client's source must be
disjoint from the encoder's storage and readable through the copy. A slot keeps its allocation until growth
or native teardown. Render and compute keep the full byte count until constructing the compiler binding.

- [WindowServer](src/recording_ffi/bytes.rs) clears the active length before copying, keeps
  up to 512 bytes in the slot and rejects lengths beyond `UINT32_MAX`. A failed growth leaves the slot inactive.
- Application render clears the old binding before resizing. It keeps the new bytes through draw upload.
- Compute first updates the built-in slots for lengths through 256, including zero. A missing source leaves
  both copies alone. A zero length or failed allocation keeps the previous AIR copy and bound buffer.
  Only after a successful AIR copy can Objective-C release the bound buffer, and WindowServer keeps it.

The [device unit target](BUILD.bazel) and [offline suite](../../tests/graphics.sh) run
the [argument](src/encoder_ffi/tests.rs) and [geometry](src/vertex_ffi/tests.rs) workloads directly in Rust.
They cover 65,152 unaligned and aligned word writes, 65,536 texture publications
including counter wrap, and 364 line vertices plus point and surface layouts. Temporary host traces matched
77,824 sampler IDs and decoded states, including all half-precision bit patterns and the values on either side
of each LOD rounding threshold.

The [inline fixture](src/encoder_test.rs) reads the encoder ivars independently of the production getter.
It shares just the [slot layout](src/recording_ffi/inline.rs) and sends Metal messages through the
[ARC host](../../tests/metal/inline_data.m). The test archive links into the host separately for each
architecture, keeping the plug-in's export list unchanged.

Before the byte and resource changes, the original and Rust-linked bundles passed all 34
[Metal host checks](../../tests/metal.sh). The
[argument encoder](../../tests/metal/argument_encoder_host_test.m) matched 38 reflected offsets. The
[texture lifetime](../../tests/metal/texture_bindings.m) and [inline copy](../../tests/metal/inline_data.m)
checks also matched. A relocatable Intel link resolved all 32 Metal imports. Verify Intel execution and check
shader reads, texture reuse and WindowServer geometry on the 8 GB Pi 5 after migration.

The updated device, comparison archive and existing fixture binaries built locally under the default,
sanitizer and release profiles. ARM64 and Intel object checks covered both diagnostic modes and both
reference switches. Including mirror transfers, all 134 production Metal imports matched the Rust archive, and the full native
reference objects stayed byte-identical. Execution of the updated encoders remains open.

### Vertex pulls and deferred commands

The [input planner](src/vertex.rs) translates `_rvDraw:` in the [WindowServer encoder](../../graphics/metal/device.m)
at `9f76064`. It caps draws at 65,536 vertices and clips indexed draws to complete 16- or 32-bit entries.
A short index buffer can leave zero vertices without skipping binding lookup. Rust selects the position,
two texture coordinates, color and transform binding. For generic QuartzCore draws it validates the two
matrix flags and calls the [record layout helper](src/encoder.rs) directly. Invalid flags stop the draw
before the slot 1 lookup. A missing or short record still reaches the layout trace before rejection.

The [vertex adapter](src/vertex_ffi.rs) borrows only complete, initialized fields
for one read. It skips record padding and reads the separate diameter only for an accepted point.
Descriptor attributes preserve half-precision NaN payloads. Generic QuartzCore colors quiet signaling
NaNs as the original `_Float16` cast did.

The [projection stage](src/vertex/project.rs) follows `_rvDraw:` at `288b9aa`. The device retains the
[selected bindings](native/projection.h) and allocates both vertex arrays. The two matrix inputs may share
storage. The encoder lends them together with an exclusive zeroed transform containing the optional viewport.
Rust checks the 64-byte model-view-projection matrix before reading any texture matrix bytes. A rejected
matrix returns to the original skip and logging path. Rust selects texture transforms, pulls indexed or sequential
vertices and widens to double precision only after the perspective divide. ARM64 rounds the second
matrix product first, then fuses the other three. Each rejected slot receives only the validity byte and
[first UV pair](../../docs/issues/fixed/038-rejected-vertex-uv.md). The
[wrapped attribute offset](../../docs/issues/open/097-vertex-attribute-offset.md) remains unchanged.
Points and lines emit two triangles per accepted primitive. Lines shift by 1/1024 pixel against the
dominant direction so the first pixel is included and the last excluded.

The [geometry assertions](src/vertex_ffi/tests.rs) exercise configuration selection, unaligned record
reads and point diameters through the production helpers. The four single-record exports are gone.
An AddressSanitizer and UndefinedBehaviorSanitizer replay of input selection matched 1,048,576 draws
per profile, including 797,914 skips and 12,525 accepted empty draws. Both branches agreed on binding
lookups and trace order. The ARM64 and Intel reference objects stayed byte-identical in both diagnostic modes.

A separate sanitized replay of projection matched 262,144 draws per profile. It compared
the matrices, viewport, masks, maximum texture coordinate, all 3,815,342 vertex slots including
1,663,494 rejections, and 4,607,022 expanded vertices. The signed bundle and live coverage remain open.

The [deferred recorder](src/recording.rs) recognizes up to 16 selector parts. Byte pointers require an adjacent
length. Arrays use the first count or range. The [Objective-C adapter](native/recording.h) reads the corresponding
NSInvocation fields. [Rust](src/recording_ffi.rs) checks the byte count, copies non-null arguments and retains
objects in array order. The recorder owns earlier copies and retains even when a later allocation fails.
The capture callbacks read types and arguments, install the copies, clear the target and take references.
These Foundation operations have no project implementations that run encoder methods.

Parallel passes retain each sub-encoder before keeping its calls so that the copied arguments survive replay.
Each nonzero segment start resets draw state, including repeated boundaries from empty sub-encoders. Store actions
come last. A Rust cursor returns each batch of invocations and its preceding reset count while the recorder
holds the calls. Objective-C creates the real encoder, sends resets and invocations, ends encoding and releases
the encoder outside each Rust call. A recorded tile dispatch can therefore enter the renderer through the real
encoder without reentering Rust from a replay callback. Destruction detaches the recording and releases invocations
before the objects and arrays they use. A final release can destroy a child recorder and enter its Rust cleanup.
Keep the deferred and [parallel encoder workloads](../../tests/metal/par_host_test.m) for the signed plug-in.

The [command list](src/recording_ffi/commands.rs) retains each encoder and event until its operation completes.
Rust returns one action at a time. The native runner acknowledges it after releasing the object, then Rust
clears that slot and advances. Abandonment drains only the remaining references from the detached list.
Rust returns to the native runner for a render barrier before a blit, wait or signal. An unsatisfied wait keeps
both its event and cursor position. Listener registration can wake the queue immediately if allocation fails,
so the runner registers only after Rust returns the event and value. Each retry requests a fresh barrier.

The [admission decision](src/recording.rs) follows `rv_cb_defers` and the event encoders in
[device.m](../../graphics/metal/device.m) at `a1a976a`. An unreached wait starts recording on an application
queue before commit. A reached wait still records if that buffer already defers or earlier work must run
first. WindowServer reports an unreached wait and continues. A signal joins the recording in order or
occupies one of 16 retained slots until commit. A full slot array or an already committed buffer signals
immediately. Explicit queue limits still force recording at command buffer creation.

When order matters, the [queue adapter](src/recording_ffi/queue.rs) checks the head and deferred count
under the native lock. The first enqueued buffer can run. A buffer without a place can run only when
neither queued nor deferred work precedes it. When recording begins, Objective-C takes one queue reference
and increments its count in a separate lock interval. Completion or abandonment drops that count once.

The [queue](src/recording_ffi/queue.rs) links entries embedded in the command buffers. The Objective-C owner
retains the queue and buffer before linking them. The scheduler checks only the first entry under the queue lock.
A request posts at most one asynchronous worker. A request during execution records a wakeup, checked under
the lock again after an empty scan or parked wait. The runner drains its autorelease pool after each attempt,
then detaches a finished buffer before sending completion messages and releasing both references. Deferred
and immediate parallel passes use the same replay implementation.

Deferred signals return the event and target value to Objective-C while the command list retains the event.
Only after signaling does the runner release the event and advance. Both initiation and delivery can thus use
the [listener list](src/recording_ffi/events.rs) without reentering the command runner.

Signaling enters the same locked scan even when the list is empty. The former unlocked read of the head
could race with registration or removal on another queue. The signal updates the atomic event value and
wakes address waiters before scanning. Each matching listener gets a fresh acquire load from the same
aligned word in the event or its shared page. Prepending at registration and again at removal restores
registration order among ready listeners. After unlocking, Objective-C reads the value again at each post.

Registration holds a temporary event reference through the final scan. Another queue can consume the
listener's reference immediately after publication. The shared watcher claims its flag under the lock
and takes its own reference after unlocking, before dispatch. The watcher clears that flag only after
finding no remaining listener for its event. The native allocation paths remain unchanged.
A failed listener allocation for a parked queue wakes it synchronously. A failed notification allocation
can still lose delivery after the listener has been detached.

The [resource sets](src/recording_ffi/resources.rs) follow the render and compute encoders in
[device.m](../../graphics/metal/device.m) at `6a21f52`. A heap shares a GPU handle across its buffers. Only
the first buffer named for each handle gains a reference. The GPU array grows first. If the object array
cannot grow, the encoder keeps the new GPU pointer and the previous capacity and count. Render state refreshes
that pointer even on failure. A capacity that cannot double safely also leaves the count unchanged.

Mirrors retain each distinct buffer object. A render encoder registers the first buffer for a GPU handle
and its mirror in the same call, in that order. Compute waits to register mirrors until a dispatch reads
addresses. WindowServer includes directly owned buffers for vertex reads.
Imported, no-copy and heap storage cannot use the direct allocation's write-only wait. Objective-C owns the
native mapping and cache synchronization. [Rust](src/recording_ffi/resources.rs) retains each inserted
buffer through libobjc and releases the counted entries before freeing the arrays. The render split hook can run under the compiler lock
and uploads only newly tracked mirrors to avoid overwriting earlier GPU stores.

The [mirror traversal](src/recording/mirrors.rs) follows [device.m](../../graphics/metal/device.m) at `fb070438`.
Registration takes a batch of successfully mapped buffers and preserves insertion and retain order. Compute uploads
every entry. Render completion resumes after any split uploads. Application passes reset the cursor before submission.
WindowServer keeps it for the compiler's bounds lookup. The split hook and lookup remain native so neither callback
has to reenter Rust. WindowServer also keeps the per-buffer barriers and waits before upload.

After GPU completion, [writeback](src/recording_ffi/resources/mirrors.rs) visits either all mirrors or just the stored
attachments. It handles each color before its resolve and skips a stencil texture identical to the depth texture,
even for a stencil-only store. Objective-C supplies disjoint client and mirror ranges under the mirror lock. Rust
compares 4,096-byte chunks and the final short chunk, copying only differences because unchanged client memory can
be read-only. The lock ends before the next object. No Rust borrow spans a GPU wait or object release.

Compute and render encoders share the [compiler buffer layout](../../graphics/compiler/mfcs.h). The
[binding operation](src/recording_ffi/resources.rs) tracks each mapped buffer before looking up its IOSurface
identity. Only WindowServer AIR draws record that identity. They expose a CPU address for in-range fragment
buffers and leave index sizes at zero to use the rest of the allocation. An application index buffer still
supplies its offset and range when mapping fails. Other mapped bindings preserve their existing error paths.
Inline data stays with the native encoder. Offset changes clear any dynamic stride, even on an unbound slot,
and preserve the prior 32-bit end calculation. A static attribute stride becomes zero.

The [render area](src/recording/render.rs) uses the descriptor only for dimensions left unspecified by
the attachments. Application pass setup installs the default viewport extent and far plane after the pass
attempt, even on failure. A parallel reset keeps the used buffers and point-coordinate flip, restores the
viewport and [stencil masks](src/pipeline.rs), then releases the tile encoder. An unbound depth state
disables writes. A depth-stencil object created without a readable descriptor enables them. WindowServer
lends an optional viewport and scissor rectangle only for the duration of the area calculation.

The [direct draw adapter](src/recording_ffi/resources.rs) builds the compiler command and binds any index
mapping in one call. An application keeps its buffer before mapping it and preserves the caller's index
type byte. A missing or invalid object still produces an indexed command with an empty binding. WindowServer
declines a missing mapping before submission. It draws one instance, keeps the supplied start and selects
32-bit indices only for type 1. The adapter returns before Objective-C submits the command. Shader readiness
and the lifetime of the native pass remain with the caller.

The [fragment configuration copy](src/recording_ffi/bytes.rs) takes up to 49 bytes, excluding the tail padding of
[FragmentShaderConfig](native/fragment.h). Application draws prefer inline bytes from
fragment slot zero, then use the mapped buffer at the current offset. An out-of-range mapped prefix leaves the size
zero. WindowServer lends its already selected source. Both encoders keep their original shader gates and copy timing.

[Indirect commands](src/recording.rs) check four-byte alignment and the complete record before requesting
CPU access. Dispatch, draw and indexed draw read 12, 16 and 20 bytes respectively. The [checked record
helper](src/encoder.rs) also rejects offsets whose sum with the record size would wrap. The original check
could accept such an invalid span and read outside the allocation. The adapter reports the same error as
for any other out-of-range span. It waits for prior GPU writes outside Rust and copies only the selected
words. Dispatch skips an empty grid. Draws keep the direct selectors' zero-count handling, signed base
vertices and wrapping index buffer offset arithmetic.

WindowServer uses a separate [list of distinct IOSurfaces](src/recording_ffi/commands.rs) per command buffer.
Rust calls CoreFoundation and IOSurface directly. Each surface gains one reference and
one use count, in that order. Completion and abandonment release the use count first. The existing
[ahead](../../tests/metal/ahead_host_test.m) and [deferred](../../tests/metal/deferred_test.m) workloads cover
timing and resource lifetimes on a signed bundle.

Removing the render and texture switches from `device.m` preserved the four ARM64 and Intel
production objects byte for byte with diagnostics on and off, before moving CPU row copies and texture
table operations to Rust. On ARM64 Linux the default, release and native sanitizer profiles each passed
all nine compatible Metal checks. Temporary comparisons against the original code matched 988,672 attribute
reads, 397,232 vertex records, 589,824 source selections and 1,751 selector strings. ARM64 and Intel
Mach-O device objects each imported 36 Metal operations, all defined by the matching Rust archive, with
diagnostics on and off. Run the [macOS host suite](../../tests/metal.sh) on the new bundle before the final
Pi checks for live bindings, deferred replay and rendered output.

### Fixed-function render lists

[Fixed draws](src/fixed_draw.rs) follow [draw.h](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/graphics/metal/renderer/draw.h) at `1082000a`.
The allocator accounts for alignment padding even when a request fails. [Shader state](src/fixed_commands.rs)
reserves coordinate, vertex and fragment uniforms in order before the 32-byte-aligned record. The
V3D 7.1.10 draw-index layout keeps the implicit varying flag out of the primitive ID field. Each uniform list writes the
prefetch guard and leaves the padding word untouched. [Compute](src/fixed_compute.rs) uses the same
uniform writer with a private copy of the cursor for synchronous fill and SAXPY submissions.

[Geometry](src/fixed_geometry.rs) stages compact and textured vertices and records dependencies once.
An invalid source rolls the cursor back. The [mesh reader](src/fixed_geometry_ffi.rs) accepts unaligned
80-byte lighting and 176-byte full uniform blocks. It carries unused application words through the copy as
`MaybeUninit`. The [texture planner](src/fixed_texture.rs) sizes the mip chain,
plans the TFU job and reserves a sampler pair. The [texture writer](src/fixed_texture_ffi.rs) submits that
job and packs each 24-byte Mesa record into a 32-byte slot, preserving the padding.
The [renderer client](src/fixed_client.rs) imports surfaces
and maps the seven resident allocations in order. A failed mapping releases its new handle. Shader uploads
use volatile stores for instruction and prefetch words, leaving alignment gaps untouched. Fill and SAXPY
synchronize the indirect stream before their input handles and the output after successful submission.
The native [renderer](../../graphics/metal/renderer/) supplies the generated records and Mesa packet writers.

[Fixed passes](src/fixed_pass.rs) check the target end address and stride, clip windows, choose 64-pixel
tiles and assemble the batch. With no draws the batch omits the binning command range but still synchronizes
the binning buffer. Vertex and load handles take priority over the remaining dependencies. The fixed pass
and [V3D jobs](../graphics-v3d/src/job/render.rs) call the shared [grid](../graphics-layout/src/lib.rs)
directly with respective limits of 256 and 255 supertiles. A 16×16 frame of tiles therefore uses 16 rows
in the fixed-function pass and eight in a V3D job.

The [pass recorder](src/fixed_pass_ffi.rs) builds the two command streams and submits the completed batch.
Its [packet sequence](src/fixed_packets.rs) uses the initializers and packers from Mesa 26.3.2
`src/broadcom/cle/{v3d_packet.xml,gen_pack_header.py}` through the [checked declarations](native/fixed_pass.h).
The first 256 bytes of the render mapping hold the generic tile list. A standalone clear maps only the
command buffer and keeps its tile pool GPU-only. Allocation failures allow retries. A failed clear submission
disables subsequent standalone clears on that client.

The [packet and image workload](src/fixed_test/encoders.rs) checks every inclusive 64-bit field, viewport
and sampler bytes, and the Apple GPU fingerprints from the [original fixtures](https://github.com/nikhil-pandey/pectin/tree/b555f487/tests/graphics).
It uses the actual inline packers and the same [BC6H and BC7](../../graphics/compiler/bc67.h) and
[PVRTC](../../graphics/compiler/pvrtc.h) decoders that the Metal kernels include. The seeds, reserved-mode
filter and expected hashes stay independent of the decoders.

The [draw workload](src/fixed_test/draw.rs) in `//crates/graphics-metal:fixed_test` checks the
[original cases](https://github.com/nikhil-pandey/pectin/blob/da5541d7/tests/graphics/test_draw.c).
It calls the grid, uniform writer and storage comparison directly. The [native adapter](native/fixed.c)
exposes the inline packet encoders and generated program records used by the plug-in.
[Job coverage](../graphics-v3d/src/device_test/coverage.rs) checks all four grid fields against independent
expectations.

The [fixed scene](src/fixed_test/scene.rs) shares the host workload's checked renderer records. Its separate
`//crates/graphics-metal:fixed_scene` archive uses real IOKit calls and reserves six mesh vertices directly
in Rust. The [pixel checks](src/fixed_test/scene/pixels.rs) preserve the independent expectations and single-byte
tolerance from [the original probe](https://github.com/nikhil-pandey/pectin/blob/542aa2db/tests/pi/fixed.c).
The nine output frames contain 64 × 64 BGRA pixels each. A final clipped pass checks all surrounding pixels
without writing another frame. [Build the probe](../../tests/pi/build-fixed.sh) locally and defer execution
until the final hardware pass.

The [resource workload](src/fixed_test/resources.rs) retains the [original failures and fingerprints](https://github.com/nikhil-pandey/pectin/blob/a6b5d726/tests/graphics/test_resources.c).
Its simulated IOKit client checks the seven allocation and mapping steps, the 29 resident program uploads,
dispatch words, batch synchronization order and clear retries. CommonCrypto checks the complete shader mapping
and all nine pairs of command and uniform streams, including untouched padding.

## Offline library inspection

The [metallib reader](src/archive.rs) accepts thin Metal libraries and both widths of fat Mach-O tables.
Use the [existing command](../../docs/tools.md#inspect-a-metal-library) to list functions, inspect slices
or extract bitcode. The reader validates record bounds and checks any supplied hash with the
[same host tool](src/digest.rs) used by the fixed shader linker before writing bitcode. Bulk extraction
requires names without path separators. The reader is separate from the production library search.

## Build tools

The [graphics build](../../graphics/build.sh) runs these tools locally on the Apple silicon build host.
Neither tool ships in the Metal bundle.

- `compile-fixed` compiles nine render pipelines and two compute kernels. The [Rust recipes](src/recipes.rs)
  describe the shaders. The [Rust compiler driver](src/nir/compiler.rs) owns the Mesa compiler, selects the
  stage keys and links each render vertex program to the fragment inputs. The [Rust NIR builder](src/nir.rs)
  creates the variables, buffer accesses, samples and arithmetic in recipe order. The [V3D adapter](native/fixed.c)
  checks the [NIR layouts](src/nir/mesa.rs) and exposes Mesa's generated opcode IDs and inline builders.
  Rust fills the [device profile and stage keys](src/nir/compiler/layout.rs). Mesa's native pass macros
  preserve validation and debug hooks for the standalone tool. Rust issues the compile and VPM calls,
  reads the returned stage metadata and translates supported uniforms to
  [persisted binding IDs](../../graphics/metal/shaders/bindings.h) before releasing the compiled program.
  With the [manifest](../../graphics/metal/shaders/programs.sha256) and output path as arguments, the
  [linker](src/link.rs) checks all 29 program hashes before replacing the header used by every architecture.
  With no arguments the command writes the JSON stream for the [Python reference](../../graphics/metal/shaders/link.py).
- The graphics launcher builds `prepare-slice` for the host in a separate Bazel output directory.
  Its [archive builder](src/renderer/archives.rs) takes the requested architecture, SDK and
  [shared flags](../../graphics/flags.sh) with `--archives`. It builds the Rust libraries, runs
  `compile-fixed` on ARM64, compiles the native adapters and LLVM passes, and assembles
  `libmfv3d.a` and `libair2nir.a`. The Intel build uses the ARM-generated shader header.
  The [Metal build](../../graphics/metal/build.py) checks the WebKit headers and invokes
  [`--assemble`](src/renderer.rs) to link, stage and merge the selected slices in order.
  The same operations are available separately. `--link` checks the renderer and compiler archives
  and links ARM64 and optionally Intel with the [freestanding headers and linker stubs](native/renderer/).
  [`make graphics`](../../Makefile) builds and installs the Bazel device archive for each architecture before
  `--assemble` compiles `device.m` with the current [display](native/display.h) and [texture](native/texture.h)
  interfaces. Both interfaces use new symbols for the imported operations. An older archive missing them fails to link.
  The HEVC provider belongs only to the ARM64 link. `--bundle` stages the unsigned
  [bundle resources](src/bundle.rs). `--merge` prepares arm64e, merges the thin links and checks the
  architecture set. With two paths, `prepare-slice` converts the arm64 link to an arm64e intermediate.
  The [converter](src/slice.rs) reads little-endian fields from the macOS SDK's Mach-O layouts. It matches chain
  records by virtual address, then confines each fixup to the file-backed bytes of its page. Packaging combines
  the slices and signs and verifies the finished bundle.

These tools translate Pectin's [fixed compiler](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/metal/shaders/compile.cpp),
[shader recipes](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/metal/shaders/recipes.hpp), [slice command](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/metal/packaging/slice.cpp)
and [chain conversion](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/metal/packaging/slice.hpp) at `fa7c578`. The fixed pipelines retain
[Cam396's Project Malum](../../ACKNOWLEDGMENTS.md) layouts and shading model under the
[MIT license](../../third_party/licenses/cam396.txt). The last C++ versions are in Git at `8b9bac3b`.

The linker ports `link.py` at `d265c71`. Each pipeline supplies coordinate, vertex and fragment programs in order.
Each kernel supplies one compute program. The compiler passes these typed groups directly to the linker. The
checksum input is the same compact JSON with keys in the order `code`, `state`, `uniforms`. The existing build
utility `/usr/bin/shasum -a 256` hashes each record. The pinned code includes the final 16-digit zero prefetch
word. The upload adds two more zero words and skips alignment gaps. Each program begins on a 64-byte boundary
inside the 64 KiB resident image. The [shader comparisons](../../tests/graphics/test_shaders.py) check the
generated header against the Python layout.

Run `bazelisk test //crates/graphics-metal:tests` for the [transfer](src/transfer/tests.rs) and device workloads.
The [portable slice fixture](src/slice/tests.rs) compares full words against SDK bitfields recorded at
`8b9bac3b` and checks the field encodings separately. Refresh those values against the SDK when changing
targets. The fixture no longer compiles the SDK bitfields itself. Run `make test-slice` for the converter.
With the [runtime inputs](../../docs/runtime.md) available, run `make graphics`, `make test-graphics`
and `make test-metal` for the generated programs and signed bundle.

### Bundle resources

The host tool translates the unsigned staging steps in [build.py](../../graphics/metal/build.py) and
[notices.py](../../graphics/metal/notices.py) at `126a1bf`. The build passes the bundle path, executable name,
principal class, output notice path and the registry's ordered title and license path pairs. Rust creates
`Contents/MacOS`, writes `Contents/Info.plist` and assembles
`Contents/Resources/THIRD_PARTY_NOTICES.txt`. Two line feeds follow each UTF-8 title and separate adjacent
sections. The license bytes are copied unchanged. Missing, unreadable and ASCII-whitespace-only files
stop packaging before the notice output is opened and before slice conversion, `lipo` or signing.

Both architecture selections use this path. The [installer](../../tools/prepare/prepare.py) checks the resource
byte for byte against the Python implementation using the same registry. That verifier needs no Rust tools for a
prebuilt runtime. Run `make test-notices` to exercise the host producer against the license files and verifier.
