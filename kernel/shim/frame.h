#pragma once

// AArch64 call boundaries require a 16-byte aligned SP.
#define FRAME_PC     (31 * 8)
#define FRAME_PSTATE (FRAME_PC + 8)
#define FRAME_SIZE   ((FRAME_PSTATE + 8 + 15) & ~15)
