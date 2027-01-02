# Changing a project from the command line

`mechmesh new` makes a project. `mechmesh edit` changes one, with the same operations that the app uses. Only the lines that must change are changed: comments, empty lines, quotes and line ends stay as you wrote them.

These commands need the core library, the folder `library` of the MechMesh repository. Start them in the folder of the repository, or set `MECHMESH_CORE` to its `library` folder, or give that folder with `--core`, which stands before the operation: `mechmesh edit my-robot --core FOLDER add-part ...`.

## Try it

```
mechmesh new my-robot
mechmesh edit my-robot add-part lib/linux-computer --name computer
mechmesh edit my-robot add-part lib/gps-receiver --name gps
mechmesh edit my-robot connect gps.uart computer.uart0
mechmesh edit my-robot set gps.uart baud 115200
mechmesh check my-robot
```

The last command prints errors, and that is right: the checker has found what this small system still lacks. A GPS receiver uses the world, so it must be on a body, and the world must say where on Earth it is.

```
mechmesh edit my-robot add-body --name robot
mechmesh edit my-robot set gps body robot
mechmesh edit my-robot set project world origin latitude 48deg --and set project world origin longitude 11deg
mechmesh check my-robot
```

Now `check` prints no error. What it still prints are things to know: the parts are generic ones with invented values, and the computer runs nothing yet.

## The operations

| Operation | Example | What it does |
|---|---|---|
| `add-part` | `add-part lib/gps-receiver --name gps --body robot` | One new part. Without `--name` it gets a free name |
| `add-body` | `add-body --name robot` | One new body, which stands still |
| `connect` | `connect gps.uart computer.uart0` | A new link between two or more ports. `--type` chooses it, else the usual one is taken. If something about it must be repaired, for example two speeds that differ, a note says so |
| `connect --link` | `connect wheel.can --link drive_can` | One more port on a bus, an air or a service |
| `replug` | `replug gps_computer computer.uart0 computer.uart1` | One end of a link moves. The link keeps everything else |
| `disconnect` | `disconnect wheel.can drive_can` | A port leaves a bus, an air or a service. A cable needs both of its ports |
| `remove` | `remove gps --with-uses` | The thing, and what names it: links, events, tests. Without `--with-uses` these places are listed and nothing changes |
| `rename` | `rename gps gps_front` | The thing, and every place that names it |
| `set` | `set gps.uart baud 115200` | One value. The words between the thing and the value are the names of the key. Another `type` or a smaller `count` is refused while something names what would be missing; the places are listed |
| `unset` | `unset gps.uart baud` | Takes one value out, so that the usual one counts again. It never takes out a whole part, link or scenario: `remove` does that for parts, links and bodies |
| `place` | `place gps 360 120`, `place --forget` | Where a box sits in the drawing. Only `project.layout.yaml` changes. `--forget` also works when that file cannot be read: an empty drawing takes its place, and `take-back` brings the old file back |
| `take-back` | `take-back answer.json` | Undo. The file holds the answer that `--json` printed. Take back only an answer that this program printed for this project: such a file is a right to rewrite the project |

`project` stands for the project itself: `set project world seed 5`. So no part, link or body can get this name; in a file that has one already, write `part:project`. If a part and a body have the same name, say which one you mean: `body:robot`, `part:robot`. For a counted part, `wheel` means all copies and `wheel2` one of them.

**Several operations in one command** are joined with `--and`: `add-body --name robot --and set gps body robot`. All of them are done, or none. There is one answer, and one `take-back` undoes them all. Some values come in pairs: a latitude without a longitude is refused, so both go into one command, as above. A later operation can name what an earlier one made, if you gave it the name yourself. `take-back` stands alone.

A value that begins with `--` cannot be typed here, because the program takes it for an option. Use `--request` for it.

`--dry-run` does everything but write. `--json` prints the answer as data; its form is `proto/edit.schema.json`. `--request FILE` takes a whole request in that form, with several operations that are all done or not at all; `-` reads it from the standard input.

**The program ends with** 0 when the edit was done, 1 when the project or the request says no, and 2 when the command cannot be understood or the program could not do its work. A project file without read rights, a read-only one and a name that fits two things end with 1; a folder without write rights and a full disk end with 2. When it ends with 1 or 2, no file was changed. One case is different: if the disk fails between the two files and also when the first one is put back, the message names that file, and `--break-lock` finishes the edit later. For a program that was stopped from outside, see "Two programs at once".

## What it will not do

- **Leave a project that cannot be read.** A value that the format cannot hold, for example `yes` for a speed, is refused. Any other wrong value, for example a speed that no port has, is written, and `mechmesh check` reports it. A missing half, for example a latitude without a longitude, is refused: join both with `--and`.
- **Write in a style that it does not know.** Then it names the line and says what to do by hand.
- **Look inside comments and scripts.** A name in them stays. The answer names the lines.
- **Change `project.local.yaml`.** It belongs to one PC.
- **Write through a symbolic link.** This is about the files: `project.yaml`, `project.layout.yaml` and the lock. The project folder itself may be a link, because you named it.
- **Change a read-only file.** A file whose rights forbid it is left alone, although a new file could take its place.
- **Keep the owner of a file, or a hard link.** A new file takes the place of the old one. If the file belonged to another user and you may write it, it is yours afterwards. A hard link, which is a second name for the same file, keeps the old text.
- **Look at variants when it judges a link.** `connect`, `replug` and `mechmesh fits` judge the project as it is written, without its variants. A link that they accept can still bring a finding in a variant; `mechmesh check` reports it. Known and open.

## Two programs at once

While it works, the program keeps the file `project.yaml.mechmesh-new` beside the project. It is the lock. Another MechMesh waits up to a second for it. The new texts stand in `project.yaml.mechmesh-next` and `project.layout.yaml.mechmesh-next` until they take the places of the old ones.

If a program was stopped in that moment, for example with `kill -9`, these files stay. The project itself can always be read, but it can be one step apart from its layout. `mechmesh edit my-robot --break-lock` brings both files into one state and says which: as before the edit, or as after it. So do not remove the lock by hand. If somebody changed a file after the stop, nothing is done, and the answer says which files to compare. If the lock is a symbolic link or a folder, no MechMesh made it: remove it by hand. This is about a program that stops, not about a PC that loses its power.

A text editor does not know this lock. The program compares the files again directly before it writes, so a change that you saved before that moment is not lost. A gap of a moment remains.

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
| A stop leaves one state after `--break-lock` | Six edits, stopped before every call that changes a file, and in the middle of every write; `--break-lock` stopped in the same way and started again |
| Nor does a lock that is broken while an edit is at work | One program renames a part 80 times while another breaks the lock at changing moments |
| A drawing that cannot be read goes with `place --forget`, and comes back byte for byte | Eight such files, among them wrong numbers, no YAML and an empty one; done, undone and done again |
| No input ends the program with a panic | Requests and answer files made by chance, and good ones with something wrong in them |
| The commands of "Try it" work as written | They are read from this page and run |

By default the tests take one of several values and pairs of ports. `MECHMESH_ALL_EDITS=1` tries all; this takes long.

Windows: the automatic tests do not run there. That includes the tests with a stopped program: the steps are the same there, but a stop at every call was tried only on Linux. Tried once by hand with a Windows build: all commands of "Try it", a removal, a rename and its undo, a project file that is read-only, and 40 edits each from two programs at once, of which none was lost. The check that a lock is still our own is weaker there: it compares the time and the size of the file, because the standard library gives no number of a file.

`scripts/measure-edit.sh` measures how long an edit takes. Measured with other programs at work on the PC, so not a final number: one `set` took 191 and 205 ms in a small project, and 644 and 550 ms in one with 300 parts (middle of 20 starts, measured twice, Windows build).

## Known and open

- A number in another style loses it: `set gps.uart baud 0x1F` writes `31`.
- `$(index)` is taken as a value of a part that has no `count`. `mechmesh check` reports it.
- `--break-lock` answers in words, also with `--json`.
- `mechmesh new a/../b` makes the folder `a` too.
- On Windows, `edit my-robot\PROJECT.YAML` is refused, although it is the same file there.
- `rename project:anything other` renames the project. What stands behind `project:` is not looked at.
- With `--and`, a later operation takes a name that an earlier one chose by itself for the name of a part. Give a link or a body its name with `--name`, or write `link:gps_computer`.
- `place --forget` leaves a `project.layout.yaml` that is not UTF-8 text, or larger than 8 MiB: take it away by hand. An answer is text, so it could not bring such bytes back.
- If the disk fails for one program at the same moment in which another one breaks its lock, the two files can still be one step apart.
