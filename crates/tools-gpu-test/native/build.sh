#!/bin/bash
# Assemble the standalone arm64 diagnostic and the shared CLIF decoder.
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
out="$root/build/graphics/out"
work="$root/build/tests/graphics"
mkdir -p "$work" "$out/bin"
cd "$root"
bazelisk --ignore_all_rc_files build --lockfile_mode=error -c opt \
    --repo_env=ASPECT_TOOLS_TELEMETRY=-all --action_env=MACOSX_DEPLOYMENT_TARGET=15.0 \
    --@rules_rust//rust/settings:extra_rustc_flag=-Ctarget-cpu=cortex-a76 \
    --symlink_prefix=build/graphics/gpu-test/bazel- //crates/tools-gpu-test
tool="$root/build/graphics/gpu-test/bazel-bin/crates/tools-gpu-test/libpectin_tools_gpu_test.a"
cd "$work"
ROOT="$root/graphics"
OUT="$out"
SDK="$(xcrun --sdk macosx --show-sdk-path)"
source "$ROOT/flags.sh"
read -ra libs < "$out/mesa.libs"
# Mesa’s decoder references both packet revisions even on a V3D 7.1 device.
mesa="$out/../mesa/src/broadcom"
decoder=(-include "$root/tests/graphics/clif_output.h" -DWITH_LIBEXPAT)
xcrun clang $CFLAGS "${decoder[@]}" -c "$mesa/cle/v3d_decoder.c" -o decoder.o
xcrun clang $CFLAGS "${decoder[@]}" -c "$mesa/clif/clif_dump.c" -o clif.o
for version in 42 71; do
    xcrun clang $CFLAGS -UV3D_VERSION -DV3D_VERSION="$version" "${decoder[@]}" \
        -c "$mesa/clif/v3dx_dump.c" -o "dump$version.o"
done
xcrun clang $CFLAGS -I"$root/tests/graphics" -c "$root/tests/graphics/command_decoder.c" -o validation.o
xcrun ar rcs libdiagnostics.a validation.o decoder.o clif.o dump42.o dump71.o

source_dir="$root/crates/tools-gpu-test/native"
# The tool archive already contains the Rust V3D backend. Only its four
# native adapters are needed from the renderer build.
xcrun clang $CFLAGS -Wl,-dead_strip "$source_dir/gpu_test_abi.c" "$source_dir/gpu_nir_abi.c" "$tool" \
    "$out"/obj/mfv3d_{device,job,shader,iokit}_abi.o libdiagnostics.a "$out/lib/libpectin_mesa.a" "${libs[@]}" \
    -framework IOKit -o "$out/bin/pectin-gpu-test"
