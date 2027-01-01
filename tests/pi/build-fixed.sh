#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
out=build/graphics/out
mkdir -p build/tests/fixed
# The scene writes its mesh directly into a reserved vertex span. Only the
# comparison archive exposes that single operation to a native workload.
bazelisk --ignore_all_rc_files build --lockfile_mode=error -c opt \
    --repo_env=ASPECT_TOOLS_TELEMETRY=-all --action_env=MACOSX_DEPLOYMENT_TARGET=15.0 \
    --symlink_prefix=build/tests/fixed/bazel- --platforms=@rules_rs//rs/platforms:aarch64-apple-darwin \
    //crates/graphics-metal:comparison
xcrun clang -arch arm64 -std=c11 -O2 -Wall -Werror -Wl,-dead_strip -DPECTIN_METAL_PASS_COMPARISON \
    -I"$out/generated" -Igraphics/metal -Igraphics/metal/freestanding \
    -Ibuild/graphics/mesa/src -I"$out/mesa-build/src/broadcom/cle" \
    tests/pi/fixed.c build/tests/fixed/bazel-bin/crates/graphics-metal/libpectin_graphics_metal_comparison.a \
    -framework IOKit -framework CoreFoundation -o build/tests/fixed/probe
