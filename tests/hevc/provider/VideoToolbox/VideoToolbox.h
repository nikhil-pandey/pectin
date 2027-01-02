// Stand-ins for the provider adapter in the isolated host workload.
// The production build validates the constants in provider_spi.c.
#pragma once
#include "tests/hevc/software/VideoToolbox/VideoToolbox.h"

typedef uint8_t Boolean;
typedef uint32_t VTDecodeFrameFlags;
typedef uint64_t CMBaseClassVersion;
typedef CFTypeRef CFAllocatorRef;
#define CFSTR(s) ((const void *)(s))
enum {
    kCFNumberIntType = 9,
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
