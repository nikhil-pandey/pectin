// Use the target SDK on macOS and the software test declarations on Linux.
#include <VideoToolbox/VideoToolbox.h>
#include <pthread.h>
#include <stddef.h>
#include <sys/time.h>
#include <time.h>

#define LAYOUT(type, bytes) _Static_assert(sizeof(type) == bytes && _Alignof(type) == 4, #type)
#define FIELD(type, name, offset) _Static_assert(offsetof(type, name) == offset, #type "." #name)

_Static_assert(kVTDecodeFrame_EnableAsynchronousDecompression == 1 &&
               kVTDecodeFrame_DoNotOutputFrame == 2 && kVTVideoDecoderMalfunctionErr == -12911, "VideoToolbox values");
_Static_assert(kCMTimeFlags_Valid == 1 && kCMAttachmentMode_ShouldPropagate == 1 &&
               kCMBlockBufferCustomBlockSourceVersion == 0, "CoreMedia values");
_Static_assert(sizeof(CMItemCount) == 8 && sizeof(VTDecodeInfoFlags) == 4 && sizeof(OSStatus) == 4, "scalar sizes");
LAYOUT(CMTime, 24);
FIELD(CMTime, value, 0);
FIELD(CMTime, timescale, 8);
FIELD(CMTime, flags, 12);
FIELD(CMTime, epoch, 16);
LAYOUT(CMSampleTimingInfo, 72);
FIELD(CMSampleTimingInfo, duration, 0);
FIELD(CMSampleTimingInfo, presentationTimeStamp, 24);
FIELD(CMSampleTimingInfo, decodeTimeStamp, 48);
LAYOUT(VTDecompressionOutputCallbackRecord, 16);
FIELD(VTDecompressionOutputCallbackRecord, decompressionOutputCallback, 0);
FIELD(VTDecompressionOutputCallbackRecord, decompressionOutputRefCon, 8);
LAYOUT(CMBlockBufferCustomBlockSource, 28);
FIELD(CMBlockBufferCustomBlockSource, version, 0);
FIELD(CMBlockBufferCustomBlockSource, AllocateBlock, 4);
FIELD(CMBlockBufferCustomBlockSource, FreeBlock, 12);
FIELD(CMBlockBufferCustomBlockSource, refCon, 20);

_Static_assert(sizeof(pthread_mutex_t) <= 64 && _Alignof(pthread_mutex_t) <= 8, "mutex storage");
// Lend the target's exact initializer bytes to the Rust comparison.
static const pthread_mutex_t initial = PTHREAD_MUTEX_INITIALIZER;
__attribute__((visibility("hidden")))
const struct {
    const void *bytes;
    size_t length;
} software_mutex_initializer = {&initial, sizeof(initial)};

_Static_assert(sizeof(pthread_cond_t) <= 48 && _Alignof(pthread_cond_t) <= 8, "condition storage");
_Static_assert(sizeof(struct timeval) == 16 && sizeof(struct timespec) == 16, "clock sizes");
FIELD(struct timeval, tv_sec, 0);
FIELD(struct timeval, tv_usec, 8);
FIELD(struct timespec, tv_sec, 0);
FIELD(struct timespec, tv_nsec, 8);
#ifdef __APPLE__
_Static_assert(sizeof(pthread_key_t) == 8 && sizeof(suseconds_t) == 4, "Darwin key and clock widths");
#else
_Static_assert(sizeof(pthread_key_t) == 4 && sizeof(suseconds_t) == 8, "Linux key and clock widths");
#endif

_Static_assert(sizeof(pthread_attr_t) <= 64 && _Alignof(pthread_attr_t) <= 8, "pthread attributes");
_Static_assert(sizeof(pthread_t) == 8, "thread identity");
#ifdef __APPLE__
_Static_assert(PTHREAD_CREATE_DETACHED == 2 && QOS_CLASS_USER_INITIATED == 0x19 && CLOCK_UPTIME_RAW == 8, "Darwin");
#else
_Static_assert(PTHREAD_CREATE_DETACHED == 1 && CLOCK_MONOTONIC == 1, "Linux");
#endif
