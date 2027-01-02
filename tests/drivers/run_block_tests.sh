#!/bin/sh
set -eu
here=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
root="$here/../.."
objects=${1:-$root/build/output/work/objects}
(
    cd "$root"
    bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
        --symlink_prefix="$tmp/bazel-" -c opt //crates/driver-storage \
        //crates/driver-block:unit //crates/driver-storage:unit //crates/kernel-iokit:unit
)
xcrun clang++ -std=c++20 -Wall -Wextra -Werror -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all \
    -I"$root/drivers/storage" -I"$root/kernel/runtime" -I"$objects" \
    "$here/media_host_test.cpp" "$tmp/bazel-bin/crates/driver-storage/libpectin_driver_storage.a" -o "$tmp/media"
"$tmp/media"
