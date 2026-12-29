#!/bin/sh
set -eu

"$1" > "$TEST_TMPDIR/contexts-c.bin"
"$2" > "$TEST_TMPDIR/contexts-rust.bin"
cmp "$TEST_TMPDIR/contexts-c.bin" "$TEST_TMPDIR/contexts-rust.bin"
