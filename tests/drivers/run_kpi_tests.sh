#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
objects=${1:?missing kernel object directory}
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --symlink_prefix="$work/bazel-" -c opt //crates/kernel-iokit //crates/kernel-iokit:unit
xcrun clang++ -std=c++20 -Wall -Wextra -Werror -O1 -fsanitize=address,undefined \
    -I"$objects" -Ikernel/runtime tests/drivers/kpi.cpp \
    "$work/bazel-bin/crates/kernel-iokit/libpectin_kernel_iokit.a" -o "$work/kpi"
"$work/kpi"
