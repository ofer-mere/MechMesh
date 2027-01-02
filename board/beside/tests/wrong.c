// SPDX-License-Identifier: Apache-2.0
// Controls for cases.c: a small library written from the same rules, with one fault built in by -DWRONG=<number>.
// WRONG=0 has no fault and passes every case. Each other number must be caught; controls.txt says by which case.
// This is not the product's library and was written without its source. It is never shipped.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/un.h>
#include <unistd.h>

#ifndef WRONG
#define WRONG 0
#endif
#define IS(n) (WRONG == (n))

static struct entry { char name[108]; int fd, used; } entries[64];
static int count, memory = -1, own = -1, seeded;
static uint64_t state;
static unsigned char first[16];
static int first_left;

// Text to a whole number, 0 to `most`. 0: it is none.
static int number(const char *t, uint64_t most, uint64_t *n, int seed) {
    if (!t) return 0;
    if (IS(1) && seed) return *n = strtoull(t, NULL, 0), 1;   // any prefix, any base
    if (IS(2) && !seed) return *n = (uint64_t)atoi(t), 1;     // a word is 0
    if (IS(3) && !seed) return *n = strtoull(t, NULL, 0), 1;  // 010 is eight
    if (IS(4) && strlen(t) > 20) return 0;                    // counts the zeros in front
    int digits = 0;
    *n = 0;
    for (; *t; t++) {
        if (*t < '0' || *t > '9') {
            if (IS(5)) continue;  // jumps over what is no digit
            if (IS(6)) break;     // stops at it
            return 0;
        }
        uint64_t d = *t - '0';
        if (!IS(7) && (*n > most / 10 || *n * 10 > most - d)) return 0;  // 7: too large goes round
        *n = *n * 10 + d;
        digits++;
    }
    if (IS(8) && *n == most) return 0;
    if (IS(9) && seed && !*n) *n = 1;
    return digits || IS(5) || IS(6);
}

static void find_seed(void) {
    static const unsigned char known[2][16] = {
        {0x89, 0x65, 0xfb, 0xee, 0xd1, 0x90, 0xd7, 0x12, 0x35, 0x74, 0x01, 0x14, 0x4b, 0x90, 0x6f, 0xa5},
        {0x1c, 0x0b, 0xdd, 0xff, 0x3f, 0x7b, 0xae, 0xf6, 0x58, 0xef, 0xe8, 0x31, 0x61, 0xb8, 0x30, 0x1e}};
    uint64_t n;
    if (!number(getenv("MECHMESH_SEED"), UINT64_MAX, &n, 1)) {
        if (IS(10)) n = 0;
        else {
            if (!IS(11)) dprintf(2, "noise.so: the seed is missing or is no whole number\n");
            _exit(IS(12) ? 1 : 2);
        }
    }
    if (IS(13)) n = (uint32_t)n;
    state = n, seeded = 1;
    if (n == 1 || n == 2) memcpy(first, known[n - 1], 16), first_left = 16;
}

__attribute__((constructor)) static void begin(void) {
    uint64_t n;
    if (!IS(14)) find_seed();  // 14: only at the first question, after the beginning of main
    if (number(getenv("MECHMESH_MEMORY"), INT32_MAX, &n, 0)) memory = (int)n;
    const char *list = getenv("MECHMESH_SOCKETS");
    while (list && *list && count < 64) {
        size_t len = strcspn(list, ","), name = strcspn(list, "=,");
        char value[256] = "";
        struct entry *e = &entries[count];
        if (name < len) snprintf(value, sizeof value, "%.*s", (int)(len - name - 1), list + name + 1);
        snprintf(e->name, sizeof e->name, "%.*s", (int)name, list);
        e->fd = name < len && number(value, INT32_MAX, &n, 0) ? (int)n : -1;
        if (IS(15) && e->fd < 0) break;  // one bad entry ends the list
        for (int i = 0; i < count; i++)  // a number belongs to one partner only
            if (!IS(16) && entries[i].fd == e->fd) e->used = -1 - i;
        struct stat st;
        if (!IS(17) && e->fd >= 0 && (fstat(e->fd, &st) || !S_ISSOCK(st.st_mode))) e->fd = -1;
        count++;
        list += len + (list[len] == ',');
    }
}

ssize_t getrandom(void *to, size_t n, unsigned flags) {
    unsigned char *b = to;
    (void)flags;
    if (!seeded) find_seed();
    if (IS(18)) return syscall(SYS_getrandom, to, n, flags);  // the PC's numbers
    for (size_t i = 0; i < n; i++) {
        if (first_left) { b[i] = first[16 - first_left--]; continue; }
        state = (state ^ (state >> 31)) * 0x9e3779b97f4a7c15 + 1;  // any mixing will do here
        b[i] = (unsigned char)(state >> 56);
    }
    return (ssize_t)n;
}

int connect(int fd, const struct sockaddr *to, socklen_t size) {
    (void)size;
    const char *name = ((const struct sockaddr_un *)to)->sun_path;
    int known = 0;
    for (int i = 0; i < count; i++) {
        struct entry *e = &entries[i];
        size_t part = IS(19) ? strlen(e->name) : IS(30) ? strlen(name) : sizeof e->name;  // 19, 30: the beginning will do
        if (strncmp(e->name, name, part)) continue;
        if (known && !IS(20)) break;  // 20: the second entry of a name is a second socket
        known = 1;
        int twin = e->used < 0 ? -1 - e->used : -1, gone = e->used > 0 || (twin >= 0 && entries[twin].used > 0);
        for (int j = i + 1; j < count; j++) gone |= entries[j].used == -1 - i && entries[j].fd == -2;
        if (e->fd < 0 || (gone && !IS(21))) continue;  // 21: the entry stays in the list after its use
        if (dup2(e->fd, fd) < 0) return -1;
        if (!IS(22) && e->fd != fd) close(e->fd);
        if (twin >= 0) e->fd = -2;
        else e->used = 1;
        return 0;
    }
    if (!IS(23)) dprintf(2, "noise.so: a socket was not handed over: %s\n", name);
    errno = IS(24) ? EINVAL : ENOENT;
    return -1;
}

static int opened(const char *path, int how, mode_t mode) {
    int fd = (int)syscall(SYS_openat, AT_FDCWD, path, how, mode);
    if ((how & O_TMPFILE) == O_TMPFILE) own = fd;
    return fd;
}
#define MODE(how) va_list l; va_start(l, how); mode_t mode = va_arg(l, mode_t); va_end(l)
int open64(const char *path, int how, ...) {
    MODE(how);
    return IS(31) ? (int)syscall(SYS_openat, AT_FDCWD, path, how, mode) : opened(path, how, mode);  // 31: only open
}
int open(const char *path, int how, ...) {
    MODE(how);
    return IS(25) ? (int)syscall(SYS_openat, AT_FDCWD, path, how, mode) : opened(path, how, mode);  // 25: only open64
}

ssize_t write(int fd, const void *from, size_t n) {
    off_t size = fd == own && fd >= 0 && n == 1 ? lseek(fd, 0, SEEK_CUR) + 1 : 0;
    if (size > (IS(26) ? 65535 : 65536)) {  // 26: 64 KiB counts as the board's memory
        struct stat st;
        int there = memory >= 0 && !fstat(memory, &st) && (S_ISREG(st.st_mode) || IS(17));
        if (!there || (st.st_size != size && !IS(27))) {  // 27: any size will do
            if (!IS(28)) dprintf(2, "noise.so: the memory was not handed over, or has another size\n");
            errno = IS(29) ? ENOENT : EPERM;
            return -1;
        }
        dup2(memory, fd);
        own = -1;
        return 1;
    }
    return syscall(SYS_write, fd, from, n);
}
