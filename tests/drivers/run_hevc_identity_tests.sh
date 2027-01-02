#!/bin/sh
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root="$here/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# Firmware and its mutations stay outside Bazel's inputs and shared cache.
# With --binaries, pass the directory containing the driver-hevc unit binary.
if test "${1:-}" = --binaries; then
    binaries=$2
    shift
else
    (
        cd "$root"
        bazelisk --ignore_all_rc_files build --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
            --symlink_prefix="$work/bazel-" //crates/driver-hevc:unit
    )
    binaries="$work/bazel-bin/crates/driver-hevc"
fi
expect() {  # expect <accepted|refused> <device tree> <what>
    PECTIN_HEVC_DTB="$2" PECTIN_HEVC_EXPECTED="$1" \
        "$binaries/unit" --ignored --exact identity::tests::firmware_tree ||
        { echo "FAIL $3: not $1"; exit 1; }
}
for base in "${2%/*}"/bcm2712*rpi-*.dtb; do expect accepted "$base" "${base##*/}"; done
dtb="$work/other.dtb"
codec=/axi/codec@800000
change() { cp "$1" "$dtb"; shift; fdtput "$@"; }
change "$2" -t s "$dtb" / compatible raspberrypi,4-model-b brcm,bcm2711
expect refused "$dtb" "another chip"
change "$2" -t s "$dtb" / compatible brcm,bcm2712
expect refused "$dtb" "a chip without a board"
change "$2" -t s "$dtb" "$codec" status disabled
expect refused "$dtb" "a disabled decoder"
change "$2" -t x "$dtb" "$codec" interrupts 0 63 4
expect refused "$dtb" "another decoder interrupt"
echo 'PASS HEVC decoder on every BCM2712 board, and on no other'
