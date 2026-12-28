#pragma once
#include "../../../platform/bcm2712/firmware_tree.hpp"

namespace pectin::firmware {

// The native tree and its bounded, immutable firmware copy outlive the Rust call.
// A missing property has a null pointer. An empty property still has an address.
struct TreeView {
    const Tree *tree;
    FdtValue (*get)(const Tree *, const char *, const char *) noexcept;
};

static_assert(sizeof(FdtValue) == 16 && alignof(FdtValue) == 8);
static_assert(offsetof(FdtValue, bytes) == 0 && offsetof(FdtValue, size) == 8);
static_assert(sizeof(TreeView) == 16 && alignof(TreeView) == 8);
static_assert(offsetof(TreeView, tree) == 0 && offsetof(TreeView, get) == 8);

inline TreeView view(const Tree &tree) noexcept {
    return {&tree, [](const Tree *t, const char *node, const char *key) noexcept {
        return t->get(node, key);
    }};
}

} // namespace pectin::firmware
