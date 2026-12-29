#pragma once

// Retired test adapter from 4c4a4e6. The Rust fixture now calls the converter
// directly in crates/graphics-metal/src/slice/tests.rs. These exports are gone.
using pectin::metal::Bytes;
using pectin::metal::Starts;
using pectin::metal::read;
using pectin::metal::require;
using pectin::metal::store;

extern "C" bool pectin_test_metal_page(std::byte*, size_t, size_t, uint32_t);
extern "C" bool pectin_test_metal_segment(std::byte*, size_t, uint64_t, uint64_t, uint64_t,
                                          std::byte*, size_t, uint32_t);
extern "C" bool pectin_test_metal_slice(std::byte*, size_t);

inline void adapt_page(Bytes page, size_t offset, uint32_t imports) {
    require(pectin_test_metal_page(page.data(), page.size(), offset, imports), "invalid page");
}

inline void adapt_segment(Bytes file, const segment_command_64& segment, Bytes record, uint32_t imports) {
    require(pectin_test_metal_segment(file.data(), file.size(), segment.vmaddr, segment.fileoff,
                                      segment.filesize, record.data(), record.size(), imports),
            "invalid segment");
}

inline void prepare_slice(Bytes file) {
    require(pectin_test_metal_slice(file.data(), file.size()), "invalid slice");
}
