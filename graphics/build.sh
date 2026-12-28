#!/bin/bash
# Build the user-space VideoCore VII renderer and AIR compiler, for arm64 or x86_64.
set -euo pipefail
ARCH="${1:-arm64}"
PROJECT="$(cd "$(dirname "$0")/.." && pwd)"
ROOT="$PROJECT/graphics"
OUT="$PROJECT/build/graphics/out"
[[ "$ARCH" == arm64 ]] || OUT="$PROJECT/build/graphics/$ARCH"
SDK="$(xcrun --sdk macosx --show-sdk-path)"
CC="$(xcrun -f clang)"
CXX="$(xcrun -f clang++)"
source "$ROOT/flags.sh"

mkdir -p "$OUT/obj" "$OUT/lib" "$OUT/bin" "$OUT/generated"

# Build the Rust components for this slice, including Intel app support.
rust_flags=(--platforms=@rules_rs//rs/platforms:x86_64-apple-darwin)
rust_targets=(//crates/graphics-v3d //crates/graphics-air //crates/graphics-compiler //crates/graphics-compositor)
rust_targets+=(//crates/graphics-metal:device)
if [[ "$ARCH" == arm64 ]]; then
  rust_flags=(--@rules_rust//rust/settings:extra_rustc_flag=-Ctarget-cpu=cortex-a76)
  rust_targets+=(//crates/graphics-metal)
fi
(
  cd "$PROJECT"
  bazelisk --ignore_all_rc_files build --lockfile_mode=error -c opt \
    --repo_env=ASPECT_TOOLS_TELEMETRY=-all --action_env=MACOSX_DEPLOYMENT_TARGET=15.0 \
    --symlink_prefix="build/graphics/$ARCH/bazel-" "${rust_flags[@]}" \
    "${rust_targets[@]}"
)
RUST_LIBS="$PROJECT/build/graphics/$ARCH/bazel-bin/crates"
if [[ "$ARCH" == arm64 ]]; then
  # The fixed compiler is a host tool. Both slices include its verified output.
  read -ra libs < "$OUT/mesa.libs"
  METAL_NATIVE="$PROJECT/crates/graphics-metal/native"
  "$CC" $CFLAGS -I"$ROOT/metal/shaders" "$METAL_NATIVE/fixed.c" "$METAL_NATIVE/nir.c" \
    -o "$OUT/bin/compile-fixed" "$RUST_LIBS/graphics-metal/libpectin_graphics_metal.a" \
    "$OUT/lib/libpectin_mesa.a" "${libs[@]}"
  python3 -B "$ROOT/metal/shaders/link.py" "$OUT/bin/compile-fixed" "$OUT/generated/pectin_programs.h"
fi

V3D="$RUST_LIBS/graphics-v3d/libpectin_graphics_v3d.a"
COMPOSITOR="$RUST_LIBS/graphics-compositor/libpectin_graphics_compositor.a"
V3D_NATIVE="$PROJECT/crates/graphics-v3d/native"
AIR_NATIVE="$PROJECT/crates/graphics-air/native"
SOURCES=(
  "$V3D_NATIVE/mfv3d_device_abi.c"
  "$V3D_NATIVE/mfv3d_shader_abi.c"
  "$V3D_NATIVE/mfv3d_job_abi.c"
  "$V3D_NATIVE/mfv3d_iokit_abi.c"
  "$ROOT/compositor/mfws.c"
  "$PROJECT/crates/graphics-compositor/native/stream_abi.c"
)
OBJS=()
for src in "${SOURCES[@]}"; do
  name="${src##*/}"
  obj="$OUT/obj/${name%.c}.o"
  "$CC" $CFLAGS -c "$src" -o "$obj"
  OBJS+=("$obj")
done
rm -f "$OUT/lib/libmfv3d.a"
xcrun libtool -static -o "$OUT/lib/libmfv3d.a" "${OBJS[@]}" "$V3D"
install -m 644 "$COMPOSITOR" "$OUT/lib/libpectin_graphics_compositor.a"
install -m 644 "$RUST_LIBS/graphics-metal/libpectin_graphics_metal_device.a" "$OUT/lib/libpectin_graphics_metal_device.a"

LLVM_CONFIG="${LLVM_CONFIG:-/opt/homebrew/opt/llvm/bin/llvm-config}"
  LLVM_INC="$("$LLVM_CONFIG" --includedir)"
  [[ "$ARCH" == arm64 ]] || LLVM_INC="$PROJECT/build/llvm/x86_64/include -I$PROJECT/build/llvm/source/llvm/include"
  "$CC" $CFLAGS -I$LLVM_INC -c "$ROOT/compiler/air2nir.c" -o "$OUT/obj/air2nir.o"
  "$CC" $CFLAGS -c "$AIR_NATIVE/air_math_abi.c" -o "$OUT/obj/air_math_abi.o"
  "$CC" $CFLAGS -c "$AIR_NATIVE/air_nir_abi.c" -o "$OUT/obj/air_nir_abi.o"
  # The clean-up pass pipeline, linked pass by pass (no PassBuilder). Same
  # flags LLVM itself was built with: C++17, no RTTI, no exceptions.
  "$CXX" $MACHINE -mmacosx-version-min=15.0 -isysroot "$SDK" -O2 -g -std=c++17 -fno-rtti -fno-exceptions \
    -DNDEBUG -I$LLVM_INC -c "$ROOT/compiler/air2nir_passes.cpp" -o "$OUT/obj/air2nir_passes.o"
  # Metal compute pipelines from AIR (the Metal plug-in links libair2nir.a)
  "$CC" $CFLAGS -c "$ROOT/compiler/mfcs.c" -o "$OUT/obj/mfcs.o"
  rm -f "$OUT/lib/libair2nir.a"
  xcrun libtool -static -o "$OUT/lib/libair2nir.a" "$OUT/obj/air2nir.o" "$OUT/obj/air_math_abi.o" "$OUT/obj/air_nir_abi.o" "$OUT/obj/air2nir_passes.o" "$OUT/obj/mfcs.o" \
    "$RUST_LIBS/graphics-air/libpectin_graphics_air.a"
  install -m 644 "$RUST_LIBS/graphics-compiler/libpectin_graphics_compiler.a" "$OUT/lib/libpectin_graphics_compiler.a"
  if [[ "$ARCH" != arm64 ]]; then echo "$PROJECT/build/llvm/lib/libllvm.a" > "$OUT/llvm-static.libs"; exit; fi
  LLVM_STATIC="$("$LLVM_CONFIG" --link-static --libs core bitreader ipo instcombine scalaropts transformutils analysis target)"
  echo "$LLVM_STATIC" > "$OUT/llvm-static.libs"
