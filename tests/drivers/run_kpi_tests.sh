#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
objects=${1:?missing kernel object directory}
bazelisk --ignore_all_rc_files build --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --symlink_prefix="$work/bazel-" -c opt //crates/kernel-iokit
check_kpi() {
    xcrun clang++ -std=c++20 -Wall -Wextra -Werror -O1 -fsanitize=address,undefined \
        -I"$objects" -Ikernel/runtime tests/drivers/kpi.cpp "$@" -o "$work/kpi"
    "$work/kpi"
}
check_kpi
check_kpi -DPECTIN_RUST_IOKIT "$work/bazel-bin/crates/kernel-iokit/libpectin_kernel_iokit.a"
