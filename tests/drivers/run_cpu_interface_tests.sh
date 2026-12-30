#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
xcrun clang -std=c11 -O1 -fsanitize=address,undefined -Wall -Wextra -Werror \
    -Ikernel/translation -Ikernel/shim tests/cpu/platform.c -o "$work/platform"
"$work/platform"
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --test_output=all //tests/cpu:arithmetic_c //tests/cpu:arithmetic_rust \
    //tests/cpu:complex_float_c //tests/cpu:complex_float_rust \
    //tests/cpu:x86_float_c //tests/cpu:x86_float_rust \
    //crates/kernel-el1:unit //crates/kernel-el2:unit //tests/cpu:rosetta_hook_rust
xcrun clang -std=c11 -O2 -Wall -Wextra -Werror -Ikernel/translation tests/cpu/rosetta_hook.c \
    tools/rosetta/hook.c kernel/translation/x86_float.S -o "$work/rosetta_hook"
"$work/rosetta_hook"
