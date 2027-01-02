#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --test_output=all //tests/cpu:arithmetic_c //tests/cpu:arithmetic_rust \
    //tests/cpu:complex_float_c //tests/cpu:complex_float_rust \
    //tests/cpu:x86_float_c //tests/cpu:x86_float_rust \
    //crates/kernel-el1:unit //crates/kernel-el2:unit //crates/rosetta-hook:unit //tests/cpu:rosetta_hook_rust
