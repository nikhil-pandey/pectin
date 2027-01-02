#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --test_output=all --cxxopt=-Wall --cxxopt=-Wextra --cxxopt=-Werror \
    --cxxopt=-O1 --cxxopt=-g --cxxopt=-fno-omit-frame-pointer --features=asan --features=ubsan \
    //crates/platform-pcie:unit //tests/drivers:platform_rust \
    //crates/kernel-iokit:unit //crates/platform-bcm2712:unit \
    //crates/platform-mailbox:unit
