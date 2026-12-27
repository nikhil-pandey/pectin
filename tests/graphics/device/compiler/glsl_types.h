/* Only the singleton lifetime is exercised by the device probe. */
#pragma once
void glsl_type_singleton_init_or_ref(void);
void glsl_type_singleton_decref(void);
