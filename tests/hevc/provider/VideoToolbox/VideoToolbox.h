// Declarations used by the C provider on hosts without an Apple SDK.
// The production build validates the constants in provider_spi.c.
#pragma once
#include "tests/hevc/software/VideoToolbox/VideoToolbox.h"
#include <stdlib.h>

typedef uint8_t Boolean;
typedef uint32_t FourCharCode, OSType, VTDecodeFrameFlags;
typedef uint64_t CMBaseClassVersion;
typedef CFTypeRef CFAllocatorRef, CFDataRef, CFNumberRef, CMFormatDescriptionRef;
typedef void *CVPixelBufferPoolRef, *CVPixelBufferRef;
#define CFSTR(s) ((const void *)(s))
enum {
    noErr = 0, kCFNumberIntType = 9,
    kVTPropertyNotSupportedErr = -12900, kVTParameterErr = -12902,
    kVTInvalidSessionErr = -12903, kVTAllocationFailedErr = -12904,
    kVTVideoDecoderBadDataErr = -12909, kVTVideoDecoderUnsupportedDataFormatErr = -12910,
    kVTVideoDecoderReferenceMissingErr = -17694,
    kVTDecodeFrame_1xRealTimePlayback = 4, kVTDecodeInfo_Asynchronous = 1,
    kVTDecodeInfo_FrameDropped = 2, kVTDecodeInfo_SkippedLeadingFrameDropped = 8,
    kCMTimeFlags_ImpliedValueFlagsMask = 28, kCMVideoCodecType_HEVC = 'hvc1',
    kCVPixelBufferLock_ReadOnly = 1,
    kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange = '420v',
    kCVPixelFormatType_420YpCbCr8BiPlanarFullRange = '420f',
    kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange = 'x420',
    kCVPixelFormatType_420YpCbCr10BiPlanarFullRange = 'xf20',
};

extern const CFStringRef kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey;
extern const CFStringRef kCVPixelBufferHeightKey, kCVPixelBufferIOSurfacePropertiesKey;
extern const CFStringRef kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms;
extern const CFStringRef kCMFormatDescriptionExtension_ContainsAlphaChannel;

size_t CFGetTypeID(CFTypeRef);
size_t CFDictionaryGetTypeID(void);
Boolean CFDictionaryContainsKey(CFDictionaryRef, CFStringRef);
CFTypeRef CFDictionaryGetValue(CFDictionaryRef, CFStringRef);
size_t CFArrayGetTypeID(void);
ptrdiff_t CFArrayGetCount(CFTypeRef);
CFTypeRef CFArrayGetValueAtIndex(CFTypeRef, ptrdiff_t);
size_t CFDataGetTypeID(void);
const uint8_t *CFDataGetBytePtr(CFDataRef);
ptrdiff_t CFDataGetLength(CFDataRef);
CFNumberRef CFNumberCreate(CFAllocatorRef, ptrdiff_t, const int *);
Boolean CFEqual(CFTypeRef, CFTypeRef);

CFTypeRef CMFormatDescriptionGetExtension(CMFormatDescriptionRef, CFStringRef);
FourCharCode CMFormatDescriptionGetMediaSubType(CMFormatDescriptionRef);
Boolean CMFormatDescriptionEqual(CMFormatDescriptionRef, CMFormatDescriptionRef);
CMBlockBufferRef CMSampleBufferGetDataBuffer(CMSampleBufferRef);
CMFormatDescriptionRef CMSampleBufferGetFormatDescription(CMSampleBufferRef);
ptrdiff_t CMSampleBufferGetNumSamples(CMSampleBufferRef);
CMTime CMSampleBufferGetPresentationTimeStamp(CMSampleBufferRef);
CFTypeRef CMGetAttachment(CFTypeRef, CFStringRef, uint32_t *);
OSStatus CMBlockBufferGetDataPointer(CMBlockBufferRef, size_t, size_t *, size_t *, char **);
size_t CMBlockBufferGetDataLength(CMBlockBufferRef);
OSStatus CMBlockBufferCopyDataBytes(CMBlockBufferRef, size_t, size_t, void *);
OSStatus CVPixelBufferPoolCreatePixelBuffer(CFAllocatorRef, CVPixelBufferPoolRef, CVPixelBufferRef *);
CFDictionaryRef CVPixelBufferPoolGetPixelBufferAttributes(CVPixelBufferPoolRef);
OSStatus CVPixelBufferLockBaseAddress(CVPixelBufferRef, uint64_t);
OSStatus CVPixelBufferUnlockBaseAddress(CVPixelBufferRef, uint64_t);
void *CVPixelBufferGetBaseAddressOfPlane(CVPixelBufferRef, size_t);
size_t CVPixelBufferGetBytesPerRowOfPlane(CVPixelBufferRef, size_t);
OSType CVPixelBufferGetPixelFormatType(CVPixelBufferRef);
size_t CVPixelBufferGetWidth(CVPixelBufferRef);
size_t CVPixelBufferGetHeight(CVPixelBufferRef);
void CVBufferRemoveAllAttachments(CVPixelBufferRef);
