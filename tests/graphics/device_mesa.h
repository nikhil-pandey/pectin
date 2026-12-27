#pragma once

#include "mfv3d.h"

struct compiler_state {
   bool reject;
   unsigned refs, inits, frees, cache_frees;
   const struct v3d_device_info *info;
};

extern struct compiler_state compiler_state;
