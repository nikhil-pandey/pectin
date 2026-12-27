// The C part of fast_path.S, which JavaScript and Rosetta use often. el1.py compiles it for speed.
#include "saved_state.h"
#include "x86_float.h"

uint32_t platform_float(uint32_t w, struct float_operands *operands, uint32_t fpcr) {
    return float_registers(w, operands, fpcr, is_translated(current_thread()));
}
