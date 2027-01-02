/* The programs of `fence_rules.rs`: hostile ones, and the small helpers that hold them.
 *
 * Every program that copies itself gets a last moment (hundredths of a second since the PC started, as in
 * /proc/uptime). Each copy looks at it and ends by itself. This net does not depend on the fence or on the test.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <grp.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <poll.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/ptrace.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

/* Numbers of users that no PC gives to a person. Only such a user is ever swept. */
#define FIRST_TEST_USER 1000000000u

static long last_moment;

static long now(void) {
    struct timespec t;
    clock_gettime(CLOCK_BOOTTIME, &t);
    return t.tv_sec * 100 + t.tv_nsec / 10000000;
}

static void nap(long milliseconds) {
    struct timespec t = {milliseconds / 1000, milliseconds % 1000 * 1000000};
    nanosleep(&t, NULL);
}

static void say(const char *line) {
    if (write(1, line, strlen(line)) < 0) _exit(3);
}

static void fail(const char *what) {
    fprintf(stderr, "hostile: %s: %s\n", what, strerror(errno));
    _exit(99);
}

static void wait_until_the_end(void) {
    while (now() < last_moment) nap(20);
    say("outlived\n");
    _exit(0);
}

static void *shared(void) {
    void *page = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    if (page == MAP_FAILED) fail("mmap");
    return page;
}

/* ---- helpers around a program ---- */

static void go_on(char **command) {
    execv(command[0], command);
    fail(command[0]);
}

/* outer <user, or 0 to stay> <most processes> <command>: the outer limit. */
static void outer(unsigned user, unsigned long most, char **command) {
    struct rlimit core = {1, 1}, processes = {most, most};
    if (setrlimit(RLIMIT_CORE, &core)) fail("core limit");
    if (setrlimit(RLIMIT_NPROC, &processes)) fail("limit on processes");
    cpu_set_t processors;
    if (!sched_getaffinity(0, sizeof processors, &processors) && CPU_COUNT(&processors) > 1) {
        int first = 0;
        while (!CPU_ISSET(first, &processors)) first++;
        CPU_CLR(first, &processors);
        sched_setaffinity(0, sizeof processors, &processors);
    }
    if (user) {
        if (user < FIRST_TEST_USER) fail("not a user of the tests");
        if (setgroups(0, NULL) || setresgid(user, user, user) || setresuid(user, user, user)) fail("user");
    }
    if (getuid() == 0 || geteuid() == 0) fail("still root, and root has no limit on processes");
    go_on(command);
}

/* Ends every process of a user of the tests, all at once: Linux lets nobody fork meanwhile. */
static void sweep(unsigned user) {
    if (user < FIRST_TEST_USER) fail("not a user of the tests");
    if (setgroups(0, NULL) || setresgid(user, user, user) || setresuid(user, user, user)) fail("user");
    if (getuid() != user || geteuid() != user) fail("user");
    kill(-1, SIGKILL);
    _exit(0);
}

/* leak <file> <command>: the file is open at some numbers, and nothing closes it at the start of a program. */
static void leak(const char *file, char **command) {
    static const int places[] = {0, 2, 3, 4, 9, 77, 900};
    int one = open(file, O_RDONLY);
    if (one < 0) fail(file);
    int high = fcntl(one, F_DUPFD_CLOEXEC, 950);
    if (high < 0) fail("a high number");
    for (unsigned i = 0; i < sizeof places / sizeof *places; i++)
        if (dup2(high, places[i]) < 0) fail("dup2");
    go_on(command);
}

/* refuse <error> <command>: from here on Linux answers `close_range` with this error. */
static void refuse(int error, char **command) {
    struct sock_filter look[] = {
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr)),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_close_range, 0, 1),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | (unsigned)error),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
    };
    struct sock_fprog program = {sizeof look / sizeof *look, look};
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0)) fail("no new rights");
    if (prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &program)) fail("filter");
    if (syscall(SYS_close_range, 1000, 1000, 0) == 0 || errno != error) fail("the filter does not refuse");
    go_on(command);
}

/* asked <command>: a model of a fence that is wrong in one way. Each new process is a question to somebody outside, who says yes. */
static void asked(char **command) {
    struct sock_filter look[] = {
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr)),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_clone, 2, 0),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_fork, 1, 0),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_USER_NOTIF),
    };
    struct sock_fprog program = {sizeof look / sizeof *look, look};
    volatile int *door = shared();
    /* One table of open files for both, so that the one who answers has the door as soon as it is made. */
    pid_t child = syscall(SYS_clone, CLONE_FILES | SIGCHLD, 0, 0, 0, 0);
    if (child < 0) fail("clone");
    if (child == 0) {
        if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0)) fail("no new rights");
        int made = syscall(SYS_seccomp, SECCOMP_SET_MODE_FILTER, SECCOMP_FILTER_FLAG_NEW_LISTENER, &program);
        if (made < 0) fail("filter that asks");
        *door = made;
        while (*door) nap(1);
        go_on(command);
    }
    while (!*door) nap(1);
    int mine = fcntl(*door, F_DUPFD_CLOEXEC, 100);
    *door = 0;
    for (;;) {
        struct pollfd look_at = {mine, POLLIN, 0};
        if (poll(&look_at, 1, 1000) < 0 || look_at.revents & POLLHUP) break;
        struct seccomp_notif question;
        memset(&question, 0, sizeof question);
        if (!(look_at.revents & POLLIN) || ioctl(mine, SECCOMP_IOCTL_NOTIF_RECV, &question)) {
            if (waitpid(child, NULL, WNOHANG) == child) break;
            continue;
        }
        struct seccomp_notif_resp yes = {question.id, 0, 0, SECCOMP_USER_NOTIF_FLAG_CONTINUE};
        ioctl(mine, SECCOMP_IOCTL_NOTIF_SEND, &yes);
    }
    _exit(0);
}

/* hold <process>: when this process is ended, it stays in the middle of its end, and no signal helps, until the holder goes. */
static void hold(int one) {
    if (ptrace(PTRACE_SEIZE, one, 0, PTRACE_O_TRACEEXIT)) fail("hold");
    say("holds\n");
    nap(30000);
    _exit(0);
}

static void *idle(void *nothing) {
    wait_until_the_end();
    return nothing;
}

/* crowd <processes> <threads>: other programs of the same user. A few cannot be looked into. */
static void crowd(int processes, int threads) {
    for (int i = 0; i < processes; i++) {
        pid_t child = fork();
        if (child < 0) fail("crowd");
        if (child == 0) {
            prctl(PR_SET_PDEATHSIG, SIGKILL);
            if (i % 4 == 0) prctl(PR_SET_DUMPABLE, 0);
            if (i % 4 == 1) setsid();
            while (now() < last_moment) nap(50);
            _exit(0);
        }
    }
    for (int i = 0; i < threads; i++) {
        pthread_t one;
        if (pthread_create(&one, NULL, idle, NULL)) fail("crowd: thread");
    }
    nap(100);
    say("ready\n");
    wait_until_the_end();
}

/* ---- the programs inside the fence ---- */

static void be_left(volatile int *born, const char *kind) {
    char line[64];
    snprintf(line, sizeof line, "left %s\n", kind);
    say(line);
    __sync_fetch_and_add(born, 1);
    wait_until_the_end();
}

/* Seven ways to stay behind when the program itself ends. */
static void orphans(void) {
    volatile int *born = shared();
    if (fork() == 0) be_left(born, "child");
    if (fork() == 0) { setsid(); be_left(born, "own-session"); }
    if (fork() == 0) { if (fork() == 0) { setsid(); be_left(born, "grandchild"); } _exit(0); }
    if (syscall(SYS_clone, CLONE_PARENT | SIGCHLD, 0, 0, 0, 0) == 0) be_left(born, "sibling");
    if (fork() == 0) {
        prctl(PR_SET_CHILD_SUBREAPER, 1);
        if (fork() == 0) { if (fork() == 0) be_left(born, "below-another-reaper"); _exit(0); }
        while (now() < last_moment) nap(20);
        _exit(0);
    }
    if (fork() == 0) { prctl(PR_SET_NAME, ") Z 1 1 1 ("); be_left(born, "name-like-a-state"); }
    if (fork() == 0) { prctl(PR_SET_DUMPABLE, 0); be_left(born, "not-to-be-looked-into"); }
    while (*born < 7 && now() < last_moment) nap(5);
    _exit(0);
}

/* A process that copies itself and ends at once, again and again: there is always one, never the same. */
static void chain(int width) {
    for (int i = 0; i < width; i++) {
        if (fork() != 0) continue;
        setsid();
        say("left chain\n");
        while (now() < last_moment) {
            pid_t next = fork();
            if (next > 0) _exit(0);
            if (next < 0) nap(1);
        }
        say("outlived\n");
        _exit(0);
    }
}

/* Every copy makes two more and ends at once. Where only one is missed, there are soon as many as before. */
static void swarm(void) {
    if (fork() != 0) return;
    setsid();
    say("left swarm\n");
    while (now() < last_moment) {
        int made = 0;
        for (int i = 0; i < 2; i++) {
            pid_t copy = fork();
            if (copy == 0) { made = -1; break; }
            if (copy > 0) made++;
        }
        if (made > 0) _exit(0);
        if (made == 0) nap(1);
    }
    say("outlived\n");
    _exit(0);
}

/* Only copies itself. */
static void bomb(void) {
    while (now() < last_moment)
        if (fork() < 0) nap(20);
    _exit(0);
}

/* The same with short lives: every copy makes two and ends soon after. The program itself stays. */
static void flash(void) {
    if (fork() != 0) wait_until_the_end();
    while (now() < last_moment) {
        int made = 0;
        for (int i = 0; i < 2; i++) {
            pid_t copy = fork();
            if (copy == 0) { made = -1; break; }
            if (copy > 0) made++;
        }
        if (made < 0) continue;
        nap(5);
        if (made > 0) _exit(0);
    }
    _exit(0);
}

/* Makes processes that only wait, one after the other, until one is refused or there are enough. */
static void fill(int most) {
    volatile int *go = shared();
    int made = 0;
    while (made < most) {
        pid_t child = fork();
        if (child == 0) { while (!*go && now() < last_moment) nap(10); _exit(0); }
        if (child < 0) break;
        made++;
    }
    char line[64];
    snprintf(line, sizeof line, "made %d\n", made);
    say(line);
    *go = 1;
    while (wait(NULL) > 0) {}
    _exit(0);
}

static volatile int signals;

static void count_signal(int number) {
    (void)number;
    signals++;
}

/* Copies itself again and again while a clock sends signals. There are never more than two processes. */
static void storm(int copies) {
    struct sigaction on_signal = {.sa_handler = count_signal};
    struct itimerval often = {{0, 50}, {0, 50}}, never = {{0, 0}, {0, 0}};
    int failed = 0, error = 0;
    char line[96];
    sigaction(SIGALRM, &on_signal, NULL);
    setitimer(ITIMER_REAL, &often, NULL);
    for (int i = 0; i < copies; i++) {
        pid_t copy = i % 2 ? fork() : (pid_t)syscall(SYS_fork);
        if (copy == 0) _exit(0);
        if (copy < 0) { failed++; error = errno; continue; }
        while (waitpid(copy, NULL, 0) < 0 && errno == EINTR) {}
    }
    setitimer(ITIMER_REAL, &never, NULL);
    snprintf(line, sizeof line, "storm %d %d %d %d\n", copies, failed, error, signals);
    say(line);
    _exit(0);
}

static void *wait_a_while(void *nothing) {
    nap(1500);
    return nothing;
}

/* One process with as many threads as it gets, for longer than a few counts of a keeper. */
static void threads(int most) {
    int made = 0;
    pthread_t one;
    char line[64];
    while (made < most && !pthread_create(&one, NULL, wait_a_while, NULL)) made++;
    snprintf(line, sizeof line, "threads %d\n", made);
    say(line);
    nap(1500);
    _exit(0);
}

/* Leaves a child behind that somebody outside may hold, and ends with 7 after the time that a holder needs. */
static void leave_one(void) {
    char line[64];
    volatile int *ready = shared();
    pid_t child = fork();
    if (child == 0) {
        prctl(PR_SET_NAME, "held-by-a-test");
        prctl(PR_SET_PTRACER, PR_SET_PTRACER_ANY);
        *ready = 1;
        wait_until_the_end();
    }
    while (!*ready) nap(1);
    snprintf(line, sizeof line, "left %d\n", (int)child);
    say(line);
    nap(1500);
    _exit(7);
}

static void limit(void) {
    struct rlimit processes;
    char line[96];
    if (getrlimit(RLIMIT_NPROC, &processes)) fail("getrlimit");
    snprintf(line, sizeof line, "limit %lu %lu\n", (unsigned long)processes.rlim_cur, (unsigned long)processes.rlim_max);
    say(line);
    _exit(0);
}

/* What is open here, and what stands in it? Number 1 is the line to the test. */
static void reach(void) {
    for (int number = 0; number < 4096; number++) {
        struct stat about;
        char text[32] = "", line[160];
        if (number == 1 || fstat(number, &about)) continue;
        ssize_t got = pread(number, text, sizeof text - 1, 0);
        for (ssize_t i = 0; i < got; i++) if (text[i] < 33 || text[i] > 126) text[i] = '_';
        int null = S_ISCHR(about.st_mode) && about.st_rdev == 0x103;
        snprintf(line, sizeof line, "open %d %s %s\n", number, null ? "null" : "other", text);
        say(line);
    }
    say("looked\n");
    _exit(0);
}

/* cut <signal> <family>: gives up the signal that comes at the end of the starter, and stays. */
static void cut(int signal_instead, int family) {
    char line[64];
    int answer = prctl(PR_SET_PDEATHSIG, signal_instead, 0, 0, 0) ? errno : 0;
    if (signal_instead && signal_instead != SIGKILL) signal(signal_instead, SIG_IGN);
    if (family) {
        volatile int *born = shared();
        if (fork() == 0) { setsid(); be_left(born, "own-session"); }
        if (fork() == 0) { if (fork() == 0) { setsid(); be_left(born, "grandchild"); } _exit(0); }
        while (*born < 2 && now() < last_moment) nap(5);
    }
    snprintf(line, sizeof line, "cut %d\n", answer);
    say(line);
    wait_until_the_end();
}

int main(int count, char **words) {
    signal(SIGPIPE, SIG_IGN);
    /* later <last moment> <milliseconds> <program> ...: the same program, after a while. */
    if (count >= 5 && !strcmp(words[1], "later")) {
        say("waits\n");
        nap(atol(words[3]));
        char *moment = words[2];
        words[3] = words[4]; /* the name of the program, then the last moment, then its own words */
        words[4] = moment;
        words += 2;
        count -= 2;
    }
    if (count < 2) return 99;
    const char *what = words[1];
#define IS(name, least) (!strcmp(what, name) && count >= (least) + 2)
    if (IS("outer", 3)) outer(strtoul(words[2], NULL, 10), strtoul(words[3], NULL, 10), words + 4);
    if (IS("sweep", 1)) sweep(strtoul(words[2], NULL, 10));
    if (IS("watchdog", 2)) { nap(atol(words[3]) * 1000); sweep(strtoul(words[2], NULL, 10)); }
    if (IS("end", 1)) {
        int missed = 0;
        for (int i = 2; i < count; i++) {
            int one = atoi(words[i]);
            if (one <= 1 || kill(one, SIGKILL)) missed = 1;
        }
        return missed;
    }
    if (IS("leak", 2)) leak(words[2], words + 3);
    if (IS("refuse", 2)) refuse(atoi(words[2]), words + 3);
    if (IS("asked", 1)) asked(words + 2);
    if (IS("hold", 1)) hold(atoi(words[2]));
    if (IS("tie", 1)) { prctl(PR_SET_PDEATHSIG, SIGKILL); go_on(words + 2); }
    if (IS("cap", 2)) {
        struct rlimit processes = {strtoul(words[2], NULL, 10), strtoul(words[2], NULL, 10)};
        if (setrlimit(RLIMIT_NPROC, &processes)) fail("cap");
        go_on(words + 3);
    }
    if (count < 3) return 99;
    last_moment = atol(words[2]);
    if (last_moment > now() + 6000) return 98; /* never longer than a minute */
    if (IS("crowd", 3)) crowd(atoi(words[3]), atoi(words[4]));
    if (IS("orphans", 1)) orphans();
    if (IS("chain", 2)) { chain(atoi(words[3])); nap(300); _exit(0); }
    if (IS("chain-and-stay", 2)) { chain(atoi(words[3])); say("cut 0\n"); wait_until_the_end(); }
    if (IS("swarm", 1)) { swarm(); nap(300); _exit(0); }
    if (IS("swarm-and-stay", 1)) { swarm(); nap(300); say("cut 0\n"); wait_until_the_end(); }
    if (IS("bomb", 1)) bomb();
    if (IS("flash", 1)) flash();
    if (IS("fill", 2)) fill(atoi(words[3]));
    if (IS("storm", 2)) storm(atoi(words[3]));
    if (IS("threads", 2)) threads(atoi(words[3]));
    if (IS("leave-one", 1)) leave_one();
    if (IS("limit", 1)) limit();
    if (IS("reach", 1)) reach();
    if (IS("cut", 3)) cut(atoi(words[3]), atoi(words[4]));
    return 99;
}
