#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --test_output=all --cxxopt=-Wall --cxxopt=-Wextra --cxxopt=-Werror \
    --cxxopt=-O1 --cxxopt=-g --cxxopt=-fno-omit-frame-pointer --features=asan --features=ubsan \
    //tests/drivers:platform_cpp //tests/drivers:platform_rust \
    //tests/drivers:product_name_cpp //tests/drivers:product_name_rust \
    //tests/drivers:mailbox_cpp //tests/drivers:mailbox_rust
