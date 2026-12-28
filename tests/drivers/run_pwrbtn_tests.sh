#!/bin/sh
# Run the existing power button workload with both implementations and native sanitizers.
set -eu
cd "$(dirname -- "$0")/../.."
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --test_output=all --cxxopt=-Wall --cxxopt=-Wextra --cxxopt=-Werror \
    --cxxopt=-O1 --cxxopt=-g --cxxopt=-fno-omit-frame-pointer --features=asan --features=ubsan \
    //tests/drivers:pwrbtn_cpp //tests/drivers:pwrbtn_rust
