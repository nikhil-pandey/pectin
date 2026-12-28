#!/bin/sh
# Requires Apple silicon for the ARM64 barrier in the mode setter.
set -eu
check_modes() {
    for port in 0 1; do
        "$1" 82 "$port" -1
        for chip in 83 84; do
            for bank in -1 0 1 2 3 4 5 6 7 8 9; do
                "$1" "$chip" "$port" "$bank"
            done
            "$2" "$chip" "$port" -1
        done
    done
    echo "PASS HDMI callback rejection, ordering and lock ownership on C0/D0 and both ports"
}
if test "${1:-}" = --binaries; then
    check_modes "$2" "$3"
    exit 0
fi

cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
compiler=${CXX:-clang++}
bazelisk --ignore_all_rc_files build --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --symlink_prefix="$work/bazel-" -c opt //crates/driver-display
set -- -std=c++20 -Wall -Wextra -Werror -O1 -g -fsanitize=address,undefined \
    -fno-sanitize-recover=all -Itests/drivers/hdmi_kms_mock -Idrivers/display -Idrivers/audio \
    -Iplatform/bcm2712 tests/drivers/hdmi_kms_notify_test.cpp
build_modes() {
    "$compiler" "$@" drivers/display/hdmi_kms_bcm2712.cpp -o "$work/check"
    "$compiler" "$@" -DPECTIN_KMS_FORCE_REJECTION -o "$work/forced"
    check_modes "$work/check" "$work/forced"
}
build_modes "$@" -DPECTIN_CPP_REFERENCE
build_modes "$@" -DPECTIN_RUST_DISPLAY "$work/bazel-bin/crates/driver-display/libpectin_driver_display.a"
