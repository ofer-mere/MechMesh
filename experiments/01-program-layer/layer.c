// SPDX-License-Identifier: Apache-2.0
// Experiment 1 (throwaway): run unmodified Linux programs with simulated time
// and simulated ports, by catching their system calls from outside (ptrace +
// seccomp). Nothing is injected into the program and no kernel module is used.
//
//   layer [-l limit_seconds] [-v] -- prog1 args... --- prog2 args... --- ...
//
// Rule for time: the clock moves only when every thread of every program is
// waiting. It then jumps to the earliest deadline and wakes exactly one waiter.
#define _GNU_SOURCE
#include <dirent.h>
#include <elf.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/futex.h>
#include <linux/i2c-dev.h>
#include <linux/i2c.h>
#include <linux/seccomp.h>
#include <math.h>
#include <poll.h>
#include <sched.h>
#include <signal.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/prctl.h>
#include <sys/ptrace.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <sys/uio.h>
#include <sys/user.h>
#include <sys/wait.h>
#include <termios.h>
#include <time.h>
#include <unistd.h>

typedef int64_t ns_t;
#define SEC 1000000000LL
#define NEVER INT64_MAX
static const ns_t EPOCH = 1767225600LL * SEC; // simulated date: 2026-01-01 UTC
static const ns_t MONO0 = 1000LL * SEC;
static ns_t now;
static int verbose;
static long n_calls, n_jumps, n_spin;

static void die(const char *m) { perror(m); exit(2); }

// ---------------------------------------------------------------- threads
enum { RUN, PARKED, WAIT, PATCH };
typedef struct {
  pid_t tid, tgid;
  int used, state, kick;
  long nr;
  ns_t deadline;
  struct user_regs_struct orig;
} thr;
#define MAXT 1024
static thr T[MAXT];
static int nT;

static pid_t tgid_of(pid_t tid) {
  char p[64], l[256];
  snprintf(p, sizeof p, "/proc/%d/status", tid);
  FILE *f = fopen(p, "r");
  if (!f) return tid;
  pid_t g = tid;
  while (fgets(l, sizeof l, f)) if (sscanf(l, "Tgid: %d", &g) == 1) break;
  fclose(f);
  return g;
}
static thr *get(pid_t tid) {
  for (int i = 0; i < nT; i++) if (T[i].used && T[i].tid == tid) return &T[i];
  if (nT == MAXT) { fprintf(stderr, "too many threads\n"); exit(2); }
  thr *t = &T[nT++];
  *t = (thr){.tid = tid, .tgid = tgid_of(tid), .used = 1, .state = RUN, .deadline = NEVER};
  return t;
}
static int alive(void) { int n = 0; for (int i = 0; i < nT; i++) n += T[i].used; return n; }

static int rd(pid_t p, unsigned long a, void *b, size_t n) {
  struct iovec l = {b, n}, r = {(void *)a, n};
  return process_vm_readv(p, &l, 1, &r, 1, 0) == (ssize_t)n ? 0 : -1;
}
static int wr(pid_t p, unsigned long a, const void *b, size_t n) {
  struct iovec l = {(void *)b, n}, r = {(void *)a, n};
  return process_vm_writev(p, &l, 1, &r, 1, 0) == (ssize_t)n ? 0 : -1;
}
static void rdstr(pid_t p, unsigned long a, char *b, size_t n) {
  size_t i = 0;
  for (; i + 1 < n; i++) if (rd(p, a + i, b + i, 1) || !b[i]) break;
  b[i] = 0;
}

// ---------------------------------------------------------------- fake GPS
// NMEA over a pseudo-terminal, 5 messages per second, wired at 9600 baud.
static int gps_m = -1, gps_s = -1;
static char gps_path[128];
static ns_t gps_next = NEVER;
static long gps_n;
static void gps_init(void) {
  gps_m = posix_openpt(O_RDWR | O_NOCTTY | O_NONBLOCK);
  if (gps_m < 0 || grantpt(gps_m) || unlockpt(gps_m)) die("pty");
  strcpy(gps_path, ptsname(gps_m));
  gps_s = open(gps_path, O_RDWR | O_NOCTTY);
  struct termios t; tcgetattr(gps_s, &t); cfmakeraw(&t); cfsetspeed(&t, B9600);
  tcsetattr(gps_s, TCSANOW, &t);
}
static void gps_fire(void) {
  char body[128], line[160];
  double lat = 4807.038 + 0.0005 * gps_n;
  ns_t s = gps_next / SEC;
  snprintf(body, sizeof body, "GPGGA,%02d%02d%02d.%02d,%.4f,N,01131.0000,E,1,08,0.9,545.4,M,46.9,M,,",
           (int)(s / 3600 % 24), (int)(s / 60 % 60), (int)(s % 60),
           (int)(gps_next % SEC / 10000000), lat);
  unsigned c = 0; for (char *p = body; *p; p++) c ^= (unsigned char)*p;
  int n = snprintf(line, sizeof line, "$%s*%02X\r\n", body, c);
  struct termios t; tcgetattr(gps_s, &t);
  if (cfgetospeed(&t) != B9600) // program chose the wrong speed: it sees garbage
    for (int i = 0; i < n; i++) line[i] = (char)(line[i] * 37 + 101);
  int before = 0, after = 0; ioctl(gps_s, FIONREAD, &before);
  if (write(gps_m, line, n) < 0 && verbose) perror("gps write");
  // The kernel hands pty data over in the background. Wait until it arrived.
  for (int i = 0; i < 2000; i++) {
    ioctl(gps_s, FIONREAD, &after);
    if (after != before) break;
    usleep(10);
  }
  gps_n++;
  gps_next += SEC / 5;
}

// ---------------------------------------------------------------- fake I2C
// A TMP102 style temperature sensor at address 0x48. No kernel device exists.
#define MAXFD 256
static struct { pid_t g; int fd, addr, reg, used; } I2C[MAXFD];
static int i2c_find(pid_t g, int fd) {
  for (int i = 0; i < MAXFD; i++) if (I2C[i].used && I2C[i].g == g && I2C[i].fd == fd) return i;
  return -1;
}
static uint16_t tmp102(int reg) {
  if (reg != 0) return 0x60A0;
  double c = 20.0 + 5.0 * sin((double)now / SEC / 10.0);
  uint16_t raw = (uint16_t)((int)(c / 0.0625) << 4);
  return (uint16_t)(raw >> 8 | raw << 8); // most significant byte first on the wire
}
static long i2c_ioctl(thr *t, int k, unsigned long req, unsigned long arg) {
  if (req == I2C_SLAVE || req == I2C_SLAVE_FORCE) { I2C[k].addr = (int)arg; return 0; }
  if (req == I2C_FUNCS) {
    unsigned long f = I2C_FUNC_I2C | I2C_FUNC_SMBUS_EMUL;
    return wr(t->tid, arg, &f, sizeof f) ? -EFAULT : 0;
  }
  if (req == I2C_SMBUS) {
    struct i2c_smbus_ioctl_data d; union i2c_smbus_data u;
    if (rd(t->tid, arg, &d, sizeof d)) return -EFAULT;
    if (I2C[k].addr != 0x48) return -EREMOTEIO; // nobody answers at that address
    if (d.size == I2C_SMBUS_WORD_DATA && d.read_write == I2C_SMBUS_READ) {
      u.word = tmp102(d.command);
      return wr(t->tid, (unsigned long)d.data, &u, 2) ? -EFAULT : 0;
    }
    return -EOPNOTSUPP;
  }
  if (req == I2C_RDWR) {
    struct i2c_rdwr_ioctl_data d; struct i2c_msg m[8];
    if (rd(t->tid, arg, &d, sizeof d) || d.nmsgs > 8) return -EFAULT;
    if (rd(t->tid, (unsigned long)d.msgs, m, d.nmsgs * sizeof *m)) return -EFAULT;
    for (unsigned i = 0; i < d.nmsgs; i++) {
      if (m[i].addr != 0x48) return -EREMOTEIO;
      if (m[i].flags & I2C_M_RD) {
        uint16_t v = tmp102(I2C[k].reg);
        wr(t->tid, (unsigned long)m[i].buf, &v, m[i].len < 2 ? m[i].len : 2);
      } else { unsigned char r; rd(t->tid, (unsigned long)m[i].buf, &r, 1); I2C[k].reg = r; }
    }
    return d.nmsgs;
  }
  return -ENOTTY;
}

// ---------------------------------------------------------------- syscalls
static const int CAUGHT[] = {
  SYS_clock_gettime, SYS_gettimeofday, SYS_time, SYS_nanosleep, SYS_clock_nanosleep,
  SYS_poll, SYS_ppoll, SYS_select, SYS_pselect6, SYS_epoll_wait, SYS_epoll_pwait,
  SYS_epoll_pwait2, SYS_futex, SYS_timerfd_create, SYS_openat, SYS_open, SYS_ioctl, SYS_close};
#define NC ((int)(sizeof CAUGHT / sizeof *CAUGHT))

static void filter(void) {
  struct sock_filter f[NC + 8]; int n = 0;
  f[n++] = (struct sock_filter)BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr));
  for (int i = 0; i < NC; i++)
    f[n++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, CAUGHT[i], NC - i, 0);
  f[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW);
  f[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_TRACE);
  struct sock_fprog p = {n, f};
  if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) || prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &p)) die("seccomp");
}

static void go(thr *t, int how, int sig) { ptrace(how, t->tid, 0, (long)sig); }
static void finish(thr *t, struct user_regs_struct *r, long ret) { // answer without the kernel
  r->orig_rax = -1; r->rax = ret;
  ptrace(PTRACE_SETREGS, t->tid, 0, r);
  t->state = RUN; t->deadline = NEVER;
  go(t, PTRACE_CONT, 0);
}
static ns_t clk(int id) {
  switch (id) {
    case CLOCK_REALTIME: case CLOCK_REALTIME_COARSE: return EPOCH + now;
    case CLOCK_PROCESS_CPUTIME_ID: case CLOCK_THREAD_CPUTIME_ID: return now;
    default: return id < 0 ? now : MONO0 + now;
  }
}
static int rdts(pid_t p, unsigned long a, ns_t *o) {
  struct timespec x; if (rd(p, a, &x, sizeof x)) return -1;
  *o = x.tv_sec * SEC + x.tv_nsec; return 0;
}
static long spin;
static void spin_guard(void) { // a program that only asks for the time must not freeze it
  if (++spin > 20000) { now += 1000; n_spin++; }
}

static void on_call(thr *t) {
  struct user_regs_struct r;
  if (ptrace(PTRACE_GETREGS, t->tid, 0, &r)) return;
  long nr = (long)r.orig_rax; ns_t d = NEVER; int timed = 0;
  n_calls++;
  switch (nr) {
    case SYS_clock_gettime: {
      spin_guard(); ns_t v = clk((int)r.rdi); struct timespec x = {v / SEC, v % SEC};
      wr(t->tid, r.rsi, &x, sizeof x); finish(t, &r, 0); return; }
    case SYS_gettimeofday: {
      spin_guard(); ns_t v = EPOCH + now; struct timeval x = {v / SEC, v % SEC / 1000};
      if (r.rdi) wr(t->tid, r.rdi, &x, sizeof x);
      finish(t, &r, 0); return; }
    case SYS_time: {
      long v = (EPOCH + now) / SEC; if (r.rdi) wr(t->tid, r.rdi, &v, 8);
      finish(t, &r, v); return; }
    case SYS_nanosleep: case SYS_clock_nanosleep: {
      int c = nr == SYS_clock_nanosleep;
      if (rdts(t->tid, c ? r.rdx : r.rdi, &d)) { finish(t, &r, -EFAULT); return; }
      t->deadline = c && (r.rsi & TIMER_ABSTIME) ? d - clk((int)r.rdi) + now : now + d;
      t->nr = nr; t->orig = r; t->state = PARKED; return; } // stays stopped until its time comes
    case SYS_timerfd_create: finish(t, &r, -ENOSYS); return; // libraries fall back to epoll timeouts
    case SYS_ioctl: {
      int k = i2c_find(t->tgid, (int)r.rdi);
      if (k >= 0) { finish(t, &r, i2c_ioctl(t, k, r.rsi, r.rdx)); return; }
      break; }
    case SYS_close: { int k = i2c_find(t->tgid, (int)r.rdi); if (k >= 0) I2C[k].used = 0; break; }
    case SYS_open: case SYS_openat: {
      unsigned long a = nr == SYS_open ? r.rdi : r.rsi; char p[256];
      rdstr(t->tid, a, p, sizeof p);
      const char *to = !strcmp(p, "/dev/ttyAMA0") ? gps_path : !strcmp(p, "/dev/i2c-1") ? "/dev/null" : 0;
      if (to) {
        t->orig = r; t->nr = nr; t->state = PATCH; t->kick = to != gps_path;
        unsigned long s = (r.rsp - 1024) & ~15UL;
        wr(t->tid, s, to, strlen(to) + 1);
        if (nr == SYS_open) r.rdi = s; else r.rsi = s;
        ptrace(PTRACE_SETREGS, t->tid, 0, &r);
        if (to == gps_path && gps_next == NEVER) gps_next = now + SEC / 5;
        go(t, PTRACE_SYSCALL, 0); return;
      }
      break; }
    case SYS_poll: case SYS_epoll_wait: case SYS_epoll_pwait: {
      int ms = (int)(nr == SYS_poll ? r.rdx : r.r10);
      if (ms > 0) { timed = 1; d = now + ms * 1000000LL; }
      t->orig = r;
      if (nr == SYS_poll) r.rdx = (unsigned long)-1; else r.r10 = (unsigned long)-1;
      break; }
    case SYS_ppoll: case SYS_epoll_pwait2: case SYS_select: case SYS_pselect6: {
      int sel = nr == SYS_select || nr == SYS_pselect6;
      unsigned long a = sel ? r.r8 : nr == SYS_ppoll ? r.rdx : r.r10; ns_t v = 0;
      if (a) {
        if (nr == SYS_select) { struct timeval x; rd(t->tid, a, &x, sizeof x); v = x.tv_sec * SEC + x.tv_usec * 1000; }
        else rdts(t->tid, a, &v);
        if (v > 0) { timed = 1; d = now + v; }
      }
      t->orig = r;
      if (sel) r.r8 = 0; else if (nr == SYS_ppoll) r.rdx = 0; else r.r10 = 0;
      break; }
    case SYS_futex: {
      int op = (int)r.rsi & FUTEX_CMD_MASK; ns_t v;
      if ((op == FUTEX_WAIT || op == FUTEX_WAIT_BITSET) && r.r10 && !rdts(t->tid, r.r10, &v)) {
        timed = 1;
        d = op == FUTEX_WAIT ? now + v : v - ((r.rsi & FUTEX_CLOCK_REALTIME) ? EPOCH : MONO0);
        if (d < now) d = now;
      }
      t->orig = r; r.r10 = timed ? 0 : r.r10;
      break; }
  }
  if (timed) { // let the kernel wait without a limit; we end the wait at the right simulated time
    ptrace(PTRACE_SETREGS, t->tid, 0, &r);
    t->nr = nr; t->deadline = d; t->state = WAIT; t->kick = 0;
    go(t, PTRACE_SYSCALL, 0);
  } else { t->state = RUN; go(t, PTRACE_CONT, 0); }
}

static void on_exit_stop(thr *t) { // a rewritten call returned: restore what the program expects
  struct user_regs_struct r, o = t->orig;
  if (ptrace(PTRACE_GETREGS, t->tid, 0, &r)) return;
  long ret = (long)r.rax;
  if (t->state == PATCH && t->kick && ret >= 0) {
    for (int i = 0; i < MAXFD; i++) if (!I2C[i].used) {
      I2C[i].g = t->tgid; I2C[i].fd = (int)ret; I2C[i].addr = I2C[i].reg = 0; I2C[i].used = 1; break; }
  }
  if (t->state == WAIT && ret <= -512 && ret >= -516) {
    if (t->kick) { // our timeout
      ret = t->nr == SYS_futex ? -ETIMEDOUT : 0;
      char z[8] = {0};
      if (t->nr == SYS_select || t->nr == SYS_pselect6) {
        unsigned long s[3] = {o.rsi, o.rdx, o.r10};
        for (int i = 0; i < 3; i++) if (s[i]) for (unsigned long b = 0; b < (o.rdi + 63) / 64; b++) wr(t->tid, s[i] + b * 8, z, 8);
      }
      if (t->nr == SYS_poll || t->nr == SYS_ppoll)
        for (unsigned long i = 0; i < o.rsi; i++) wr(t->tid, o.rdi + i * 8 + 6, z, 2);
      r.orig_rax = -1;
    } else ret = -EINTR; // a real signal
  }
  r.rdi = o.rdi; r.rsi = o.rsi; r.rdx = o.rdx; r.r10 = o.r10; r.r8 = o.r8; r.r9 = o.r9; r.rax = ret;
  ptrace(PTRACE_SETREGS, t->tid, 0, &r);
  t->state = RUN; t->deadline = NEVER; t->kick = 0;
  go(t, PTRACE_CONT, 0);
}

static void hide_vdso(pid_t p) { // without the shortcut, every clock read becomes a system call
  struct user_regs_struct r; ptrace(PTRACE_GETREGS, p, 0, &r);
  unsigned long a = r.rsp, v; long c;
  if (rd(p, a, &c, 8)) return;
  a += 8 * (c + 2);
  do { if (rd(p, a, &v, 8)) return; a += 8; } while (v);
  for (;; a += 16) {
    if (rd(p, a, &v, 8) || v == AT_NULL) return;
    if (v == AT_SYSINFO_EHDR) { v = AT_IGNORE; wr(p, a, &v, 8); return; }
  }
}

static void on_event(pid_t tid, int st) {
  thr *t = get(tid);
  if (WIFEXITED(st) || WIFSIGNALED(st)) {
    if (verbose) fprintf(stderr, "[%.6f] %d ended (%x)\n", (double)now / SEC, tid, st);
    t->used = 0; return;
  }
  if (!WIFSTOPPED(st)) return;
  int sig = WSTOPSIG(st), ev = st >> 16;
  if (ev == PTRACE_EVENT_SECCOMP) { on_call(t); return; }
  if (sig == (SIGTRAP | 0x80)) {
    if (t->state == WAIT || t->state == PATCH) on_exit_stop(t); else go(t, PTRACE_CONT, 0);
    return;
  }
  int how = t->state == WAIT || t->state == PATCH ? PTRACE_SYSCALL : PTRACE_CONT;
  if (ev == PTRACE_EVENT_EXEC) { hide_vdso(tid); t->state = RUN; go(t, PTRACE_CONT, 0); return; }
  if (ev) { go(t, how, 0); return; }
  go(t, how, sig);
}

static char kstate(pid_t g, pid_t tid) {
  char p[80], b[512]; snprintf(p, sizeof p, "/proc/%d/task/%d/stat", g, tid);
  int f = open(p, O_RDONLY); if (f < 0) return 'X';
  ssize_t n = read(f, b, sizeof b - 1); close(f); if (n <= 0) return 'X';
  b[n] = 0; char *e = strrchr(b, ')'); return e ? e[2] : 'X';
}
static int quiet(void) { // is every thread waiting?
  for (int i = 0; i < nT; i++) {
    if (!T[i].used || T[i].state == PARKED) continue;
    char s = kstate(T[i].tgid, T[i].tid);
    if (s != 'S' && s != 'Z' && s != 'X') return 0;
  }
  return 1;
}
static void drain(void) { // handle everything until all threads wait
  int calm = 0;
  while (alive() && calm < 3) {
    int st; pid_t p = waitpid(-1, &st, __WALL | WNOHANG);
    if (p > 0) { on_event(p, st); calm = 0; continue; }
    if (p < 0 && errno == ECHILD) return;
    if (quiet()) calm++; else { calm = 0; sched_yield(); }
  }
}

int main(int argc, char **argv) {
  ns_t limit = 60 * SEC; int i = 1;
  for (; i < argc && strcmp(argv[i], "--"); i++) {
    if (!strcmp(argv[i], "-l")) limit = (ns_t)(atof(argv[++i]) * SEC);
    else if (!strcmp(argv[i], "-v")) verbose = 1;
  }
  gps_init();
  cpu_set_t one; CPU_ZERO(&one); CPU_SET(sched_getcpu(), &one);
  struct timespec a, b; clock_gettime(CLOCK_MONOTONIC, &a);
  i++;
  while (i < argc) {
    int s = i; while (i < argc && strcmp(argv[i], "---")) i++;
    argv[i] = 0; i++;
    pid_t p = fork();
    if (!p) {
      sched_setaffinity(0, sizeof one, &one); // one program thread at a time
      close(gps_m); close(gps_s); prctl(PR_SET_PDEATHSIG, SIGKILL);
      raise(SIGSTOP); filter(); execvp(argv[s], argv + s); die(argv[s]);
    }
    int st; waitpid(p, &st, WUNTRACED);
    long o = PTRACE_O_TRACESYSGOOD | PTRACE_O_TRACECLONE | PTRACE_O_TRACEFORK | PTRACE_O_TRACEVFORK |
             PTRACE_O_TRACEEXEC | PTRACE_O_TRACESECCOMP | PTRACE_O_EXITKILL;
    if (ptrace(PTRACE_SEIZE, p, 0, o)) die("seize");
    get(p); kill(p, SIGCONT);
    drain(); // programs start one after the other, in a fixed order
  }
  const char *why = "all programs ended";
  while (alive()) {
    drain(); if (!alive()) break;
    int best = -1; ns_t d = gps_next;
    for (int k = 0; k < nT; k++)
      if (T[k].used && (T[k].state == PARKED || T[k].state == WAIT) && T[k].deadline < d) { d = T[k].deadline; best = k; }
    if (d == NEVER) { why = "nothing left to wait for"; break; }
    if (d > limit) { why = "time limit"; now = limit; break; }
    if (d > now) { now = d; n_jumps++; }
    spin = 0;
    if (best < 0) { gps_fire(); continue; }
    thr *t = &T[best];
    if (t->state == PARKED) { struct user_regs_struct r = t->orig; finish(t, &r, 0); }
    else { t->kick = 1; t->deadline = NEVER; ptrace(PTRACE_INTERRUPT, t->tid, 0, 0);
           int st; pid_t p = waitpid(t->tid, &st, __WALL); if (p > 0) on_event(p, st); }
  }
  clock_gettime(CLOCK_MONOTONIC, &b);
  double real = (b.tv_sec - a.tv_sec) + (b.tv_nsec - a.tv_nsec) / 1e9;
  fprintf(stderr, "LAYER simulated=%.3fs real=%.3fs calls=%ld jumps=%ld spin=%ld threads=%d end=%s\n",
          (double)now / SEC, real, n_calls, n_jumps, n_spin, nT, why);
  for (int k = 0; k < nT; k++) if (T[k].used) kill(T[k].tgid, SIGKILL);
  return 0;
}
