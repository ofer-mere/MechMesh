// For tests only. Loaded with LD_PRELOAD into mechmesh, it stops or disturbs the program at one call that changes a file.
// The calls count from 1, in the order in which the program makes them: open (only if it makes a file), write, fsync,
// fchmod, rename, unlink.
//
// STOP_AT=n    the program ends just before its n-th such call, as with `kill -9`.
// STOP_HALF=n  the same, but if the call is a write, half of the text is written first.
// FAIL_AT=n    the n-th such call does nothing and fails with EIO.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdarg.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <unistd.h>

static int number(const char *name) {
    const char *value = getenv(name);
    return value ? atoi(value) : 0;
}

static int calls;

// 1: the call must fail.
static int next_call(void) {
    calls++;
    if (calls == number("STOP_AT") || calls == number("STOP_HALF")) raise(SIGKILL);
    if (calls == number("FAIL_AT")) {
        errno = EIO;
        return 1;
    }
    return 0;
}

#define REAL(name, ...)                    \
    static int (*real)(__VA_ARGS__);       \
    if (!real) real = dlsym(RTLD_NEXT, name)

static int open_mode(int flags, va_list more) { return flags & O_CREAT ? va_arg(more, int) : 0; }

int open(const char *path, int flags, ...) {
    REAL("open", const char *, int, ...);
    va_list more;
    va_start(more, flags);
    int mode = open_mode(flags, more);
    va_end(more);
    if ((flags & O_CREAT) && next_call()) return -1;
    return real(path, flags, mode);
}

int open64(const char *path, int flags, ...) {
    REAL("open64", const char *, int, ...);
    va_list more;
    va_start(more, flags);
    int mode = open_mode(flags, more);
    va_end(more);
    if ((flags & O_CREAT) && next_call()) return -1;
    return real(path, flags, mode);
}

ssize_t write(int fd, const void *text, size_t length) {
    static ssize_t (*real)(int, const void *, size_t);
    if (!real) real = dlsym(RTLD_NEXT, "write");
    if (fd <= 2) return real(fd, text, length);
    if (calls + 1 == number("STOP_HALF")) (void)!real(fd, text, length / 2);
    return next_call() ? -1 : real(fd, text, length);
}

int fsync(int fd) {
    REAL("fsync", int);
    return next_call() ? -1 : real(fd);
}

int fchmod(int fd, mode_t mode) {
    REAL("fchmod", int, mode_t);
    return next_call() ? -1 : real(fd, mode);
}

int rename(const char *from, const char *to) {
    REAL("rename", const char *, const char *);
    return next_call() ? -1 : real(from, to);
}

int unlink(const char *path) {
    REAL("unlink", const char *);
    return next_call() ? -1 : real(path);
}
