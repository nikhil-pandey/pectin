# Metal device and build tools

## Device source map

The [Metal plug-in](../../graphics/metal/device.m) at `78de17a` serves WindowServer and application clients.
The first row runs in Rust. The remaining rows identify candidates for later ports.

| Source in `device.m` | Portable operation | Native responsibility |
| --- | --- | --- |
| `rvNewTexture:heap:` | [Texture layout and GPU allocation policy](src/texture.rs) | Read Metal descriptors, obtain pixel block details and UIF pitches, own texture objects, heaps and IOKit mappings |
| `rv_tex_desc_refusal`, `rvViewWithPixelFormat:…` | Descriptor and view compatibility, slice ranges and view offsets | Read selectors, log refusals, retain the root and share its mapping |
| `rv_tex_mem` and blit encoders | Copy regions, strides and level selection | Manage mirrors, issue GPU jobs and record errors |
| `PectinV3DRenderCommandEncoder` and `PectinV3DAppRenderEncoder` | Draw classification, sampling, attachment and binding decisions | Retain resources and encode work against the compositor and AIR interfaces |
| `PectinV3DRecEncoder`, command buffers and queues | Deferred argument sizes, scheduling and presentation decisions | Own invocations, callbacks, locks, events and IOSurfaces |
| `PectinV3DDevice` and pipeline creation | Capabilities, function selection and pipeline restrictions | Handle Metal selectors, libraries, compiler calls and asynchronous completion |

### Texture allocation

The [graphics build](../../graphics/build.sh) builds `//crates/graphics-metal:device` separately for arm64 and
optional x86_64. The [plug-in build](../../graphics/metal/build.py) selects `PECTIN_RUST_METAL_TEXTURE` and links the
matching archive before deriving arm64e from arm64. The [device crate root](src/device.rs) keeps the hosted
compiler and its thread-local storage out of the plug-in.

The [native interface](native/texture.h) passes block geometry and the existing depth or stencil pitch callback
by value. Rust returns the size of **one** level-zero image before the device allocates the texture object.
If the descriptor requests mipmaps, Rust also returns the level count, pitches, offsets and full allocation size.
Each level holds every array slice or cube face. Depth shrinks at each level for 3D textures.
The [ABI adapter](src/texture_ffi.rs) has no access to object memory or pixel storage.

The device still requests a GPU buffer when forced or when the format is compressed. Rust decides the remaining
cases from the image count, WindowServer role, render-target usage, dimensions, format and size. Heap reuse,
mapping and allocation failure handling stay in Objective-C.

The [Metal suite](../../tests/metal.sh) checks the signed bundle, including [array and block layout](../../tests/metal/tt_host_test.m),
[multisample storage](../../tests/metal/ms_host_test.m) and [mip selection](../../tests/metal/caps_host_test.m).
Keep the native comparison branches until uploads, sampling, rendering and heap reuse pass on the 8 GB Pi 5.

### Fixed-function render lists

The [fixed-function pass](../../graphics/metal/renderer/pass.h) uses the [V3D grid calculation](../graphics-v3d/src/job/render.rs)
through [grid.h](../../graphics/v3d/grid.h). The Metal build selects `PECTIN_RUST_V3D_GRID` and requests up to
256 supertiles. V3D jobs call the same calculation directly with a limit of 255. A 16×16 frame of tiles therefore
uses 16 rows in the fixed-function pass and eight in a V3D job. The [draw workload](../../tests/graphics/test_draw.c)
checks both implementations, and [job parity](../../tests/graphics/job_parity.c) compares all four grid fields.

## Build tools

The [graphics build](../../graphics/build.sh) runs these tools locally on the Apple silicon build host.
Neither tool ships in the Metal bundle.

- `compile-fixed` compiles nine render pipelines and two compute kernels. The [Rust recipes](src/recipes.rs)
  describe the shaders. The [NIR adapter](native/nir.c) exposes Mesa's generated inline builders and the
  [V3D adapter](native/fixed.c) owns the compiler, its private keys and the mapping from Mesa uniforms to
  [persisted binding IDs](../../graphics/metal/shaders/bindings.h). Each recipe borrows one builder.
  Compilation consumes its shader and Rust releases the returned words and metadata after writing the record.
  The [linker](../../graphics/metal/shaders/link.py) checks all 29 [program hashes](../../graphics/metal/shaders/programs.sha256)
  before generating the header used by every architecture.
- `prepare-slice` reads the [arm64 link](../../graphics/metal/build.py) and produces an arm64e intermediate.
  The [converter](src/slice.rs) reads little-endian fields from the macOS SDK's Mach-O layouts. It matches chain
  records by virtual address, then confines each fixup to the file-backed bytes of its page. Packaging combines
  the slices and signs and verifies the finished bundle.

These tools translate Pectin's [fixed compiler](../../graphics/metal/shaders/compile.cpp),
[shader recipes](../../graphics/metal/shaders/recipes.hpp), [slice command](../../graphics/metal/packaging/slice.cpp)
and [chain conversion](../../graphics/metal/packaging/slice.hpp) at `fa7c578`. The fixed pipelines retain
[Cam396's Project Malum](../../ACKNOWLEDGMENTS.md) layouts and shading model under the
[MIT license](../../third_party/licenses/cam396.txt). The C++ sources remain available for comparison.

Run `bazelisk test //crates/graphics-metal:tests` to check the Rust targets and exercise both slice implementations
against the [SDK assertions](../../tests/metal/test_slice.cpp) on macOS. With the [runtime inputs](../../docs/runtime.md)
available, run `make graphics`, `make test-graphics` and `make test-metal` for the generated programs and signed bundle.
