# P113 · Restore the compositor fixture’s job capacity query

[Tracker](../README.md) / [Fixed](README.md) · Build · Seen after `8452438` · Fixed in `929545a`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

The production renderer checks job capacity through a direct Rust call. Restricting the old entry to
Rust unit builds left the [retained compositor](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/compositor/mfws.c) with no
`mf_job_has_room` for its draw table. The [standalone comparison](../../../tests/graphics.sh)
includes this source directly. The production renderer link cannot catch that dependency.

The [comparison backend](../../../crates/graphics-v3d/BUILD.bazel) now supplies the query and the
transfer encoder together. The separate prepared shader fixture needs only the transfer encoder.

On December 29, 2026, the Linux ARM64 link failed before the change and succeeded for
[`compositor_failures`](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/tests/graphics/test_compositor_failures.c) and
[`color_nir`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tests/graphics/test_color_nir.c) with the corrected archive. Symbol inspection
confirmed the query stays out of production. The fixtures were linked without running their assertions.
