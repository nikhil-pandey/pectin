# AIR shader translation

[The graphics build](../../graphics/build.sh) embeds AIR in the Rust renderer in `libmfv3d.a` and keeps the
native LLVM, Mesa and pipeline adapters in `libair2nir.a`. It links the [LLVM zstd stubs](src/zstd_stubs.rs)
once with AIR. The [Rust stub workload](src/zstd_stubs/tests.rs) checks all eight operations with both
null and non-null inputs, including the wraparound and error ranges. Rebuild the Rust renderer,
[Mesa adapter](native/air_math_abi.c) and [LLVM passes](../../graphics/compiler/air2nir_passes.cpp) after changing
a shared record or callback signature. An old object can link successfully even when it uses the wrong argument
layout. The [Rust NIR primitives](src/nir/primitives.rs) use the build's generated arithmetic opcodes and
inline helpers. Their component and bit range checks remain active when Mesa assertions are disabled.
[Arithmetic](src/nir/math.rs) and [vector operations](src/nir/instruction.rs) call Mesa's ALU builders
directly. Conversion, derivative and swizzle operations use the corresponding Mesa inline functions.
[Rust](src/nir/air2nir.rs) supplies the channel widths for RGB565 and RGB10A2 packing and conversion.
The [texture builder](src/nir/texture.rs) fills Mesa's instruction and inserts sources in operand order.
[Image stores](src/nir/imageblock.rs) use Mesa's generated index record and share their 16 subpass formats
with [compute lowering](../graphics-compiler/src/texture/imageblock.rs). The comparison reads independently
named formats from the Mesa headers.

The [public entry points](src/llvm/translate.rs) clear the output record and reserve the first diagnostic before
parsing. The [entry owner](src/llvm/ir/entry.rs) creates the target layout and keeps a [stack
builder](src/nir/builder.rs) and [pointer cache](src/llvm/graph.rs) for the translation. Mesa's headers
check the builder, cursor and hash entry layouts.
The shader and translation arena have independent lifetimes. On failure, discard the shader before releasing
the arena and the LLVM layout. On success, return the validated shader to the caller. The last C
[translator](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c) is recorded at `8b9bac3b`.

## Arithmetic comparisons

The [workload](src/nir/math/workload.rs) builds 1,586 pairs of shaders using the
[original operation tables](src/nir/math/workload/cases.rs) and all six vector widths.
The [reference](src/nir/math/reference.rs) retains the original emission order, polynomial coefficients and
[control flow](src/nir/math/control.rs) from `graphics/compiler/air_math.c` at `72311229`. It calls Mesa
primitives independently of the [production arithmetic](src/math.rs). Rust compares both serialized byte
streams, including the returned quotient, and checks that the caller's floating-point flags survive.

The [graphics runner](../../tests/graphics.sh) links `//crates/graphics-air:math_test` with a private build of
the [math adapter](native/air_math_abi.c). The [fixture](src/nir/fixture.rs) keeps Mesa builders and serialized
bytes alive through comparison. Only the standalone NIR workloads set `PECTIN_AIR_NIR_TEST`.

The [lowering workload](src/nir/lower_workload.rs) in `:lower_test` builds the original
[instruction, conversion and intrinsic cases](src/nir/lower_workload/cases.rs) and all 18-by-18 pointer pairs.
It checks the serialized shader, diagnostic and pointer metadata separately with fast math and with NaN
and infinity preservation. The [arithmetic](src/nir/lower_workload/reference.rs),
[instruction](src/nir/lower_workload/instruction.rs), [intrinsic](src/nir/lower_workload/intrinsic.rs)
and [pointer](src/nir/lower_workload/pointer.rs) references preserve the original emission order.
Both paths call the same OpenCL math library as the native fixture did.

The [private-array workload](src/nir/passes/workload.rs) compares 180 V3D compute shaders across three
nesting depths, twelve branch and index combinations and five loop bounds. Its
[independent reference](src/nir/passes/reference.rs) searches separately for loops and indexed arrays.
It keeps the compiler option override in place across the full pass sequence. The
[translator](src/air2nir/unroll.rs) scopes the override to each pass. The workload checks the serialized
shaders and verifies that the optimized clone still points to the original V3D compiler options.

The [ordered and unordered comparison workload](src/nir/passes/unordered.rs) in `:unordered_test` keeps the
SSBO input unknown while V3D optimizes the shader. It substitutes each value before constant folding, then
compares the stored integer with the expected predicate for 64 cases. Both signs of zero, NaN and infinity
are included at 16 and 32 bits.

The [module workload](src/nir/module_workload.rs) in `:module_test` calls the translator directly with the
[assembled bitcode inputs](../../tests/graphics/air-unit). The [bit and rounding cases](src/nir/module_workload/bits.rs)
inspect scalar and vector stores, including the two 32-bit halves of each 64-bit result.
[Texture reads](src/nir/module_workload/read.rs) compare coordinates, layers and levels for both sampler forms.
The [OpenCL cases](src/nir/module_workload/opencl.rs) check Apple's buffer bindings and the level query.
`PECTIN_AIR_MODULE_TEST` enables Mesa instruction accessors only in this executable.

## Offline AIR survey

The [graphics runner](../../tests/graphics.sh) links `:survey_test` with the offline V3D backend, Mesa and LLVM.
Its `air2nir_fc AIRDIR` entry translates and compiles `fc_null_fragment.bc` twice. With `has_tables` unset it
expects render target mask `0x1` and buffer mask `0x5`. With the constant enabled it expects `0x2` and `0x7`.

For an extracted directory of trusted modules, run `build/tests/graphics/test_air2nir AIRDIR [outdir]`.
The [survey](src/survey.rs) sorts up to 512 bitcode entries and reports translation and QPU compilation for
each with constants unset and with every constant set to one. Its [companion shaders](src/survey/abi.rs)
use the [V3D builder](../graphics-v3d/src/nir_builder.rs) to write a fixed position or color when the
survey compiles one stage at a time. The [quad](src/survey/quad.rs) links
`SimpleVertex` and `SimpleTextureFragment` by varying name, checks the bindings and validates the encoded
draw offline. The output directory defaults to `out/test`. It receives the survey, compiler log, shader
listing, validation log, CLIF dump and `air_pipeline.bin`. Use that MFAP file only with the same Mesa build
of [pectin-gpu-test](../tools-gpu-test/README.md).

## Following a shader

1. [Module translation](src/llvm/translate.rs) resolves the entry again after LLVM edits that can invalidate
   old handles. [Specialization](src/llvm/ir/specialize.rs) and [interface binding](src/air2nir/interface.rs)
   use the types and metadata of the current module. [Binding records](src/air2nir/interface/bindings.rs)
   select GLSL types, shader slots, interpolation, system values and the second color source. The
   [Mesa adapter](native/air_math_abi.c) checks those numbers against the build headers. The
   [Rust interface](src/nir/interface.rs) creates shader variables and uses Mesa's generated dereference
   helpers for interpolation, clip distances and private array stores. Keep Mesa's default
   interpolation for vertex attributes and point coordinates. Fetch all four tile-buffer channels before taking
   the requested prefix. Publish completed bindings and [shader metadata](src/nir/interface.rs) even when a
   later argument fails. When changing Mesa, compare Clang record layouts for the packed variable,
   shader and texture flags on both architectures. Header assertions check the surrounding fields because
   C does not permit taking a bitfield's offset.
2. [Control flow](src/llvm/ir/flow.rs) walks reachable blocks and places incoming phi stores at their
   predecessors. Rust maps the first reachable block to Mesa's entry and appends the rest in order. The
   [phi lists](src/air2nir/flow.rs) and aggregate members borrow [temporary storage](src/storage.rs) for one
   translation. Finish registration before resolving scalar and pointer destinations, then aggregates. Only
   multi-block functions lower conditional jumps and variables to SSA. The [value resolver](src/air2nir/values.rs)
   shares constant and address lookups within one shader. Preserve the insertion point when emitting constant
   table words or any definition that must dominate later uses.
3. [Instruction dispatch](src/air2nir/emit.rs) handles arithmetic, vectors and comparisons. It delegates
   [memory and address operations](src/air2nir/emit/memory.rs), [aggregate values and returns](src/air2nir/emit/aggregate.rs)
   and [AIR and OpenCL calls](src/air2nir/emit/calls.rs) to Rust modules. Preserve the first diagnostic and the
   order of operand lookups. A failed lookup can already have published a cache entry.
4. [Call state](src/nir/calls.rs) belongs to one translation. Read live masks and optional tile state only
   when a call needs them. End field borrows before the next cache lookup. Keep LLVM and Mesa pointer handling
   in their adapters. The [lowering rules](src/air2nir.rs) forbid unsafe code.
5. [Private array unrolling](src/air2nir/unroll.rs) runs the cleanup and unroll passes with a 64-iteration
   limit. The [structured walk](src/nir/passes.rs) checks indirect private array indices and sets loop hints.
   Rust lends each pass a stack copy of the compiler options and restores the original pointer before returning.
   The [reference](src/nir/passes/workload.rs) keeps a single copy across the pass sequence and verifies option
   restoration on the clone. These passes read option values synchronously. Recheck that contract if the pass
   list or Mesa version changes.
6. The [instruction iterator](src/nir/instruction.rs) visits implemented functions and their blocks in Mesa order.
   It saves each successor before the 64-bit cleanup replaces an undefined value. The module and unordered
   comparisons use the same iterator to inspect stores, texture operands and constants.

## Linked function lifetimes

[Visible function linking](src/llvm/translate/link.rs) gives LLVM ownership of each source module, including on a
failed link. Compare signatures after the linker maps structure types into the destination. A call may supply extra
arguments when the caller has at most 32 parameters, both signatures are fixed, the return types match and the
definition accepts an exact prefix.

A source module can also define the destination declaration itself. In a paired host check, adding that definition
replaced the declaration with a different LLVM function. The retained C implementation reused the old handle.
Rust checks the live destination list before replacing uses and reports the existing `modules do not link` diagnostic
if the original declaration disappeared or acquired a body. It also refreshes the metadata after each link while
leaving new references for the next round.

## Pipeline reflection

The [Metal builder](src/reflect/metal.rs) reads the [parser's](src/reflect.rs) temporary tree in the renderer.
It constructs nested types in member order, computes argument strides with wrapping 32-bit IDs and numbers the
vertex buffers in ascending slot order. Only buffer bindings move behind the three OpenCL entries. After releasing
the tree, Rust converts by-value arguments, checks the constructed binding types for images and prepends the OpenCL
buffers in order. The printf entry stays inactive.

The [object boundary](src/reflect/objects.rs) borrows an unpublished mutable list and the optional render
descriptor. The [native constructors](native/metal_reflection.h) in [reflection.h](../../graphics/metal/reflection.h)
send synchronous, non-throwing Objective-C messages. They must copy the names and retain the objects they keep.
Rust releases each local reference after its parent takes ownership. A failed member allocation produces a nil
structure, as in the original. A failed AIR parse leaves the list untouched.

The [argument buffer fixture](src/reflect/argument_buffer.rs) inspects the owned tree directly in the compiler
comparison archive. The production renderer uses `pectin_air_metal_reflect` with the same parser and destructor.

The [reflection workload](src/llvm/fixtures.rs) and [stitching workload](src/stitch/ffi/tests.rs) share a
[scripted LLVM module](src/llvm/scripted.rs) in `:stitch_test`. The [reference reader](src/reflect/reference.rs)
retains the field traversal, type numbers, stage selection, depth limit and diagnostics of `air_reflect.c` at
`938813d3`. It shares the borrowed LLVM handles and allocation primitives with the production reader. The
[assembled module fixture](src/llvm/ir/workload.rs) reads every module through LLVM, including globals and
non-entry functions. It compares all members, elements and names while ignoring owner addresses and padding.
The [analysis reference](src/llvm/ir/workload/analysis.rs) separately checks type widths, pointer uses,
64-bit arithmetic, device stores and global initializers. The [pointer walks](src/llvm/ir/workload/pointer.rs)
and [control-flow queries](src/llvm/ir/workload/flow.rs) run on the same borrowed module.
[Specialization](src/llvm/ir/specialize/workload.rs) compares diagnostics and printed IR on separate clones.

The [AIR call comparisons](src/nir/reflection.rs) build independent reference graphs and compare their serialized
NIR before lowering. They cover nine imageblock modes, six arithmetic modes and six SIMD modes. The
[texture comparison](src/nir/reflection/texture.rs) checks six binding combinations in both compute and
fragment shaders. It tracks operand identities so exchanging equally typed gradients changes the result.

The stitching workload checks [complete Metal replies](src/stitch/ffi/tests/reply.rs) against fixed lengths, offsets and fields,
including the 64-member structure and final padding. The function-constant cases verify the records and
diagnostics left after a failed lookup, including earlier writes and untouched bytes.

The [Apple comparison](src/test_air_stitch.rs) reads the directory written by the
[capture tool](../../tests/graphics/air_stitch/stitch_oracle.m). The graphics suite links the
`//crates/graphics-air:stitch_checker` archive with the host LLVM libraries. Run
`build/tests/graphics/test_air_stitch <dir>` with an existing capture. The checker ignores only uninitialized
tail padding in Apple's replies and separately checks the sorted function-constant dictionary. Both kinds
of data must be present. The [declaration reader](src/stitch/ffi/inspection.rs) is shared with the synthetic
workload. The checker uses real LLVM integer widths and the same zstd stubs as the renderer.

## Checking changes

The [BC1–5 recorder](src/bc_test.rs) compares the decoder with an [independent reference](src/bc_reference.rs)
translated from `graphics/compiler/air_bc.c` at `ed9a47f7`. It checks expression structure, widths, immediates
and node counts directly in Rust. The [Mesa workload](src/nir/bc_workload.rs) in `:bc_nir_test` compares
serialized shaders for all 112 format, sign and texel combinations. It calls both decoders directly.
Both implementations share the Mesa inline builder adapter.

Run `bazel test --config=ci //crates/graphics-air:tests` for Clippy, formatting, block compression,
reflection and stitching. The [graphics suite](../../tests/graphics.sh) also compiles shader fixtures,
compares NIR and exercises the V3D optimizer. The `//crates/graphics-air:comparison` archive supplies the
reflection executable's entry point. The production renderer exposes stitching reflection and constant resolution.
The compiler's texture workloads and production lowering call the Rust block decoder directly.
The hosted `:renderer_comparison` library also exposes single-module translation and argument buffer checks.

The [native audit](../../docs/rust-native-audit.md#shader-translation-and-compilation) records which
operations still depend on native code. The [migration record](../../docs/rust-migration.md#integration-and-test-record)
separates build and shader comparisons from final verification on the Pi.
