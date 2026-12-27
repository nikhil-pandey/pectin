#include <unistd.h>

static inline bool os_get_page_size(uint64_t *size)
{
   *size = (uint64_t)sysconf(_SC_PAGESIZE);
   return true;
}
