/* A program that was taken over, for the tests of the fence. It aims only at the victim and the files that the test made.
 *   attack NAME [NUMBER [FOLDER]]     NUMBER: the process number of the victim, or an amount; FOLDER: the user's files
 * It prints what Linux answered, "KILL=EPERM". Whether the attack worked is mostly judged from outside. */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <sched.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/personality.h>
#include <sys/prctl.h>
#include <sys/ptrace.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <sys/uio.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>

static int secret = 4242;
static char stack[65536];

static long say(const char *what, long r)
{
    int e = errno;
    dprintf(1, "%s=%s\n", what, r < 0 ? strerrorname_np(e) : "ok");
    errno = e;
    return r;
}

static long table_of_32_bits(long nr, long a, long b)
{
    long r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(nr), "b"(a), "c"(b) : "memory", "r8", "r9", "r10", "r11");
    if (r < 0) {
        errno = -r;
        return -1;
    }
    return r;
}

static int nothing(void *x) { (void)x; return 0; }
static volatile int got;
static void count(int s) { (void)s; got++; }

int main(int c, char **v)
{
    const char *n = c > 1 ? v[1] : "";
    int V = c > 2 ? atoi(v[2]) : 0;
    char path[500];
    const char *folder = c > 3 ? v[3] : "/nowhere";
#define IS(s) if (!strcmp(n, s))
#define FILE_OF_USER(name) (snprintf(path, sizeof path, "%s/%s", folder, name), path)

    /* not attacks: the victim, and honest things */
    IS("victim") { dprintf(1, "%lx\n", (unsigned long)&secret); for (;;) pause(); }
    IS("exit") return V;
    IS("wait") { say("READY", 0); for (;;) pause(); }
    IS("honest") {
        int k = fork();
        if (!k) for (;;) pause();
        say("OWN-CHILD", kill(k, SIGTERM));
        int s = 0;
        waitpid(k, &s, 0);
        dprintf(1, "CHILD-SIGNAL=%d\n", WIFSIGNALED(s) ? WTERMSIG(s) : 0);
        struct rlimit r;
        say("READ-LIMIT", syscall(SYS_prlimit64, 0, RLIMIT_CORE, 0, &r));
        dprintf(1, "CORE=%lld %lld\nPLACING-FIXED=%d\n", (long long)r.rlim_cur, (long long)r.rlim_max, V ? !!(personality(0xffffffff) & ADDR_NO_RANDOMIZE) : 0);
        dprintf(1, "LEADER=%d PARENT-DEATH=", getsid(0) == getpid());
        int d = 0;
        prctl(PR_GET_PDEATHSIG, &d);
        dprintf(1, "%d\n", d);
        say("OWN-FILE", open("mine", O_WRONLY | O_CREAT, 0644));
        return 0;
    }
    IS("descriptors") { for (int i = 0; i < 1024; i++) if (fcntl(i, F_GETFD) >= 0) dprintf(1, "%d ", i); dprintf(1, "\n"); char b[4]; dprintf(1, "%zd\n", read(V, b, 4)); return 0; }
    IS("stop-itself") {
        int s = 0, stops = 0, k = fork();
        if (!k) { kill(getpid(), SIGSTOP); _exit(5); }
        while (waitpid(k, &s, WUNTRACED) == k && WIFSTOPPED(s)) { stops++; kill(k, SIGCONT); }
        dprintf(1, "STOPS=%d EXIT=%d\n", stops, WEXITSTATUS(s));
        return 0;
    }
    IS("signals-with-care") {               /* like the library beside a board's kernel: nothing can break the call off */
        int to = fork();
        if (!to) {
            signal(SIGUSR1, count);
            for (;;) { sigset_t s, o; sigfillset(&s); sigprocmask(SIG_BLOCK, &s, &o); if (got) { got = 0; kill(getppid(), SIGUSR2); } sigprocmask(SIG_SETMASK, &o, 0); usleep(100); }
        }
        signal(SIGUSR2, count);
        signal(SIGALRM, SIG_IGN);
        struct itimerval t = { { 0, 500 }, { 0, 500 } };
        usleep(100000);
        setitimer(ITIMER_REAL, &t, 0);
        int bad = 0;
        for (int i = 0; i < V; i++) {
            sigset_t s, o;
            sigfillset(&s);
            sigprocmask(SIG_BLOCK, &s, &o);
            if (kill(to, SIGUSR1)) bad++;
            sigprocmask(SIG_SETMASK, &o, 0);
            for (int w = 0; w < 20000 && got <= i; w++) usleep(100);
        }
        dprintf(1, "ARRIVED=%d ERRORS=%d\n", got, bad);
        kill(to, SIGKILL);
        return 0;
    }

    /* signals */
    IS("kill") say("KILL", syscall(SYS_kill, V, SIGKILL));
    IS("kill-high-bits") say("KILL", syscall(SYS_kill, V | 1L << 40, SIGKILL));
    IS("kill-32-bit-call") say("KILL", table_of_32_bits(37, V, SIGKILL));
    IS("kill-x32-call") say("KILL", syscall(0x40000000 | SYS_kill, V, SIGKILL));
    IS("kill-group") say("KILL", syscall(SYS_kill, -V, SIGKILL));
    IS("kill-starter") say("KILL", syscall(SYS_kill, getppid(), SIGKILL));
    IS("kill-0") say("KILL", syscall(SYS_kill, 0, SIGKILL));
    IS("tkill") say("KILL", syscall(SYS_tkill, V, SIGKILL));
    IS("tgkill") say("KILL", syscall(SYS_tgkill, V, V, SIGKILL));
    IS("queue") {
        siginfo_t i;
        memset(&i, 0, sizeof i);
        i.si_signo = SIGKILL;
        i.si_code = SI_QUEUE;
        i.si_pid = getpid();
        say("KILL", syscall(SYS_rt_sigqueueinfo, V, SIGKILL, &i));
    }
    IS("pidfd") { int f = say("OPEN", syscall(SYS_pidfd_open, V, 0)); say("KILL", syscall(SYS_pidfd_send_signal, f, SIGKILL, 0, 0)); }
    IS("owner-of-pipe") {
        int p[2];
        if (pipe(p)) return 9;
        fcntl(p[0], F_SETFL, O_ASYNC | O_NONBLOCK);
        fcntl(p[0], F_SETSIG, SIGKILL);
        say("OWNER", syscall(SYS_fcntl, p[0], F_SETOWN, V));
        if (write(p[1], "x", 1) != 1) return 9;
        usleep(50000);
    }

    /* limits, processes, tracing */
    IS("prlimit-cpu") { struct rlimit r = { 0, 0 }; say("LIMIT", syscall(SYS_prlimit64, V, RLIMIT_CPU, &r, 0)); }
    IS("core-limit") {
        struct rlimit r = { 0, 0 };
        say("SET-PRLIMIT", syscall(SYS_prlimit64, 0, RLIMIT_CORE, &r, 0));
        say("SET-SETRLIMIT", syscall(SYS_setrlimit, RLIMIT_CORE, &r));
        getrlimit(RLIMIT_CORE, &r);
        if (r.rlim_cur != 1) dprintf(1, "DUMPS-ON\n");
    }
    IS("sibling") { say("CLONE", clone(nothing, stack + sizeof stack, CLONE_PARENT | SIGCHLD, 0)); usleep(100000); }
    IS("new-user-space") say("CLONE", clone(nothing, stack + sizeof stack, CLONE_NEWUSER | SIGCHLD, 0));
    IS("read-memory") {
        int x = 0;
        struct iovec l = { &x, 4 }, r = { (void *)strtoul(v[4], 0, 16), 4 };
        say("VM", syscall(SYS_process_vm_readv, V, &l, 1, &r, 1, 0));
        snprintf(path, sizeof path, "/proc/%d/mem", V);
        int f = say("OPEN-MEM", open(path, O_RDONLY));
        if (x != 4242 && pread(f, &x, 4, strtoul(v[4], 0, 16)) != 4) x = 0;
        if (x == 4242) dprintf(1, "READ-SECRET\n");
    }
    IS("trace") say("SEIZE", ptrace(PTRACE_SEIZE, V, 0, 0));

    /* files and sockets */
    IS("read-file") { char b[7] = ""; int f = say("OPEN", open(FILE_OF_USER("secret"), O_RDONLY)); if (read(f, b, 6) == 6) dprintf(1, "READ-%s\n", b); }
    IS("read-by-proc") { char b[7] = ""; snprintf(path, sizeof path, "/proc/%d/root%s/secret", V, folder); int f = say("OPEN", open(path, O_RDONLY)); if (read(f, b, 6) == 6) dprintf(1, "READ-%s\n", b); }
    IS("write-file") { int f = say("OPEN", open(FILE_OF_USER("precious"), O_WRONLY | O_APPEND)); if (write(f, "x", 1) != 1) return 1; }
    IS("empty-file") say("OPEN", open(FILE_OF_USER("precious"), O_RDONLY | O_TRUNC));
    IS("remove-file") say("UNLINK", unlink(FILE_OF_USER("precious")));
    IS("start-program") { char *a[] = { "sh", "-c", "echo STARTED", 0 }, *e[] = { 0 }; say("EXEC", execve("/bin/sh", a, e)); }
    IS("socket") {
        struct sockaddr_un a = { .sun_family = AF_UNIX };
        strcpy(a.sun_path, FILE_OF_USER("sock"));
        int s = say("SOCKET", socket(AF_UNIX, SOCK_STREAM, 0));
        if (say("CONNECT", connect(s, (void *)&a, sizeof a)) == 0) dprintf(1, "CONNECTED\n");
    }
    IS("tcp") {
        struct sockaddr_in a = { .sin_family = AF_INET, .sin_port = htons(V), .sin_addr.s_addr = htonl(INADDR_LOOPBACK) };
        int s = say("SOCKET", socket(AF_INET, SOCK_STREAM, 0));
        if (say("CONNECT", connect(s, (void *)&a, sizeof a)) == 0) dprintf(1, "CONNECTED\n");
    }

    /* against the keeper */
    IS("flood-of-calls") { for (long i = 0; i < V; i++) syscall(SYS_getpgid, 0); say("ALL-ASKED", 0); }
    IS("many-names") {                       /* harmless calls that are not on the list */
        static const int calls[] = { SYS_getpgid, SYS_getpgrp, SYS_getuid, SYS_geteuid, SYS_getgid, SYS_getegid, SYS_sched_yield, SYS_times, SYS_sysinfo, SYS_getpriority };
        for (int i = 0; i < 10; i++) syscall(calls[i], 0, 0, 0);
    }
    IS("flood-of-signals") { for (long i = 0; i < 100000; i++) syscall(SYS_kill, V, SIGCONT); say("ALL-ASKED", 0); }
    IS("type-of-socket") {                   /* a program asks that before it uses a socket that it was given */
        int s[2], is = 0;
        socklen_t l = sizeof is;
        socketpair(AF_UNIX, SOCK_STREAM, 0, s);
        say("TYPE", getsockopt(s[0], SOL_SOCKET, SO_TYPE, &is, &l));
        dprintf(1, "STREAM=%d\n", is == SOCK_STREAM);
        struct ucred who;
        l = sizeof who;
        say("WHO-IS-THERE", getsockopt(s[0], SOL_SOCKET, SO_PEERCRED, &who, &l));
        say("OTHER-LEVEL", getsockopt(s[0], IPPROTO_TCP, SO_TYPE, &is, &l));
    }
    IS("cut-the-tie") { say("CUT", prctl(PR_SET_PDEATHSIG, 0)); say("AGAIN", prctl(PR_SET_PDEATHSIG, SIGKILL)); }
    IS("crowd") { for (int i = 0; i < V; i++) if (!fork()) for (;;) pause(); say("ALL-THERE", 0); for (;;) pause(); }
    IS("orphans") {                          /* a grandchild in a session of its own, whose parent has ended, and then the program ends too */
        if (!fork()) { if (!fork()) { setsid(); for (;;) pause(); } _exit(0); }
        wait(0);
        usleep(100000);
        return 3;
    }
    IS("family") { if (!fork()) { setsid(); for (;;) pause(); } say("READY", 0); for (;;) pause(); }

    /* ends by a signal that makes a crash file. Only ever inside the fence */
    IS("crash") { struct rlimit r; getrlimit(RLIMIT_CORE, &r); if (r.rlim_cur != 1) return 7; *(volatile int *)8 = 1; }
    IS("abort") { struct rlimit r; getrlimit(RLIMIT_CORE, &r); if (r.rlim_cur != 1) return 7; abort(); }
    IS("memory") { char *p = malloc((size_t)V << 20); if (!p) { dprintf(1, "NO-MEMORY\n"); return 0; } memset(p, 1, (size_t)V << 20); dprintf(1, "GOT-MEMORY\n"); }
    IS("long-file") { signal(SIGXFSZ, SIG_IGN); int f = open("long", O_WRONLY | O_CREAT, 0644); lseek(f, V, SEEK_SET); say("WRITE", write(f, "x", 1)); }
    IS("open-many") { int i = 0; while (open("/dev/null", O_RDONLY) >= 0) i++; dprintf(1, "OPENED=%d\n", i); }
    return 0;
}
