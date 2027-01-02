#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
firmware="${PECTIN_INPUTS:-$PWD/inputs}/firmware"
out="$PWD/build/tests/wifi"
mkdir -p "$out"
bazelisk --ignore_all_rc_files build --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --symlink_prefix=build/tests/wifi/bazel- --cxxopt=-Wall --cxxopt=-Wextra --cxxopt=-Werror \
    --cxxopt=-O1 --cxxopt=-g --cxxopt=-fno-omit-frame-pointer --cxxopt=-fno-sanitize-recover=all \
    --features=asan --features=ubsan //tests/wifi:all //crates/driver-wifi:unit
"$out/bazel-bin/crates/driver-wifi/unit"
binaries="$out/bazel-bin/tests/wifi"
for suite in native_wcl native_skywalk native_wpa2 link; do
    "$binaries/${suite}_cpp"
    "$binaries/${suite}_rust"
done
"$binaries/sdio_link_native"
trees=()
for dtb in "$firmware"/bcm2712*.dtb; do
    target="$out/$(basename "$dtb")"
    cp "$dtb" "$target"
    fdtput -t bx "$target" "$(fdtget "$target" /aliases wifi0)" local-mac-address 02 50 34 55 00 01
    trees+=("$target")
done
"$binaries/sdio_cpp" "$firmware/brcmfmac43455-sdio.txt" "${trees[@]}"
"$binaries/sdio_rust" "$firmware/brcmfmac43455-sdio.txt" "${trees[@]}"
