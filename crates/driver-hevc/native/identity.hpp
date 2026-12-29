#pragma once
#include "../../platform-firmware/native/tree.hpp"

// Both the property reader and the structural walk borrow the same FDT copy.
namespace pectin::hevc {
extern "C" uint32_t pectin_hevc_observe(firmware::Tree) noexcept;
extern "C" uint32_t pectin_hevc_identity(firmware::Tree, char *sibling) noexcept;

struct Tree : firmware::Tree {
    using firmware::Tree::Tree;
    uint32_t observe() const noexcept {
        return pectin_hevc_observe(*this);
    }
};

// On a malformed AXI reg property, desc receives the node name (up to 39
// bytes and a terminator). Other paths leave it alone.
inline bool identity_tree(Tree tree, uint32_t *err = nullptr, char *desc = nullptr) noexcept {
    const auto reason = pectin_hevc_identity(tree, desc);
    if (reason && err) *err = reason;
    return !reason;
}
} // namespace pectin::hevc
