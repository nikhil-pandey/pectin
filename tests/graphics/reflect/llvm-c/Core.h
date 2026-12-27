// Minimal LLVM C interface for the scripted AIR metadata in metadata.c.
#pragma once

#include <stddef.h>

typedef struct LLVMOpaqueContext *LLVMContextRef;
typedef struct LLVMOpaqueMemoryBuffer *LLVMMemoryBufferRef;
typedef struct LLVMOpaqueModule *LLVMModuleRef;
typedef struct LLVMOpaqueValue *LLVMValueRef;

LLVMContextRef LLVMContextCreate(void);
void LLVMContextDispose(LLVMContextRef);
LLVMMemoryBufferRef LLVMCreateMemoryBufferWithMemoryRangeCopy(const char *, size_t, const char *);
void LLVMDisposeMemoryBuffer(LLVMMemoryBufferRef);
void LLVMDisposeModule(LLVMModuleRef);
unsigned LLVMGetNamedMetadataNumOperands(LLVMModuleRef, const char *);
void LLVMGetNamedMetadataOperands(LLVMModuleRef, const char *, LLVMValueRef *);
LLVMValueRef LLVMIsAMDNode(LLVMValueRef);
unsigned LLVMGetMDNodeNumOperands(LLVMValueRef);
void LLVMGetMDNodeOperands(LLVMValueRef, LLVMValueRef *);
LLVMValueRef LLVMIsAMDString(LLVMValueRef);
const char *LLVMGetMDString(LLVMValueRef, unsigned *);
LLVMValueRef LLVMIsAConstantInt(LLVMValueRef);
long long LLVMConstIntGetSExtValue(LLVMValueRef);
LLVMValueRef LLVMIsAConstantExpr(LLVMValueRef);
LLVMValueRef LLVMGetOperand(LLVMValueRef, unsigned);
LLVMValueRef LLVMIsAFunction(LLVMValueRef);
const char *LLVMGetValueName2(LLVMValueRef, size_t *);
