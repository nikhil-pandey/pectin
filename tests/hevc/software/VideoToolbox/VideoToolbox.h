// Linux layout assertions and shared types for the provider fixture.
// On macOS the Rust layout generator checks these assumptions against the SDK.
#pragma once
#include <stddef.h>
#include <stdint.h>

typedef int32_t OSStatus;
typedef uint32_t VTDecodeInfoFlags;
typedef ptrdiff_t CMItemCount;
typedef void *CVImageBufferRef;
typedef const void *CFTypeRef;
typedef CFTypeRef CFDictionaryRef, CFStringRef, CMVideoFormatDescriptionRef, CMSampleBufferRef;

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
