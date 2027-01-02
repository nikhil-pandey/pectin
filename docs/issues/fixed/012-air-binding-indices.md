# P012 · AIR resource indices could wrap before validation

[Tracker](../README.md) / [Fixed](README.md) · Correctness · Native adapter · Landed in `b6d78d2`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Host only |

At `735551f` the C translator added the OpenCL argument offset before checking the resulting location. A large
input could wrap into a reserved slot. Buffer, texture and sampler masks also used shifts without first checking
the width of the mask.

The native adapter now checks the location before adding the offset and rejects indices outside each 32-bit
mask before setting bits. Valid OpenCL and argument-buffer workloads passed. Those workloads do not establish
the diagnostics at every invalid index.

## How to verify

Compare the last valid and first invalid locations in each namespace. Check that rejected arguments leave
reserved slots and masks untouched and valid shader output stays the same.

## Code and checks

- [`air2nir.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c)
- [`interface.rs`](../../../crates/graphics-air/src/air2nir/interface.rs)
- [`test_opencl.c`](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/graphics/test_opencl.c)
- [`test_argument_buffer.c`](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/graphics/test_argument_buffer.c)
