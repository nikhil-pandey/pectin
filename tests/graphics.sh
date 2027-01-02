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
# The standalone compositor workloads keep their no_std archive. Compiler
# workloads use the complete renderer and its single shared V3D backend.
(
    cd "$root"
    bazelisk --ignore_all_rc_files build --lockfile_mode=error -c opt \
        --repo_env=ASPECT_TOOLS_TELEMETRY=-all --action_env=MACOSX_DEPLOYMENT_TARGET=15.0 \
        --symlink_prefix=build/tests/graphics/bazel- --@rules_rust//rust/settings:extra_rustc_flag=-Ctarget-cpu=cortex-a76 \
        //crates/graphics-air:bc_nir_test //crates/graphics-air:comparison //crates/graphics-air:lower_test \
        //crates/graphics-air:math_test //crates/graphics-air:module_test //crates/graphics-air:stitch_checker \
        //crates/graphics-air:survey_test //crates/graphics-air:unordered_test //crates/graphics-air:unroll_nir_test \
        //crates/graphics-compiler:attributes_nir //crates/graphics-compiler:comparison //crates/graphics-compiler:config_test \
        //crates/graphics-compiler:depth_stencil //crates/graphics-compiler:mip_cache //crates/graphics-compiler:open_passes \
        //crates/graphics-compiler:pipeline_comparison //crates/graphics-compiler:pipeline_test \
        //crates/graphics-compiler:shared_jobs //crates/graphics-compiler:split_pass \
        //crates/graphics-compiler:texture_access //crates/graphics-compiler:texture_nir \
        //crates/graphics-compiler:variant_nir \
        //crates/graphics-compositor //crates/graphics-compositor:color_test \
        //crates/graphics-compositor:failure_test //crates/graphics-compositor:unit \
        //crates/graphics-metal:device_unit //crates/graphics-metal:fixed_test \
        //crates/graphics-v3d:byte_dot //crates/graphics-v3d:command_list \
        //crates/graphics-v3d:prepared_test //crates/graphics-v3d:register_intervals \
        //crates/tools-gpu-test:reference
)

v3d_native=("$out"/obj/mfv3d_{device,job,shader,iokit}_abi.o)
renderer_native=("${v3d_native[@]}" "$out"/obj/{compositor,stream}_abi.o)
xcrun libtool -static -o libmfv3d_standalone.a "${renderer_native[@]}" \
    bazel-bin/crates/graphics-compositor/libpectin_graphics_compositor.a
compiler_comparison=bazel-bin/crates/graphics-compiler/libpectin_graphics_comparison.a

# Exercise damage, history, uploads, scheduling, stages, validation, pipeline caching,
# parameter writes, geometry, display pairing, draw plans, submission order, pooled jobs,
# recording ownership, queue completion, scanout and recovery.
bazel-bin/crates/graphics-compositor/unit
# Check fixed rendering and display mappings with the native packet writers and simulated IOKit clients.
xcrun clang -std=c11 -O2 -Wall -Werror -fsanitize=undefined,address -Wl,-dead_strip \
    -DPECTIN_FIXED_TEST "${metal_headers[@]}" "$root/crates/graphics-metal/native/fixed.c" \
    bazel-bin/crates/graphics-metal/libpectin_graphics_metal_fixed_test.a -o fixed_renderer
./fixed_renderer
bazel-bin/crates/graphics-compiler/texture_access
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
    xcrun clang $CFLAGS -Wl,-dead_strip "$root"/crates/tools-gpu-test/native/gpu_{test,nir}_abi.c \
        bazel-bin/crates/tools-gpu-test/libpectin_gpu_reference.a "${v3d_native[@]}" \
        libdiagnostics.a "$out/lib/libpectin_mesa.a" "${libs[@]}" \
        -framework IOKit -o "$capture/reference"
    "$capture/reference" --offline --dump "$capture/expected" > "$capture/expected.log"
    "$out/bin/pectin-gpu-test" --offline --dump "$capture/rust" | tee "$capture/rust.log"
    diff -u "$capture/expected.log" "$capture/rust.log"
    diff -rq "$capture/expected" "$capture/rust"
)

# Exercise the portable heap, layer, fragment, pixel, raster and transfer workloads.
bazel-bin/crates/graphics-metal/device_unit

# Exercise internal pass and cache operations with an offline GPU.
for name in mip_cache depth_stencil open_passes sampling_nir \
    attributes_nir variant_nir coarsen_nir; do
    case "$name" in
        mip_cache) fixture=PECTIN_MIP_CACHE_TEST ;;
        depth_stencil) fixture=PECTIN_DEPTH_STENCIL_TEST ;;
        attributes_nir) fixture=PECTIN_ATTRIBUTE_TEST ;;
        variant_nir) fixture=PECTIN_VARIANT_TEST ;;
        open_passes) fixture=PECTIN_OPEN_PASSES_TEST ;;
        sampling_nir) fixture=PECTIN_TEXTURE_TEST ;;
        *) fixture= ;;
    esac
    if [[ -n $fixture ]]; then
        input=("-D$fixture" -DPECTIN_COMPILER_COMPARISON
            "$root/crates/graphics-compiler/native/compiler_abi.c")
        target="$name"
        if [[ $name == sampling_nir ]]; then
            target=texture_nir
        elif [[ $name == variant_nir ]]; then
            input=("-D$fixture" "$root/tests/graphics/test_coarsen_nir.c")
        fi
        archive="bazel-bin/crates/graphics-compiler/libpectin_graphics_$target.a"
    else
        input=("$root/tests/graphics/test_$name.c")
        archive="$compiler_comparison"
    fi
    xcrun clang $CFLAGS -Wl,-dead_strip -fsanitize=address,undefined -fno-sanitize-recover=all \
        "${input[@]}" -o "$name" "$out/lib/libair2nir.a" \
        "$archive" "${renderer_native[@]}" libdiagnostics.a \
        "$out/lib/libpectin_mesa.a" "${libs[@]}" -framework IOKit
    "./$name"
    if [[ $name == sampling_nir ]]; then
        for workload in texel_nir tmu_nir; do
            ln -sf sampling_nir "$workload"
            "./$workload"
        done
    fi
done
for workload in imageblock_hoist_nir imageblock_flush_nir; do
    ln -sf sampling_nir "$workload"
    "./$workload"
done

# Exercise the stream with platform locks and the queue with scripted IOKit replies.
(
    cd "$root"
    bazelisk test --lockfile_mode=error --config=release --config=sanitize \
        //crates/graphics-compositor:stream_test //crates/graphics-compositor:tint_test \
        //crates/graphics-v3d:iokit_test
)

# The failure workload uses the production compositor storage and one offline
# V3D backend. Its clock and failed command submissions are private to this link.
xcrun clang $CFLAGS -Wl,-dead_strip -fsanitize=address,undefined -fno-sanitize-recover=all \
    "$root/crates/graphics-compositor/native/compositor_abi.c" -o compositor_failures \
    bazel-bin/crates/graphics-compositor/libpectin_graphics_compositor_failures.a \
    "${v3d_native[@]}" "$out/obj/stream_abi.o" \
    libdiagnostics.a "$out/lib/libpectin_mesa.a" "${libs[@]}" -framework IOKit
./compositor_failures

xcrun clang $CFLAGS -Wl,-dead_strip \
    -fsanitize=address,undefined -fno-sanitize-recover=all \
    -DPECTIN_COLOR_NIR_TEST "$root/crates/graphics-compositor/native/compositor_abi.c" -o color_nir \
    bazel-bin/crates/graphics-compositor/libpectin_graphics_compositor_color_test.a \
    "$out/obj/mfv3d_shader_abi.o" "$out/lib/libpectin_mesa.a" "${libs[@]}"
./color_nir

# Compare serialized NIR before optimization can erase differences.
llvm_config="${LLVM_CONFIG:-/opt/homebrew/opt/llvm/bin/llvm-config}"
llvm_inc="$("$llvm_config" --includedir)"
for name in bc_nir math_nir air_lower unroll_nir; do
    archive="${name#air_}_test"
    if [[ $name == math_nir ]]; then archive=math_test; fi
    xcrun clang $CFLAGS -I"$llvm_inc" -Wl,-dead_strip -fsanitize=address,undefined -fno-sanitize-recover=all \
        -DPECTIN_AIR_NIR_TEST "$root/crates/graphics-air/native/air_math_abi.c" \
        "bazel-bin/crates/graphics-air/libpectin_graphics_air_$archive.a" "$out/obj/air_nir_abi.o" \
        -o "$name" "$out/lib/libpectin_mesa.a" "${libs[@]}"
    "./$name"
done

# Optimize the unknown SSBO load before substituting each floating-point value.
xcrun clang $CFLAGS -I"$llvm_inc" -Wl,-dead_strip -DPECTIN_AIR_NIR_TEST \
    "$root/crates/graphics-air/native/air_math_abi.c" -o unordered \
    bazel-bin/crates/graphics-air/libpectin_graphics_air_unordered_test.a "$out/obj/air_nir_abi.o" \
    "$out/lib/libpectin_mesa.a" "${libs[@]}" -framework IOKit
./unordered

# Assemble synthetic AIR modules with the same LLVM used by the driver.
read -ra llvm_libs < "$out/llvm-static.libs"
xcrun clang $CFLAGS -mmacosx-version-min="$(sw_vers -productVersion)" -Wl,-dead_strip \
    -DPECTIN_AIR_MODULE_TEST "$root/crates/graphics-air/native/air_math_abi.c" -o module_test \
    bazel-bin/crates/graphics-air/libpectin_graphics_air_module_test.a \
    "$out"/obj/{air_entry_abi,air_nir_abi,air2nir_passes,mfv3d_shader_abi}.o \
    libdiagnostics.a "$out/lib/libpectin_mesa.a" -L"$("$llvm_config" --libdir)" "${llvm_libs[@]}" "${libs[@]}" -framework IOKit
# The Apple checker consumes a separately captured directory. Keep its
# local LLVM link here so building it never requests a GPU or a capture.
xcrun clang -mmacosx-version-min="$(sw_vers -productVersion)" -Wl,-dead_strip -o test_air_stitch \
    bazel-bin/crates/graphics-air/libpectin_graphics_air_stitch_checker.a \
    -L"$("$llvm_config" --libdir)" "${llvm_libs[@]}" "${libs[@]}"
# Keep the original compiler selection and give each module a fresh offline device.
link_pipeline_fixture() {
    local binary=$1
    shift
    xcrun clang $CFLAGS -mmacosx-version-min="$(sw_vers -productVersion)" -Wl,-dead_strip \
        -DPECTIN_PIPELINE_TEST "$@" "$root/crates/graphics-compiler/native/compiler_abi.c" -o "$binary" \
        "$out/lib/libair2nir.a" "bazel-bin/crates/graphics-compiler/libpectin_graphics_$binary.a" \
        "${renderer_native[@]}" libdiagnostics.a "$out/lib/libpectin_mesa.a" \
        -L"$("$llvm_config" --libdir)" "${llvm_libs[@]}" "${libs[@]}" -framework IOKit
}
link_pipeline_fixture pipeline_test
link_pipeline_fixture pipeline_comparison -DPECTIN_COMPILER_COMPARISON
# Manual split-pass captures require a directory of shader inputs.
link_pipeline_fixture split_pass -DPECTIN_COMPILER_COMPARISON -DPECTIN_SPLIT_PASS_TEST
link_pipeline_fixture config_test -DPECTIN_COMPILER_COMPARISON -DPECTIN_CONFIG_TEST -DRP_LARGE_FUNCTION=0
rm -rf config-cache prepared-cache
reflection_modules=()
for name in clip config bits grid partial_groups argument_buffer targets address_space read opencl; do
    "$("$llvm_config" --bindir)/llvm-as" "$root/tests/graphics/air-unit/$name.ll" -o "$name.bc"
    reflection_modules+=("$name.bc")
    case "$name" in
        bits|read|opencl) ./module_test "$name" ;;
        grid|address_space|targets) ./pipeline_test "$name" ;;
        argument_buffer|clip|partial_groups) ./pipeline_comparison "$name" ;;
        config) ./config_test "$name" ;;
        *) exit 1 ;;
    esac
done

# Compare the independent readers with the driver's LLVM and the same bitcode.
"$("$llvm_config" --bindir)/llvm-as" "$root/tests/graphics/air-unit/specialization.ll" -o specialization.bc
"$("$llvm_config" --bindir)/llvm-as" "$root/tests/graphics/air-unit/pointer_walks.ll" -o pointer_walks.bc
"$("$llvm_config" --bindir)/llvm-as" "$root/tests/graphics/air-unit/simd.ll" -o simd.bc
"$("$llvm_config" --bindir)/llvm-as" "$root/tests/graphics/air-unit/imageblock.ll" -o imageblock.bc
"$("$llvm_config" --bindir)/llvm-as" "$root/tests/graphics/air-unit/arithmetic.ll" -o arithmetic.bc
"$("$llvm_config" --bindir)/llvm-as" "$root/tests/graphics/air-unit/fc_null_fragment.ll" -o fc_null_fragment.bc
# The standalone survey accepts an extracted directory. Its air2nir_fc
# entry checks the assembled fragment with the table absent and present.
xcrun clang $CFLAGS -I"$llvm_inc" -mmacosx-version-min="$(sw_vers -productVersion)" -Wl,-dead_strip \
    -DPECTIN_AIR_SURVEY_TEST "$root/crates/graphics-air/native/air_entry_abi.c" -o test_air2nir \
    bazel-bin/crates/graphics-air/libpectin_graphics_air_survey_test.a \
    "$out"/obj/{air_math_abi,air_nir_abi,air2nir_passes}.o "${v3d_native[@]}" \
    libdiagnostics.a "$out/lib/libpectin_mesa.a" \
    -L"$("$llvm_config" --libdir)" "${llvm_libs[@]}" "${libs[@]}" -framework IOKit
ln -sf test_air2nir air2nir_fc
./air2nir_fc .

xcrun clang $CFLAGS -I"$llvm_inc" -DPECTIN_AIR_NIR_TEST -Wl,-dead_strip \
    -mmacosx-version-min="$(sw_vers -productVersion)" \
    "$root/crates/graphics-air/native/air_math_abi.c" -o reflect_parity \
    bazel-bin/crates/graphics-air/libpectin_graphics_air_comparison.a "$out/obj/air_nir_abi.o" \
    "$out/lib/libpectin_mesa.a" \
    -L"$("$llvm_config" --libdir)" "${llvm_libs[@]}" "${libs[@]}"
./reflect_parity "${reflection_modules[@]}" fc_null_fragment.bc pointer_walks.bc \
    simd.bc imageblock.bc arithmetic.bc specialization.bc

# ThreadSanitizer changes Rust's ABI. Rebuild the standard library with
# the workload and use one Clang runtime for Rust and the native locks.
(
    stream_build="$(mktemp -d "$tests/stream.XXXXXX")"
    trap 'rm -rf "$stream_build"' EXIT
    stream_root="$root/crates/graphics-compositor"
    nightly=nightly-2026-12-21
    host="$(rustc +"$nightly" --print host-tuple)"
    for check in thread address,undefined; do
        xcrun clang -std=gnu11 -O1 -g -Wall -Wextra -fsanitize="$check" -fno-sanitize-recover=all \
            -I"$ROOT/compositor" -c "$stream_root/native/stream_abi.c" -o "$stream_build/locks.o"
        rust_flags=(
            -Copt-level=1 -g -Zsanitizer="${check%%,*}" -Zexternal-clangrt
            -Clinker="$(xcrun --find clang)" -Cdefault-linker-libraries=yes
            -Clink-arg=-fsanitize="$check"
        )
        # Preserve spaces in the SDK and workspace paths.
        IFS=$'\x1f'
        for workload in stream tint; do
            flags=("${rust_flags[@]}")
            if [[ $workload == stream ]]; then flags+=("-Clink-arg=$stream_build/locks.o"); fi
            CARGO_ENCODED_RUSTFLAGS="${flags[*]}" TSAN_OPTIONS=halt_on_error=1 \
                cargo +"$nightly" test -Zscript -Zbuild-std --target "$host" \
                    --manifest-path "$stream_root/src/${workload}_test.rs" --target-dir "$stream_build/$check"
        done
    done
)
# Both renderers against a simulated kernel.
xcrun clang $CFLAGS -mmacosx-version-min="$(sw_vers -productVersion)" -Wl,-dead_strip -fsanitize=address,undefined \
    -fno-sanitize-recover=all -DPECTIN_SHARED_JOBS_TEST -DPECTIN_PIPELINE_TEST -DPECTIN_COMPILER_COMPARISON \
    "$root/crates/graphics-compiler/native/compiler_abi.c" \
    "$root/crates/graphics-compositor/native/compositor_abi.c" -o shared_jobs \
    "$out/lib/libair2nir.a" bazel-bin/crates/graphics-compiler/libpectin_graphics_shared_jobs.a \
    "${v3d_native[@]}" "$out/obj/stream_abi.o" \
    libdiagnostics.a "$out/lib/libpectin_mesa.a" -L"$("$llvm_config" --libdir)" "${llvm_libs[@]}" "${libs[@]}" -framework IOKit
ASAN_OPTIONS=detect_container_overflow=0 ./shared_jobs

# Count private preparation passes directly in the Rust shader cache workload.
xcrun clang $CFLAGS -fsanitize=address,undefined -fno-sanitize-recover=all -DPECTIN_PREPARED_TEST \
    "$root/tests/graphics/device_mesa.c" -o prepared \
    bazel-bin/crates/graphics-v3d/libpectin_graphics_prepared_test.a "${v3d_native[@]}" \
    libdiagnostics.a "$out/lib/libpectin_mesa.a" "${libs[@]}" -framework IOKit
./prepared

# Link Mesa's patched register allocator in this executable only.
xcrun clang $CFLAGS -fsanitize=address,undefined -fno-sanitize-recover=all -DPECTIN_INTERVAL_TEST \
    "$root/tests/graphics/device_mesa.c" -o register_intervals \
    bazel-bin/crates/graphics-v3d/libpectin_graphics_register_intervals.a \
    libmfv3d_standalone.a libdiagnostics.a "$out/lib/libpectin_mesa.a" "${libs[@]}" -framework IOKit
./register_intervals

# The selection reference and scheduler share the Rust offline device.
xcrun clang $CFLAGS -fsanitize=address,undefined -fno-sanitize-recover=all -DPECTIN_BYTE_DOT_TEST \
    "$root/tests/graphics/device_mesa.c" -o byte_dot \
    bazel-bin/crates/graphics-v3d/libpectin_graphics_byte_dot.a "${v3d_native[@]}" \
    libdiagnostics.a "$out/lib/libpectin_mesa.a" "${libs[@]}" -framework IOKit
./byte_dot

# Decode the Rust jobs using the same Mesa CLIF and packet libraries.
xcrun clang $CFLAGS -fsanitize=address,undefined -fno-sanitize-recover=all -Wl,-dead_strip \
    -DPECTIN_COMMAND_LIST_TEST "$root/tests/graphics/device_mesa.c" -o v3d71_cl \
    bazel-bin/crates/graphics-v3d/libpectin_graphics_command_list.a "${v3d_native[@]}" \
    libdiagnostics.a "$out/lib/libpectin_mesa.a" "${libs[@]}" -framework IOKit
./v3d71_cl

xcrun clang $CFLAGS -fsanitize=address,undefined -fno-sanitize-recover=all "$root/tests/graphics/test_mfws.c" -o mfws \
    libmfv3d_standalone.a libdiagnostics.a "$out/lib/libpectin_mesa.a" "${libs[@]}" -framework IOKit
python3 -B - <<'REPLAY'
import subprocess
import tempfile
with tempfile.TemporaryDirectory(dir=".") as cache:
    for mode in ("--cold", "--warm"):
        subprocess.run(["./mfws", mode, cache], check=True)
REPLAY
