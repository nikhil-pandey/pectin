// Minimal stand-in for the SPI slots used by the provider. The native build
// continues to use the separately pinned WebKit headers.
#pragma once
#include <VideoToolbox/VideoToolbox.h>
typedef void *CMBaseObjectRef, *CMBaseClassID, *VTVideoDecoderRef, *VTVideoDecoderSession, *VTVideoDecoderFrame;
typedef OSStatus (*VTVideoDecoderFunction_TBD)(void);
enum { kCMBaseObject_ClassVersion_1 = 1, kVTVideoDecoder_ClassVersion_2 = 2 };

typedef struct {
    CMBaseClassVersion version;
    size_t derivedStorageSize;
    void *unused;
    OSStatus (*invalidate)(CMBaseObjectRef);
    void (*finalize)(CMBaseObjectRef);
    void *debug;
    OSStatus (*copyProperty)(CMBaseObjectRef, CFStringRef, CFAllocatorRef, void *);
} CMBaseClass;
typedef struct {
    CMBaseClassVersion version;
    OSStatus (*startSession)(VTVideoDecoderRef, VTVideoDecoderSession, CMVideoFormatDescriptionRef);
    OSStatus (*decodeFrame)(VTVideoDecoderRef, VTVideoDecoderFrame, CMSampleBufferRef, VTDecodeFrameFlags, VTDecodeInfoFlags *);
    VTVideoDecoderFunction_TBD copySupportedPropertyDictionary, unused[2], canAcceptFormatDescription, finishDelayedFrames;
} VTVideoDecoderClass;
typedef struct {
    void *reserved;
    const CMBaseClass *baseClass;
} CMBaseVTable;
typedef struct {
    CMBaseVTable base;
    const VTVideoDecoderClass *videoDecoderClass;
} VTVideoDecoderVTable;

OSStatus CMDerivedObjectCreate(CFAllocatorRef, const CMBaseVTable *, CMBaseClassID, CMBaseObjectRef *);
void *CMBaseObjectGetDerivedStorage(CMBaseObjectRef);
CMBaseClassID VTVideoDecoderGetClassID(void);
CVPixelBufferPoolRef VTDecoderSessionGetPixelBufferPool(VTVideoDecoderSession);
OSStatus VTDecoderSessionSetPixelBufferAttributes(VTVideoDecoderSession, CFDictionaryRef);
OSStatus VTDecoderSessionEmitDecodedFrame(VTVideoDecoderSession, VTVideoDecoderFrame, OSStatus, VTDecodeInfoFlags, CVImageBufferRef);
