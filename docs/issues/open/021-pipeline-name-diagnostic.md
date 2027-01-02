# P021 · Overlong shader names are reported as out of memory

[Tracker](../README.md) / [Open](README.md) · Diagnostics · Inherited from C · Present at `6fa0bb5`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `6fa0bb5`, a function name of 128 bytes or more short-circuits
the descriptor allocation. The null descriptor then selects the out-of-memory message. The deferred pipeline
comparison reproduced this diagnostic in both implementations. Keep it unchanged during migration.

## Next check

Check names of 127 and 128 bytes alongside a real descriptor allocation failure. A long name should give a
length-specific error while a true allocation failure retains its diagnostic. Keep the existing migration
comparison until the behavior is deliberately changed.

## Code and checks

- [`mfcs.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c)
- [`templates.rs`](../../../crates/graphics-compiler/src/render/templates.rs)
