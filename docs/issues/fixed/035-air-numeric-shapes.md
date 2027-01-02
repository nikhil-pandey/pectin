# P035 · AIR casts and vector operations could build invalid graphs

[Tracker](../README.md) / [Fixed](README.md) · Memory · Native correction · Landed in `b48fdca`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `63519a1`, UBSan reported out-of-bounds accesses on a 17-lane
constant and a dynamic extract from a 32-lane undefined vector. Other illegal vector widths, effective lane
indices and sub-byte repacking triggered Mesa assertions or invalid NIR. Unsupported floating-point cast
destinations left the local bit width unset. Changing its initial value changed the serialized result for
double and bfloat destinations, while half and float were stable. An i24 truncation triggered a Mesa assertion.
Reject unsupported shapes before calling the builders. Preserve the original narrowing of immediate indices
before checking effective lanes. A separate 26-fixture comparison covers these cases.

## How to verify

Check vector widths, effective lane indices and the supported half and float cast destinations. Require stable
diagnostics on unsupported inputs and no UBSan or Mesa validation failure.

## Code and checks

- [`instruction.rs`](../../../crates/graphics-air/src/air2nir/instruction.rs)
- [`constants.rs`](../../../crates/graphics-air/src/air2nir/constants.rs)
- [`test_bits.c`](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/graphics/test_bits.c)
