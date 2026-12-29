#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --symlink_prefix="$work/bazel-" -c opt //crates/kernel-keystore //crates/kernel-keystore:unit
run_keystore_identity() {
    /usr/bin/clang++ -std=c++20 -O1 -g -Wall -Wextra -Werror -Wconversion -Wsign-conversion \
        -fsanitize=address,undefined -Ikernel/runtime tests/drivers/keystore_identity_test.cpp \
        "$@" -o "$work/keystore_identity_test"
    "$work/keystore_identity_test"
}
run_keystore_identity -DPECTIN_CPP_REFERENCE
run_keystore_identity "$work/bazel-bin/crates/kernel-keystore/libpectin_kernel_keystore.a"
