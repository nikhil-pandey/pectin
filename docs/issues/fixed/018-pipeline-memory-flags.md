# P018 · Deferred shader flags could race with template inspection

[Tracker](../README.md) / [Fixed](README.md) · Concurrency · Native correction · Landed in `a3247ef`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Partial | Pending |

At `f5afbd5`, WindowServer could skip the ready poll for a required or
dynamic shader. On the unshared draw path, `rv_ws_air_submit_before` then read the stage flags while
`rp_inspect_templates` could still be writing them outside the pipeline lock. Passing both flags by value
to Rust would extend the data race to an otherwise skipped fragment read. Use relaxed atomic stores and
loads for the individual flags. They start false and are written once. Only translation completion publishes
the rest of the shader state. A Linux pthread probe exercised the query during 4,096 simulated publications.

## Pending verification

Exercise concurrent cold shader creation in WindowServer on the Pi. Include required and dynamic shaders and
check submission ordering when a ready poll is skipped.

## Code and checks

- [`mfcs.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c)
- [`templates.rs`](../../../crates/graphics-compiler/src/render/templates.rs)
