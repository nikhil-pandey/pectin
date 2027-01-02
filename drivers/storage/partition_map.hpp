#pragma once
#include <stdint.h>

namespace pectin::storage::gpt {

// Only the startup-disk comparison still matches an entry outside the Rust inspector.
// UEFI 2.10 chapter 5. All current targets are little-endian. Media
// buffers and individual entries need not have native alignment.
template<class T>
inline T read(const uint8_t *p) noexcept {
    T value;
    __builtin_memcpy(&value, p, sizeof value);
    return value;
}

inline bool apfs(const uint8_t *entry) noexcept {
    // 7C3457EF-0000-11AA-AA11-00306543ECAC, in GPT byte order.
    return read<uint64_t>(entry) == 0x11aa00007c3457efULL &&
           read<uint64_t>(entry + 8) == 0xacec4365300011aaULL;
}

} // namespace pectin::storage::gpt
