# The board's kernel, and what stands beside it

A *board* is a simulated computer with its own Linux kernel: User Mode Linux, the official Linux built to run as a
normal program. The kernel is used **unchanged**.

| Folder or file | Content | Licence |
|---|---|---|
| `kernel/settings.txt` | Our list of settings | Apache-2.0 |
| `kernel/build.sh` | Builds the kernel from the official source, and the library | Apache-2.0 |
| `beside/noise.c` | A small library that is loaded beside the kernel, on the PC | proposed: MIT, waits for the owner |
| `fingerprints.sha256` | What `build.sh` must give, byte for byte | |

**No kernel source, no built kernel and no file made from the kernel's own files is in this repository.** The built
kernel is under GPL-2.0; its complete source is the official release that `build.sh` names, with no change.

**Fingerprints: not frozen yet.** They are written here when the build is measured.
