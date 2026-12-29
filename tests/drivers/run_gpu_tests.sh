#!/bin/sh
set -eu
here=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
objects=$(CDPATH= cd -- "${1:?missing kernel object directory}" && pwd)
cd "$here/../.."
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --symlink_prefix="$tmp/bazel-" -c opt //crates/driver-gpu //crates/driver-gpu:unit
check_gpu() {
    name=$1
    shift
    xcrun clang++ -std=c++20 -Wall -Wextra -Werror -O1 -g -fsanitize=address,undefined \
        -Ikernel/runtime -I"$objects" -Idrivers/gpu "$here/${name}_test.cpp" "$@" -o "$tmp/$name"
    "$tmp/$name"
}
check_gpu gpu_host -DPECTIN_CPP_REFERENCE
check_gpu gpu_host "$tmp/bazel-bin/crates/driver-gpu/libpectin_driver_gpu.a"
check_gpu gpu_service
