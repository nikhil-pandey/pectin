#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#import <objc/runtime.h>
#include <assert.h>
#include <dlfcn.h>
#include "../../crates/graphics-metal/native/encoder.h"

typedef id<MTLRenderCommandEncoder> Encoder;
void pectin_test_inline(Encoder, const PectinInlineData *vertex, const PectinInlineData *fragment);

void pectin_test_set_vertex(Encoder pass, const uint8_t *bytes, size_t length, size_t index) {
    [pass setVertexBytes:bytes length:length atIndex:index];
}

void pectin_test_set_fragment(Encoder pass, const uint8_t *bytes, size_t length, size_t index) {
    [pass setFragmentBytes:bytes length:length atIndex:index];
}

void pectin_test_clear_vertex(Encoder pass, size_t index) {
    [pass setVertexBuffer:nil offset:0 atIndex:index];
}

void pectin_test_clear_fragment(Encoder pass, size_t index) {
    [pass setFragmentBuffer:nil offset:0 atIndex:index];
}

static void *slots(id pass, const char *name) {
    Ivar ivar = class_getInstanceVariable(object_getClass(pass), name);
    assert(ivar);
    return (uint8_t *)(__bridge void *)pass + ivar_getOffset(ivar);
}

int main(int argc, char **argv) {
    @autoreleasepool {
        assert(argc == 2 && dlopen(argv[1], RTLD_NOW));
        id<MTLRenderCommandEncoder> pass = class_createInstance(objc_getClass("PectinV3DRenderCommandEncoder"), 0);
        pectin_test_inline(pass, slots(pass, "_vertexData"), slots(pass, "_fragmentData"));
    }
}
