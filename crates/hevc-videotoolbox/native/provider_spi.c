// Clang owns the pinned WebKit class records, CFSTR literals, constructor
// and os_log format encoding. Session policy and callbacks live in Rust.
#include <VideoToolbox/VideoToolbox.h>
#include <dlfcn.h>
#include <os/log.h>
#include <stddef.h>
#include <stdlib.h>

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

extern OSStatus mhp_invalidate(CMBaseObjectRef);
extern void mhp_finalize(CMBaseObjectRef);
extern OSStatus mhp_copy_property(CMBaseObjectRef, CFStringRef, CFAllocatorRef, void *);
extern OSStatus mhp_start_session(VTVideoDecoderRef, VTVideoDecoderSession, CMVideoFormatDescriptionRef);
extern OSStatus mhp_decode(VTVideoDecoderRef, VTVideoDecoderFrame, CMSampleBufferRef, VTDecodeFrameFlags, VTDecodeInfoFlags *);
extern OSStatus mhp_copy_supported(VTVideoDecoderRef, CFDictionaryRef *);
extern Boolean mhp_accepts(VTVideoDecoderRef, CMVideoFormatDescriptionRef);
extern OSStatus mhp_finish(VTVideoDecoderRef);

static const CMBaseClass base __attribute__((aligned(8))) = {
    .version = kCMBaseObject_ClassVersion_1,
    .derivedStorageSize = 40, // sizeof(Provider), checked in provider_ffi.rs
    .invalidate = mhp_invalidate, .finalize = mhp_finalize, .copyProperty = mhp_copy_property,
};
// VideoToolbox asks canAcceptFormatDescription starting at version 2.
static const VTVideoDecoderClass codec __attribute__((aligned(8))) = {
    .version = kVTVideoDecoder_ClassVersion_2,
    .startSession = mhp_start_session, .decodeFrame = mhp_decode,
    .copySupportedPropertyDictionary = (VTVideoDecoderFunction_TBD)(void *)mhp_copy_supported,
    .canAcceptFormatDescription = (VTVideoDecoderFunction_TBD)(void *)mhp_accepts,
    .finishDelayedFrames = (VTVideoDecoderFunction_TBD)(void *)mhp_finish,
};
const VTVideoDecoderVTable mhp_table __attribute__((aligned(8))) = {{0, &base}, &codec};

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

const char *mhp_image_name(const void *header) {
    Dl_info image;
    return dladdr(header, &image) ? image.dli_fname : NULL;
}

static void log_note(const char *what, int value) {
    static os_log_t log;
    if (!log) log = os_log_create("io.github.cosmo.pectin.hevc", "decoder");
    os_log(log, "%{public}s %{public}s %d", getprogname(), what, value);
}
extern void mhp_start(const char *, void (*)(const char *, int));
__attribute__((constructor)) static void install(void) {
    mhp_start(getprogname(), log_note);
}

#ifdef PECTIN_PROVIDER_TEST
// The host workload inspects the class records and repeats the constructor
// with another process name. Keep this handle out of the Metal bundle.
_Static_assert(sizeof(VTVideoDecoderVTable) == 24 && offsetof(CMBaseVTable, baseClass) == 8 &&
               offsetof(VTVideoDecoderVTable, videoDecoderClass) == 16, "decoder vtable");
_Static_assert(sizeof(CMBaseClass) == 56 && offsetof(CMBaseClass, version) == 0 &&
               offsetof(CMBaseClass, finalize) == 32 && offsetof(CMBaseClass, copyProperty) == 48, "base slots");
_Static_assert(sizeof(VTVideoDecoderClass) == 64 && offsetof(VTVideoDecoderClass, version) == 0 &&
               offsetof(VTVideoDecoderClass, decodeFrame) == 16 &&
               offsetof(VTVideoDecoderClass, copySupportedPropertyDictionary) == 24 &&
               offsetof(VTVideoDecoderClass, canAcceptFormatDescription) == 48, "decoder slots");
_Static_assert(offsetof(Dl_info, dli_fname) == 0, "image path");
void (*const mhp_install)(void) = install;
#endif
