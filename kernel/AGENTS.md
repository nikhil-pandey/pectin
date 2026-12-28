# Legacy kernel

Limit changes here to preserving existing behavior, wiring verified ports and bringing in changes from
[upstream Pectin](https://github.com/Cosmo/pectin). Follow the [migration rules](../docs/rust-migration.md).

Put new kernel features in `crates/kernel-*/` and host-side build tools in `crates/tools-*/`.
Keep component-specific resources with the [owning crate](../docs/rust-migration.md#component-ownership).
