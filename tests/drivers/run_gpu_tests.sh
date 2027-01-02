#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
exec bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --symlink_prefix=build/gpu/bazel- -c opt //crates/driver-gpu:unit
