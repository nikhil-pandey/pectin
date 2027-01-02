/* Linux parity tests use pthread exclusion in place of Darwin unfair locks. */
#include <pthread.h>
typedef pthread_mutex_t os_unfair_lock;
#define OS_UNFAIR_LOCK_INIT PTHREAD_MUTEX_INITIALIZER
