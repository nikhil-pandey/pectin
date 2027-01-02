#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --test_output=all //crates/kernel-el1:mac_test \
    //crates/kernel-el1:unit //crates/kernel-el2:unit //crates/rosetta-hook:unit //tests/cpu:rosetta_hook_rust
