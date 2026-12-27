/* Mesa 26.3.2 compiler lifetime declarations, without generated NIR headers. */
#pragma once
#include "broadcom/common/v3d_device_info.h"
#include "mesa_compute.h"

struct v3d_compiler;
const struct v3d_compiler *v3d_compiler_init(const struct v3d_device_info *, uint32_t);
void v3d_compiler_free(const struct v3d_compiler *);
