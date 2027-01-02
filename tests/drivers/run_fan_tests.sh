#!/bin/sh
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root="$here/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
(
    cd "$root"
    mkdir -p build/tests
    bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
        --symlink_prefix=build/tests/fan-bazel- //crates/driver-sensors:unit
    # Materialize the test binary even on a cache hit. Private DTBs stay outside Bazel.
    bazelisk --ignore_all_rc_files build --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
        --symlink_prefix=build/tests/fan-bazel- //crates/driver-sensors:unit
)
check_fan() {
    PECTIN_FAN_DTB="$1" PECTIN_FAN_CASE="$2" \
        "$root/build/tests/fan-bazel-bin/crates/driver-sensors/unit" --ignored --exact fan::tests::firmware_tree
}
pwm=/axi/pcie@1000120000/rp1/pwm@9c000
trip=/thermal-zones/cpu-thermal/trips/cpu-tepid
dtb="$work/boot.dtb"
for base in "${2%/*}"/bcm2712*rpi-*.dtb; do
    cp "$base" "$dtb"
    check_fan "$dtb" disabled
    fdtput -t s "$dtb" /cooling_fan status okay
    fdtput -t s "$dtb" "$pwm" status okay
    check_fan "$dtb" stock
done
fdtput -t i "$dtb" "$trip" temperature 54000
fdtput -t i "$dtb" "$trip" hysteresis 3000
fdtput -t i "$dtb" /cooling_fan cooling-levels 0 90 125 175 255
check_fan "$dtb" custom
fdtput -d "$dtb" /cooling_fan rpm-regmap
check_fan "$dtb" no-tach
fdtput -t i "$dtb" /cooling_fan cooling-levels 0 125 175 250
check_fan "$dtb" invalid
fdtput -t i "$dtb" /cooling_fan cooling-levels 0 75 125 175 250
fdtput -t i "$dtb" /thermal-zones/cpu-thermal/cooling-maps/warm trip 42
check_fan "$dtb" invalid
fdtput -t s "$dtb" /axi/pcie@1000120000/rp1/gpio@d0000/rp1_pwm1_gpio45 pins gpio44
check_fan "$dtb" external
fdtput -r "$dtb" /cooling_fan
check_fan "$dtb" unknown
echo 'PASS firmware fan discovery, thermal steps, tach, SMC directory and ownership'
