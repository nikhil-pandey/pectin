#!/bin/sh
set -eu
cd "$(dirname -- "$0")/../.."
bazelisk --ignore_all_rc_files test --lockfile_mode=error --repo_env=ASPECT_TOOLS_TELEMETRY=-all \
    --test_output=all //crates/platform-mailbox:unit //crates/driver-display:unit //crates/kernel-iokit:unit
