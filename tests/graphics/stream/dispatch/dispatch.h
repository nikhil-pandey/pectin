/* The command stream has one semaphore and one synchronous once block. */
#include <errno.h>
#include <pthread.h>
#include <semaphore.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
typedef sem_t *dispatch_semaphore_t;
typedef intptr_t dispatch_once_t;
#define DISPATCH_TIME_FOREVER (-1)
static inline dispatch_semaphore_t dispatch_semaphore_create(long value)
{
   static sem_t sem;
   return sem_init(&sem, 0, value) ? NULL : &sem;
}
static inline void dispatch_semaphore_wait(dispatch_semaphore_t sem, int unused)
{
   while (sem_wait(sem))
      if (errno != EINTR)
         abort();
}
#define dispatch_semaphore_signal sem_post
/* The Rust consumer calls this libdispatch entry directly. Each fixture
 * links one native implementation that includes this header. */
void dispatch_once_f(dispatch_once_t *once, void *context, void (*init)(void *))
{
   static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
   pthread_mutex_lock(&lock);
   if (!*once) {
      init(context);
      *once = true;
   }
   pthread_mutex_unlock(&lock);
}
