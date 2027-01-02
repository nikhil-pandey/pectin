#pragma once
#include <stdint.h>

// FEAT_FCMA and FEAT_FHM, which the Cortex-A76 lacks and Apple's libBLAS uses without a check.
// From Project Malum (Cam396).
//
//   FCMLA, vector                  0x2e00c400   bits 12:11 rotation
//   FCMLA, by element              0x2f001000   bits 14:13 rotation, bits 11 and 21 index
//   FCADD                          0x2e00e400   bit 12 rotation by 270 degrees instead of 90
//   FMLAL FMLSL, vector            0x0e20ec00   bit 23 subtract
//   FMLAL2 FMLSL2, vector          0x2e20cc00   bit 23 subtract
//   FMLAL FMLSL, by element        0x0f800000   bit 14 subtract, bits 11, 21 and 20 index
//   FMLAL2 FMLSL2, by element      0x2f808000   the same
//   All                            bit 30 Q. FCMLA and FCADD: bits 23:22 element size, 1 half to 3 double
//
// Integer code arranges the operands. One FADD or FMLA with the program's FPCR does the arithmetic, so NaN,
// rounding and flags need no code.

enum vector_operation { VectorMultiplyAdd, VectorAdd };

enum complex_operation { ComplexNone, ComplexMultiply, ComplexMultiplyElement, ComplexAdd, WidenMultiply,
                         WidenMultiplyElement };
