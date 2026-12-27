// Run the unmodified C reader and Rust on the same module. Compare the
// entire tree without comparing pointer values, owner storage or padding.
#include <assert.h>
#include <string.h>

#define mf_air_reflect reference_reflect
#define mf_air_reflection_free reference_free
#include "graphics/compiler/air_reflect.c"
#undef mf_air_reflect
#undef mf_air_reflection_free

extern __typeof__(reference_reflect) mf_air_reflect;
extern __typeof__(reference_free) mf_air_reflection_free;

#define LAYOUT(T, size) _Static_assert(sizeof(struct T) == size && _Alignof(struct T) == 8, #T)
#define OFFSET(T, field, pos) _Static_assert(offsetof(struct T, field) == pos, #T "." #field)
LAYOUT(mf_air_type, 80);
OFFSET(mf_air_type, element, 16);
OFFSET(mf_air_type, members, 32);
OFFSET(mf_air_type, member_count, 40);
OFFSET(mf_air_type, argument_buffer, 72);
LAYOUT(mf_air_member, 96);
OFFSET(mf_air_member, type, 16);
LAYOUT(mf_air_binding, 136);
OFFSET(mf_air_binding, name, 8);
OFFSET(mf_air_binding, index, 16);
OFFSET(mf_air_binding, type, 56);
LAYOUT(mf_air_reflection, 16);
OFFSET(mf_air_reflection, count, 8);
OFFSET(mf_air_reflection, attributes, 12);

static void compare_name(const char *a, const char *b) {
    assert((a == NULL) == (b == NULL));
    if (a)
        assert(!strcmp(a, b));
}

static void compare_type(const struct mf_air_type *a, const struct mf_air_type *b) {
    assert(a->data_type == b->data_type && a->element_type == b->element_type);
    assert(a->length == b->length && a->stride == b->stride);
    assert(a->texture_type == b->texture_type && a->texel_type == b->texel_type);
    assert(a->depth == b->depth && a->access == b->access);
    assert(a->size == b->size && a->align == b->align);
    assert(a->constant == b->constant && a->argument_buffer == b->argument_buffer);
    compare_name(a->name, b->name);
    assert((a->element == NULL) == (b->element == NULL));
    if (a->element)
        compare_type(a->element, b->element);
    assert((a->members == NULL) == (b->members == NULL));
    assert(a->member_count == b->member_count);
    for (unsigned i = 0; i < a->member_count; ++i) {
        const struct mf_air_member *x = &a->members[i], *y = &b->members[i];
        compare_name(x->name, y->name);
        assert(x->offset == y->offset && x->id == y->id);
        compare_type(&x->type, &y->type);
    }
}

int compare_reflection(const void *bytes, size_t length, const char *name, size_t capacity) {
    char expected[128], actual[128];
    assert(capacity <= sizeof(expected));
    memset(expected, 0x5a, sizeof(expected));
    memset(actual, 0x5a, sizeof(actual));
    struct mf_air_reflection *a = reference_reflect(bytes, length, name, expected, capacity);
    struct mf_air_reflection *b = mf_air_reflect(bytes, length, name, actual, capacity);
    assert(!memcmp(expected, actual, sizeof(actual)));
    assert((a == NULL) == (b == NULL));
    if (a) {
        assert(a->count == b->count && a->attributes == b->attributes);
        assert((a->bindings == NULL) == (b->bindings == NULL));
        for (unsigned i = 0; i < a->count; ++i) {
            const struct mf_air_binding *x = &a->bindings[i], *y = &b->bindings[i];
            compare_name(x->name, y->name);
            assert(x->kind == y->kind && x->access == y->access && x->used == y->used);
            assert(x->index == y->index && x->count == y->count);
            assert(x->constant == y->constant && x->by_value == y->by_value);
            assert(x->size == y->size && x->align == y->align);
            assert(x->argument_buffer == y->argument_buffer);
            compare_type(&x->type, &y->type);
        }
    }
    int found = a != NULL;
    reference_free(a);
    mf_air_reflection_free(b);
    return found;
}
