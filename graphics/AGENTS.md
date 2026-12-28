# Legacy graphics

Limit changes here to preserving existing behavior, wiring verified ports and bringing in changes from
[upstream Pectin](https://github.com/Cosmo/pectin). Follow the [migration rules](../docs/rust-migration.md).

Put new graphics features in `crates/graphics-*/` and kernel GPU driver work in `crates/driver-*/`.
Keep component-specific resources with the [owning crate](../docs/rust-migration.md#component-ownership).
