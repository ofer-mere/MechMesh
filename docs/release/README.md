# MechMesh for Linux

MechMesh simulates robot networks and the components on them. This is a first test version. It is not version 1.

## Start

Unpack the archive where you like. Nothing is installed.

- `./mechmesh-app` opens the app. Press **Open "first run"** and then **Run**.
- `./mechmesh run examples/first-run` runs the same project on the command line. `./mechmesh --help` lists all commands.

Leave the files together: the app and the program find the folders `library`, `python` and `examples` beside them.

## What you need

- Linux on a normal 64-bit PC (x86-64) with version 2.35 or newer of the C library: Ubuntu 22.04, Debian 12, or newer. `ldd --version` shows yours.
- A desktop with the usual libraries of a browser (GTK 3, NSS, ALSA).
- Python 3.10 or newer, only for parts that are written in Python.

## What works

- Draw and check: open a project, see it on a map, see what does not fit.
- Run projects with **serial cables**, the simple parts that come with MechMesh, and your own parts in Python. Pause, step, change the speed, and see the bytes on a cable.

All other links (CAN, Ethernet, radio and so on) and boards that run real programs can be drawn and checked, but **not run yet**.

## What you must know

- **Not tried on a real Linux desktop.** The archive was tested on machines without a screen, with a virtual one. Please tell us what happens on yours.
- **Code that you trust is not fenced in.** A project can bring code of its own. MechMesh asks before it starts it, and shows what it will start. If you say yes, that code can do everything that you can do on this PC. Say yes only if you trust the people who wrote it.
- **Parts in Python run on Linux only.**
- **Values are invented** where the app says so. Do not take them for those of a real product.

## If the app does not start

The app keeps its window in a sandbox (a fence that Linux provides). Some systems do not let a program that was only unpacked use it. Ubuntu 24.04 is one. The app then ends at once and prints a message with the word "sandbox".

We do not turn the sandbox off, because it protects you from harmful projects. What you can do on Ubuntu 24.04, with administrator rights: allow it for this one program. Make the file `/etc/apparmor.d/mechmesh-app` with this content, and put in the place where you unpacked the archive:

```
abi <abi/4.0>,
include <tunables/global>
profile mechmesh-app "/home/you/mechmesh-*/app/mechmesh-app" flags=(unconfined) {
  userns,
}
```

Then run `sudo apparmor_parser -r /etc/apparmor.d/mechmesh-app`. This text follows the form that Ubuntu uses for browsers. **We have not tried it ourselves yet.**

The program `mechmesh` on the command line works without this.

## Licence

MechMesh is under the Apache License 2.0 (`LICENSE`). The archive also holds software of others: see the folder `licences`, and `app/LICENSE` and `app/LICENSES.chromium.html` for Electron.
