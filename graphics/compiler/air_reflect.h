/* air_reflect.h - the buffers, textures and samplers of a shader function, from its AIR metadata.
 *
 * Metal reports them in MTLRenderPipelineReflection and MTLComputePipelineReflection, with the
 * fields of every struct. SceneKit binds its buffers by them. tests/metal/reflection_host_test.m
 * compares them with Apple's. */
#ifndef AIR_REFLECT_H
#define AIR_REFLECT_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

struct mf_air_member;

/* A type. Fields that do not apply are 0. */
struct mf_air_type {
   uint32_t data_type;                  /* MTLDataType, 0 if Metal has none for it */
   uint32_t element_type;               /* of an array */
   uint32_t length, stride;             /* of an array */
   const struct mf_air_type *element;   /* of a pointer, and of an array unless its elements are numbers */
   const char *name;                    /* of a struct */
   const struct mf_air_member *members;
   uint32_t member_count;
   uint32_t texture_type, texel_type;   /* of a texture: MTLTextureType, MTLDataType */
   int depth;                           /* the same */
   uint32_t access;                     /* of a texture or pointer in an argument buffer: MTLBindingAccess */
   uint32_t size, align;                /* of what a pointer points to */
   int constant, argument_buffer;       /* the same */
};

struct mf_air_member {
   const char *name;
   uint32_t offset;
   uint32_t id;                         /* in an argument buffer: [[id(n)]] */
   struct mf_air_type type;
};

enum mf_air_binding_kind { MF_AIR_BUFFER, MF_AIR_THREADGROUP_MEMORY, MF_AIR_TEXTURE, MF_AIR_SAMPLER };

struct mf_air_binding {
   enum mf_air_binding_kind kind;
   const char *name;
   uint32_t index, count;
   uint32_t access;                     /* MTLBindingAccess: 0 read, 1 read and write, 2 write */
   int used, constant;
   int by_value;                        /* an OpenCL kernel's argument that is not a pointer: a constant buffer */
   uint32_t size, align;                /* of a buffer or threadgroup memory */
   int argument_buffer;                 /* the same */
   struct mf_air_type type;             /* of a texture without its data_type and access */
};

struct mf_air_reflection {
   struct mf_air_binding *bindings;
   uint32_t count;
   uint32_t attributes;                 /* bit n: a vertex function reads [[attribute(n)]] */
};

/* Match the Rust records at the native boundary. */
#ifdef __cplusplus
#define PECTIN_AIR_ASSERT static_assert
#define PECTIN_AIR_ALIGN alignof
#else
#define PECTIN_AIR_ASSERT _Static_assert
#define PECTIN_AIR_ALIGN _Alignof
#endif
PECTIN_AIR_ASSERT(sizeof(struct mf_air_type) == 80 && PECTIN_AIR_ALIGN(struct mf_air_type) == 8, "mf_air_type");
PECTIN_AIR_ASSERT(offsetof(struct mf_air_type, element) == 16, "mf_air_type.element");
PECTIN_AIR_ASSERT(offsetof(struct mf_air_type, members) == 32, "mf_air_type.members");
PECTIN_AIR_ASSERT(offsetof(struct mf_air_type, member_count) == 40, "mf_air_type.member_count");
PECTIN_AIR_ASSERT(offsetof(struct mf_air_type, argument_buffer) == 72, "mf_air_type.argument_buffer");
PECTIN_AIR_ASSERT(sizeof(struct mf_air_member) == 96 && PECTIN_AIR_ALIGN(struct mf_air_member) == 8, "mf_air_member");
PECTIN_AIR_ASSERT(offsetof(struct mf_air_member, type) == 16, "mf_air_member.type");
PECTIN_AIR_ASSERT(sizeof(struct mf_air_binding) == 136 && PECTIN_AIR_ALIGN(struct mf_air_binding) == 8, "mf_air_binding");
PECTIN_AIR_ASSERT(offsetof(struct mf_air_binding, name) == 8, "mf_air_binding.name");
PECTIN_AIR_ASSERT(offsetof(struct mf_air_binding, index) == 16, "mf_air_binding.index");
PECTIN_AIR_ASSERT(offsetof(struct mf_air_binding, type) == 56, "mf_air_binding.type");
PECTIN_AIR_ASSERT(sizeof(struct mf_air_reflection) == 16 && PECTIN_AIR_ALIGN(struct mf_air_reflection) == 8, "mf_air_reflection");
PECTIN_AIR_ASSERT(offsetof(struct mf_air_reflection, count) == 8, "mf_air_reflection.count");
PECTIN_AIR_ASSERT(offsetof(struct mf_air_reflection, attributes) == 12, "mf_air_reflection.attributes");
#undef PECTIN_AIR_ALIGN
#undef PECTIN_AIR_ASSERT

/* NULL with a reason in err if the AIR cannot be read. mf_air_reflection_free() frees everything. */
struct mf_air_reflection *mf_air_reflect(const void *bitcode, size_t size, const char *function,
                                         char *err, size_t err_size);
void mf_air_reflection_free(struct mf_air_reflection *reflection);

#ifdef __cplusplus
}
#endif

#endif
