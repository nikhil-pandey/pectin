// Expose the policy shared with EL1 and the platform's stdio macros to Rust.
#include "kernel/translation/a76.h"
#include <stdio.h>

uint32_t a76_kernel_instruction(uint32_t word) {
    return a76_instruction(word, kernel_image);
}

size_t a76_read(void *data, size_t bytes) { return fread(data, 1, bytes, stdin); }
size_t a76_write(const void *data, size_t bytes) { return fwrite(data, 1, bytes, stdout); }
int a76_input_error(void) { return ferror(stdin); }
int a76_flush(void) { return fflush(stdout); }
