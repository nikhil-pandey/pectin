#!/bin/sh
set -eu
cd "$(dirname -- "$0")/../.."
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --test_output=all --cxxopt=-Wall --cxxopt=-Wextra --cxxopt=-Werror \
    --cxxopt=-O1 --cxxopt=-g --cxxopt=-fno-omit-frame-pointer --cxxopt=-fno-sanitize-recover=all \
    --features=asan --features=ubsan \
    //tests/drivers:audio_slot_cpp //tests/drivers:audio_slot_rust \
    //tests/drivers:audio_loan_cpp //tests/drivers:audio_loan_rust \
    //tests/drivers:audio_volume_cpp //tests/drivers:audio_volume_rust \
    //tests/drivers:audio_formats_cpp //tests/drivers:audio_formats_rust
echo "PASS record loan, partial writes and owner changes"
