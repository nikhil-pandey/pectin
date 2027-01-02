#!/bin/sh
set -eu
here=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
objects=$(CDPATH= cd -- "${1:?missing kernel object directory}" && pwd)
cd "$here/../.."
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --symlink_prefix="$tmp/bazel-" -c opt //crates/driver-gpu:unit //crates/kernel-iokit
xcrun clang++ -std=c++20 -Wall -Wextra -Werror -O1 -g -fsanitize=address,undefined \
    -Ikernel/runtime -I"$objects" -Idrivers/gpu "$here/gpu_service_test.cpp" \
    "$tmp/bazel-bin/crates/kernel-iokit/libpectin_kernel_iokit.a" -o "$tmp/gpu_service"
"$tmp/gpu_service"
