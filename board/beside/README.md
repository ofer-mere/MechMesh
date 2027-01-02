# The library beside the kernel: `noise.so`

A board's kernel runs as a normal program on the PC. Three things in it would differ from run to run or could not be
allowed by the fence around a board: it takes random numbers from the PC, it makes its own memory file, and it opens
sockets. `noise.c` (one file, at most 220 lines) puts an answer of ours in place of each. The kernel itself is unchanged.

**Licence: Apache-2.0, like the rest of MechMesh.** Four facts matter for that choice:

> (1) The PC's loader puts it into the process of the kernel, a GPL-2.0 program, with LD_PRELOAD; it is never
> loaded into the user's programs.
>
> (2) It replaces functions of the C library that the kernel calls (getrandom, open, write, socket, connect,
> memfd_create, kill), no function of the kernel: random numbers from the seed; a memory file that the
> controller made; sockets that exist already; the heap at a fixed place; signals that are never broken off.
>
> (3) It names one header of Linux for user programs, linux/prctl.h, "GPL-2.0 WITH Linux-syscall-note", the
> exception for such headers. The C library's own headers bring in more headers of Linux; those that were opened carry
> the same line or only include another.
>
> (4) It lies in one archive with the built kernel, as a file of its own. Apache-2.0 beside GPL-2.0 rests on the
> two being separate works, which (1) to (3) speak for [argued, not legal advice].

**Open point.** The Free Software Foundation writes about the Apache License 2.0: "this license is not compatible
with GPL version 2" [checked on 2 January 2027: <https://www.gnu.org/licenses/license-list.html#apache2>]. That
sentence is about two pieces of code joined into one work. `noise.so` is not joined into the kernel: it is a file of its
own, it replaces functions of the C library and none of the kernel, and the kernel is built without it. Whether that
makes two works is argued here, not proven, and nobody with legal training has read it. The authors hold the rights to
this file and can offer it under a second licence if that is ever needed.

## What it does

| Job | Why | Without it |
|---|---|---|
| Random numbers from the seed | A run must repeat | Every run has other keys, process orders and port numbers |
| The board's memory is a file that the controller made, sealed | The kernel cannot cut or grow it, and the controller has it from the start | The kernel makes one itself; the fence would have to allow it |
| Sockets are handed over, already connected | The fence can refuse every new socket | The kernel connects by path |
| A signal to another process is not broken off | Under the fence's keeper a signal waits for an answer; SIGIO breaks the waiting off | 347 of 2,000 signals lost in one test under a storm of SIGIO; with the blocking 0 of 2,000 [measured, experiment 34, one run each] |
| "May hold programs" flag for memory files (`MFD_EXEC`) tried again without | Linux before 6.3 does not know it | The kernel then makes a temporary file and runs it from there [measured 35], which the fence does not allow [argued] |
| The heap at a fixed place | Where random placing cannot be switched off (Docker's default rights) the board's memory would get another size in every run | Runs differ there [measured 35]. This job was not tried again in experiment 34 |

## How it is started

The starter switches random placing of memory off (`personality`, ADDR_NO_RANDOMIZE), hands the descriptors over open,
and gives the kernel an environment that holds **only** these:

| Variable | Content |
|---|---|
| `LD_PRELOAD` | the path of `noise.so` |
| `HOME` | the kernel's own folder: an empty one that it may write to |
| `MECHMESH_SEED` | a whole number in decimal, 0 to 18446744073709551615 (`010` is ten). Missing, or anything else: an error, and the kernel does not start |
| `MECHMESH_MEMORY` | the descriptor of the memory file, a whole number in decimal. It has exactly the size of the option `mem=` |
| `MECHMESH_SOCKETS` | `name=descriptor,name=descriptor`: connected stream sockets, each descriptor a whole number in decimal. `name` is the path that the kernel is told |

A socket or a memory file that is wanted and was not handed over is a line on the board's console that begins with
`noise.so:`. A descriptor that is no such number, is not open at the start, or has the wrong kind of thing behind it
counts as not handed over. At its start the library asks each handed descriptor of the list for its kind (`getsockopt`
with `SOL_SOCKET` and `SO_TYPE`, nothing else); a fence around a board must allow that call, or every socket counts as
not handed over. One request is refused without a word: the kernel's management console, which no board has.

**A limit: each name can be used once.** On a real board a program may take a device away from its driver and bind it
again, and it works. Here the second `connect` with a name is refused, with the line `noise.so: a socket was not handed
over: <name>`, and the device stays away until the board starts again. Without the refusal the device could get the
socket of another one [measured on a kernel 6.17.0]. A true reconnect is still to be built, before boards are released.

Programs on the board, also as root, see nothing of this library: not in the environment of process 1, not in
`/proc/cmdline`, not in the kernel's log, not in the board's memory through `/dev/mem` [measured 34, with a control].

Built by `../kernel/build.sh`, together with the kernel. Its rules and their tests, which need no kernel: `tests/README.md`.
