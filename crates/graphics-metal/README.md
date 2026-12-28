# Metal build tools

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
