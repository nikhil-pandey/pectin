#pragma once
#include "air_reflect.h"
#include <stdbool.h>

// The adapter borrows a descriptor and a mutable list for one synchronous AIR
// projection. Constructors return +1 objects. No callback keeps an AIR pointer.
typedef struct {
    size_t slot;
    bool formatted;
} PectinAirAttribute;

typedef struct {
    id (*vertex)(id);
    PectinAirAttribute (*attribute)(id, uint32_t);
    void (*vertex_buffer)(id, id, uint32_t, uint32_t, bool);
    id (*member)(const struct mf_air_member *, id);
    id (*structure)(const struct mf_air_type *, id *);
    id (*texture)(const struct mf_air_type *);
    id (*pointer)(const struct mf_air_type *, id);
    id (*array)(const struct mf_air_type *, id);
    void (*stride)(id, uint32_t);
    id (*buffer)(const struct mf_air_binding *, uint32_t, uint32_t);
    id (*memory)(const struct mf_air_binding *);
    id (*texture_binding)(const struct mf_air_binding *);
    id (*sampler)(const struct mf_air_binding *);
    void (*attach)(id, id);
    void (*append)(id, id);
    void (*release)(id);
    size_t (*count)(id);
    id (*binding)(id, size_t);
    size_t (*kind)(id);
    void (*by_value)(id);
    void (*insert)(id, const char *, uint32_t, bool, bool, uint32_t, uint32_t);
} PectinAirMetal;

_Static_assert(sizeof(PectinAirAttribute) == 16 && _Alignof(PectinAirAttribute) == 8 &&
               offsetof(PectinAirAttribute, slot) == 0 && offsetof(PectinAirAttribute, formatted) == 8,
               "Metal attribute projection");
_Static_assert(sizeof(PectinAirMetal) == 168 && _Alignof(PectinAirMetal) == 8 &&
               offsetof(PectinAirMetal, vertex) == 0 && offsetof(PectinAirMetal, attribute) == 8 &&
               offsetof(PectinAirMetal, vertex_buffer) == 16 && offsetof(PectinAirMetal, member) == 24 &&
               offsetof(PectinAirMetal, structure) == 32 && offsetof(PectinAirMetal, texture) == 40 &&
               offsetof(PectinAirMetal, pointer) == 48 && offsetof(PectinAirMetal, array) == 56 &&
               offsetof(PectinAirMetal, stride) == 64 && offsetof(PectinAirMetal, buffer) == 72 &&
               offsetof(PectinAirMetal, memory) == 80 && offsetof(PectinAirMetal, texture_binding) == 88 &&
               offsetof(PectinAirMetal, sampler) == 96 && offsetof(PectinAirMetal, attach) == 104 &&
               offsetof(PectinAirMetal, append) == 112 && offsetof(PectinAirMetal, release) == 120 &&
               offsetof(PectinAirMetal, count) == 128 && offsetof(PectinAirMetal, binding) == 136 &&
               offsetof(PectinAirMetal, kind) == 144 && offsetof(PectinAirMetal, by_value) == 152 &&
               offsetof(PectinAirMetal, insert) == 160, "Metal reflection callbacks");

bool pectin_air_metal_reflect(const void *bitcode, size_t length, const char *name, id descriptor, id list,
                              bool opencl, const PectinAirMetal *);
