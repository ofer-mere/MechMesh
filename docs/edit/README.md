# Changing a project from the command line

`mechmesh new` makes a project. `mechmesh edit` changes one, with the same operations that the app uses. Only the lines that must change are changed: comments, empty lines, quotes and line ends stay as you wrote them.

## Try it

```
mechmesh new my-robot
mechmesh edit my-robot add-part lib/linux-computer --name computer
mechmesh edit my-robot add-part lib/gps-receiver --name gps
mechmesh edit my-robot connect gps.uart computer.uart0
mechmesh edit my-robot set gps.uart baud 115200
mechmesh check my-robot
```

## The operations

| Operation | Example | What it does |
|---|---|---|
| `add-part` | `add-part lib/gps-receiver --name gps --body robot` | One new part. Without `--name` it gets a free name |
| `add-body` | `add-body --name robot` | One new body, which stands still |
| `connect` | `connect gps.uart computer.uart0` | A new link between two or more ports. `--type` chooses it, else the usual one is taken |
| `connect --link` | `connect wheel.can --link drive_can` | One more port on a bus, an air or a service |
| `replug` | `replug gps_computer computer.uart0 computer.uart1` | One end of a link moves. The link keeps everything else |
| `disconnect` | `disconnect wheel.can drive_can` | A port leaves a bus, an air or a service. A cable needs both of its ports |
| `remove` | `remove gps --with-uses` | The thing, and what names it: links, events, tests. Without `--with-uses` these places are listed and nothing changes |
| `rename` | `rename gps gps_front` | The thing, and every place that names it |
| `set` | `set gps.uart baud 115200` | One value. The words between the thing and the value are the names of the key |
| `unset` | `unset gps.uart baud` | Takes the value out, so that the usual one counts again |
| `place` | `place gps 360 120`, `place --forget` | Where a box sits in the drawing. Only `project.layout.yaml` changes |
| `take-back` | `take-back answer.json` | Undo. The file holds the answer that `--json` printed |

`project` stands for the project itself: `set project world seed 5`. If a part and a body have the same name, say which one you mean: `body:robot`, `part:robot`. For a counted part, `wheel` means all copies and `wheel2` one of them.

`--dry-run` does everything but write. `--json` prints the answer as data; its form is `proto/edit.schema.json`. `--request FILE` takes a whole request in that form, with several operations that are all done or not at all; `-` reads it from the standard input.

`--core`, the folder of the library, stands before the operation.

**The program ends with** 0 when the edit was done, 1 when it was refused, and 2 when it could not do its work. When it is not 0, no file was changed. One case is different: if the disk fails between the two files, the message names the file that could not be put back.

## What it will not do

- **Leave a project that cannot be read.** A wrong value is written and `mechmesh check` reports it. A missing half, for example a latitude without a longitude, is refused. Send both in one request.
- **Write in a style that it does not know.** Then it names the line and says what to do by hand.
- **Look inside comments and scripts.** A name in them stays. The answer says so when there may be one.
- **Change `project.local.yaml`.** It belongs to one PC.
- **Write through a symbolic link.** This is about the files: `project.yaml`, `project.layout.yaml` and the lock. The project folder itself may be a link, because you named it.
- **Look at variants when it judges a link.** `connect`, `replug` and `mechmesh fits` judge the project as it is written, without its variants. A link that they accept can still bring a finding in a variant; `mechmesh check` reports it. Known and open.

## Two programs at once

While it works, the program keeps the file `project.yaml.mechmesh-new` beside the project. Another MechMesh waits up to a second for it. If a program was stopped in that moment, the file stays; `mechmesh edit my-robot --break-lock` removes it. A text editor does not know this lock. The program compares the files again directly before it writes, so a change that you saved before that moment is not lost. A gap of a moment remains.

## What is proven

The tests are in `crates/mechmesh/tests/edit_*.rs`. Each compares files with code of its own.

| Claim | Tested with |
|---|---|
| Only the intended lines change; undo and redo give the same bytes | Every operation, on every thing of every readable project under `examples/` and one sample of the app |
| The same for lines that stand four spaces deep, Windows line ends, single `\r`, a byte order mark, no last line end, a comment behind every line | The same projects, with one of nine of the small wrong ones and one of four operations |
| Long chains of edits, undone and done again | Chains of 20 edits by chance, 40 at a time. `MECHMESH_CHAINS=1000` tries 1,000; that was done once, with 20,000 edits |
| A rename and a removal find every place | A table of places of the test's own, and one project that has every place |
| `connect`, `replug` and `set` agree with what `fits` and `can_set` say | Pairs of ports and values of the same projects |
| Nothing is lost when two programs edit at once | 200 edits each |

By default the tests take one of several values and pairs of ports. `MECHMESH_ALL_EDITS=1` tries all; this takes long.

Windows: the automatic tests do not run there. Tried once by hand with a Windows build: the first six commands of this page, a removal, and 40 edits each from two programs at once, of which none was lost. The check that a lock is still our own is weaker there: it compares the time and the size of the file, because the standard library gives no number of a file.

`scripts/measure-edit.sh` measures how long an edit takes. Measured with other programs at work on the PC, so not a final number: one `set` took 200 ms in a small project and 507 ms in one with 300 parts (middle of 20 starts, Windows build).
