#pragma once
#include "../../../platform/bcm2712/firmware_tree.hpp"

namespace pectin::firmware {

// Discovery borrows the existing firmware copy until the Rust call returns.
static_assert(__is_standard_layout(Tree) && __is_trivially_copyable(Tree));
static_assert(sizeof(Tree) == 16 && alignof(Tree) == 8);
static_assert(offsetof(Tree, data) == 0 && offsetof(Tree, size) == 8);

} // namespace pectin::firmware
