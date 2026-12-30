#!/bin/bash
# Use the same native flags as the offline workloads. The coordinator runs on
# the build Mac even when the requested renderer slice is for Intel apps.
set -euo pipefail
ARCH="${1:-arm64}"
PROJECT="$(cd "$(dirname "$0")/.." && pwd)"
ROOT="$PROJECT/graphics"
OUT="$PROJECT/build/graphics/out"
[[ "$ARCH" == arm64 ]] || OUT="$PROJECT/build/graphics/$ARCH"
SDK="$(xcrun --sdk macosx --show-sdk-path)"
source "$ROOT/flags.sh"
(
    cd "$PROJECT"
    bazelisk --ignore_all_rc_files build --lockfile_mode=error -c opt \
        --repo_env=ASPECT_TOOLS_TELEMETRY=-all --action_env=MACOSX_DEPLOYMENT_TARGET=15.0 \
        --symlink_prefix=build/graphics/host/bazel- //crates/graphics-metal:prepare-slice
)
exec "$PROJECT/build/graphics/host/bazel-bin/crates/graphics-metal/prepare-slice" \
    --archives "$PROJECT" "$ARCH" "$SDK" "$MACHINE" $CFLAGS
