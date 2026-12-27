#include <CoreFoundation/CoreFoundation.h>
#include <stdlib.h>

// The parity test assigns an independent counter to each implementation's image.
void CFRelease(const void *image) {
    ++*(unsigned *)image;
}

// These tests never create a software session. Fail if the archive attempts
// any other framework operation. software_parity provides its own objects.
const CFTypeRef kCFBooleanFalse = NULL, kCFBooleanTrue = NULL;
const unsigned char kCFTypeDictionaryKeyCallBacks = 0, kCFTypeDictionaryValueCallBacks = 0;

CFTypeRef CFRetain(CFTypeRef value) {
    (void)value;
    abort();
}

CFDictionaryRef CFDictionaryCreate(CFTypeRef allocator, const void **keys, const void **values,
                                   ptrdiff_t count, const void *key_callbacks, const void *value_callbacks) {
    (void)allocator;
    (void)keys;
    (void)values;
    (void)count;
    (void)key_callbacks;
    (void)value_callbacks;
    abort();
}
