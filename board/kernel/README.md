# The kernel of a board

**Linux 6.18.71, unchanged**, built as User Mode Linux: a kernel that runs as a normal program on the PC.

- **Source:** <https://cdn.kernel.org/pub/linux/kernel/v6.x/linux-6.18.71.tar.xz>, SHA-256
  `d11c81147c62c5e79497a5b21c53e157cc76ffca768b677f52d8433664896536`. This is the complete source of the kernel in our
  releases. There is no patch.
- **Settings:** `settings.txt`, our own list. The complete settings file is made from it by the kernel's own tools and is
  not in this repository, because it holds text of the kernel (GPL-2.0).
- **Tools:** Ubuntu 22.04 by its digest, with packages from Ubuntu's archive as it was on 20 December 2026. The old
  Ubuntu is on purpose: a kernel built there also starts on Debian 12 [measured 23].

## Build

    docker run --rm -v "$PWD/board:/board:ro" -v "$PWD/out:/out" \
      ubuntu@sha256:f8094bc50f643efc04935a4bc01e4050c7e117cfaefc6653c8215aa876f7762f bash /board/kernel/build.sh

It needs 2.5 GB of memory, 3 GB of disk and about 10 minutes with 3 processors. The last step compares the result with
`../fingerprints.sha256`: exit code 0 means byte for byte equal, 3 means built but different.

- **The folder is part of the result.** The kernel holds paths of its source, so it is always built in
  `/build/mechmesh-kernel`. Another folder gives another fingerprint.
- **Each line of the list is checked.** The kernel drops a setting that it cannot have without a word. `build.sh` stops
  when a line had no effect.

## What to know about these settings

- **Serial ports begin at `/dev/ttyS4`.** The kernel keeps `ttyS0` to `ttyS3` for the built-in ports of an old PC. The
  first four ports on the PCI bus become `ttyS4` to `ttyS7`, and only the next ones get the low numbers [first port:
  measured 34; the others: checked in `drivers/tty/serial/8250/8250_core.c`]. So a port must be found by its PCI device
  (`/sys/class/tty/*/device`), never by a fixed number.
- **No access to the PC's files.** `HOSTFS` and the old disk driver (`BLK_DEV_UBD`) are off. A board gets its disks only
  through virtio.
