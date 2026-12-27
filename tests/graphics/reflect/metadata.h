// Supply the same borrowed LLVM values to the C and Rust readers without
// requiring the Apple toolchain or a host LLVM installation in Bazel.
#pragma once

#include <llvm-c/BitReader.h>

struct LLVMOpaqueValue {
    enum { STRING, INTEGER, NODE, FUNCTION, EXPR } kind;
    const char *name;
    long long number;
    LLVMValueRef *operands;
    unsigned count;
};

extern struct LLVMOpaqueModule {
    LLVMValueRef vertex, fragment, kernel, visible, constants;
    int live, eager_parse;
} module;

void check_cleanup(void);

#define COUNT(items) (sizeof(items) / sizeof((items)[0]))
#define TEXT(s) (&(struct LLVMOpaqueValue){.kind = STRING, .name = (s)})
#define INT(n) (&(struct LLVMOpaqueValue){.kind = INTEGER, .number = (n)})
#define FUNC(s) (&(struct LLVMOpaqueValue){.kind = FUNCTION, .name = (s)})
#define LIST(items) (&(struct LLVMOpaqueValue){.kind = NODE, .operands = (items), .count = COUNT(items)})
#define MD(...) LIST(((LLVMValueRef[]){__VA_ARGS__}))
