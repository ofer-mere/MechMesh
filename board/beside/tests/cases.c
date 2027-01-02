// SPDX-License-Identifier: Apache-2.0
// Rule tests for the library beside the board's kernel (`noise.so`). Written from its rules, not from its source.
//
// This one program plays both sides. Called as `cases <library> <empty folder>` it is the starter: for each case it
// prepares sockets and memory files at exact descriptor numbers, starts itself again with the library loaded, and
// compares what that second process printed. Called as `cases inside ...` it is the program beside the library: it
// stands for the board's kernel. `run.sh` builds and starts it; README.md lists the rules.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/personality.h>
#include <sys/random.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>

#define WORD 8    // every message on a socket has this length
#define WORDS 32  // so many messages wait on each socket, more than any case reads
#define MIB (1024 * 1024)

// ---------------------------------------------------------------------------------------------------------------
// The program beside the library. Its arguments are small orders; each prints one line.

static int inside(int argc, char **argv) {
    int var[128];
    memset(var, -1, sizeof var);
    printf("main\n");
    fflush(stdout);
    for (int i = 2; i < argc; i++) {
        char *order = argv[i], *text = strchr(order, ':') + 1;
        int *v = &var[(unsigned char)text[0] & 127];
        switch (order[0]) {
        case 's':  // s:V       a new socket, kept in V
            *v = socket(AF_UNIX, SOCK_STREAM, 0);
            if (*v < 0) printf("socket failed: %s\n", strerrorname_np(errno));
            break;
        case 'c': {  // c:V:NAME  connect V to NAME
            struct sockaddr_un to = {.sun_family = AF_UNIX};
            snprintf(to.sun_path, sizeof to.sun_path, "%s", text + 2);
            int bad = connect(*v, (struct sockaddr *)&to, sizeof to);
            printf("connect %s %s\n", text + 2, bad ? strerrorname_np(errno) : "ok");
            break;
        }
        case 't': {  // t:V       who is at the other end of V? Read one word and send it back
            char word[WORD + 1] = "";
            if (recv(*v, word, WORD, MSG_DONTWAIT) == WORD && send(*v, word, WORD, MSG_NOSIGNAL) == WORD)
                printf("%c talks to %s\n", text[0], word);
            else
                printf("%c talks to nobody\n", text[0]);
            break;
        }
        case 'x':  // x:V       close V
            close(*v);
            break;
        case 'f':  // f:N       is the descriptor number N free?
            printf("number %s is %s\n", text, fcntl(atoi(text), F_GETFD) < 0 ? "free" : "taken");
            break;
        case 'r': {  // r:N       N random bytes
            unsigned char b[256];
            int n = atoi(text);
            if (getrandom(b, n, 0) != n) printf("getrandom failed");
            for (int k = 0; k < n; k++) printf("%02x", b[k]);
            printf("\n");
            break;
        }
        case 'm':    // m:SIZE    the board's memory: a file without a name, made as large as SIZE by one zero byte
        case 'M': {  // M:SIZE    the same through the C library's second name for it, open64
            off_t size = atoll(text);
            const char *home = getenv("HOME");
            int how = O_TMPFILE | O_RDWR | O_EXCL | O_CLOEXEC;
            int fd = order[0] == 'm' ? open(home, how, 0700) : open64(home, how, 0700);
            char zero = 0, mark[WORD + 1] = "";
            struct stat st;
            if (fd < 0 || lseek(fd, size - 1, SEEK_SET) != size - 1) {
                printf("no file: %s\n", strerrorname_np(errno));
            } else if (write(fd, &zero, 1) != 1) {
                printf("memory %s\n", strerrorname_np(errno));
            } else {
                if (pread(fd, mark, WORD, 0) != WORD || fstat(fd, &st)) mark[0] = '?';
                printf("memory is %s, %s\n", mark[0] ? mark : "its own", st.st_size == size ? "right size" : "wrong size");
            }
            break;
        }
        }
        fflush(stdout);
    }
    return 0;
}

// ---------------------------------------------------------------------------------------------------------------
// The starter.

enum what { NOTHING, SOCKET, FILE_OF };
struct give {       // what stands at one descriptor number when the program starts
    int at;         // the number
    enum what what;
    const char *who;  // what the other end says, or the first bytes of the file
    off_t size;       // of a file
};
struct start {
    const char *seed, *sockets, *memory;  // the three variables; NULL: not set
    struct give give[12];
    char ops[4096];  // the orders, with spaces between them
};
struct result {
    char out[16384], err[16384], wrong_ear[256];
    int code;
};

static const char *library, *folder;
static int failed, passed;

static void must(int ok, const char *what) {
    if (!ok) {
        fprintf(stderr, "the test itself failed: %s: %s\n", what, strerror(errno));
        exit(3);
    }
}

static int high(int fd) {  // out of the way of the numbers that a case asks for
    int up = fcntl(fd, F_DUPFD_CLOEXEC, 200);
    must(fd >= 0 && up >= 0, "a descriptor");
    close(fd);
    return up;
}

static void word_of(char word[WORD], const char *who) {
    memset(word, 0, WORD);
    memcpy(word, who, strnlen(who, WORD - 1));
}

static void read_all(int fd, char *to, size_t room) {
    size_t n = 0;
    ssize_t got;
    while (n < room - 1 && (got = read(fd, to + n, room - 1 - n)) > 0) n += got;
    to[n] = 0;
}

static void run(const struct start *s, struct result *r) {
    memset(r, 0, sizeof *r);
    int mine[12], theirs[12], gives = 0;
    for (; gives < 12 && s->give[gives].what; gives++) {
        const struct give *g = &s->give[gives];
        char word[WORD];
        word_of(word, g->who);
        mine[gives] = -1;
        if (g->what == SOCKET) {
            int p[2];
            must(!socketpair(AF_UNIX, SOCK_STREAM, 0, p), "socketpair");
            mine[gives] = high(p[0]);
            theirs[gives] = high(p[1]);
            for (int k = 0; k < WORDS; k++) must(write(mine[gives], word, WORD) == WORD, "greeting");
        } else {
            theirs[gives] = high(memfd_create("given", 0));
            must(!ftruncate(theirs[gives], g->size) && pwrite(theirs[gives], word, WORD, 0) == WORD, "file");
        }
    }
    // Outputs go to files, so that no amount of text can block.
    int out = high(memfd_create("out", 0)), err = high(memfd_create("err", 0)), null = high(open("/dev/null", O_RDWR));
    static char env[5][1024];
    char *envp[6], *argv[600] = {"cases", "inside"}, ops[sizeof s->ops];
    int e = 0, a = 2;
    snprintf(env[e], sizeof env[0], "LD_PRELOAD=%s", library), envp[e] = env[e], e++;
    snprintf(env[e], sizeof env[0], "HOME=%s", folder), envp[e] = env[e], e++;
    if (s->seed) snprintf(env[e], sizeof env[0], "MECHMESH_SEED=%s", s->seed), envp[e] = env[e], e++;
    if (s->sockets) snprintf(env[e], sizeof env[0], "MECHMESH_SOCKETS=%s", s->sockets), envp[e] = env[e], e++;
    if (s->memory) snprintf(env[e], sizeof env[0], "MECHMESH_MEMORY=%s", s->memory), envp[e] = env[e], e++;
    envp[e] = NULL;
    strcpy(ops, s->ops);
    for (char *w = strtok(ops, " "); w && a < 599; w = strtok(NULL, " ")) argv[a++] = w;
    argv[a] = NULL;
    fflush(stdout);
    pid_t child = fork();
    must(child >= 0, "fork");
    if (!child) {
        for (int fd = 3; fd < 200; fd++) close(fd);
        dup2(null, 0), dup2(out, 1), dup2(err, 2);
        for (int k = 0; k < gives; k++) dup2(theirs[k], s->give[k].at);
        personality(ADDR_NO_RANDOMIZE);  // as the real starter does; where it is refused the cases hold as well
        alarm(20);
        execve("/proc/self/exe", argv, envp);
        _exit(127);
    }
    int status;
    must(waitpid(child, &status, 0) == child, "waitpid");
    r->code = WIFEXITED(status) ? WEXITSTATUS(status) : 1000 + WTERMSIG(status);
    lseek(out, 0, SEEK_SET), lseek(err, 0, SEEK_SET);
    read_all(out, r->out, sizeof r->out), read_all(err, r->err, sizeof r->err);
    for (int k = 0; k < gives; k++) {
        close(theirs[k]);
        if (mine[k] < 0) continue;
        char word[WORD], heard[WORD];
        word_of(word, s->give[k].who);
        while (recv(mine[k], heard, WORD, MSG_DONTWAIT) == WORD)  // each partner hears only its own name
            if (memcmp(word, heard, WORD)) snprintf(r->wrong_ear, sizeof r->wrong_ear, "%s heard %.8s", s->give[k].who, heard);
        close(mine[k]);
    }
    close(out), close(err), close(null);
}

static int lines_with(const char *text, const char *line, int whole) {
    int n = 0;
    for (const char *p = text; *p;) {
        size_t len = strcspn(p, "\n"), want = strlen(line);
        if (len >= want && !memcmp(p, line, want) && (!whole || len == want)) n++;
        p += len + (p[len] == '\n');
    }
    return n;
}

static void one_line(const char *text) {
    for (; *text; text++) putchar(*text == '\n' ? '|' : *text);
}

static void report(const char *name, int ok, const char *expected, const struct result *r) {
    ok ? passed++ : failed++;
    printf("%s %s\n", ok ? "ok    " : "FAILED", name);
    if (ok) return;
    printf("         expected: "), one_line(expected);
    printf("\n         seen:     code %d; out: ", r->code), one_line(r->out);
    printf("; err: "), one_line(r->err);
    if (r->wrong_ear[0]) printf("; %s", r->wrong_ear);
    printf("\n");
}

// The program must end with 0 and print `out`. Names in `refused` (each followed by a space, one for each refusal) must
// give the line of R1, as often as they are listed. `memory_line`: a line about the memory must be there. No other
// line of the library may be there.
static int good(const struct start *s, struct result *r, const char *out, const char *refused, int memory_line) {
    char want[16384], names[2048], line[1200];
    run(s, r);
    snprintf(want, sizeof want, "main\n%s", out);
    int ok = r->code == 0 && !strcmp(r->out, want) && !r->wrong_ear[0], refusals = 0;
    snprintf(names, sizeof names, "%s", refused);
    for (char *w = strtok(names, " "); w; w = strtok(NULL, " ")) {
        int times = 0;
        refusals++;
        for (const char *p = refused; *p; p += strcspn(p, " ") + 1) times += !strncmp(p, w, strlen(w)) && p[strlen(w)] == ' ';
        snprintf(line, sizeof line, "noise.so: a socket was not handed over: %s", w);
        ok &= lines_with(r->err, line, 1) == times;
    }
    int all = lines_with(r->err, "noise.so:", 0);
    return ok && (memory_line ? all > refusals : all == refusals);
}

static void check(const char *name, const struct start *s, const char *out, const char *refused, int memory_line) {
    struct result r;
    char expected[16384];
    int ok = good(s, &r, out, refused, memory_line);
    snprintf(expected, sizeof expected, "code 0; out: main|%s; refused: %s%s", out, *refused ? refused : "none",
             memory_line ? "; a line about the memory" : "");
    report(name, ok, expected, &r);
}

static void add(char *to, size_t room, const char *form, ...) {
    size_t n = strlen(to);
    va_list l;
    va_start(l, form);
    must(vsnprintf(to + n, room - n, form, l) < (int)(room - n), "room for text");
    va_end(l);
}
#define ADD(to, ...) add(to, sizeof(to), __VA_ARGS__)

// ---------------------------------------------------------------------------------------------------------------
// R4. What was right stays.

#define SEED1 "8965fbeed190d712357401144b906fa5"
#define SEED2 "1c0bddff3f7baef658efe83161b8301e"

static void refused_start(const char *name, const char *seed) {
    struct start s = {.seed = seed, .ops = "r:16"};
    struct result r;
    run(&s, &r);
    report(name, r.code == 2 && !r.out[0] && lines_with(r.err, "noise.so:", 0) >= 1,
           "code 2 before main; a line that begins with noise.so:", &r);
}

static void rule4(void) {
    check("R4 seed 1 gives its known bytes", &(struct start){.seed = "1", .ops = "r:16"}, SEED1 "\n", "", 0);
    check("R4 seed 2 gives its known bytes", &(struct start){.seed = "2", .ops = "r:16"}, SEED2 "\n", "", 0);
    refused_start("R4 a missing seed ends with code 2", NULL);
    check("R4 the bytes follow from the seed alone, not from sockets and memory",
          &(struct start){.seed = "1", .sockets = "/b/a=3", .memory = "4", .ops = "r:16",
                          .give = {{3, SOCKET, "a", 0}, {4, FILE_OF, "starter", MIB}}}, SEED1 "\n", "", 0);
    check("R4 each name used once gets its own socket, and the starter's number is free again",
          &(struct start){.seed = "1", .sockets = "/b/a=3,/b/b=4,/b/c=5",
                          .give = {{3, SOCKET, "a", 0}, {4, SOCKET, "b", 0}, {5, SOCKET, "c", 0}},
                          .ops = "s:a s:b s:c f:3 f:4 f:5 c:b:/b/b f:3 f:4 f:5 c:a:/b/a c:c:/b/c f:3 f:4 f:5 t:a t:b t:c"},
          "number 3 is taken\nnumber 4 is taken\nnumber 5 is taken\nconnect /b/b ok\n"
          "number 3 is taken\nnumber 4 is free\nnumber 5 is taken\nconnect /b/a ok\nconnect /b/c ok\n"
          "number 3 is free\nnumber 4 is free\nnumber 5 is free\na talks to a\nb talks to b\nc talks to c\n", "", 0);
    static const char *const alike[][2] = {{"/b/u10=3,/b/u1=4,/b/u=5", "long names first"}, {"/b/u=5,/b/u1=4,/b/u10=3", "short names first"}};
    for (int i = 0; i < 2; i++) {
        char name[128];
        snprintf(name, sizeof name, "R4 names that begin alike are not mixed up, %s in the list", alike[i][1]);
        check(name,
              &(struct start){.seed = "1", .sockets = alike[i][0],
                              .give = {{3, SOCKET, "u10", 0}, {4, SOCKET, "u1", 0}, {5, SOCKET, "u", 0}},
                              .ops = "s:a c:a:/b/u1 s:b c:b:/b/u10 s:c c:c:/b/u s:d c:d:/b/u100 t:a t:b t:c t:d"},
              "connect /b/u1 ok\nconnect /b/u10 ok\nconnect /b/u ok\nconnect /b/u100 ENOENT\n"
              "a talks to u1\nb talks to u10\nc talks to u\nd talks to nobody\n", "/b/u100 ", 0);
    }
    check("R4 a name without any list is refused",
          &(struct start){.seed = "1", .ops = "s:a c:a:/b/a"}, "connect /b/a ENOENT\n", "/b/a ", 0);
    for (int second = 0; second < 2; second++) {
        char name[128], ops[32];
        const char *which = second ? "open64" : "open";
        struct start s = {.seed = "1", .memory = "3", .give = {{3, FILE_OF, "starter", MIB}}};
        snprintf(s.ops, sizeof s.ops, "%c:%d", second ? 'M' : 'm', MIB);
        snprintf(name, sizeof name, "R4 the starter's memory takes the place of the program's (%s)", which);
        check(name, &s, "memory is starter, right size\n", "", 0);
        snprintf(name, sizeof name, "R4 memory of another size is refused (%s)", which);
        s.give[0].size = 2 * MIB;
        check(name, &s, "memory EPERM\n", "", 1);
        snprintf(name, sizeof name, "R4 memory that was not handed over is refused (%s)", which);
        s.memory = NULL, s.give[0].what = NOTHING;
        check(name, &s, "memory EPERM\n", "", 1);
        snprintf(name, sizeof name, "R4 a file of 64 KiB is no memory and stays the program's own (%s)", which);
        snprintf(ops, sizeof ops, "%c:65536", second ? 'M' : 'm');
        strcpy(s.ops, ops);
        check(name, &s, "memory is its own, right size\n", "", 0);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// R1. A name is used once.

// Three names on 3, 4, 5. The program uses the first `k` of `order`, then asks again for one that it has used, with the
// old socket closed before or still open; then it uses the rest; then it asks again once more.
static void again_in_order(const int order[3], int closed) {
    char name[160], expected[16384] = "", out[4096], refused[256];
    struct result r, bad;
    int ok = 1;
    for (int k = 1; k <= 3; k++)
        for (int j = 0; j < k; j++) {
            struct start s = {.seed = "1", .sockets = "/b/a=3,/b/b=4,/b/c=5",
                              .give = {{3, SOCKET, "a", 0}, {4, SOCKET, "b", 0}, {5, SOCKET, "c", 0}}};
            int again = 'a' + order[j];
            out[0] = refused[0] = 0;
            for (int i = 0; i < 3; i++) {
                int n = 'a' + order[i];
                if (i == k) {
                    if (closed) ADD(s.ops, "x:%c ", again);
                    ADD(s.ops, "s:y c:y:/b/%c t:y ", again);
                    ADD(out, "connect /b/%c ENOENT\ny talks to nobody\n", again);
                    ADD(refused, "/b/%c ", again);
                }
                ADD(s.ops, "s:%c c:%c:/b/%c t:%c ", n, n, n, n);
                ADD(out, "connect /b/%c ok\n%c talks to %c\n", n, n, n);
            }
            if (k == 3 && closed) ADD(s.ops, "x:%c ", again);
            ADD(s.ops, "s:z c:z:/b/%c t:z ", again);
            ADD(out, "connect /b/%c ENOENT\nz talks to nobody\n", again);
            ADD(refused, "/b/%c ", again);
            for (int n = 'a'; n <= 'c'; n++)
                if (n != again || !closed) {
                    ADD(s.ops, "t:%c ", n);
                    ADD(out, "%c talks to %c\n", n, n);
                }
            if (!good(&s, &r, out, refused, 0) && ok) {
                ok = 0, bad = r;
                snprintf(expected, sizeof expected, "(%d used, then %c again) code 0; out: main|%s; refused: %s", k, again, out, refused);
            }
        }
    snprintf(name, sizeof name, "R1 order %c %c %c, each used name asked again, the old socket %s", 'a' + order[0], 'a' + order[1],
             'a' + order[2], closed ? "closed before" : "still open");
    report(name, ok, expected, &bad);
}

static void rule1(void) {
    static const int orders[6][3] = {{0, 1, 2}, {0, 2, 1}, {1, 0, 2}, {1, 2, 0}, {2, 0, 1}, {2, 1, 0}};
    for (int i = 0; i < 6; i++)
        for (int closed = 1; closed >= 0; closed--) again_in_order(orders[i], closed);

    check("R1 one name alone: the second connect is refused",
          &(struct start){.seed = "1", .sockets = "/b/a=3", .give = {{3, SOCKET, "a", 0}},
                          .ops = "s:a c:a:/b/a t:a x:a s:b c:b:/b/a t:b s:c c:c:/b/a t:c"},
          "connect /b/a ok\na talks to a\nconnect /b/a ENOENT\nb talks to nobody\nconnect /b/a ENOENT\nc talks to nobody\n",
          "/b/a /b/a ", 0);

    struct start s = {.seed = "1", .sockets = "/b/a=3,/b/b=4,/b/c=5,/b/d=6,/b/e=7",
                      .give = {{3, SOCKET, "a", 0}, {4, SOCKET, "b", 0}, {5, SOCKET, "c", 0}, {6, SOCKET, "d", 0}, {7, SOCKET, "e", 0}}};
    char out[4096] = "", refused[256] = "";
    for (int n = 'a'; n <= 'e'; n++) ADD(s.ops, "s:%c c:%c:/b/%c ", n, n, n), ADD(out, "connect /b/%c ok\n", n);
    for (int n = 'p'; n <= 'u'; n++) ADD(s.ops, "s:%c ", n);  // sockets of the program's own fill every free number
    for (int n = 'e'; n >= 'a'; n--) {
        ADD(s.ops, "s:z c:z:/b/%c t:z ", n);
        ADD(out, "connect /b/%c ENOENT\nz talks to nobody\n", n);
        ADD(refused, "/b/%c ", n);
    }
    for (int n = 'a'; n <= 'e'; n++) ADD(s.ops, "t:%c ", n), ADD(out, "%c talks to %c\n", n, n);
    for (int n = 'p'; n <= 'u'; n++) ADD(s.ops, "t:%c ", n), ADD(out, "%c talks to nobody\n", n);
    check("R1 five names, every free number taken by other sockets, all asked again", &s, out, refused, 0);

    check("R1 a name that the list has twice is used once",
          &(struct start){.seed = "1", .sockets = "/b/a=3,/b/a=4", .give = {{3, SOCKET, "a", 0}, {4, SOCKET, "a", 0}},
                          .ops = "s:a c:a:/b/a t:a s:b c:b:/b/a t:b"},
          "connect /b/a ok\na talks to a\nconnect /b/a ENOENT\nb talks to nobody\n", "/b/a ", 0);

    for (int first = 'a'; first <= 'b'; first++) {
        int other = first == 'a' ? 'b' : 'a';
        char name[128];
        struct start t = {.seed = "1", .sockets = "/b/a=3,/b/b=3,/b/c=4", .give = {{3, SOCKET, "ab", 0}, {4, SOCKET, "c", 0}}};
        snprintf(t.ops, sizeof t.ops, "s:1 c:1:/b/%c s:2 c:2:/b/c s:3 c:3:/b/%c t:1 t:2 t:3", first, other);
        snprintf(out, sizeof out, "connect /b/%c ok\nconnect /b/c ok\nconnect /b/%c ENOENT\n1 talks to ab\n2 talks to c\n3 talks to nobody\n", first, other);
        snprintf(refused, sizeof refused, "/b/%c ", other);
        snprintf(name, sizeof name, "R1 one number for the names a and b: %c comes first and gets it, %c is refused", first, other);
        check(name, &t, out, refused, 0);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// R2. A seed is a whole number in decimal.

static void same_bytes(const char *name, const char *seed, const char *like, int same) {
    struct start a = {.seed = seed, .ops = "r:16"}, b = {.seed = like, .ops = "r:16"};
    struct result ra, rb;
    char expected[400];
    run(&a, &ra), run(&b, &rb);
    snprintf(expected, sizeof expected, "code 0 and %s bytes as seed %s: %.60s", same ? "the same" : "other", like, rb.out);
    report(name, !ra.code && !rb.code && strlen(ra.out) == strlen("main\n") + 33 && (strcmp(ra.out, rb.out) == 0) == same, expected, &ra);
}

static void rule2(void) {
    static const char *const bad[] = {"", " ", "seed", "12x", "x12", "0x10", "0x", "1e3", "1.0", "1,0", "1_000", "-1", "-0", "+5", " 5",
                                      "5 ", "5\n", "\t5", "5 6", "18446744073709551616", "18446744073709551617",
                                      "99999999999999999999", "340282366920938463463374607431768211457", "\xd9\xa5"};
    for (size_t i = 0; i < sizeof bad / sizeof *bad; i++) {
        char name[160] = "R2 refused before main: \"";
        for (const char *p = bad[i]; *p; p++) ADD(name, *p < ' ' ? "\\x%02x" : "%c", *p & 255);
        ADD(name, "\"");
        refused_start(name, bad[i]);
    }
    same_bytes("R2 010 is ten", "010", "10", 1);
    same_bytes("R2 010 is not eight", "010", "8", 0);
    same_bytes("R2 zeros in front change nothing, however many", "0000000000000000000000000000001", "1", 1);
    same_bytes("R2 0 is a seed of its own", "0", "1", 0);
    same_bytes("R2 the largest seed is accepted", "18446744073709551615", "18446744073709551614", 0);
    same_bytes("R2 a seed over 32 bits is not cut", "4294967297", "1", 0);
}

// ---------------------------------------------------------------------------------------------------------------
// R3. A descriptor is a whole number in decimal.

static void rule3(void) {
    // Each of these leads a careless reader to 7, to 0 or to -1. At 7 and at 0 stands something that would be noticed.
    static const char *const bad[] = {"", "x", "7x", "x7", "-1", "-7", "+7", " 7", "7 ", "0x7", "7.0", "4294967303", "4294967296",
                                      "18446744073709551623", "18446744073709551616", "99999999999999999999999"};
    char name[160], list[128];
    for (size_t i = 0; i < sizeof bad / sizeof *bad; i++) {
        struct start s = {.seed = "1", .sockets = list, .ops = "s:b c:b:/b/b t:b s:a c:a:/b/a t:a s:c c:c:/b/c t:c",
                          .give = {{0, SOCKET, "stdin", 0}, {3, SOCKET, "a", 0}, {4, SOCKET, "c", 0}, {7, SOCKET, "seven", 0}}};
        snprintf(list, sizeof list, "/b/a=3,/b/b=%s,/b/c=4", bad[i]);
        snprintf(name, sizeof name, "R3 socket refused, its neighbours work: \"%s\"", bad[i]);
        check(name, &s, "connect /b/b ENOENT\nb talks to nobody\nconnect /b/a ok\na talks to a\nconnect /b/c ok\nc talks to c\n", "/b/b ", 0);
    }
    static const char *const places[][2] = {{"/b/b=7x,/b/a=3,/b/c=4", "first"}, {"/b/a=3,/b/c=4,/b/b=7x", "last"}, {"/b/a=3,/b/b,/b/c=4", "without ="}};
    for (int i = 0; i < 3; i++) {
        struct start s = {.seed = "1", .sockets = places[i][0], .ops = "s:b c:b:/b/b t:b s:a c:a:/b/a t:a s:c c:c:/b/c t:c",
                          .give = {{0, SOCKET, "stdin", 0}, {3, SOCKET, "a", 0}, {4, SOCKET, "c", 0}, {7, SOCKET, "seven", 0}}};
        snprintf(name, sizeof name, "R3 socket refused, its neighbours work: the bad entry %s", places[i][1]);
        check(name, &s, "connect /b/b ENOENT\nb talks to nobody\nconnect /b/a ok\na talks to a\nconnect /b/c ok\nc talks to c\n", "/b/b ", 0);
    }
    check("R3 socket 010 is ten, not eight",
          &(struct start){.seed = "1", .sockets = "/b/a=010", .ops = "s:a c:a:/b/a t:a",
                          .give = {{8, SOCKET, "eight", 0}, {10, SOCKET, "ten", 0}}}, "connect /b/a ok\na talks to ten\n", "", 0);
    for (size_t i = 0; i < sizeof bad / sizeof *bad; i++) {
        struct start s = {.seed = "1", .memory = bad[i], .give = {{0, FILE_OF, "stdin", MIB}, {7, FILE_OF, "seven", MIB}}};
        snprintf(s.ops, sizeof s.ops, "M:%d", MIB);
        snprintf(name, sizeof name, "R3 memory refused: \"%s\"", bad[i]);
        check(name, &s, "memory EPERM\n", "", 1);
    }
    struct start ten = {.seed = "1", .memory = "010", .give = {{8, FILE_OF, "eight", MIB}, {10, FILE_OF, "ten", MIB}}};
    snprintf(ten.ops, sizeof ten.ops, "M:%d", MIB);
    check("R3 memory 010 is ten, not eight", &ten, "memory is ten, right size\n", "", 0);

    // A right number with nothing, or the wrong thing, behind it.
    check("R3 a socket's number that is not open is refused, also when the program's own socket gets it",
          &(struct start){.seed = "1", .sockets = "/b/a=3,/b/b=9", .ops = "s:a c:a:/b/a t:a s:b c:b:/b/b t:b"},
          "connect /b/a ENOENT\na talks to nobody\nconnect /b/b ENOENT\nb talks to nobody\n", "/b/a /b/b ", 0);
    check("R3 a file where a socket should be is refused",
          &(struct start){.seed = "1", .sockets = "/b/a=3,/b/b=4", .ops = "s:a c:a:/b/a t:a s:b c:b:/b/b t:b",
                          .give = {{3, FILE_OF, "file", MIB}, {4, SOCKET, "b", 0}}},
          "connect /b/a ENOENT\na talks to nobody\nconnect /b/b ok\nb talks to b\n", "/b/a ", 0);
    struct start shut = {.seed = "1", .memory = "9"};
    snprintf(shut.ops, sizeof shut.ops, "M:%d", MIB);
    check("R3 a memory number that is not open is refused", &shut, "memory EPERM\n", "", 1);
    struct start sock = {.seed = "1", .memory = "3", .give = {{3, SOCKET, "a", 0}}};
    strcpy(sock.ops, shut.ops);
    check("R3 a socket where the memory should be is refused", &sock, "memory EPERM\n", "", 1);
}

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "inside")) return inside(argc, argv);
    if (argc != 3) return fprintf(stderr, "use: cases <library> <empty folder>\n"), 3;
    library = argv[1], folder = argv[2];
    rule4(), rule1(), rule2(), rule3();
    printf("%d passed, %d failed\n", passed, failed);
    return failed ? 1 : 0;
}
