#!/bin/bash
# Build the standalone diagnostic and the shared decoder on the build Mac.
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
bazelisk --ignore_all_rc_files build --lockfile_mode=error -c opt \
    --repo_env=ASPECT_TOOLS_TELEMETRY=-all --action_env=MACOSX_DEPLOYMENT_TARGET=15.0 \
    --@rules_rust//rust/settings:extra_rustc_flag=-Ctarget-cpu=cortex-a76 \
    --symlink_prefix=build/graphics/gpu-test/bazel- \
    //crates/tools-gpu-test //crates/tools-gpu-test:assemble-gpu-test
ROOT="$root/graphics"
OUT="$root/build/graphics/out"
SDK="$(xcrun --sdk macosx --show-sdk-path)"
source "$ROOT/flags.sh"
exec "$root/build/graphics/gpu-test/bazel-bin/crates/tools-gpu-test/assemble-gpu-test" "$root" $CFLAGS
