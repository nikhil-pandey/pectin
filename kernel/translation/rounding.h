#pragma once

// Native result codes checked against fast_path.S and the Rust EL1 shim.
// FRINT behavior derives from Project Malum (Cam396).
#define FPSR_IOC 0x01u
#define FPSR_IXC 0x10u

// Results of round_registers. Bits 15:8 are the FPSR flags to add, bit 16 is the new Z flag for ROUNDED_TO_WREG.
#define ROUNDED_NONE    0u  // another instruction, v unchanged
#define ROUNDED_TO_VREG 1u  // v is the new Vd
#define ROUNDED_TO_WREG 2u  // v[0] is the new Xd, NZCV becomes 0Z00
