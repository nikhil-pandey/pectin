# Legacy tools

Limit changes here to preserving existing behavior, wiring verified ports and bringing in changes from
[upstream Pectin](https://github.com/Cosmo/pectin). Follow the [migration rules](../docs/rust-migration.md).

Put new tools and installer features in `crates/tools-*/` and Rosetta support in `crates/rosetta-*/`.
Link new tools from the [tools index](../docs/tools.md).
Keep component-specific resources with the [owning crate](../docs/rust-migration.md#component-ownership).
