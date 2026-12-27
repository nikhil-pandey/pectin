/* Minimal xf86drm.h so Mesa's src/broadcom/common builds on Darwin.
 *
 * Mesa's v3d_util.h only needs drmIoctl() for the (optional) v3d_ioctl() helper. On macOS
 * there is no DRM device. During a probe, crates/graphics-v3d/src/device_ffi.rs forwards
 * DRM_IOCTL_V3D_GET_PARAM to the active backend. Other requests fail with ENOTTY.
 */
#ifndef METAL_FULL_COMPAT_XF86DRM_H
#define METAL_FULL_COMPAT_XF86DRM_H

#include <errno.h>

#ifdef __cplusplus
extern "C" {
#endif

int pectin_drm_ioctl(int fd, unsigned long request, void *arg);

static inline int
drmIoctl(int fd, unsigned long request, void *arg)
{
   return pectin_drm_ioctl(fd, request, arg);
}

#ifdef __cplusplus
}
#endif

#endif
