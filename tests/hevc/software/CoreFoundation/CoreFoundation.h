// Stand-ins for the objects used in the software decoder parity test.
#pragma once
#include <stddef.h>

typedef const void *CFTypeRef;
typedef CFTypeRef CFDictionaryRef;
typedef CFTypeRef CFStringRef;
extern const CFTypeRef kCFBooleanFalse, kCFBooleanTrue;
extern const unsigned char kCFTypeDictionaryKeyCallBacks, kCFTypeDictionaryValueCallBacks;

CFDictionaryRef CFDictionaryCreate(CFTypeRef, const void **, const void **, ptrdiff_t,
                                   const void *, const void *);
CFTypeRef CFRetain(CFTypeRef);
void CFRelease(CFTypeRef);
