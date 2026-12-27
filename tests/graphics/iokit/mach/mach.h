// Linux stand-in for the remaining Mach and IOKit declarations used by
// mfv3d_iokit.c. The LP64 IOKit entry points come from tests/hevc.
#pragma once
#include <IOKit/IOKitLib.h>
#define KERN_SUCCESS 0
#define kIOMainPortDefault 0
#define kIOReturnBadArgument ((kern_return_t)0xe00002c2u)
#define kIOReturnIOError ((kern_return_t)0xe00002cau)
CFMutableDictionaryRef IOServiceNameMatching(const char *);
