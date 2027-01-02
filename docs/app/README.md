# The MechMesh app

A desktop app that opens a project, draws it as a map, shows on the map what the checker found, changes it, and runs it.

You can begin with an empty folder and draw a small robot without opening a text file: [Drawing a project](drawing.md) shows how, and says what the window cannot change yet. The app opens your own project folders. The examples that come with it are for looking only.

![The ground robot example](pictures/ground-robot.png)

## Open a project

Press **Open a project folder** on the first page, use **File, Open folder** (Ctrl+O), or drop the folder on the window. It is the folder that holds `project.yaml`.

The app starts the `mechmesh` program, which checks the project, and draws the answer. When you have changed a file in your editor, come back to the window: if `project.yaml` or the file with the places is different, the app says so and reads the project again. For other files, for example your own part definitions, press **Check again** (F5), which always reads everything again. The last five folders are offered on the first page.

**Where the program is looked for**, in this order:

1. the file named by the environment variable `MECHMESH_BIN`;
2. a `mechmesh` program beside the app;
3. `mechmesh` on the `PATH`.

If none is found, the first page says so. The prepared examples still work, but nothing can run. On Windows, `scripts/env.sh` sets `MECHMESH_BIN` to `.cache/bin/mechmesh.exe` if that file exists.

**Where the core library is looked for:** the folder named by `MECHMESH_CORE`, else `library` beside the program, else `library` of the repository that the app runs from. The app never takes it from the folder of the project.

The program has 60 seconds to answer, and its answer may be 64 MB large. If it takes longer, fails, or answers in another form, the app says so in words and draws nothing new.

## Run a project

The first page offers **first run**, a small real project. Your own project folders have the same controls. The prepared examples are for looking only; the app says so instead of showing a Run button.

- **Run** starts at real time, so that you can see something. **Start paused** waits before the first moment.
- **Pause**, **Resume** and **Stop**. **Step**, while paused, works through the next moment at which something happens. The very first step often shows nothing: it is the start of the parts.
- **Speed**: from 10000 times slower than real time to 1000 times faster, or as fast as possible. Below it stands the speed that was really reached.
- **The bytes on a cable.** Choose a cable on the map. Under the map you see what was sent, as text and as hex, when it left and arrived, and which bytes were lost. The page shows the last 200 records. If records are missing in the list, it says how many; the recording holds all of them. On the map, a dashed line and a number show that bytes are on the way now.
- **Anything else on a link.** Not everything that travels is bytes: it can be a frame, the level of a wire, or a request and its answer. The app shows each of these in one general way: the name of its kind, and every value in it with its name, as the engine gives them (times in nanoseconds, data in hex). Nothing is left out; a long value scrolls. It arrives or is lost as a whole. A kind that is added later is shown the same way. The app speaks contract number 1, with version 0 of the control interface. Only what was sent and what arrived is listed: a full queue, something dropped or a link that went down shows in the numbers above the list and on the map.
- **Three views**: **Map**, **Top view** and **Report**. See below.
- **Faults and changes**: choose a part, a port or a link, and do something to it. See below.
- **What the parts report**: their outputs, what they printed, and which part crashed and why.
- **If the project brings code of its own**, a dialog of the system shows what would start and asks. The usual button is "Do not run".
- **If you change the project during a run**, the app says that the run shows the project as it was.

The time on the screen is the last moment at which something happened. If nothing happens for a while, it stands still, also when the run goes on. At a slow speed this can take long.

The app keeps the recordings of the last ten runs in its own data folder. Point at the verdict to see where. [Running a project](../run/README.md) explains recordings, verdicts and trust.

What can run is limited: serial cables, simple parts, and parts in Python on Linux. For everything else the app shows the sentence of the program.

For a run, the core library comes only from beside the program or from the repository, never from `MECHMESH_CORE`, because a run starts code.

### Change something while it runs

Choose a part, a port or a link on the map, or from the list **Change** under the map. Beside the traffic you see what can be done to it: cut a link, switch a part off, pull a plug, set a value. The engine says what is possible; the app has no list of its own. Under **for** you can say after which time it is undone, for example `2s`. Empty means that it stays.

- If the engine refuses, its sentence stands below the button, and nothing has happened.
- An action that this version of the app does not know is shown as text, without a button.
- On the map, a thing that does not work has a sign in words and a broken line or border, not only a colour: **✕ does not work now**, **⏻ no power**, **⏏ pulled out**, **✕ crashed at 2 s**, **✎ changed at 5 s**. A closed group says how many things inside do not work.
- "Does not work now", "no power", "crashed at" and "pulled out" come from the state of the engine and hold now. Only "changed at" is what was told at that moment. The engine does not tell the present value of a thing that was changed, so the app shows none.
- A part that crashed keeps its sign until it is started again or switched off and on. **Switch on** alone starts nothing if the part still has power.
- **What was changed** lists the changes of the scenario, of scripts and of your hand, the newest first. If some are missing in the list, it says how many.

### The top view

It shows the bodies from above: where they are, where their front points, their written paths, a scale, and a list with the numbers. North is up. Drag to move, use the wheel or the keys + and − for the size, and **Show everything** (key 0) to fit it to the window.

The app computes no place. All of them come from the engine, and bodies follow written paths: they do not react to the drives. The sentence of the engine about this stays in sight in all three views and stands in the report.

### The report

When the run has ended, **Report** shows what came of it. At the top stands **What this run does not show**: computers that were replaced by a stand-in, tests that are invalid, what the parts and links do not model, what the engine notes about this run (for example that no data travels on a link), links that the test of all links could not break, and events that lay after the end. The results follow: parts that are gone, tests (failed ones first), what was changed, the links at the end, how realistic each part is, and how it was run.

What you did by hand is there as lines for the project file. **Copy these lines** and put them under `events:` of a scenario.

A run whose recording has no last line is called "not finished" and never counts as passed.

## What you see

- **The map.** A part is a box with its ports. A cable is a line from port to port. A bus, a radio channel and a service are nodes with a line to each port. Parts that sit on the same body stand in one area. "How to read the map" explains the signs.
- **Editing.** Parts come from the list on the left, lines are dragged from port to port, boxes can be moved, and the card holds an input for each value. [Drawing a project](drawing.md) explains all of it.
- **Groups of parts (assemblies)** have a double border and show only their outside ports. "Show what is inside" opens them.
- **How realistic each part is** stands at the foot of its box, in the words of the library.
- **The findings** are on the left, the worst first. A click shows the place on the map. Parts, ports and links with findings carry a sign of the worst level.
- **The card** on the right tells everything about the chosen thing: its findings, settings, ports, and where each value comes from.
- **Signs that cannot be seen.** Some letters of a text are invisible but turn or hide the letters around them, so a name could seem to say something else. The window writes them out, for example `[U+202E]`. An input keeps them, because it holds the text itself, and says so below.

With the keyboard: Tab to the findings, arrow keys to move, Enter to show the place, Esc to close the card. [The keys for drawing](drawing.md#with-the-keyboard).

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

`bash scripts/check.sh` runs every check: lint, types, unit tests, and tests in the real window. On Linux without a screen: `xvfb-run -a bash scripts/check.sh`. Most tests use a stand-in for the program, `tests/stand-in/mechmesh.mjs`, which answers from the prepared examples. For runs it is `tests/stand-in/engine.mjs`, and for changes, bodies and reports `tests/stand-in/faults.mjs`. `tests/window/real.spec.ts` and `engine.spec.ts` use the real program: the one named by `MECHMESH_REAL_BIN`, or on Windows `.cache/bin/mechmesh.exe`. Without one they are skipped. On Linux the folder `python/` must lie beside that program, or the test of a part in Python fails. One of these tests makes the same calls to the stand-in and to the real engine and compares the answers.

`tests/window/archive.spec.ts` needs an unpacked [archive for Linux](../development.md#the-archive-for-linux); `scripts/test-archive.sh` runs it.

`bash scripts/make-fixtures.sh ../target/debug/mechmesh` writes the prepared examples again, with the program that you name (`cargo build -p mechmesh` builds it).
Afterwards `git diff fixtures` shows what the program says differently now.

## How it is built

| Folder | Content |
|---|---|
| `app/src/shared/` | `SystemSource`, the small interface between the app and the engine side, and the types of the data |
| `app/src/shell/` | The Electron side: the window, the menu, its safety rules, `FixtureSource`, which reads the prepared examples, `ProgramSource`, which starts `mechmesh`, `edit-ipc.ts` with `history.ts`, which change a project and take steps back, and `runs.ts` with `engine-client.ts`, which run a project, with `offer.ts`, which lets only those changes through that the engine has offered |
| `app/src/map/` | What is drawn where: boxes, areas and lines. Plain functions, no window needed |
| `app/src/window/` | What you see, in React. `edit-store.ts` is the one way to change a project, `panel/` holds the inputs of the card, `run/` the controls and the traffic, `faults/` the changes by a click and their signs on the map, `top/` the top view, `report/` the report |
| `proto/` | The form of the data. See `proto/README.md` |

The call to the program is `mechmesh view --core <library> <folder>`. It must print one JSON object, `{"view": …, "findings": …}`, in the two forms of `proto/`. For a run it is `mechmesh engine --core <library> <folder>`, one process for each run; every line that it writes is checked against `proto/control.schema.json`. The page asks for news, about ten times a second, so a slow page is never buried.

**Safety.** A project may come from a stranger. The page has no access to Node or to files, loads only its own files, cannot use the network or `eval`, and opens no other window. All text of a project is shown as text, and signs in it that cannot be seen are written out; a test reads the source of the window and looks for places that forget this.

**Starting the program.** It is started without a shell, and the folder is one argument. It does not start in the folder of the project. The answer is checked against the schemas of `proto/` before anything is drawn. The page cannot name a folder itself: it can only open an example, a remembered folder, a folder chosen in the dialog of the system, or a dropped one.

**Trust.** The page cannot say yes for you. No channel between the page and the shell can cause the call `trust` or pass on a line for the engine. A test tries every channel with every call. The page can ask for a change only if the engine has offered it for this run, and it can add only a value and a time; everything else is refused before it reaches the engine. When the project or the window is closed, the engine is ended; if it does not end within two seconds, it is stopped.

**What can be changed.** The page never names a folder and never writes a file: it asks for operations on the project that is open, with the number of that opening, and `mechmesh edit` makes them. A project that lies in the `examples` folder beside the program, or in `examples/` of this repository, can be run and looked at but not changed. To change something, make a new project or open a copy of its folder.

**Closing the window.** While changes are not saved, the window waits and says how many. It closes by itself when they are. After 10 seconds, or when the program is over its time limit, it asks whether to close anyway. It never ends a program that is writing. A value that you were still typing is sent too. If a change could not be made meanwhile, the window stays open.

**Places.** Positions from `project.layout.yaml` are used where they exist. The app finds places for everything else.

## What is proven

**Opening and looking.** Measured on 26 December 2026 with `bash scripts/check.sh`, on Windows 10 and in a Linux container (Debian 12, virtual screen):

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

**Runs.** Measured on 27 December 2026.

| Check | Windows 10 | Linux container |
|---|---|---|
| Controls, traffic, trust, crash, bad engines, with the stand-in | 11 of 11 | 11 of 11 |
| The same steps with the real program (`engine.spec.ts`): step, pause, speed, end. The bytes on the screen are those of the recording, and the recording is the one of the command line, byte for byte | 4 of 4 | 4 of 4 |
| A project with a part in Python: no starts nothing, yes is remembered | the program refuses with a sentence | runs |
| The archive, unpacked in a folder with a space in its name: the app finds its own program and runs the first example; the program runs the one with a part in Python on the command line | | passed |

While 10,000 records a second arrived for 30 seconds, the longest time between two pictures was 0.2 s, and the memory did not grow without end. The checks can fail here too: in 30 controls something was broken on purpose or taken away, and the tests failed each time. One of these was found only by an error that no test expected.

**Changes by a click, top view and report.** Measured on 2 January 2027 on a Linux machine in the cloud (4 processors, virtual screen), **with a stand-in for the engine**, if the line does not say otherwise. The stand-in repeats what it is told; it does not show that a real engine does the same.

| Check | Result |
|---|---|
| Tests of these views in the window | 21 of 21 |
| The signs "crashed" and "pulled out" with the real program (`signs-real.spec.ts`): a part in Python crashes, a plug is pulled by the scenario, then the plug is put in and the part is started again | 1 of 1 |
| All tests of the app, with the stand-ins and with the real program | 483 unit tests and 129 tests in the window pass. The test of the archive is skipped, because it needs an unpacked archive |
| 200 bodies, ten states a second, for 5 s | every state was drawn; time between two pictures: middle 17 ms, longest 33 ms; a click on Pause took less than 0.1 s. While other tests ran beside it: longest 117 ms, and 0.2 s for the click |
| A report with 10,000 tests | on the screen 0.2 s after the end; each thousand more took at most 0.6 s |
| Controls: something broken on purpose in 38 ways | a test failed each time |

**Drawing and changing.** Measured on 27 December 2026, on Windows 10 only.

| Check | Result |
|---|---|
| Unit tests, all of the app | 424 pass, five times in a row; one is for Linux only |
| Tests in the real window, all of the app, with the stand-ins and with the real program | 105 of 105 in one run. The test of the archive is skipped, because it needs an unpacked archive |

[Drawing a project](drawing.md#what-is-proven) says what these tests do. The bytes of the project file are compared after each step, a value typed just before the window closes is in the file, and what was refused or lost is said and stays until you close the message.

**What an independent reader found.** `tests/window/repairs.spec.ts` repeats each finding with the real program: a question acts only on what it showed, closing a project of 600 parts loses nothing, every way in which the undo history ends is said, and a line that waits for the checker can be given up.

**Large projects.** Measured on 27 December 2026 on one PC (Windows 10, 6 cores of 2017) while other work ran, with computers of 21 ports, every two joined by a cable. "Standstill" is the longest time in which the window answers nothing.

| Parts | Start to map | One change | of it the program alone | Standstill in a change |
|---|---|---|---|---|
| 100 | 1.5 s | 0.6 s | 0.6 s | under 0.15 s |
| 300 | 1.9 s | 1.5 to 2.0 s | 1.1 s | 0.3 s |
| 600 | 2.4 s | 3.2 to 3.8 s | 2.2 s | 0.5 s |
| 1,000 | 3.9 s | 5.2 to 6.2 s | 4 to 5 s | 1.0 s |
| 2,000 | 6 to 8 s | 12 to 13.4 s | 9 to 10 s | 1.7 s |

Before 27 December the map of 2,000 parts took more than two minutes: 122 s of that was the copy of the answer (64 MB) from the shell to the page, which now goes as one text. Arranging the boxes and finding the ways of the lines takes 0.4 s. From about 7,000 ports on, the bar says that every change takes several seconds.

Not proven:

- **Changes, top view and report with the real engine.** The `mechmesh` program does not answer these calls yet. Until it does, the app says under the run that nothing can be changed by a click, and that there is no report.
- **These three on Windows**, and with a graphics card instead of a virtual screen.
- **Drawing by a person.** Nobody has tried to draw a project who did not build the app.
- **Runs on a real project.** Only the small examples were run in the window.
- **An engine that hangs while the app is killed from outside.** On Linux nobody would stop that engine.
- **The folder dialog of the system.** The tests answer for it. The drop is made with a command to the window, not with a mouse from a file manager.
- **A real Linux desktop.** The Linux run used a virtual screen in a container, without the process sandbox of Chromium, because the container does not allow it. The archive was tried in the same container only.
- **Screen readers.** Names and roles are set, but nobody has listened to it.
- **More than 2,000 parts.** The answer of the program may be 64 MB at most, and 2,000 computers need 96 % of that. A larger project could not be opened; this was calculated, not tried.
- **Large projects with other parts**, with places that a person chose, or on Linux. Only the project above was measured.

Known and open:

- **Remembered projects stay editable.** The last five projects can be opened from the first page, and then changed, without a new act of the person outside the page. This is accepted, not solved: a page that went wrong could change one of these five projects, within what the `mechmesh` program accepts. Against that stand the strict rules of the window (see **Safety**), and that the page shows everything from files as text.
- **Names of parts can be seen for a moment by other users of the same computer.** The question "what fits this port?" gives the names as words of a command (`mechmesh fits`), and systems show the words of running commands to other users. Values that you type do not go this way.
- **Two apps at once on one project.** The program refuses to write over a change that it has not seen, and a lock keeps two writers apart. An independent reader tried two apps on one project of 600 parts: the second one was refused, and after "Remove the lock" the change of the first one was refused with its text kept. No test repeats that.
- **Changing projects on Linux.** All tests of this part ran on Windows only.
- **Large projects are slow.** The program answers every change with the whole project: 64 MB for 2,000 parts. The full repair has two pieces. The program would send only what changed. The map would draw only the boxes in sight; for that, the search for a line's place (`data-port` in the page), the keyboard's way through the boxes, "Show everything" and the tests that count boxes must work without a box that is not drawn.
- **Boxes placed very far away.** With places such as 900,000,000 the map looks empty, also after **Show everything**, because the map cannot be made that small. **Arrange again** brings the boxes back; the window does not say so.
- **The window does not say what it cannot do yet.** A bus has no grips, a box does not move with the arrow keys, and a computer without a program has inputs but no word that programs are written in the text file. Only [Drawing a project](drawing.md#what-the-window-cannot-change-yet) says it.
- **A drawing that cannot be read.** The window offers to throw it away, but the `mechmesh` program refuses that for a file that it cannot read. Until it can, correct or delete `project.layout.yaml` yourself.
- **What cannot be done on the map yet:** dragging the end of a bus, a radio channel or a service to another port. Remove the port from the link in the text file, or delete the link and draw it again. Only the ends of a cable can be plugged elsewhere.
