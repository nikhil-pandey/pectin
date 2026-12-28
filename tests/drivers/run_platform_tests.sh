#!/bin/sh
set -eu
here=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
root="$here/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
xcrun clang++ -std=c++20 -Wall -Wextra -Werror -O1 -g -fsanitize=address,undefined \
    -I"$root/platform/bcm2712" -I"$root/kernel/runtime" -I"${1:?missing kernel object directory}" \
    "$here/platform_host_test.cpp" -o "$work/platform"
"$work/platform"
(
    cd "$root"
    bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
        --test_output=all --cxxopt=-Wall --cxxopt=-Wextra --cxxopt=-Werror \
        --cxxopt=-O1 --cxxopt=-g --cxxopt=-fno-omit-frame-pointer --features=asan --features=ubsan \
        //tests/drivers:product_name_cpp //tests/drivers:product_name_rust
)
xcrun clang++ -std=c++20 -Wall -Wextra -Werror -O1 -g -fsanitize=address,undefined \
    -I"$root/platform/bcm2712" -I"$root/drivers/display" "$here/mailbox_host_test.cpp" -o "$work/mailbox"
"$work/mailbox"
