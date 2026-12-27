#include "sysinfo_pi5.cpp"

#include <cassert>
#include <cstring>

// Raspberry Pi's published revision codes, including the 500+ board read
// from /chosen/board-id. Check the same strings published to /product.
static void check(uint32_t revision, const char *expected) {
    char name[96]{};
    assert(pectin::sysinfo::format_product_name(revision, name, sizeof(name)));
    assert(std::strcmp(name, expected) == 0);
}

// The types that platform/PectinTypes.bundle lists for the CM5, the Pi 500 and the Pi 500+.
static void check_color(uint32_t revision, uint32_t expected) {
    uint32_t color[4];
    assert(pectin::sysinfo::format_housing_color(revision, color));
    assert(color[0] == 0 && color[1] == 0 && color[2] == 0 && color[3] == expected);
}

int main() {
    check(0xd04190, "Raspberry Pi 500 (Rev 1.0)");
    check(0xe04190, "Raspberry Pi 500+ (Rev 1.0)");
    check(0xe04171, "Raspberry Pi 5 (Model B, Rev 1.1)");
    check(0xe04180, "Raspberry Pi CM5 (eMMC, Rev 1.0)");
    check(0xe041a0, "Raspberry Pi CM5 (Lite, Rev 1.0)");
    check_color(0xe04171, 23);
    check_color(0xe04180, 24);
    check_color(0xd04190, 25);
    check_color(0xe04190, 281);
    check_color(0xe041a0, 26);
    uint32_t unknown[4];
    assert(!pectin::sysinfo::format_housing_color(0, unknown));
}
