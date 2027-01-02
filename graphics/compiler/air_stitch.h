/* air_stitch.h - reflection from AIR: [[stitchable]] functions, function constants.
 *
 * Metal asks the device's compiler for the argument and return-type reflection of a
 * stitchable function (-[MTLCompiler reflectionWithFunction:options:sync:completionHandler:]
 * with option 0x20000000, used by -[_MTLFunction arguments] / -returnType). Apple's GPU
 * compilers answer with a serialised "MTLPSBIN" record inside a compiler-reply header, which
 * Metal.framework's MTLStitchingReflectionDeserializer turns into MTLBinding / MTLType objects.
 *
 * mf_air_stitching_reflection builds that record from what the record describes: the
 * function's own AIR metadata (!air.visible -> !"air.stitching_info", whose stitching types
 * carry every argument's name, size, alignment, element types, struct members, texture
 * kinds and address spaces). The format and the mapping were derived from Metal.framework's
 * deserializer (macOS 27.2) and are checked byte for byte against Apple's compiler output in
 * crates/graphics-air/src/test_air_stitch.rs. Unsupported AIR types return an error
 * with a reason. */
#ifndef AIR_STITCH_H
#define AIR_STITCH_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* function: the stitchable function's name (NULL: the module's only stitchable function).
 * On success returns 0 and a malloc'ed blob in *out / *out_size (free() it). On failure
 * returns -1 with a reason in err. */
int mf_air_stitching_reflection(const void *bitcode, size_t size, const char *function,
                                void **out, size_t *out_size, char *err, size_t err_size);

/* One MTLFunctionConstantValues entry: by name (name non-NULL and non-empty) or by index. */
struct mf_air_fc_value {
   const char *name;
   int index;
   unsigned data_type;   /* MTLDataType it was given as */
   unsigned size;        /* bytes at 'bytes' */
   const void *bytes;
};
/* Match the Rust records at the native boundary. */
#ifdef __cplusplus
#define PECTIN_AIR_ASSERT static_assert
#define PECTIN_AIR_ALIGN alignof
#else
#define PECTIN_AIR_ASSERT _Static_assert
#define PECTIN_AIR_ALIGN _Alignof
#endif
PECTIN_AIR_ASSERT(sizeof(struct mf_air_fc_value) == 32 && PECTIN_AIR_ALIGN(struct mf_air_fc_value) == 8, "mf_air_fc_value");
PECTIN_AIR_ASSERT(offsetof(struct mf_air_fc_value, index) == 8, "mf_air_fc_value.index");
PECTIN_AIR_ASSERT(offsetof(struct mf_air_fc_value, data_type) == 12, "mf_air_fc_value.data_type");
PECTIN_AIR_ASSERT(offsetof(struct mf_air_fc_value, size) == 16, "mf_air_fc_value.size");
PECTIN_AIR_ASSERT(offsetof(struct mf_air_fc_value, bytes) == 24, "mf_air_fc_value.bytes");
#undef PECTIN_AIR_ALIGN
#undef PECTIN_AIR_ASSERT

/* The values of a MTLFunctionConstantValues for the function constants a module declares, as
 * Metal specialises a function: each value goes to the index the AIR declares for its name (or
 * its index); values for constants the module does not declare are ignored; a value whose type
 * differs from the declaration, or a required constant without a value, is an error. Fills
 * set[2] (bit i: index i has a value) and bytes[i] (raw, zero padded). count 0: nothing is set
 * (an unspecialised function). Returns 0, or -1 with a reason. */
int mf_air_resolve_constants(const void *bitcode, size_t size, const struct mf_air_fc_value *values,
                             int count, uint64_t set[2], unsigned char bytes[128][16], char *err,
                             size_t err_size);

#ifdef __cplusplus
}
#endif

#endif
