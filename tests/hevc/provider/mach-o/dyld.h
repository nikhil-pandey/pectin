#pragma once
#include <stdint.h>
struct mach_header { const char *name; };
typedef void (*image_callback)(const struct mach_header *, intptr_t);
void _dyld_register_func_for_add_image(image_callback);
