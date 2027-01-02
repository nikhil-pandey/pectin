#!/bin/sh
# The mode setter uses the ARM64 data synchronization barrier.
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
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --test_output=all --cxxopt=-Wall --cxxopt=-Wextra --cxxopt=-Werror \
    --cxxopt=-O1 --cxxopt=-g --cxxopt=-fno-sanitize-recover=all --features=asan --features=ubsan \
    //crates/driver-display:unit //crates/kernel-iokit:unit \
    //tests/drivers:hdmi_kms_notify_rust
