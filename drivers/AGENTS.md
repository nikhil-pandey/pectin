# Legacy drivers

Limit changes here to preserving existing behavior, wiring verified ports and bringing in changes from
[upstream Pectin](https://github.com/Cosmo/pectin). Follow the [migration rules](../docs/rust-migration.md).

Put new driver features in `crates/driver-*/` and shared board support in `crates/platform-*/`.
Keep component-specific resources with the [owning crate](../docs/rust-migration.md#component-ownership).
