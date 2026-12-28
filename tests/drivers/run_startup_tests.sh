#!/bin/sh
set -eu
check_startup() {
    for scenario in normal unavailable absent disabled wrong; do
        "$1" "$scenario"
        "$2" "$scenario"
    done
}
if test "${1:-}" = --binaries; then
    check_startup "$2" "$3"
    exit 0
fi

cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
objects=${1:?missing kernel object directory}
bazelisk --ignore_all_rc_files build --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --symlink_prefix="$work/bazel-" -c opt //crates/kernel-runtime
set -- -I"$objects" -Ikernel/runtime -Iplatform/bcm2712
for path in drivers/* drivers/storage/*/; do
    if test -d "$path"; then set -- "$@" -I"$path"; fi
done
build_startup() {
    xcrun clang++ -std=c++20 -Wall -Wextra -Werror -O1 -g -fsanitize=address,undefined \
        tests/drivers/startup_host_test.cpp "$@" -o "$work/startup"
    xcrun clang++ -std=c++20 -Wall -Wextra -Werror -O1 -g -fsanitize=address,undefined -DFILLED_SLOT \
        tests/drivers/startup_host_test.cpp "$@" -o "$work/startup-addon"
    check_startup "$work/startup" "$work/startup-addon"
}
build_startup "$@" -DPECTIN_CPP_REFERENCE
build_startup "$@" "$work/bazel-bin/crates/kernel-runtime/libpectin_kernel_runtime.a"
