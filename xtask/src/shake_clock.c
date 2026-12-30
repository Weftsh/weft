/* Put before a test program by `shake_clock.rs`, with LD_PRELOAD: from the monotonic clock's read number JUMP_AT on, counted
   from 0, that clock is JUMP_MS later. Rust's `Instant` and tokio's read it through this function. */
#define _GNU_SOURCE
#include <stdatomic.h>
#include <stdlib.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

static atomic_long reads;
static long at = -1, ms = 0;

__attribute__((constructor)) static void init(void) {
  char *jump_at = getenv("JUMP_AT"), *jump_ms = getenv("JUMP_MS");
  if (jump_at && jump_ms) {
    at = atol(jump_at);
    ms = atol(jump_ms);
  }
  /* The programs a test starts keep the real clock. */
  unsetenv("LD_PRELOAD");
}

int clock_gettime(clockid_t clock, struct timespec *time) {
  int failed = syscall(SYS_clock_gettime, clock, time);
  if (!failed && clock == CLOCK_MONOTONIC && at >= 0 && atomic_fetch_add(&reads, 1) >= at) {
    time->tv_sec += ms / 1000;
    time->tv_nsec += ms % 1000 * 1000000L;
    if (time->tv_nsec >= 1000000000L) {
      time->tv_nsec -= 1000000000L;
      time->tv_sec++;
    }
  }
  return failed;
}
