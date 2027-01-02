# P053 · Storage fixture called through an incompatible function type

[Tracker](../README.md) / [Fixed](README.md) · Test · Upstream `4df8cad`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

On December 28, 2026, Clang 18 UBSan on Linux ARM64 diagnosed the first indirect call in
[`segment`](https://github.com/nikhil-pandey/pectin/blob/30146a4f33da0d45caa37d50b0c09aab7eb8bdda/drivers/storage/request.hpp). The [fixture](https://github.com/nikhil-pandey/pectin/blob/30146a4f33da0d45caa37d50b0c09aab7eb8bdda/tests/drivers/request_host_test.cpp)
installed methods taking an unrelated `Buffer *` where the 26B131 interface takes `IOMemoryDescriptor *`.
The import defines the opaque descriptor in the fixture and uses that exact type for both callbacks.
The [block suite](../../../tests/drivers/run_block_tests.sh) now stops on a sanitizer error. All four
workloads passed with ASan and UBSan after the change. The production interface is unchanged.
