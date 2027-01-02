/* noise.so: what stands beside the kernel of a board. Copyright 2026 the MechMesh authors.
 *
 * LICENCE: Apache-2.0, like the rest of MechMesh. The four facts that matter for that choice, and the point that is
 * open, stand in README.md beside this file.
 *
 * What the starter of a board must do: switch the random placing of memory off (personality ADDR_NO_RANDOMIZE), or
 * the kernel starts itself a second time; hand over the descriptors below, open; and set these variables. Each number
 * is plain decimal; anything else counts as missing:
 *   MECHMESH_SEED     0 to 18446744073709551615
 *   MECHMESH_MEMORY   descriptor of the board's memory file: full size ("mem="), sealed against shrinking and growing
 *   MECHMESH_SOCKETS  NAME=descriptor, with commas between: connected stream sockets, each for one use. NAME is the
 *                     path that the kernel is told
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <link.h>
#include <signal.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/un.h>
#include <unistd.h>
#include <linux/prctl.h>

#ifndef MFD_EXEC
#define MFD_EXEC 0x10U                                  /* new in Linux 6.3 */
#endif
#define REAL(name) static __typeof__(name) *real; if (!real) real = (__typeof__(name) *)dlsym(RTLD_NEXT, #name)

static uint64_t seed;
static int memory = -1;                                 /* the descriptor that was handed over */
static int unnamed = -1;                                /* the newest file without a name, until it gets its size */
static char *sockets = "";                              /* the list; what may not be used (again) is crossed out in it */

/* An error for a person: on the kernel's own output, which is the board's console. No memory is asked for here. */
static void say(const char *what, const char *which)
{
    char line[300];
    int n = snprintf(line, sizeof line, "noise.so: %s%s\n", what, which);
    if (n > (int)sizeof line - 1) n = sizeof line - 1;
    int kept = errno;
    if (syscall(SYS_write, 2, line, n) < 0) { /* nobody listens */ }
    errno = kept;
}

/* A whole number in decimal, at most `most`, and nothing else up to `end` or the end of the text. */
static int decimal(const char *text, char end, uint64_t most, uint64_t *value)
{
    const char *at = text;
    for (*value = 0; *at >= '0' && *at <= '9'; at++) {
        if (*value > (most - (*at - '0')) / 10) return 0;
        *value = *value * 10 + (*at - '0');
    }
    return at > text && (!*at || *at == end);
}

/* 1. Random numbers from the seed. Linux feeds its own generator from here at the start; splitmix64, one byte a step. */
ssize_t getrandom(void *buffer, size_t length, unsigned flags)
{
    unsigned char *to = buffer;
    (void)flags;
    for (size_t i = 0; i < length; i++) {
        uint64_t z = seed += 0x9e3779b97f4a7c15u;
        z = (z ^ z >> 30) * 0xbf58476d1ce4e5b9u;
        z = (z ^ z >> 27) * 0x94d049bb133111ebu;
        to[i] = (z ^ z >> 31) >> 24;
    }
    return length;
}

/* 2. Linux before 6.3 does not know the flag "may hold programs" and allows it without. */
int memfd_create(const char *name, unsigned flags)
{
    REAL(memfd_create);
    int fd = real(name, flags);
    return fd < 0 && errno == EINVAL && flags & MFD_EXEC ? real(name, flags & ~MFD_EXEC) : fd;
}

/* 3. The board's memory. The kernel makes files without a name: small ones for trials (how many depends on its mode),
 *    and one for the memory. It gives each its size by writing one zero at the last place. So the size tells which one
 *    is the memory: there the file that the controller made takes its place, and nothing is written, because it has its
 *    size already and Linux would count the place in the file against the limit on written files. */
#define OPEN(name)                                                                                                     \
    int name(const char *path, int flags, ...)                                                                         \
    {                                                                                                                  \
        REAL(name);                                                                                                    \
        if ((flags & O_TMPFILE) == O_TMPFILE) return unnamed = memfd_create("trial", MFD_CLOEXEC | MFD_EXEC);          \
        va_list rest;                                                                                                  \
        va_start(rest, flags);                                                                                         \
        mode_t mode = flags & O_CREAT ? va_arg(rest, mode_t) : 0;                                                      \
        va_end(rest);                                                                                                  \
        return real(path, flags, mode);                                                                                \
    }
OPEN(open)
OPEN(open64)
ssize_t write(int fd, const void *data, size_t length)
{
    REAL(write);
    if (fd < 0 || fd != unnamed) return real(fd, data, length);
    unnamed = -1;
    off_t size = lseek(fd, 0, SEEK_CUR) + length;
    if (size <= 65536) return real(fd, data, length);   /* a trial: one page */
    struct stat file;
    if (memory < 0 || fstat(memory, &file)) say("the board's memory file was not handed over", "");
    else if (file.st_size != size) say("the board's memory file has another size than the kernel's \"mem=\"", "");
    else if (dup3(memory, fd, O_CLOEXEC) >= 0) { close(memory); memory = -1; return length; }
    errno = EPERM;
    return -1;
}

/* 4. Sockets that the controller has connected already. So the fence can refuse every new one. A handed number is free
 *    after its use and soon belongs to something else, so its name and its number are crossed out then. */
#define EACH(entry) for (char *entry = sockets; entry; entry = strchr(entry, ','), entry = entry ? entry + 1 : 0)
static int handed(const char *entry, const char *name)  /* its descriptor; -1: none, or the entry has another name */
{
    const char *is = memrchr(entry, '=', strcspn(entry, ","));
    uint64_t fd;
    if (!is || !decimal(is + 1, ',', INT32_MAX, &fd)) return -1;
    return name && (strlen(name) != (size_t)(is - entry) || memcmp(name, entry, is - entry)) ? -1 : (int)fd;
}
int socket(int family, int type, int protocol)
{
    (void)protocol;
    if (family == AF_UNIX && type == SOCK_STREAM) return open("/dev/null", O_RDONLY | O_CLOEXEC);     /* connect() puts the real one here */
    if (family != AF_UNIX || type != SOCK_DGRAM) say("the kernel wants a socket of a kind that no board has", "");
    errno = EPERM;                                      /* without a word for the kernel's management console */
    return -1;
}
int connect(int fd, const struct sockaddr *to, socklen_t length)
{
    char path[sizeof ((struct sockaddr_un *)to)->sun_path + 1] = "";
    if (to->sa_family == AF_UNIX && length > sizeof(sa_family_t))
        strncpy(path, ((const struct sockaddr_un *)to)->sun_path, sizeof path - 1);
    int from = -1;
    EACH(entry) if (from < 0 && *path) from = handed(entry, path);
    if (from >= 0 && dup3(from, fd, O_CLOEXEC) >= 0) {
        EACH(entry) if (handed(entry, path) >= 0 || handed(entry, 0) == from) *entry = 1;
        return close(from), 0;
    }
    say("a socket was not handed over: ", path);
    errno = ENOENT;
    return -1;
}

/* 5. A signal to another process waits for the keeper's answer. The kernel gets SIGIO all the time, which would break
 *    the waiting off, and the signal would be lost or sent twice. So all signals wait meanwhile. A signal to the own
 *    process goes straight on, with no call after it: a start test of the kernel looks at exactly the next call. */
int kill(pid_t target, int number)
{
    if (target == getpid()) return syscall(SYS_kill, target, number);
    sigset_t all, before;
    sigfillset(&all);
    sigprocmask(SIG_BLOCK, &all, &before);
    int result = syscall(SYS_kill, target, number), kept = errno;
    sigprocmask(SIG_SETMASK, &before, 0);
    errno = kept;
    return result;
}

/* 6. The heap directly behind the program. Where the random placing of memory cannot be switched off (Docker's default
 *    rights), the kernel would add the gap to the board's memory, and every run would have another size. */
static int program_end(struct dl_phdr_info *info, size_t size, void *end)
{
    (void)size;
    for (int i = 0; i < info->dlpi_phnum; i++) {
        uintptr_t e = info->dlpi_addr + info->dlpi_phdr[i].p_vaddr + info->dlpi_phdr[i].p_memsz;
        if (info->dlpi_phdr[i].p_type == PT_LOAD && e > *(uintptr_t *)end) *(uintptr_t *)end = e;
    }
    return 1;                                           /* the first entry is the program itself, the others are libraries */
}
static void heap_back(void)
{
    uintptr_t end = 0, now = (uintptr_t)sbrk(0);
    dl_iterate_phdr(program_end, &end);
    end = (end + 4095) & ~(uintptr_t)4095;
    if (now - end < 1 << 20) return;                    /* the kernel leaves a gap under 1 MB out of its count */
    char text[2048], *word;
    int fd = open("/proc/self/stat", O_RDONLY | O_CLOEXEC);
    ssize_t n = fd < 0 ? -1 : read(fd, text, sizeof text - 1);
    if (fd >= 0) close(fd);
    if (n <= 0) { say("/proc/self/stat cannot be read, so the board's memory has another size in every run", ""); return; }
    text[n] = 0;
    unsigned long field[53] = { 0 };                    /* numbered as in the manual page proc(5) */
    word = strrchr(text, ')');                          /* the end of field 2; a name can hold spaces */
    int i = 3;
    for (word = word ? strtok(word + 1, " ") : 0; word && i < 53; word = strtok(0, " ")) field[i++] = strtoul(word, 0, 10);
    struct prctl_mm_map map = { .start_code = field[26], .end_code = field[27], .start_stack = field[28], .start_data = field[45],
        .end_data = field[46], .start_brk = end, .brk = end, .arg_start = field[48], .arg_end = field[49], .env_start = field[50],
        .env_end = field[51], .exe_fd = -1 };
    if (prctl(PR_SET_MM, PR_SET_MM_MAP, &map, sizeof map, 0)) say("the heap could not be moved: ", strerror(errno));
    else if (sbrk(0) != (void *)end) { extern void *__curbrk; __curbrk = (void *)end; }       /* the C library keeps its own copy */
}

__attribute__((constructor)) static void begin(void)
{
    char *s = getenv("MECHMESH_SEED"), *m = getenv("MECHMESH_MEMORY"), *l = getenv("MECHMESH_SOCKETS");
    if (!s || !decimal(s, 0, UINT64_MAX, &seed)) { say("MECHMESH_SEED is missing or no whole number, so no run could be repeated", ""); _exit(2); }
    uint64_t fd;
    struct stat file;
    if (m && decimal(m, 0, INT32_MAX, &fd) && !fstat(fd, &file) && S_ISREG(file.st_mode)) memory = fd;
    if (l) sockets = l;
    EACH(entry) {                                       /* what is not there now must not be found there later */
        int from = handed(entry, 0), kind = 0;
        socklen_t length = sizeof kind;
        if (from >= 0 && (getsockopt(from, SOL_SOCKET, SO_TYPE, &kind, &length) || kind != SOCK_STREAM)) *entry = 1;
    }
    heap_back();
}
