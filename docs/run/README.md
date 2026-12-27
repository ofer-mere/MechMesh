# Running a project

`mechmesh run` runs a project from its start to its end in simulated time. The same project gives the same recording every time.

**What can run today:** projects with serial cables, the simple parts that come with MechMesh (a sender and a reader of text lines), and your own parts written in Python. If a project has something else, `run` names it and starts nothing. Boards with real programs, and all other links, come later: see [the roadmap](../roadmap.md).

## Try it

```sh
mechmesh run examples/first-run --out first
mechmesh run examples/first-run --out second --speed 5
mechmesh compare first second          # equal
```

If you built the program yourself, add `--core library`: the program looks for the core library beside its own file and nowhere else.

In the [desktop app](../app/README.md), open "first run" and press **Run**.

## `mechmesh run`

| Option | Meaning |
|---|---|
| `--scenario NAME` | Which scenario. Needed if the project has more than one |
| `--for TIME` | How long, in simulated time, for example `10s`. Without it, the time of the scenario |
| `--speed N` | How fast simulated time goes: 0.0001 to 1000, where 1 is real time, or `max`. Without it: `time.pace` of the project, or else `max` |
| `--out FOLDER` | A new or empty folder for the recording and the report. Without it nothing is stored |
| `--processes one` or `each` | All built-in parts in one process, or each in its own |
| `--core FOLDER` | The core library |

The speed, a pause, a step and `--processes` change no recording.

**The program ends with** 0 if the run passed, 1 if it failed or did not finish, and 2 if it could not start. If the result cannot be printed, a note goes to the error output, and the exit code is still that of the run.

**A run that is not stored has failed.** If you asked for a recording with `--out`, and at the end the recording or the report does not lie there, the program says why and ends with 1. This happens if the folder was removed or moved during the run, or if the disk is full.

A run **fails** if a part crashes and the project does not expect that. The other parts go on to the end, so you can see what they do without it. A part that does not answer within the limit of the project (30 seconds if it says nothing) ends the run. A part that puts out something that its definition does not list under `outputs:` counts as crashed.

## What a recording is

The folder of `--out` holds two files.

**`recording.jsonl`** is what happened, one record in each line, in JSON. The form is `proto/recording.schema.json`.

| Record | Says |
|---|---|
| `run` | The first line: what was run. Parts, links, settings, seed, and a fingerprint of the code of each part |
| `tx` | A piece was sent on a link: when, from where, the bytes, and when it is expected at each receiver |
| `rx` | It arrived: when, where, and which bytes were lost |
| `part` | What a part put out, printed or noted |
| `tie` | Two things happened at the same moment, and a name decided the order |
| `life` | A part crashed, refused to run, or did not answer |
| `end` | The last line: the verdict and the counts of each link. Without it the run did not finish |

It holds simulated time only: nothing about your PC, no folder, no speed, no pause. So recordings from two PCs can be compared. One exception is yours: what a part prints is recorded as it is.

**`report.json`** is about this one run on this PC: the verdict, the findings of the checker, how realistic each part and link is, the full text of a crash, how fast it ran and on what system.

### What a run leaves if it is ended by force

If you end the program yourself, for example with Ctrl+C, the recording has no `end` line and there is no `report.json`.

- With a part in a process of its own (every part in Python), or with a client of `mechmesh engine`, each record is handed to the system at once. So everything up to that moment is in the file.
- If all parts are built in and run in one process, the last records can be missing, and the last line can be cut off. Such a run does not wait for anything outside itself.
- Handed to the system is not the same as safe on the disk. After a power cut, the last records can be missing.

On Linux the parts are ended, and the folder for their temporary files is removed.

## `mechmesh compare`

`mechmesh compare FIRST SECOND` takes two recordings, or their folders. It names the first difference with its time and link. **It ends with** 0 if they are equal, 1 if they differ, and 2 if they cannot be compared. A run that did not finish cannot be compared either: the first difference is still shown, but the exit code is 2.

## `mechmesh trust`

A project can bring code of its own: parts written in Python. That code can do on your PC what you can do. MechMesh does not fence it in yet. So `run` starts none of it before you say yes:

```sh
mechmesh trust examples/first-run-python
```

This shows the folders, the command that starts each part, and the full path of the Python that is used. Only the word `yes` is a yes. In the app, a dialog of the system asks the same.

- If a start command is new or changed, you are asked again. **If only the content of a code file changes, you are not.** The recording holds a fingerprint of the code.
- `--yes` is for scripts whose writer has read the list. `--remove` takes the trust back.
- `check`, `view` and opening a project in the app start no code of a project.

The mark is kept in `mechmesh/trust.json` in your configuration folder (`$XDG_CONFIG_HOME` or `~/.config`; on Windows `%APPDATA%\MechMesh`), or in the folder that `MECHMESH_CONFIG` names. **It ends with** 0 if the project is trusted or needs no trust, 1 if you did not say yes, and 2 if it could not ask.

## `mechmesh engine`: steer a run from another program

`mechmesh engine PROJECT` is what the app uses. It reads calls from its standard input and writes answers and events to its standard output, one JSON object in each line. The form is `proto/control.schema.json`, with examples in `proto/samples/m1/control`.

```
{"id": 1, "call": {"hello": {"version": 0}}}
{"id": 2, "call": {"start": {"scenario": "ten_seconds", "speed": 1, "paused": true, "out": "/home/you/first"}}}
{"id": 3, "call": {"step": {"instant": true}}}
```

| Call | What it does |
|---|---|
| `hello` | Must agree on the version. Tells the scenarios, and whether trust is needed |
| `trust` | The yes of the person, for exactly the list that `hello` gave |
| `start` | Starts a run. After its end a new one may start |
| `pause`, `resume`, `stop` | What they say |
| `step` | Only while paused: the next moment at which something happens, or up to a time |
| `speed` | 0.0001 to 1000, or `max` |
| `watch_link`, `unwatch_link` | The last 200 records of a link, and then the new ones |
| `state` | The state now |

Good to know if you write such a program:

- **The run never waits for you.** If you read slowly, or a link carries more than you asked for, records are left out and `skipped` says how many. The recording holds all of them.
- `time_ns` is the last moment at which something happened. Between two events it stands still, and no `state` comes.
- The last records of a link can come after the state `ended`.
- When its input is closed, the engine stops the run, finishes the recording, and ends. If a part hangs at that moment, the engine ends after about a second and a half, and the recording has no `end` line.
- `out` must be a full path. A relative one is refused.
- **It ends with** 0, however the runs ended, and with 2 if it could not open the project or the core library.

## What is proven

Measured on 27 December 2026.

| Claim | Tested with |
|---|---|
| Four projects each give the same recording, byte for byte, in six ways of running them, and twelve times out of twelve with all processors busy | `crates/mechmesh/tests/run_whole.rs`, `run_twelve.rs`, on Linux |
| The times of the first example are right to the nanosecond | Numbers worked out by hand, in `run_whole.rs` |
| Pauses, steps and changes of speed leave no trace in the recording | `engine_same.rs` on Linux; the window test of the app on Linux and Windows compares with a plain run |
| Nothing of a project is started without a yes | `run_trust.rs`, `engine_trust.rs`; in the window on Linux |
| A part that crashes, hangs, ends or sends nonsense gives a verdict and a message | `run_failing.rs` |
| A recording that was removed or moved during the run, and a full disk, are told and fail the run | `run_stored.rs`, on Linux |
| What was recorded is in the file if the program is ended by force while a part hangs | `run_stored.rs`, on Linux |
| A client that does not read costs no memory and stops nothing, and what is left out is counted | `engine_live.rs` |

**Equal is not the same as right.** That runs repeat says nothing about how real they are. The realism of each part and link is in the report; today none of them has been compared with a real device.

Not tried by anybody:

- a long run, hours of simulated time or many parts;
- how exactly a run keeps its speed when the PC is busy;
- a disk that is really full (the tests set a limit for the size of files instead), and a power cut;
- the automatic tests of the program on Windows. The app ran `examples/first-run` there with the real program. **Parts in Python run on Linux only**; on Windows the program says so and starts nothing.
