#pragma once
#include <stdint.h>
#include "rounding.h"

// Scalar SSE instructions of x86_64 programs (Rosetta 2).
//
// Rosetta translates ADDSD, MINSS, CMPLTSD and similar into one scalar Arm instruction each and relies on
// a mode of Apple cores in which these keep the upper part of the register and treat NaN and zero as x86
// does. The Cortex-A76 has no such mode. crates/rosetta-hook replaces them with ordinary instructions.
// NaN results, and code that leaves no register free, use undefined instructions with the same registers,
// handled by crates/kernel-el1/src/float.rs. From Project Malum (Cam396).
//
//   Arm                                             changed
//   FMUL FDIV FADD FSUB FMAX FMIN                   bit 31 set
//   FSQRT FCVT FRINTN/P/M/Z/A/X/I, Rd == Rn         bit 31 set
//   FCMEQ, scalar, Rd == Rm                         bit 23 set
//   FCMGE FCMGT, scalar, Rd == Rm                   bit 29 clear, bit 11 set

enum x86_operation {  // positions in the table of x86_float.S
    X86Mul, X86Div, X86Add, X86Sub, X86Max, X86Min,
    X86Unary = 8,         // plus the instruction's opcode field, 3 to 15
    X86Equal = 24, X86GreaterEqual, X86Greater, X86None
};

// Vd, Vn and Vm of the instruction. The result replaces vd.
struct float_operands { uint64_t vd[2], vn[2], vm[2]; };
