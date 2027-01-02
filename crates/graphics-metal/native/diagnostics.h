#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

enum { PectinCompositorLog, PectinShellLog, PectinStubLog };
enum { PectinFullTrace, PectinBlurTrace, PectinShapeTrace };

void pectin_metal_record(uint32_t sink, const char *message);
bool pectin_metal_compositor_logging(void);
bool pectin_metal_shell_trace(void);
// Use the full buffer size for the trace gate and for flushing even a full frame.
// Only the variadic append site passes the unused tail.
bool pectin_metal_frame_trace(bool window_server, size_t remaining);
size_t pectin_metal_frame_written(size_t remaining, int requested);
uint32_t pectin_metal_trace_request(const char *text, long length);
bool pectin_metal_blur_consumer(uint64_t target, uint64_t first, uint64_t second);
