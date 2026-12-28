# Legacy platform

Limit changes here to preserving existing behavior, wiring verified ports and bringing in changes from
[upstream Pectin](https://github.com/Cosmo/pectin). Follow the [migration rules](../docs/rust-migration.md).

Put new board support in `crates/platform-*/` and shared boot profiles in [config/](../config/).
Keep component-specific resources with the [owning crate](../docs/rust-migration.md#component-ownership).
