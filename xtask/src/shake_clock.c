/* Put before a test program by `shake_clock.rs`, with LD_PRELOAD: from the monotonic clock's read number JUMP_AT on, counted
   from 0, that clock is JUMP_MS later. Rust's `Instant` and tokio's read it through `clock_gettime`. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <linux/futex.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

static atomic_long reads;
static long at = -1, ms = 0;
static long (*libc_syscall)(long, ...);

/* `time`, `by` milliseconds later, or earlier when that is below 0. */
static void move(struct timespec *time, long by) {
  time->tv_sec += by / 1000;
  time->tv_nsec += by % 1000 * 1000000L;
  if (time->tv_nsec >= 1000000000L) {
    time->tv_nsec -= 1000000000L;
    time->tv_sec++;
  } else if (time->tv_nsec < 0) {
    time->tv_nsec += 1000000000L;
    time->tv_sec--;
  }
}

__attribute__((constructor)) static void init(void) {
  libc_syscall = (long (*)(long, ...))dlsym(RTLD_NEXT, "syscall");
  char *jump_at = getenv("JUMP_AT"), *jump_ms = getenv("JUMP_MS");
  if (jump_at && jump_ms) {
    at = atol(jump_at);
    ms = atol(jump_ms);
  }
  /* The programs a test starts keep the real clock. */
  unsetenv("LD_PRELOAD");
}

int clock_gettime(clockid_t clock, struct timespec *time) {
  int failed = libc_syscall(SYS_clock_gettime, clock, time);
  if (!failed && clock == CLOCK_MONOTONIC && at >= 0 && atomic_fetch_add(&reads, 1) >= at) move(time, ms);
  return failed;
}

/* Each wait of `std` with a time (`park_timeout`, `recv_timeout`, `wait_timeout`) comes through here, and tells the kernel
   when it ends by the clock above. The kernel's own did not jump: each would last JUMP_MS longer, where a thread that is
   held up loses that once. */
long syscall(long number, ...) {
  long given[6];
  va_list rest;
  va_start(rest, number);
  for (int i = 0; i < 6; i++) given[i] = va_arg(rest, long);
  va_end(rest);
  struct timespec end;
  int on_the_clock = ((int)given[1] & (FUTEX_CMD_MASK | FUTEX_CLOCK_REALTIME)) == FUTEX_WAIT_BITSET;
  if (number == SYS_futex && on_the_clock && given[3] && at >= 0 && atomic_load(&reads) > at) {
    end = *(struct timespec *)given[3];
    move(&end, -ms);
    /* Worked out before the jump: it is over. */
    if (end.tv_sec < 0) end = (struct timespec){0, 0};
    given[3] = (long)&end;
  }
  return libc_syscall(number, given[0], given[1], given[2], given[3], given[4], given[5]);
}
