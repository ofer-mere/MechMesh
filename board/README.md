# The board's kernel, and what stands beside it

A *board* is a simulated computer with its own Linux kernel: User Mode Linux, the official Linux built to run as a
normal program. The kernel is used **unchanged**.

A label such as [measured 34] names one of the project's numbered throwaway experiments. Only experiment 1 is published
so far, so these numbers say that we ran it, not that you can check it yet. What you can check is the build: `build.sh`
and the fingerprints.

| Folder or file | Content | Licence |
|---|---|---|
| `kernel/settings.txt` | Our list of settings | Apache-2.0 |
| `kernel/build.sh` | Builds the kernel from the official source, and the library | Apache-2.0 |
| `beside/noise.c` | A small library that is loaded beside the kernel, on the PC | Apache-2.0 (see the open point in `beside/README.md`) |
| `beside/tests/` | Tests of that library, which need no kernel | Apache-2.0 |
| `fingerprints.sha256` | What `build.sh` must give, byte for byte | |

**No kernel source, no built kernel and no file made from the kernel's own files is in this repository.** The built
kernel is under GPL-2.0; its complete source is the official release that `build.sh` names, with no change.

## Fingerprints (SHA-256)

| File | Fingerprint |
|---|---|
| `linux` (6.18.71) | `97997d65dfd905f521898ea5c5079f0858cd11cbc5b4678d030339cbdaf40825` |
| `noise.so` | `9bc17dff7e2b01d525fc207a24b2625d78b4b159446b9ff52af27abec4e39a89` |
| the complete settings | `223639529f41c8afdb0878a970de080aa2c8ee286e0d677477b465474363cbdf` |

The kernel and the settings came out the same, byte for byte, in every build so far, each in a new container. For the
first one the library was compiled by hand with the same command. `noise.so` is new since 2 January 2027: two builds of
`build.sh` from start to end gave it, on a cloud machine [measured].
Another build folder gave another kernel [measured].

**The settings are frozen since 27 December 2026.** On this kernel, with the library as it was then (`5a0aca39...c452f`),
the 41 acceptance tests that were run gave 12 of 12 equal runs (6 idle, 6 beside a load program), in both modes of the
kernel (`seccomp` and `ptrace`) [measured, experiment 34, one PC]. Some older tests were not run on this kernel, among
them UDP with `iperf3`, `ubxtool` and a 1 kHz loop. The fence around a board was not part of that.

**The library was changed on 2 January 2027:** strict numbers, and each socket for one use (`beside/README.md`). Its own
tests pass. The acceptance tests have not run with it yet [to prove]. A change of the list, the compiler, the folder or `noise.c`
gives other fingerprints, and then the set must run again.
