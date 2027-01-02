#!/bin/sh
# Run the DA9091 register, battery and calendar cases with simulated firmware.
set -eu
cd "$(dirname -- "$0")/../.."
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --test_output=all //crates/driver-rtc:unit
