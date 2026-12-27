#pragma once
#include <dlfcn.h>
#include <stdlib.h>
typedef void *os_log_t;
os_log_t os_log_create(const char *, const char *);
void os_log(os_log_t, const char *, const char *, const char *, int);
const char *test_getprogname(void);
int test_dladdr(const void *, Dl_info *);
#define getprogname test_getprogname
#define dladdr test_dladdr
