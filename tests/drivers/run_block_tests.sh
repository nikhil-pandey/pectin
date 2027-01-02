#!/bin/sh
set -eu
here=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
cd "$here/../.."
exec bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --symlink_prefix=build/block/bazel- -c opt \
    //crates/driver-block:unit //crates/driver-storage:unit //crates/kernel-iokit:unit //crates/driver-nvme:unit
