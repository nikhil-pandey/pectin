// Native comparisons called from graphics-air/src/llvm/ir/workload.rs.
#include <llvm-c/BitReader.h>
#include <llvm-c/Core.h>
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define PECTIN_AIR_POINTER_TEST
#include "graphics/compiler/air_analysis.h"
#include "analysis_reference.inc"
#include "texture_parity.inc"
