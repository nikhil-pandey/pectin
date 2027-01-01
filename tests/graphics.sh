#!/bin/bash
# Exercise the V3D command encoder and compositor without a Pi.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/build/graphics/out"
tests="$root/build/tests/graphics"
mkdir -p "$tests/out/test"
cd "$tests"
python3 -B "$root/tests/graphics/test_shaders.py"
metal_headers=(
    -I"$out/generated" -I"$root/graphics/metal" -I"$root/graphics/metal/freestanding"
    -I"$out/../mesa/src" -I"$out/mesa-build/src/broadcom/cle"
)
for name in packets damage blend fragment_inputs image_inputs heap_cache diagnostics bc67 pvrtc; do
    xcrun clang -std=c11 -O2 -Wall -Werror -fsanitize=undefined,address \
        "${metal_headers[@]}" "$root/tests/graphics/test_$name.c" -o "$name"
    "./$name"
done
# The standalone compositor workloads keep their no_std archive. Compiler
# workloads use the complete renderer and its single shared V3D backend.
(
    cd "$root"
    bazelisk --ignore_all_rc_files build --lockfile_mode=error -c opt \
        --repo_env=ASPECT_TOOLS_TELEMETRY=-all --action_env=MACOSX_DEPLOYMENT_TARGET=15.0 \
        --symlink_prefix=build/tests/graphics/bazel- --@rules_rust//rust/settings:extra_rustc_flag=-Ctarget-cpu=cortex-a76 \
        //crates/graphics-air:comparison //crates/graphics-compiler:comparison \
        //crates/graphics-compositor //crates/graphics-compositor:comparison \
        //crates/graphics-metal:comparison //crates/graphics-metal:device_unit \
        //crates/graphics-v3d:prepared_test
)
air_comparison=(bazel-bin/crates/graphics-air/libpectin_graphics_air_comparison.a "$out"/obj/air_{math,nir}_abi.o)

v3d_native=("$out"/obj/mfv3d_{device,job,shader,iokit}_abi.o)
renderer_native=("${v3d_native[@]}" "$out"/obj/{compositor,stream}_abi.o)
xcrun libtool -static -o libmfv3d_standalone.a "${renderer_native[@]}" \
    bazel-bin/crates/graphics-compositor/libpectin_graphics_compositor.a
compiler_comparison=bazel-bin/crates/graphics-compiler/libpectin_graphics_comparison.a
v3d_comparison=(bazel-bin/crates/graphics-v3d/libpectin_graphics_prepared_test.a "${v3d_native[@]}")

# Repeat the same scanout damage sequence through the plug-in's locked Rust adapter.
xcrun clang -std=c11 -O2 -Wall -Werror -fsanitize=undefined,address -Wl,-dead_strip \
    -DPECTIN_RUST_COMPOSITOR_DAMAGE "$root/tests/graphics/test_damage.c" \
    bazel-bin/crates/graphics-compositor/libpectin_graphics_compositor_comparison.a -o damage_rust
./damage_rust
# Exercise the shared grid with the original pass and desktop input planner.
# Its standalone C entry is confined to the V3D comparison backend.
xcrun clang -std=c11 -O2 -Wall -Werror -fsanitize=undefined,address -Wl,-dead_strip \
    -DPECTIN_RUST_V3D_GRID -DPECTIN_METAL_RENDER_REFERENCE "${metal_headers[@]}" \
    "$root/tests/graphics/test_draw.c" bazel-bin/crates/graphics-compositor/libpectin_graphics_compositor_comparison.a \
    -o draw_grid_rust
./draw_grid_rust
xcrun clang -std=c11 -O2 -Wall -Werror -fsanitize=undefined,address "$root/tests/graphics/test_texture_access.c" \
    -Wl,-dead_strip "$compiler_comparison" -o texture_access
./texture_access
./diagnostics disabled
ROOT="$root/graphics"
OUT="$out"
SDK="$(xcrun --sdk macosx --show-sdk-path)"
source "$ROOT/flags.sh"
read -ra libs < "$out/mesa.libs"
# Build the same command decoder used by the standalone GPU diagnostic.
bash "$root/crates/tools-gpu-test/native/build.sh"
# Exercise the same offline workload through both launchers, including the
# optional AIR pipeline when present. Compare fresh dumps so a stale file
# cannot hide a missing pass.
(
    capture="$(mktemp -d "$tests/gpu-parity.XXXXXX")"
    trap 'rm -rf "$capture"' EXIT
    xcrun clang $CFLAGS -Wl,-dead_strip "$root/tools/graphics/gpu_test/gpu_test.c" \
        "${v3d_comparison[@]}" libdiagnostics.a "$out/lib/libpectin_mesa.a" "${libs[@]}" \
        -framework IOKit -o "$capture/reference"
    "$capture/reference" --offline --dump "$capture/native" > "$capture/native.log"
    "$out/bin/pectin-gpu-test" --offline --dump "$capture/rust" | tee "$capture/rust.log"
    diff -u "$capture/native.log" "$capture/rust.log"
    diff -rq "$capture/native" "$capture/rust"
)

# The Metal unit binary checks the argument sampler cases and each half.
# Geometry reads a single record and its point diameter. The integral
# fixture uses the device table builder. The display fixture replaces IOKit
# with the same changing framebuffer snapshots in both implementations.
# The existing C workloads also cover desktop layers, pixel conversions,
# clipped blits, rasterization, fixed draws and pass resources in both modes.
bazel-bin/crates/graphics-metal/device_unit
for name in arguments geometry integral display layers desktop draw resources pixels blit raster; do
    xcrun clang -std=c11 -O2 -Wall -Werror -fsanitize=undefined,address \
        -DPECTIN_METAL_RENDER_REFERENCE "${metal_headers[@]}" "$root/tests/graphics/test_$name.c" -o "$name"
    "./$name"
    encoder=("$out/lib/libpectin_graphics_metal_device.a")
    if [[ $name == arguments ]]; then
        encoder=(-DPECTIN_METAL_ARGUMENT_COMPARISON bazel-bin/crates/graphics-metal/libpectin_graphics_metal_comparison.a)
    elif [[ $name == pixels || $name == blit || $name == raster ]]; then
        encoder=(-DPECTIN_METAL_PIXEL_COMPARISON bazel-bin/crates/graphics-metal/libpectin_graphics_metal_comparison.a)
    elif [[ $name == draw || $name == resources ]]; then
        encoder=(-DPECTIN_METAL_PASS_COMPARISON bazel-bin/crates/graphics-metal/libpectin_graphics_metal_comparison.a)
    elif [[ $name == geometry ]]; then
        encoder=(-DPECTIN_METAL_VERTEX_COMPARISON bazel-bin/crates/graphics-metal/libpectin_graphics_metal_comparison.a)
    fi
    xcrun clang -std=c11 -O2 -Wall -Werror -fsanitize=undefined,address -Wl,-dead_strip \
        "${metal_headers[@]}" "$root/tests/graphics/test_$name.c" "${encoder[@]}" -o "${name}_rust"
    "./${name}_rust"
done

# Exercise internal pass and cache operations with an offline GPU.
# The comparison compiler enables the mip layout entry used by mip_cache.
for name in mip_cache depth_stencil open_passes sampling_nir texel_nir tmu_nir \
    attributes_nir variant_nir coarsen_nir imageblock_hoist_nir imageblock_flush_nir; do
    xcrun clang $CFLAGS -Wl,-dead_strip -fsanitize=address,undefined -fno-sanitize-recover=all \
        "$root/tests/graphics/test_$name.c" -o "$name" "$out/lib/libair2nir.a" \
        "$compiler_comparison" "${renderer_native[@]}" libdiagnostics.a \
        "$out/lib/libpectin_mesa.a" "${libs[@]}" -framework IOKit
    "./$name"
done

# The queue test reads the backend's private writer count. Only the test
# archive exposes it. Run the same simulated kernel against C and Rust.
(
    cd "$root"
    bazelisk test --lockfile_mode=error --config=release --config=sanitize \
        //tests/graphics:queue_c //tests/graphics:queue_rust
)

# Check compressed blocks and strided boxes with both planners, including direct block bounds checks.
xcrun clang -std=c11 -O2 -Wall -Werror -fsanitize=undefined,address \
    -DPECTIN_METAL_TEXTURE_REFERENCE "${metal_headers[@]}" "$root/tests/graphics/test_transfer.c" -o transfer
./transfer
xcrun clang -std=c11 -O2 -Wall -Werror -fsanitize=undefined,address -Wl,-dead_strip \
    -DPECTIN_METAL_TRANSFER_COMPARISON "${metal_headers[@]}" "$root/tests/graphics/test_transfer.c" \
    bazel-bin/crates/graphics-metal/libpectin_graphics_metal_comparison.a -o transfer_rust
./transfer_rust

# Run the same fragment assertions against the individual Rust decisions.
for name in blend image_inputs fragment_inputs; do
    xcrun clang -std=c11 -O2 -Wall -Werror -fsanitize=undefined,address -Wl,-dead_strip \
        -DPECTIN_METAL_FRAGMENT_COMPARISON "${metal_headers[@]}" "$root/tests/graphics/test_$name.c" \
        bazel-bin/crates/graphics-metal/libpectin_graphics_metal_comparison.a -o "${name}_rust"
    "./${name}_rust"
done

# Both fixtures include mfws.c. Keep the recovery clock and shader expression
# checks private, with one V3D backend and the same native adapters.
for name in compositor_failures color_nir; do
    xcrun clang $CFLAGS -DPECTIN_COMPOSITOR_COMPARISON -Wl,-dead_strip \
        -fsanitize=address,undefined -fno-sanitize-recover=all \
        "$root/tests/graphics/test_$name.c" -o "$name" \
        bazel-bin/crates/graphics-compositor/libpectin_graphics_compositor_comparison.a \
        "${v3d_native[@]}" "$out/obj/stream_abi.o" \
        libdiagnostics.a "$out/lib/libpectin_mesa.a" "${libs[@]}" -framework IOKit
    "./$name"
done

# Compare serialized NIR before optimization can erase differences.
llvm_config="${LLVM_CONFIG:-/opt/homebrew/opt/llvm/bin/llvm-config}"
llvm_inc="$("$llvm_config" --includedir)"
for name in bc_nir math_nir air_lower unroll_nir; do
    xcrun clang $CFLAGS -I"$llvm_inc" -Wl,-dead_strip -fsanitize=address,undefined -fno-sanitize-recover=all \
        "$root/tests/graphics/test_$name.c" -o "$name" "${air_comparison[@]}" "$out/lib/libpectin_mesa.a" "${libs[@]}"
    "./$name"
done

# Test the translator's private comparison builder against the V3D optimizer.
xcrun clang $CFLAGS -I"$llvm_inc" -Wl,-dead_strip "$root/tests/graphics/test_unordered.c" \
    -o unordered "${air_comparison[@]}" "$out/lib/libpectin_mesa.a" "${libs[@]}" -framework IOKit
./unordered

# Assemble synthetic AIR modules with the same LLVM used by the driver.
read -ra llvm_libs < "$out/llvm-static.libs"
rm -rf config-cache prepared-cache
reflection_modules=()
for name in clip config bits grid partial_groups argument_buffer targets address_space read opencl; do
    "$("$llvm_config" --bindir)/llvm-as" "$root/tests/graphics/air-unit/$name.ll" -o "$name.bc"
    reflection_modules+=("$name.bc")
    compiler=("$out/lib/libmfv3d.a")
    if [[ $name == clip || $name == config || $name == argument_buffer || $name == partial_groups ]]; then
        compiler=("$compiler_comparison" "${renderer_native[@]}")
    fi
    # This host-only executable links the local LLVM archives.
    xcrun clang $CFLAGS -mmacosx-version-min="$(sw_vers -productVersion)" -Wl,-dead_strip "$root/tests/graphics/test_$name.c" -o "$name" \
        "$out/lib/libair2nir.a" "${compiler[@]}" libdiagnostics.a "$out/lib/libpectin_mesa.a" \
        -L"$("$llvm_config" --libdir)" "${llvm_libs[@]}" "${libs[@]}" -framework IOKit
    "./$name"
done

# Compare C and Rust trees with the driver's LLVM and the same bitcode.
"$("$llvm_config" --bindir)/llvm-as" "$root/tests/graphics/air-unit/specialization.ll" -o specialization.bc
"$("$llvm_config" --bindir)/llvm-as" "$root/tests/graphics/air-unit/pointer_walks.ll" -o pointer_walks.bc
"$("$llvm_config" --bindir)/llvm-as" "$root/tests/graphics/air-unit/simd.ll" -o simd.bc
"$("$llvm_config" --bindir)/llvm-as" "$root/tests/graphics/air-unit/imageblock.ll" -o imageblock.bc
"$("$llvm_config" --bindir)/llvm-as" "$root/tests/graphics/air-unit/arithmetic.ll" -o arithmetic.bc
"$("$llvm_config" --bindir)/llvm-as" "$root/tests/graphics/air-unit/fc_null_fragment.ll" -o fc_null_fragment.bc
# Compile the specialized fragment through the V3D backend with the table absent and present.
xcrun clang $CFLAGS -mmacosx-version-min="$(sw_vers -productVersion)" -Wl,-dead_strip \
    "$root/tests/graphics/test_air2nir_fc.c" -o air2nir_fc \
    "$out/lib/libair2nir.a" "$out/lib/libmfv3d.a" libdiagnostics.a "$out/lib/libpectin_mesa.a" \
    -L"$("$llvm_config" --libdir)" "${llvm_libs[@]}" "${libs[@]}" -framework IOKit
./air2nir_fc .

xcrun clang $CFLAGS -UNDEBUG -I"$root" -I"$llvm_inc" -mmacosx-version-min="$(sw_vers -productVersion)" -Wl,-dead_strip \
    "$root/tests/graphics/reflect/reflect_parity.c" "$root/tests/graphics/reflect/fixtures.c" -o reflect_parity \
    "${air_comparison[@]}" "$out/lib/libpectin_mesa.a" \
    -L"$("$llvm_config" --libdir)" "${llvm_libs[@]}" "${libs[@]}"
./reflect_parity "${reflection_modules[@]}" fc_null_fragment.bc pointer_walks.bc \
    simd.bc imageblock.bc arithmetic.bc specialization.bc

# Retain the instrumented C reference. Stable Rust does not instrument
# its atomic operations for ThreadSanitizer, so run that check on C only.
for check in thread address,undefined; do
    xcrun clang -std=gnu11 -O1 -g -Wall -Wextra -Wno-unused-parameter -fsanitize="$check" -fno-sanitize-recover=all \
        -I"$ROOT/compositor" "$root/tests/graphics/test_stream.c" "$ROOT/compositor/stream.c" -o stream_c
    TSAN_OPTIONS=halt_on_error=1 ./stream_c
done
xcrun clang -std=gnu11 -O1 -g -Wall -Wextra -Wno-unused-parameter -Wl,-dead_strip \
    -fsanitize=address,undefined -fno-sanitize-recover=all \
    -I"$ROOT/compositor" "$root/tests/graphics/test_stream.c" "$out/obj/stream_abi.o" \
    bazel-bin/crates/graphics-compositor/libpectin_graphics_compositor_comparison.a -o stream
./stream
for check in thread address,undefined; do
    xcrun clang -std=gnu11 -O1 -g -Wall -Wextra -fsanitize="$check" -fno-sanitize-recover=all \
        -I"$ROOT/metal" "$root/tests/graphics/test_tint_wait.c" -o tint_wait
    TSAN_OPTIONS=halt_on_error=1 ./tint_wait
done
xcrun clang -std=gnu11 -O1 -g -Wall -Wextra -Wl,-dead_strip -DPECTIN_TINT_COMPARISON \
    -fsanitize=address,undefined -fno-sanitize-recover=all \
    -I"$ROOT/metal" "$root/tests/graphics/test_tint_wait.c" \
    bazel-bin/crates/graphics-compositor/libpectin_graphics_compositor_comparison.a -o tint_wait_rust
./tint_wait_rust
# Both renderers against a simulated kernel.
xcrun clang $CFLAGS -mmacosx-version-min="$(sw_vers -productVersion)" -Wl,-dead_strip -fsanitize=address,undefined \
    -fno-sanitize-recover=all "$root/tests/graphics/test_shared_jobs.c" \
    "$root/crates/graphics-compositor/native/compositor_abi.c" -o shared_jobs \
    "$out/lib/libair2nir.a" "$compiler_comparison" "${v3d_native[@]}" "$out/obj/stream_abi.o" \
    libdiagnostics.a "$out/lib/libpectin_mesa.a" -L"$("$llvm_config" --libdir)" "${llvm_libs[@]}" "${libs[@]}" -framework IOKit
ASAN_OPTIONS=detect_container_overflow=0 ./shared_jobs

# The Mesa cache workload counts calls to private preparation passes. Link
# the same native adapters with the preparation and command-list archive.
xcrun clang $CFLAGS -fsanitize=address,undefined -fno-sanitize-recover=all "$root/tests/graphics/test_prepared.c" -o prepared \
    "${v3d_comparison[@]}" \
    libdiagnostics.a "$out/lib/libpectin_mesa.a" "${libs[@]}" -framework IOKit
./prepared

for name in register_intervals byte_dot v3d71_cl mfws; do
    v3d=(libmfv3d_standalone.a)
    if [[ $name == v3d71_cl ]]; then v3d=("${v3d_comparison[@]}"); fi
    xcrun clang $CFLAGS -fsanitize=address,undefined -fno-sanitize-recover=all "$root/tests/graphics/test_$name.c" -o "$name" \
        "${v3d[@]}" libdiagnostics.a "$out/lib/libpectin_mesa.a" "${libs[@]}" -framework IOKit
    if [[ "$name" == mfws ]]; then
        python3 -B - <<'REPLAY'
import subprocess
import tempfile
with tempfile.TemporaryDirectory(dir=".") as cache:
    for mode in ("--cold", "--warm"):
        subprocess.run(["./mfws", mode, cache], check=True)
REPLAY
    else
        "./$name"
    fi
done
