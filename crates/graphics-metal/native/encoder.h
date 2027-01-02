#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    size_t offset;
    bool valid;
} PectinMetalRecord;

// The encoder owns both fields, initially null and zero. The large copy
// remains allocated across draws. Only the encoder frees its last value.
typedef struct {
    uint8_t **bytes;
    size_t *capacity;
} PectinMetalStorage;

// A WindowServer slot reuses its allocation across draws. Only length
// identifies a live copy. The encoder frees the allocation at teardown.
typedef struct {
    size_t length, capacity;
    uint8_t *large;
    uint8_t local[512];
} PectinInlineData;

_Static_assert(sizeof(PectinInlineData) == 536 && _Alignof(PectinInlineData) == 8 &&
               offsetof(PectinInlineData, length) == 0 && offsetof(PectinInlineData, capacity) == 8 &&
               offsetof(PectinInlineData, large) == 16 && offsetof(PectinInlineData, local) == 24 &&
               sizeof(((PectinInlineData *)0)->local) == 512, "Metal inline storage");

// The generic QuartzCore vertex function pulls records from slot 1.
// Configuration byte 2 selects the layout. Vertex constant fc_base_color
// (index 1) selects normalized bytes instead of half precision.
typedef enum { PECTIN_SURFACE_VERTEX, PECTIN_LINE_VERTEX, PECTIN_POINT_VERTEX } PectinVertexKind;
typedef struct PectinGeometry {
    PectinVertexKind kind;
    unsigned stride, colorOffset;
    bool packed;
} PectinGeometry;

_Static_assert(sizeof(PectinGeometry) == 16 && _Alignof(PectinGeometry) == 4 &&
               offsetof(PectinGeometry, kind) == 0 && offsetof(PectinGeometry, stride) == 4 &&
               offsetof(PectinGeometry, colorOffset) == 8 && offsetof(PectinGeometry, packed) == 12 &&
               PECTIN_SURFACE_VERTEX == 0 && PECTIN_LINE_VERTEX == 1 && PECTIN_POINT_VERTEX == 2,
               "Metal vertex layout");

typedef struct {
    int8_t position, texture0, texture1, color;
    uint8_t transform;
} PectinMetalSources;

_Static_assert(sizeof(PectinMetalSources) == 5 && _Alignof(PectinMetalSources) == 1 &&
               offsetof(PectinMetalSources, position) == 0 && offsetof(PectinMetalSources, texture0) == 1 &&
               offsetof(PectinMetalSources, texture1) == 2 && offsetof(PectinMetalSources, color) == 3 &&
               offsetof(PectinMetalSources, transform) == 4, "Metal vertex sources");
_Static_assert(sizeof(PectinMetalRecord) == 16 && _Alignof(PectinMetalRecord) == 8 &&
               offsetof(PectinMetalRecord, offset) == 0 && offsetof(PectinMetalRecord, valid) == 8, "Metal encoder record");
_Static_assert(sizeof(PectinMetalStorage) == 16 && _Alignof(PectinMetalStorage) == 8 &&
               offsetof(PectinMetalStorage, bytes) == 0 && offsetof(PectinMetalStorage, capacity) == 8,
               "Metal inline allocation");

size_t pectin_metal_argument_offset(size_t base, size_t element, size_t stride, bool reflected);
// Client offsets can be unaligned. Lend a writable eight-byte field for this call.
enum { PECTIN_ARGUMENT_BYTES = 512, PECTIN_ARGUMENT_ALIGN = 8 };
void pectin_encode(uint8_t *field, uint64_t value);

// IDs cross the boundary between the argument encoder and compositor.
// The low word contains 20 generation bits and 12 slot bits. The tag and
// the treatment of zero in either field are part of the existing ABI.
enum { PECTIN_TEXTURE_SLOTS = 4096 };

typedef struct {
    uint64_t id;
    void *object;
} PectinTextureEntry;

typedef struct {
    uint32_t issued;
    PectinTextureEntry slots[PECTIN_TEXTURE_SLOTS];
} PectinTextureTable;

_Static_assert(sizeof(PectinTextureEntry) == 16 && _Alignof(PectinTextureEntry) == 8 &&
               offsetof(PectinTextureEntry, id) == 0 && offsetof(PectinTextureEntry, object) == 8, "Texture entry");
_Static_assert(sizeof(PectinTextureTable) == 65544 && _Alignof(PectinTextureTable) == 8 &&
               offsetof(PectinTextureTable, issued) == 0 && offsetof(PectinTextureTable, slots) == 8, "Texture table");

bool pectin_texture_candidate(uint64_t id);
// Hold the texture lock through each call and until any returned object has been retained.
uint64_t pectin_publish_texture(PectinTextureTable *table, void *object, uint64_t *id, uint32_t *slot);
void *pectin_find_texture(const PectinTextureTable *table, uint64_t id);
void pectin_retire_texture(PectinTextureTable *table, const void *object, uint64_t *id, uint32_t *slot);
// The source must be disjoint from the encoder's private slots. The
// optional compute slot and length are supplied together for slots 0..11.
void pectin_inline_copy(PectinInlineData *slot, const void *bytes, size_t length);
const uint8_t *pectin_inline_bytes(const PectinInlineData *slot);
bool pectin_metal_compute_bytes(PectinMetalStorage, size_t *active, uint8_t local[256], size_t *local_length,
                                const void *bytes, size_t length, bool window_server);
struct mfcs_buffer;
// Supply storage at setBytes time. A null storage binds an existing copy.
struct mfcs_buffer pectin_metal_inline_buffer(const void *bytes, size_t length, PectinMetalStorage *storage);

#ifdef __OBJC__
@class PectinV3DTexture;
bool pectin_is_cls(id object, const char *name);
void pectin_assign_retained(id *slot, id object, const char *name);

// Each bound slot owns a reference. Indirect resources are a separate
// ordered set used by the compositor when resolving an argument buffer.
enum {
    PECTIN_VERTEX_TEXTURES = 16,
    PECTIN_FRAGMENT_TEXTURES = 32,
    PECTIN_INDIRECT_TEXTURES = 32,
};
typedef struct {
    PectinV3DTexture *fragment[PECTIN_FRAGMENT_TEXTURES];
    PectinV3DTexture *vertex[PECTIN_VERTEX_TEXTURES];
    PectinV3DTexture *indirect[PECTIN_INDIRECT_TEXTURES];
    uint32_t indirect_count, fragment_mask;
} PectinEncoderTextures;
typedef enum { PECTIN_BIND_VERTEX, PECTIN_BIND_FRAGMENT } PectinTextureStage;
_Static_assert(sizeof(PectinEncoderTextures) == 648 && _Alignof(PectinEncoderTextures) == 8 &&
               offsetof(PectinEncoderTextures, fragment) == 0 && offsetof(PectinEncoderTextures, vertex) == 256 &&
               offsetof(PectinEncoderTextures, indirect) == 384 && offsetof(PectinEncoderTextures, indirect_count) == 640 &&
               offsetof(PectinEncoderTextures, fragment_mask) == 644 && sizeof(PectinTextureStage) == 4 &&
               PECTIN_BIND_VERTEX == 0 && PECTIN_BIND_FRAGMENT == 1, "Metal encoder texture slots");

void pectin_set_textures(PectinEncoderTextures *, PectinTextureStage, size_t first, size_t count, const id *textures);
void pectin_use_textures(PectinEncoderTextures *, const id *resources, size_t count);
void pectin_release_textures(const PectinEncoderTextures *);

// The encoder retains the reflected tree. All property readers are synchronous
// and return borrowed objects or copied values. A nil root selects fixed slots.
typedef struct {
    id list;
    size_t count;
} PectinMetalMembers;

typedef struct {
    id object;
    size_t index;
} PectinMetalMember;

// A selected member supplies its byte offset. An accepted array element
// supplies its byte stride. Width-only queries do not read either value.
typedef struct {
    size_t bytes;
    id structure, array;
} PectinMetalField;

typedef struct {
    PectinMetalMembers (*members)(id);
    PectinMetalMember (*member)(id, size_t);
    PectinMetalField (*field)(id);
    id (*structure)(id);
    id (*array)(id);
    id (*element_structure)(id);
    id (*element_array)(id);
    size_t (*length)(id);
    PectinMetalField (*element)(id);
} PectinMetalReflection;

_Static_assert(sizeof(PectinMetalMembers) == 16 && _Alignof(PectinMetalMembers) == 8 &&
               offsetof(PectinMetalMembers, list) == 0 && offsetof(PectinMetalMembers, count) == 8,
               "Metal reflected member list");
_Static_assert(sizeof(PectinMetalMember) == 16 && _Alignof(PectinMetalMember) == 8 &&
               offsetof(PectinMetalMember, object) == 0 && offsetof(PectinMetalMember, index) == 8,
               "Metal reflected member");
_Static_assert(sizeof(PectinMetalField) == 24 && _Alignof(PectinMetalField) == 8 &&
               offsetof(PectinMetalField, bytes) == 0 && offsetof(PectinMetalField, structure) == 8 &&
               offsetof(PectinMetalField, array) == 16, "Metal reflected field");
_Static_assert(sizeof(PectinMetalReflection) == 72 && _Alignof(PectinMetalReflection) == 8 &&
               offsetof(PectinMetalReflection, members) == 0 && offsetof(PectinMetalReflection, member) == 8 &&
               offsetof(PectinMetalReflection, field) == 16 && offsetof(PectinMetalReflection, structure) == 24 &&
               offsetof(PectinMetalReflection, array) == 32 && offsetof(PectinMetalReflection, element_structure) == 40 &&
               offsetof(PectinMetalReflection, element_array) == 48 && offsetof(PectinMetalReflection, length) == 56 &&
               offsetof(PectinMetalReflection, element) == 64, "Metal argument reflection");

PectinMetalRecord pectin_metal_argument_field(const PectinMetalReflection *, id root, size_t length, size_t base,
                                              size_t index, size_t size);
#endif
