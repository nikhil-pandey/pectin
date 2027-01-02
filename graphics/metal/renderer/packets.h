#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

// The plug-in already holds GPU virtual addresses. Mesa's generated encoder
// takes a relocation callback even when the addresses are final.
#define __gen_user_data void
#define __gen_address_type uint32_t
#define __gen_address_offset(address) (*(address))
#define __gen_emit_reloc(context, address) ((void)(context), (void)(address))

// Keep the freestanding build independent of libc's assertion handler.
#pragma push_macro("assert")
#undef assert
#define assert(condition) ((void)sizeof(condition))
#include <v3d_packet_v71_pack.h>
#pragma pop_macro("assert")

#undef __gen_emit_reloc
#undef __gen_address_offset
#undef __gen_address_type
#undef __gen_user_data

// Link the generated inline encoders with their original signature and
// check each Rust record against this exact version of the V3D header.
#define PECTIN_PACKER(name, length, bytes) \
   _Static_assert(V3D71_##name##_length == length && sizeof(struct V3D71_##name) == bytes && \
                  _Alignof(struct V3D71_##name) == 4, #name); \
   void (*const pectin_pack_##name)(void *, uint8_t *, const struct V3D71_##name *) = V3D71_##name##_pack
#define PECTIN_MEMBER(name, field, byte, width) \
   _Static_assert(offsetof(struct V3D71_##name, field) == byte && \
                  sizeof(((struct V3D71_##name *)0)->field) == width, #name "." #field)

#define PECTIN_COMMAND(name, length, bytes) \
   PECTIN_PACKER(name, length, bytes); \
   PECTIN_MEMBER(name, opcode, 0, 4); \
   const struct V3D71_##name pectin_header_##name = { V3D71_##name##_header }
