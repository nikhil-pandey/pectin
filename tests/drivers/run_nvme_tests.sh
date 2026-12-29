#!/bin/sh
set -eu
here=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
objects=${1:-"$here/../../build/output/work/objects"}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
(
    cd "$here/../.."
    bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
        --symlink_prefix="$work/bazel-" -c opt //crates/driver-nvme //crates/driver-nvme:unit
)
check_nvme() {
    xcrun clang++ -std=c++20 -Wall -Wextra -Werror -O1 -g -fsanitize=address,undefined \
        -I"$objects" -I"$here/../../kernel/runtime" -I"$here/../../drivers/storage/nvme" \
        "$here/nvme_host_test.cpp" "$@" -o "$work/nvme"
    "$work/nvme"
}
check_nvme -DPECTIN_CPP_REFERENCE
check_nvme "$work/bazel-bin/crates/driver-nvme/libpectin_driver_nvme.a"
