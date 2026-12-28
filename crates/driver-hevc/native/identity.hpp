#pragma once
#include "../../platform-firmware/native/tree.hpp"

// The shared firmware reader returns a view within the boot device's bounded,
// immutable FDT copy. Neither the callback nor any view escapes the call.
namespace pectin::hevc {
extern "C" uint32_t pectin_hevc_observe(firmware::TreeView) noexcept;
extern "C" uint32_t pectin_hevc_identity(firmware::TreeView, const uint8_t *, uint32_t, char *sibling) noexcept;

struct Tree : firmware::Tree {
    using firmware::Tree::Tree;
    uint32_t observe() const noexcept {
        return pectin_hevc_observe(firmware::view(*this));
    }
};

// On a malformed AXI reg property, desc receives the node name (up to 39
// bytes and a terminator). Other paths leave it alone.
inline bool identity_tree(Tree tree, uint32_t *err = nullptr, char *desc = nullptr) noexcept {
    const auto reason = pectin_hevc_identity(firmware::view(tree), tree.data, tree.size, desc);
    if (reason && err) *err = reason;
    return !reason;
}
} // namespace pectin::hevc
