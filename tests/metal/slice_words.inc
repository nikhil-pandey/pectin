// Little-endian words from the SDK fixture. This tuple is also the C++20
// initializer for SliceWords in test_slice.cpp.
(
    0x0002400000000018, // size, page size and DYLD_CHAINED_PTR_64
    0x0000000100000020, // segment offset
    0x0000000100000000, // one page, starting at zero
    0x8020000010010203, // bind ordinal 0x10203, addend 16, next 4
    0x00000ab123456789, // rebase target 0x123456789, high8 0xab
    0x000c400000000018, // converted starts with DYLD_CHAINED_PTR_ARM64E_USERLAND24
    0x4010001000010203, // arm64e bind with next 2
    0x0005580123456789, // arm64e rebase
    0xffff000100000000, // DYLD_CHAINED_PTR_START_NONE
    0x8000000100000000, // DYLD_CHAINED_PTR_START_MULTI
    0x8008000010010203  // bind with next 1
)
