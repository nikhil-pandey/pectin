// The reflection objects that Metal returns with a pipeline, made of its own classes. The shader functions'
// AIR has the names, slots and types (air_reflect.h). SceneKit binds its buffers by them.
#pragma once
#include "air_reflect.h"

enum { REFLECT_BY_VALUE = 22 };  // the binding type of an OpenCL kernel's argument that is not a pointer
enum { REFLECT_OPTIONS = 1 | 2 | 4 };  // MTLPipelineOptionBindingInfo, BufferTypeInfo and FailOnBinaryArchiveMiss. Metal does the same for all.

@interface NSObject (PectinReflection)
- (unsigned char)bitcodeType;
- (id)pluginData;
- (float)sampleCoverage;
- (id)initWithDataType:(NSUInteger)type;
- (id)initWithMembers:(id *)members count:(NSUInteger)count typeName:(NSString *)name;
- (id)initWithName:(NSString *)name offset:(NSUInteger)offset dataType:(NSUInteger)type pixelFormat:(NSUInteger)format
           aluType:(NSUInteger)alu indirectArgumentIndex:(NSUInteger)index render_target:(NSUInteger)target
raster_order_group:(NSUInteger)group details:(id)details;
- (id)initWithArrayLength:(NSUInteger)length elementType:(NSUInteger)type stride:(NSUInteger)stride
              pixelFormat:(NSUInteger)format aluType:(NSUInteger)alu details:(id)details;
- (id)initWithDataType:(NSUInteger)type textureType:(NSUInteger)texture access:(NSUInteger)access isDepthTexture:(BOOL)depth;
- (id)initWithElementType:(NSUInteger)type elementTypeDescription:(id)element access:(NSUInteger)access
                alignment:(NSUInteger)align dataSize:(NSUInteger)size elementIsIndirectArgumentBuffer:(BOOL)argument
         isConstantBuffer:(BOOL)constant;
- (id)initWithName:(NSString *)name type:(NSUInteger)type access:(NSUInteger)access index:(NSUInteger)index
            active:(BOOL)active arrayLength:(NSUInteger)length;
- (id)initWithName:(NSString *)name type:(NSUInteger)type access:(NSUInteger)access isActive:(BOOL)active
     locationIndex:(NSUInteger)index arraySize:(NSUInteger)count dataType:(NSUInteger)data
       pixelFormat:(NSUInteger)format aluType:(NSUInteger)alu isConstantBuffer:(BOOL)constant
          dataSize:(NSUInteger)size alignment:(NSUInteger)align;
- (id)initWithName:(NSString *)name access:(NSUInteger)access isActive:(BOOL)active locationIndex:(NSUInteger)index
         arraySize:(NSUInteger)count dataType:(NSUInteger)data textureType:(NSUInteger)type isDepthTexture:(BOOL)depth;
- (id)initWithName:(NSString *)name type:(NSUInteger)type access:(NSUInteger)access isActive:(BOOL)active
     locationIndex:(NSUInteger)index arraySize:(NSUInteger)count dataType:(NSUInteger)data
          dataSize:(NSUInteger)size alignment:(NSUInteger)align;
- (void)setArgumentIndexStride:(NSUInteger)stride;
- (void)setStructType:(id)type doRetain:(BOOL)retain;
- (void)setIsArgument:(BOOL)argument;
- (void)setVertexDescriptorBuffer:(BOOL)buffer;
@end

static id rv_function_air(id function) {
    const PectinMetalAirSelectors selectors = {
        @selector(respondsToSelector:), @selector(bitcodeData), @selector(bitcodeType), @selector(pluginData),
        @selector(bytes), @selector(length), @selector(dataWithBytes:length:),
    };
    return pectin_metal_function_air(function, &selectors);
}

typedef struct objc_ivar *Ivar;
extern Ivar class_getInstanceVariable(Class cls, const char *name);
extern void object_setIvar(id object, Ivar ivar, id value);
extern Class object_getClass(id object);
extern ptrdiff_t ivar_getOffset(Ivar ivar);

static NSString *reflect_string(const char *text) {
    NSString *string = [NSString stringWithUTF8String:text];
    return string ? string : @"";
}

#include "../../crates/graphics-air/native/metal_reflection.h"

static void reflect_number(id reflection, const char *ivar, uint64_t value, size_t size);

static id reflect_vertex(id descriptor) { return [descriptor vertexDescriptor]; }

static PectinAirAttribute reflect_attribute(id vertex, uint32_t index) {
    id attribute = [[vertex attributes] objectAtIndexedSubscript:index];
    const NSUInteger slot = [attribute bufferIndex];
    return (PectinAirAttribute){slot, [attribute format] != 0};
}

static void reflect_vertex_buffer(id vertex, id list, uint32_t slot, uint32_t number, bool active) {
    char name[32];
    snprintf(name, sizeof name, "vertexBuffer.%u", number);
    id binding = [[objc_getClass("MTLBufferBindingInternal") alloc] initWithName:reflect_string(name) type:0 access:0
        isActive:active locationIndex:slot arraySize:1 dataType:1 pixelFormat:0 aluType:0 isConstantBuffer:NO
        dataSize:[[[vertex layouts] objectAtIndexedSubscript:slot] stride] alignment:4];
    [binding setVertexDescriptorBuffer:YES];
    [list addObject:binding];
    [binding release];
}

static id reflect_member(const struct mf_air_member *member, id details) {
    return [[objc_getClass("MTLStructMemberInternal") alloc]
        initWithName:reflect_string(member->name) offset:member->offset dataType:member->type.data_type pixelFormat:0
        aluType:0 indirectArgumentIndex:member->id render_target:0 raster_order_group:0 details:details];
}

static id reflect_structure(const struct mf_air_type *type, id *members) {
    return [[objc_getClass("MTLStructTypeInternal") alloc] initWithMembers:members count:type->member_count
                                                                 typeName:reflect_string(type->name)];
}

static id reflect_texture(const struct mf_air_type *type) {
    return [[objc_getClass("MTLTextureReferenceTypeInternal") alloc] initWithDataType:type->texel_type
        textureType:type->texture_type access:type->access isDepthTexture:type->depth != 0];
}

static id reflect_pointer(const struct mf_air_type *type, id element) {
    return [[objc_getClass("MTLPointerTypeInternal") alloc] initWithElementType:type->element_type
        elementTypeDescription:element access:type->access alignment:type->align dataSize:type->size
        elementIsIndirectArgumentBuffer:type->argument_buffer != 0 isConstantBuffer:type->constant != 0];
}

static id reflect_array(const struct mf_air_type *type, id element) {
    return [[objc_getClass("MTLArrayTypeInternal") alloc] initWithArrayLength:type->length elementType:type->element_type
        stride:type->stride pixelFormat:0 aluType:0 details:element];
}

static void reflect_stride(id array, uint32_t stride) { [array setArgumentIndexStride:stride]; }

static id reflect_buffer(const struct mf_air_binding *b, uint32_t index, uint32_t kind) {
    NSString *name = reflect_string(b->name);
    return [[objc_getClass("MTLBufferBindingInternal") alloc] initWithName:name
        type:kind access:b->access isActive:b->used != 0 locationIndex:index arraySize:b->count dataType:b->type.data_type
        pixelFormat:0 aluType:0 isConstantBuffer:b->constant != 0 dataSize:b->size alignment:b->align];
}

static id reflect_memory(const struct mf_air_binding *b) {
    NSString *name = reflect_string(b->name);
    return [[objc_getClass("MTLThreadgroupMemoryBindingInternal") alloc] initWithName:name type:1 access:b->access
        isActive:b->used != 0 locationIndex:b->index arraySize:b->count dataType:b->type.data_type
        dataSize:b->size alignment:b->align];
}

static id reflect_texture_binding(const struct mf_air_binding *b) {
    NSString *name = reflect_string(b->name);
    return [[objc_getClass("MTLTextureBindingInternal") alloc] initWithName:name access:b->access isActive:b->used != 0
        locationIndex:b->index arraySize:b->count dataType:b->type.texel_type textureType:b->type.texture_type
        isDepthTexture:b->type.depth != 0];
}

static id reflect_sampler(const struct mf_air_binding *b) {
    NSString *name = reflect_string(b->name);
    return [[objc_getClass("MTLBindingInternal") alloc] initWithName:name type:3 access:b->access index:b->index
        active:b->used != 0 arrayLength:b->count];
}

static void reflect_attach(id binding, id type) { [binding setStructType:type doRetain:YES]; }
static void reflect_append(id list, id binding) {
    [binding setIsArgument:YES];
    [list addObject:binding];
}
static void reflect_release(id object) { [object release]; }
static size_t reflect_count(id list) { return [list count]; }
static id reflect_binding_at(id list, size_t index) { return [list objectAtIndexedSubscript:index]; }
static size_t reflect_kind(id binding) { return [binding type]; }
static void reflect_by_value(id binding) { reflect_number(binding, "_type", 0, sizeof(uint64_t)); }

static void reflect_insert(id list, const char *name, uint32_t index, bool write, bool active,
                           uint32_t data, uint32_t bytes) {
    id binding = [[objc_getClass("MTLBufferBindingInternal") alloc] initWithName:reflect_string(name) type:0
        access:write isActive:active locationIndex:index arraySize:1 dataType:data
        pixelFormat:0 aluType:0 isConstantBuffer:NO dataSize:bytes alignment:bytes];
    [binding setIsArgument:YES];
    [list insertObject:binding atIndex:index];
    [binding release];
}

static BOOL reflect_function(id function, id descriptor, id list, BOOL opencl) {
    static const PectinAirMetal callbacks = {
        .vertex = reflect_vertex, .attribute = reflect_attribute, .vertex_buffer = reflect_vertex_buffer,
        .member = reflect_member, .structure = reflect_structure, .texture = reflect_texture,
        .pointer = reflect_pointer, .array = reflect_array, .stride = reflect_stride,
        .buffer = reflect_buffer, .memory = reflect_memory, .texture_binding = reflect_texture_binding,
        .sampler = reflect_sampler, .attach = reflect_attach, .append = reflect_append, .release = reflect_release,
        .count = reflect_count, .binding = reflect_binding_at, .kind = reflect_kind, .by_value = reflect_by_value,
        .insert = reflect_insert,
    };
    id bitcode = rv_function_air(function);
    if (!bitcode) return NO;
    NSString *name = [function name];
    return pectin_air_metal_reflect([bitcode bytes], [bitcode length], name ? [name UTF8String] : NULL,
                                    descriptor, list, opencl != NO, &callbacks);
}

// The object owns the list from here on.
static void reflect_store(id reflection, const char *ivar, id list) {
    object_setIvar(reflection, class_getInstanceVariable(object_getClass(reflection), ivar), [list copy]);
}

static void reflect_number(id reflection, const char *ivar, uint64_t value, size_t size) {
    Ivar field = class_getInstanceVariable(object_getClass(reflection), ivar);
    if (field) memcpy((uint8_t *)(void *)reflection + ivar_getOffset(field), &value, size);
}

// Autoreleased, like Metal's. nil without options, and if a function has no AIR.
static id reflect_render_pipeline(id descriptor, NSUInteger options) {
    if (!(options & REFLECT_OPTIONS)) return nil;
    id vertex = [descriptor vertexFunction], fragment = [descriptor fragmentFunction];
    id vertex_list = [objc_getClass("NSMutableArray") array], fragment_list = [objc_getClass("NSMutableArray") array];
    if (!vertex || !reflect_function(vertex, descriptor, vertex_list, 0) ||
        (fragment && !reflect_function(fragment, nil, fragment_list, 0)))
        return nil;
    id reflection = [[objc_getClass("MTLRenderPipelineReflectionInternal") alloc] init];
    if (!reflection) return nil;
    reflect_store(reflection, "_vertexBindings", vertex_list);
    reflect_store(reflection, "_vertexArguments", vertex_list);
    reflect_store(reflection, "_fragmentBindings", fragment_list);
    reflect_store(reflection, "_fragmentArguments", fragment_list);
    reflect_number(reflection, "_printStyle", 1 | 2, sizeof(uint64_t));  // -description shows both functions
    reflect_number(reflection, "_traceBufferIndex", UINT32_MAX, sizeof(uint32_t));  // none
    return [reflection autorelease];
}

// -[MTLFunction reflectionWithOptions:], which Apple's OpenCL reads a kernel's arguments from. Autoreleased
static id reflect_arguments(id function) {
    id list = [objc_getClass("NSMutableArray") array];
    if (!reflect_function(function, nil, list, 0)) return nil;
    id reflection = [[objc_getClass("MTLFunctionReflectionInternal") alloc] init];
    if (!reflection) return nil;
    reflect_store(reflection, "_bindings", list);
    reflect_store(reflection, "_arguments", list);
    return [reflection autorelease];
}

static id reflect_compute_pipeline(id function, NSUInteger options, BOOL opencl) {
    if (!function || !(options & REFLECT_OPTIONS)) return nil;
    id list = [objc_getClass("NSMutableArray") array];
    if (!reflect_function(function, nil, list, opencl)) return nil;
    id reflection = [[objc_getClass("MTLComputePipelineReflectionInternal") alloc] init];
    if (!reflection) return nil;
    reflect_store(reflection, "_bindings", list);
    reflect_store(reflection, "_arguments", list);
    reflect_number(reflection, "_traceBufferIndex", UINT32_MAX, sizeof(uint32_t));
    return [reflection autorelease];
}
