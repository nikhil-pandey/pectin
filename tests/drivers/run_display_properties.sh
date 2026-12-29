#!/bin/sh
set -eu
cd "$(dirname -- "$0")/../.."
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --test_output=all --cxxopt=-Wall --cxxopt=-Wextra --cxxopt=-Werror \
    --cxxopt=-O1 --cxxopt=-fno-sanitize-recover=all --features=asan --features=ubsan \
    //tests/drivers:display_properties_cpp //tests/drivers:display_properties_rust \
    //tests/drivers:monitor_controller_cpp //tests/drivers:monitor_controller_rust \
    //tests/drivers:edid_extension_cpp //tests/drivers:edid_extension_rust \
    //tests/drivers:hdr_cpp //tests/drivers:hdr_rust \
    //crates/driver-display:unit
