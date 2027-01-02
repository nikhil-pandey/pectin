#!/bin/sh
# Run the CPU governor, operating point and rail telemetry workload.
set -eu
cd "$(dirname -- "$0")/../.."
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --test_output=all //crates/driver-power:unit
