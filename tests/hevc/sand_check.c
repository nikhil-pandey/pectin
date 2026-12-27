#include "sand_check.h"

#ifdef SAND_PARITY
bool reference_sand_convert(const struct sand_picture *, const struct sand_planes *, uint32_t, uint32_t);

// Compare Rust's randomly sized bands with one C conversion of the same input.
// Include stride padding in the comparison, omitting padding after the final row.
static void check_reference(const struct sand_picture *p, const struct sand_planes *rust, const size_t size[2]) {
    struct sand_planes c = *rust;
    for (unsigned i = 0; i < 2; ++i) {
        c.plane[i] = malloc(size[i]);
        CHECK(c.plane[i], "allocation failed");
        memset(c.plane[i], 0xa5, size[i]);
    }
    CHECK(reference_sand_convert(p, &c, 0, p->height), "C conversion failed");
    for (unsigned i = 0; i < 2; ++i) {
        CHECK(!memcmp(c.plane[i], rust->plane[i], size[i]), "C/Rust mismatch on plane %u", i);
        free(c.plane[i]);
    }
}
#endif

int main(void) {
    srandom(11);
    compare(4000);
    return 0;
}
