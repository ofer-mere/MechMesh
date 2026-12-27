# The MechMesh app

A desktop app that opens a project, draws it as a map, and shows on the map what the checker found.

It shows; it does not change or run anything yet. It opens your own project folders, and prepared examples that come with it.

![The ground robot example](pictures/ground-robot.png)

## Open a project

Press **Open a project folder** on the first page, use **File, Open folder** (Ctrl+O), or drop the folder on the window. It is the folder that holds `project.yaml`.

The app starts the `mechmesh` program, which checks the project, and draws the answer. When you have changed a file in your editor, press **Check again** (F5). The app does not watch the files by itself. The last five folders are offered on the first page.

**Where the program is looked for**, in this order:

1. the file named by the environment variable `MECHMESH_BIN`;
2. a `mechmesh` program beside the app;
3. `mechmesh` on the `PATH`.

If none is found, the first page says so. The examples still work. On Windows, `scripts/env.sh` sets `MECHMESH_BIN` to `.cache/bin/mechmesh.exe` if that file exists.

**Where the core library is looked for:** the folder named by `MECHMESH_CORE`, else `library` beside the program, else `library` of the repository that the app runs from. The app never takes it from the folder of the project.

The program has 60 seconds to answer, and its answer may be 64 MB large. If it takes longer, fails, or answers in another form, the app says so in words and draws nothing new.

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

`bash scripts/check.sh` runs every check: lint, types, unit tests, and tests in the real window. On Linux without a screen: `xvfb-run -a bash scripts/check.sh`. Most tests use a stand-in for the program, `tests/stand-in/mechmesh.mjs`, which answers from the prepared examples. `tests/window/real.spec.ts` uses the real program: the one named by `MECHMESH_REAL_BIN`, or on Windows `.cache/bin/mechmesh.exe`. Without one it is skipped.

`bash scripts/make-fixtures.sh` writes the examples again. It needs the reference checker (the Python prototype), which is not in this repository yet, so today only the maintainers can run it.

## How it is built

| Folder | Content |
|---|---|
| `app/src/shared/` | `SystemSource`, the small interface between the app and the engine side, and the types of the data |
| `app/src/shell/` | The Electron side: the window, the menu, its safety rules, `FixtureSource`, which reads the prepared examples, and `ProgramSource`, which starts `mechmesh` |
| `app/src/map/` | What is drawn where: boxes, areas and lines. Plain functions, no window needed |
| `app/src/window/` | What you see, in React |
| `proto/` | The form of the data. See `proto/README.md` |

The call to the program is `mechmesh view --core <library> <folder>`. It must print one JSON object, `{"view": …, "findings": …}`, in the two forms of `proto/`.

**Safety.** A project may come from a stranger. The page has no access to Node or to files, loads only its own files, cannot use the network or `eval`, and opens no other window. All text of a project is shown as text.

**Starting the program.** It is started without a shell, and the folder is one argument. It does not start in the folder of the project. The answer is checked against the schemas of `proto/` before anything is drawn. The page cannot name a folder itself: it can only open an example, a remembered folder, a folder chosen in the dialog of the system, or a dropped one.

**What can be changed.** The page never names a folder and never writes a file: it asks for operations on the project that is open, with the number of that opening, and `mechmesh edit` makes them. A project that lies in the `examples` folder beside the program, or in `examples/` of this repository, can be run and looked at but not changed. To change something, make a new project or open a copy of its folder.

**Closing the window.** While changes are not saved, the window waits and says how many. It closes by itself when they are. After 10 seconds, or when the program is over its time limit, it asks whether to close anyway. It never ends a program that is writing. If a change could not be made meanwhile, the window stays open.

**Places.** Positions from `project.layout.yaml` are used where they exist. The app finds places for everything else.

## What is proven

Measured on 26 December 2026 with `bash scripts/check.sh`, on Windows 10 and in a Linux container (Debian 12, virtual screen):

| Check | Result on both |
|---|---|
| Lint and types | clean |
| Unit tests | 178 on Windows (one test is for Linux only), 179 in Linux |
| Tests in the real window, with the stand-in | 26 of 26 |
| Tests in the real window, with the real program | 6 of 6 on Windows, skipped in Linux |

Opening a folder is tested with the stand-in: the map and the findings, check again, a failed check, the menu, a dropped folder, the remembered folders, and a missing program. Each bad answer (none in time, too large, not JSON, wrong form, an error of the program) gives a plain message.

With the real program, the five example projects show the same boxes, lines, places, findings and cards as their prepared answers. The one difference: the app gives the program a full path, so the card about the whole project shows the full path of `project.yaml`.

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

**The checks can fail.** The code was broken on purpose in seven ways, and each time a test failed: a line left out, a port with a finding hidden, boxes too close, lines that ignore boxes (unit tests); a click that chooses the wrong thing, a link left out, `eval` allowed (window tests). For the program: without the check of the form, and with a shell between the app and the program, tests failed too.

Not proven:

- **The real `mechmesh` program on Linux in the window.** It was run in the window on Windows only.
- **The folder dialog of the system.** The tests answer for it. The drop is made with a command to the window, not with a mouse from a file manager.
- **A real Linux desktop.** The Linux run used a virtual screen in a container, without the process sandbox of Chromium, because the container does not allow it.
- **Screen readers.** Names and roles are set, but nobody has listened to it.
- **Very large projects.** 300 parts were tried, not more.

Known and open:

- **Remembered projects stay editable.** The last five projects can be opened from the first page, and then changed, without a new act of the person outside the page. This is accepted, not solved: a page that went wrong could change one of these five projects, within what the `mechmesh` program accepts. Against that stand the strict rules of the window (see **Safety**), and that the page shows everything from files as text.
- **Names of parts can be seen for a moment by other users of the same computer.** The question "what fits this port?" gives the names as words of a command (`mechmesh fits`), and systems show the words of running commands to other users. Values that you type do not go this way.
- **Two apps at once on one project.** The program refuses to write over a change that it has not seen, and a lock keeps two writers apart. Two windows of the app working on one project at the same time were not tested.
- **Changing projects on Linux.** The review of this part ran on Windows only.
