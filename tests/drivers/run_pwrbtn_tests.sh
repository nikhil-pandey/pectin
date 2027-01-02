#!/bin/sh
# Run the power button cases in the Rust driver suite.
set -eu
cd "$(dirname -- "$0")/../.."
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --test_output=all --test_arg=button::tests:: //crates/driver-power:unit
