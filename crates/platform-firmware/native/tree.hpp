#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::firmware {

// Discovery borrows the existing firmware copy until the Rust call returns.
struct Tree {
    constexpr Tree(const uint8_t *p, uint32_t n) noexcept : data(p), size(n) {}
    const uint8_t *data;
    uint32_t size;
};

static_assert(__is_standard_layout(Tree) && __is_trivially_copyable(Tree));
static_assert(sizeof(Tree) == 16 && alignof(Tree) == 8);
static_assert(offsetof(Tree, data) == 0 && offsetof(Tree, size) == 8);

} // namespace pectin::firmware
