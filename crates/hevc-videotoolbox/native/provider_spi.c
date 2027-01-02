// Clang verifies the SDK and WebKit layouts and supplies CFSTR literals,
// the os_log format and the load-time reference to the Rust static archive.
#include <VideoToolbox/VideoToolbox.h>
#include <dlfcn.h>
#include <os/log.h>
#include <stddef.h>

typedef struct CMBaseProtocolVTable CMBaseProtocolVTable;
typedef struct CMBaseProtocolTable CMBaseProtocolTable;
#include <VTVideoDecoderSPI.h>

_Static_assert(sizeof(CMBaseClassVersion) == 8 && offsetof(CMBaseClass, derivedStorageSize) == 8 &&
               offsetof(CMBaseClass, invalidate) == 24, "base layout");
_Static_assert(offsetof(VTVideoDecoderClass, startSession) == 8 &&
               offsetof(VTVideoDecoderClass, finishDelayedFrames) == 56, "class layout");
_Static_assert(kVTPropertyNotSupportedErr == -12900 && kVTParameterErr == -12902 &&
               kVTInvalidSessionErr == -12903 && kVTAllocationFailedErr == -12904 &&
               kVTVideoDecoderBadDataErr == -12909 && kVTVideoDecoderUnsupportedDataFormatErr == -12910 &&
               kVTVideoDecoderMalfunctionErr == -12911 && kVTVideoDecoderReferenceMissingErr == -17694, "status codes");
_Static_assert(kVTDecodeInfo_Asynchronous == 1 && kVTDecodeInfo_FrameDropped == 2 &&
               kVTDecodeInfo_SkippedLeadingFrameDropped == 8, "output flags");
_Static_assert(kVTDecodeFrame_EnableAsynchronousDecompression == 1 && kVTDecodeFrame_DoNotOutputFrame == 2 &&
               kVTDecodeFrame_1xRealTimePlayback == 4, "decode flags");
_Static_assert(kCMTimeFlags_Valid == 1 && kCMTimeFlags_ImpliedValueFlagsMask == 28, "time flags");
_Static_assert(kCFNumberIntType == 9 && sizeof(int) == 4, "CFNumber representation");
_Static_assert(kCMVideoCodecType_HEVC == 'hvc1' && kCVPixelBufferLock_ReadOnly == 1, "media constants");
_Static_assert(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange == '420v' &&
               kCVPixelFormatType_420YpCbCr8BiPlanarFullRange == '420f' &&
               kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange == 'x420' &&
               kCVPixelFormatType_420YpCbCr10BiPlanarFullRange == 'xf20', "pixel formats");

_Static_assert(kCMBaseObject_ClassVersion_1 == 1 && kVTVideoDecoder_ClassVersion_2 == 2, "versions");
_Static_assert(sizeof(VTVideoDecoderVTable) == 24 && offsetof(CMBaseVTable, baseClass) == 8 &&
               offsetof(VTVideoDecoderVTable, videoDecoderClass) == 16, "decoder vtable");
_Static_assert(sizeof(CMBaseClass) == 80 && offsetof(CMBaseClass, version) == 0 &&
               offsetof(CMBaseClass, finalize) == 32 && offsetof(CMBaseClass, copyProperty) == 48, "base slots");
_Static_assert(sizeof(VTVideoDecoderClass) == 88 && offsetof(VTVideoDecoderClass, version) == 0 &&
               offsetof(VTVideoDecoderClass, decodeFrame) == 16 &&
               offsetof(VTVideoDecoderClass, copySupportedPropertyDictionary) == 24 &&
               offsetof(VTVideoDecoderClass, canAcceptFormatDescription) == 48, "decoder slots");
_Static_assert(sizeof(Dl_info) == 32 && offsetof(Dl_info, dli_fname) == 0, "image path");

const CFStringRef mhp_hvcc = CFSTR("hvcC"), mhp_lhvc = CFSTR("lhvC");
const CFStringRef mhp_info_keys[] = {
    CFSTR("CMClassImplementationID"), CFSTR("VTIsHardwareAccelerated"), CFSTR("VTRating"),
};
const CFStringRef mhp_names[] = {
    CFSTR("io.github.cosmo.pectin.hevc.hvc1"),
    CFSTR("io.github.cosmo.pectin.hevc.hev1"),
    CFSTR("io.github.cosmo.pectin.hevc.hev1.pq"),
    CFSTR("io.github.cosmo.pectin.hevc.hev1.software"),
    CFSTR("io.github.cosmo.pectin.hevc.hev1.software.pq"),
};

void mhp_log(os_log_t log, const char *program, const char *what, int value) {
    os_log(log, "%{public}s %{public}s %d", program, what, value);
}

extern void mhp_start(void);
__attribute__((constructor)) static void install(void) {
    mhp_start();
}
