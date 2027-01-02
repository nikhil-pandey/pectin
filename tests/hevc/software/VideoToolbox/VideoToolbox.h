// Linux layout assertions and shared types for the provider fixture.
// On macOS software_layout.c checks these assumptions against the SDK.
#pragma once
#include <CoreFoundation/CoreFoundation.h>
#include <stdint.h>

typedef int32_t OSStatus;
typedef uint32_t VTDecodeInfoFlags;
typedef ptrdiff_t CMItemCount;
typedef void *CVImageBufferRef;
typedef CFTypeRef CMVideoFormatDescriptionRef;
typedef CFTypeRef CMSampleBufferRef;
typedef CFTypeRef CMBlockBufferRef;

enum {
    kVTDecodeFrame_EnableAsynchronousDecompression = 1,
    kVTDecodeFrame_DoNotOutputFrame = 2,
    kVTVideoDecoderMalfunctionErr = -12911,
    kCMBlockBufferCustomBlockSourceVersion = 0,
    kCMTimeFlags_Valid = 1,
    kCMAttachmentMode_ShouldPropagate = 1,
};

#pragma pack(push, 4)
typedef struct {
    int64_t value;
    int32_t timescale;
    uint32_t flags;
    int64_t epoch;
} CMTime;
typedef struct {
    CMTime duration, presentationTimeStamp, decodeTimeStamp;
} CMSampleTimingInfo;
typedef struct {
    void (*decompressionOutputCallback)(void *, void *, OSStatus, VTDecodeInfoFlags, CVImageBufferRef, CMTime, CMTime);
    void *decompressionOutputRefCon;
} VTDecompressionOutputCallbackRecord;
typedef struct {
    uint32_t version;
    void *(*AllocateBlock)(void *, size_t);
    void (*FreeBlock)(void *, void *, size_t);
    void *refCon;
} CMBlockBufferCustomBlockSource;
#pragma pack(pop)

extern const CFStringRef kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder;
extern const CFStringRef kCMSampleBufferAttachmentKey_ResetDecoderBeforeDecoding;
