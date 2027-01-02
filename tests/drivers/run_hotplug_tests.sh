#!/bin/sh
# Run the Rust monitor and scanout cases plus the native display interfaces.
set -eu
cd "$(dirname -- "$0")/../.."
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --test_output=all --cxxopt=-Wall --cxxopt=-Wextra --cxxopt=-Werror \
    --cxxopt=-O1 --cxxopt=-g --cxxopt=-fno-omit-frame-pointer --features=asan --features=ubsan \
    //crates/driver-display:unit \
    //tests/drivers:hotplug_host_rust \
    //tests/drivers:scanout_host_rust
