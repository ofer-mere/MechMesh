# The MechMesh app

A desktop app that opens a project, draws it as a map, and shows on the map what the checker found.

This is the first piece. It shows; it does not change or run anything yet. **It cannot open your own project folders yet.** It opens prepared examples from `app/fixtures/`, because the `mechmesh` program does not print the data that the app needs yet.

![The ground robot example](pictures/ground-robot.png)

## What you see

- **The map.** A part is a box with its ports. A cable is a line from port to port. A bus, a radio channel and a service are nodes with a line to each port. Parts that sit on the same body stand in one area. "How to read the map" explains the signs.
- **Groups of parts (assemblies)** have a double border and show only their outside ports. "Show what is inside" opens them.
- **How realistic each part is** stands at the foot of its box, in the words of the library.
- **The findings** are on the left, the worst first. A click shows the place on the map. Parts, ports and links with findings carry a sign of the worst level.
- **The card** on the right tells everything about the chosen thing: its findings, settings, ports, and where each value comes from.

With the keyboard: Tab to the findings, arrow keys to move, Enter to show the place, Esc to close the card.

Light and dark follow the system.

## Build and run

You need Node 22 or newer. From the `app` folder, in Bash (Git Bash on Windows):

```sh
. scripts/env.sh      # keeps all caches and temporary files in .cache/ of this repository
npm ci                # packages; no install script runs
npm run setup         # downloads Electron
npm start             # builds and opens the window
npx electron . fixtures/team     # opens one example at once
```

`bash scripts/check.sh` runs every check: lint, types, unit tests, and tests in the real window. On Linux without a screen: `xvfb-run -a bash scripts/check.sh`.

`bash scripts/make-fixtures.sh` writes the examples again. It needs the reference checker (the Python prototype), which is not in this repository yet, so today only the maintainers can run it.

## How it is built

| Folder | Content |
|---|---|
| `app/src/shared/` | `SystemSource`, the small interface between the app and the engine side, and the types of the data |
| `app/src/shell/` | The Electron side: the window, its safety rules, and `FixtureSource`, which reads the prepared examples |
| `app/src/map/` | What is drawn where: boxes, areas and lines. Plain functions, no window needed |
| `app/src/window/` | What you see, in React |
| `proto/` | The form of the data. See `proto/README.md` |

To connect the real checker, write a second `SystemSource` that starts `mechmesh`, and use it in `app/src/shell/main.ts`. Nothing in `map/` or `window/` has to change.

**Safety.** A project may come from a stranger. The page has no access to Node or to files, loads only its own files, cannot use the network or `eval`, and opens no other window. All text of a project is shown as text.

**Places.** Positions from `project.layout.yaml` are used where they exist. The app finds places for everything else.

## What is proven

Measured on 26 December 2026 with `bash scripts/check.sh`, on Windows 10 and in a Linux container (Debian 12, virtual screen):

| Check | Result on both |
|---|---|
| Lint and types | clean |
| Unit tests | 156 of 156 |
| Tests in the real window | 22 of 22 |

What these tests look at, for each of the 16 examples:

- the data follows the schemas;
- every part, port, link and body is drawn exactly once;
- every finding leads to its own thing on the map, in sight and not under the card;
- no box lies on another, and no line goes through a box, with groups closed and opened;
- the numbers of boxes, lines and findings in the window are those of the data.

Other tests: clicks on parts, ports, cables and bodies open the right card; the keyboard alone is enough to use the findings; a project with HTML in its names stays text; `eval`, the network, files, other pages and other windows are refused.

**Large map.** A made-up project with 300 parts and 450 lines, dragged with the mouse. The page measures the time between two pictures with `requestAnimationFrame`.

| | Windows PC | Linux container (3 processors, virtual screen) |
|---|---|---|
| From start to the finished map | 1.9 to 2.2 s | 1.9 to 2.4 s |
| Dragging, everything in sight | middle 23 to 31 ms, 95 % under 40 ms | middle 17 ms, 95 % under 34 ms |
| Dragging, closer | middle 8 ms | middle 17 ms |

**The checks can fail.** The code was broken on purpose in seven ways, and each time a test failed: a line left out, a port with a finding hidden, boxes too close, lines that ignore boxes (unit tests); a click that chooses the wrong thing, a link left out, `eval` allowed (window tests).

Not proven:

- **A real Linux desktop.** The Linux run used a virtual screen in a container, without the process sandbox of Chromium, because the container does not allow it.
- **Screen readers.** Names and roles are set, but nobody has listened to it.
- **Very large projects.** 300 parts were tried, not more.
