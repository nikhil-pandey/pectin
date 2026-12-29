// Expose the platform's standard stream macros to Rust.
#include <stdio.h>

size_t a76_read(void *data, size_t bytes) { return fread(data, 1, bytes, stdin); }
size_t a76_write(const void *data, size_t bytes) { return fwrite(data, 1, bytes, stdout); }
int a76_input_error(void) { return ferror(stdin); }
int a76_flush(void) { return fflush(stdout); }
