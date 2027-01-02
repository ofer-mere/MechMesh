# The board's kernel, and what stands beside it

A *board* is a simulated computer with its own Linux kernel: User Mode Linux, the official Linux built to run as a
normal program. The kernel is used **unchanged**.

| Folder or file | Content | Licence |
|---|---|---|
| `kernel/settings.txt` | Our list of settings | Apache-2.0 |
| `kernel/build.sh` | Builds the kernel from the official source, and the library | Apache-2.0 |
| `beside/noise.c` | A small library that is loaded beside the kernel, on the PC | Apache-2.0 (see the open point in `beside/README.md`) |
| `fingerprints.sha256` | What `build.sh` must give, byte for byte | |

**No kernel source, no built kernel and no file made from the kernel's own files is in this repository.** The built
kernel is under GPL-2.0; its complete source is the official release that `build.sh` names, with no change.

## Fingerprints (SHA-256)

| File | Fingerprint |
|---|---|
| `linux` (6.18.71) | `97997d65dfd905f521898ea5c5079f0858cd11cbc5b4678d030339cbdaf40825` |
| `noise.so` | `5a0aca39331331ddf4e0866d405f1384b51a1ad58f1f266b2b888704caec452f` |
| the complete settings | `223639529f41c8afdb0878a970de080aa2c8ee286e0d677477b465474363cbdf` |

Three builds in three new containers gave these, byte for byte; the third ran `build.sh` from this repository from start to end.
Another build folder gave another kernel [measured].

**The settings are frozen since 27 December 2026.** On this kernel and library the 41 acceptance tests that were run gave 12 of 12
equal runs (6 idle, 6 beside a load program), in both modes of the kernel (`seccomp` and `ptrace`) [measured, experiment
34, one PC]. The fence around a board was not part of that. A change of the list, the compiler, the folder or `noise.c`
gives other fingerprints, and then the set must run again.
