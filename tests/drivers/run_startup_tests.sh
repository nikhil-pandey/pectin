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
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --symlink_prefix="$work/bazel-" -c opt //crates/kernel-runtime:unit //tests/drivers:startup_rust
