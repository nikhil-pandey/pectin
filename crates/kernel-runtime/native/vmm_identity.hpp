#pragma once

namespace pectin::vmm_identity {

extern "C" bool pectin_runtime_native_process(const char process[32], bool bluetooth) noexcept;

inline bool native(const char (&process)[32], bool bluetooth) noexcept {
    return pectin_runtime_native_process(process, bluetooth);
}

} // namespace pectin::vmm_identity
