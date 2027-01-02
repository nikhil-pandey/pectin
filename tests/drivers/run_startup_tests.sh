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
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --symlink_prefix="$work/bazel-" -c opt //crates/kernel-runtime:unit \
    //crates/kernel-runtime:startup_host //crates/kernel-runtime:startup_host_addon
set -- -I"$objects" -Ikernel/runtime -Iplatform/bcm2712
for path in drivers/* drivers/storage/*/; do
    if test -d "$path"; then set -- "$@" -I"$path"; fi
done
runtime="$work/bazel-bin/crates/kernel-runtime"
xcrun clang++ -std=c++20 -Wall -Wextra -Werror -O1 -g -fsanitize=address,undefined \
    kernel/runtime/root_search.cpp "$@" "$runtime/libstartup_host.a" -o "$work/startup"
xcrun clang++ -std=c++20 -Wall -Wextra -Werror -O1 -g -fsanitize=address,undefined \
    kernel/runtime/root_search.cpp "$@" "$runtime/libstartup_host_addon.a" -o "$work/startup-addon"
check_startup "$work/startup" "$work/startup-addon"
