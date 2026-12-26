# The checker

The checker answers one question before anything runs: **does it all fit together?**
It reads a project file and the definitions of its parts and links, and reports what does not fit: a speed that differs at the two ends of a cable, an address used twice, a supply that is too weak, a port that cannot speak a protocol, and more. It has 116 rule names, all listed in `crates/mm-check/src/rules.rs`. Earlier texts said 113 (112 of the reference and `too-large`); `assembly-circle`, `port-types-differ` and `unknown-frame` were not counted there. [What 24 rules mean](rules.md) describes the rules that no fixed test triggers yet.

It reads files. **It never starts code.**

The files may come from strangers. So the checker reads only normal files, up to a fixed size, and a name inside a library can never lead out of the folder of that library. It refuses files and systems that could fill the memory of the PC, with the rule `too-large`. The limits are in entry 20 of [the differences file](differences-from-the-reference.md). They are far above the size of real systems. Two points are open: a project may name any relative folder as a library, and the helper files beside a project may be symbolic links that lead elsewhere.

## Use

```sh
mechmesh check path/to/project.yaml        # a project
mechmesh check path/to/library             # a whole library (the folder with library.yaml)
mechmesh check path/to/components/x.yaml   # one definition
```

Each finding is one line: `level[rule] place: message`. The last line counts them. The exit code is 1 if there is an error.

```sh
mechmesh view path/to/project              # for programs: the project written out, and the findings, as JSON
```

`view` prints one JSON object on one line: `{"view": ..., "findings": ...}`. The view is the project as the checker sees it: every part with its ports, every link with its ends, bodies, the names of variants and scenarios. Each finding says what it is about (a part, a port, a link, a body, or the project). The desktop app draws its map from this. The form is fixed by the JSON Schema files in [`proto/`](../../proto/README.md). The exit code is 0 when the object was printed, also for a project with errors or one that cannot be read (the view then says `readable: false`); it is 2, with one sentence on standard error, when there is nothing to read.

| Level | Meaning |
|---|---|
| `error` | Something does not fit, or a file cannot be understood |
| `warning` | Probably a mistake, but the file can be used |
| `not-checked` | The checker could not check this, because a fact is missing. Never counted as passed |
| `placeholder` | Invented values stand in the place of real ones |
| `notice` | Nothing is wrong, but you should know it |
| `accepted` | A finding that the project accepted, with a reason. It stays visible |

A finding is always one line. Control characters in it are written out, for example `\n`.

The core library is looked for in the folder given with `--core`, then in the folder named by the environment variable `MECHMESH_CORE`, then in `./library`.

Stored copies of makers' documents are needed to compare the quotes in definitions with their sources. They are not part of this repository. Give their folder with `--sources` or `MECHMESH_SOURCES`. Without them the checker says for each source that its quotes were not compared.

## State: what is proven and what is not

The checker was first written as a prototype in Python ("the reference"). The code in `crates/` is a port of it, made function by function.

- **Measured:** on 378 targets both give the same findings, in level, rule, place, words and order: the core library, a library of 88 real products, every definition file on its own, 7 example projects and 165 files that are each wrong in exactly one way. 94 of these targets were not used while the port was written.
- **Measured:** every one of the 112 rule names of the reference exists in the Rust code. The fixed targets trigger 88 of them. The other 24 are compared only by the random runs below, or not at all: `after-the-end`, `attached-to`, `duplicate-id`, `id-is-file-name`, `ip-networks-differ`, `library`, `lock`, `missing-setting`, `name-clash`, `needs-body`, `port-used-twice`, `power-voltage`, `service-side`, `stale-layout`, `unknown-body`, `unknown-component`, `unknown-copy`, `unknown-library`, `unknown-port-type`, `unknown-substitution`, `unknown-type`, `unknown-value-type`, `unknown-way`, `unknown-world-item`.
- **Measured, random runs:** about 12,000 randomly damaged definitions and projects went through both checkers. Both give the same findings for about 98 % of them. Of the rest, about 110 files make the reference crash, and Rust reports an error there; the others differ in the ways that [the differences file](differences-from-the-reference.md) lists (the words of one message, exact decimals, order). Rust never crashed in these runs. After the corrections of the next point, two seeded runs of 1,500 files each were repeated: the projects differ from the run before in one file (the new words for two parts with one name), and for the definitions the program gives the same output as before the corrections, byte for byte. After the 16 mistakes were fixed in both, the two seeded runs were repeated once more. Of 1,500 damaged projects, 1,459 are equal, 20 differ in words that the differences file lists (a range of voltages that is no list; two parts with one name), 21 stop the reference and none stops Rust. Of 1,500 damaged definitions, 1,496 are equal, 2 differ only in order and 2 in the exact decimals of entry 1.
- **Measured:** an independent reading of the code then found 14 mistakes that these comparisons could not show, among them crashes and files that were read outside their folder. They are corrected, each with a test where one can be written; the inputs of the reader were run again on the program from before and after. The reader and the checker are also run on random and damaged input in the tests below.
- **Measured:** the strict reader agrees with the reference on 8,149 awkward texts, and the shape check on 3,263 files, with the differences listed in the same file.
- **Measured:** with only the files of this repository (no stored documents, no prototype), the format check, the lint and all tests pass.
- **Measured:** the reference itself had 16 known mistakes, which the port had copied on purpose so that both could be compared. They are fixed in both. Because agreement proves nothing when both change together, three helpers worked apart: one wrote 392 small test files with the finding each must give, from the description of each mistake and before any fix existed; one changed the reference; one changed the Rust code without reading the changed reference. Both checkers give the expected result on all 392, and the same findings on all but one (a system 17 assemblies deep, where only Rust has a limit). No real part of the two libraries got a new error; one evidence entry had to say that its value is derived.
- **Measured:** a fresh reader then attacked the changed rules with hostile inputs, twice. The first read found two new defects of the fix (a limit that could be passed, and work that was repeated for every event), a gap in one rule (an input pin drives nothing) and holes that were left in the worst mistake. The second read found that one new rule refused right values. All of this is corrected. What both reads found and nobody fixed yet is in the list "Known and open in both checkers" of the differences file: 17 points.
- **Not proven:** that the reference itself is right. The port shows that the two agree, not that they are correct. The list above is what is known; a comparison between the two can never show a mistake that both have.
- **Not proven:** that no file can make the checker slow. Memory is limited (the rule `too-large`), time is not. Most large inputs inside the limits take about one second (a definition with 9,000 ports, one with 9,000 settings, a system of 99,000 parts without links). But the ports of one link are compared pair by pair: a link with 2,000 ports takes about 4 seconds, and one with 10,000 ports, which the limit allows, about 90 seconds. Ten quotes of about 7 MB each take about 20 seconds. Tests now fail if three known heavy inputs take longer than 30 seconds, but nobody has searched for the worst case.
- **Not proven:** that `view` fits the two schemas for every input. It was compared once with a schema checker (342 outputs, none broke the form), and the app checks every answer before it draws; no test in this repository repeats the comparison. A very large system needs more memory for `view` than for `check`: 20,000 computers worked with 2 GB and failed with 1.5 GB, and a program that runs out of memory ends without an answer.
- **Open:** the helper files beside a project (`project.lock.yaml` and the others) may still be symbolic links that lead out of the project folder. They are read only as normal files and up to the size limit.
- **Not proven:** anything about real hardware. A project that passes the checker has no known mismatch in what its files say. Whether the files say the truth about the parts is a separate question; see the evidence rule in `CONTRIBUTING.md`.
- **Not done:** no person has yet corrected the list of expected findings by hand, as the build plan asks before a first release.

## Tests in this repository

| Test | Checks |
|---|---|
| `crates/mm-format/tests/reference_reader.rs` | The strict reader against the reference, 8,149 texts; and the same texts again with a comment in Hebrew, Japanese and an emoji in front, which must change nothing |
| `crates/mm-format/tests/reference_schema.rs` | The shape check against the reference, 995 files |
| `crates/mm-check/tests/reference_findings.rs` | The whole checker against the reference, 232 targets from `library/` and `examples/`; and each file of `examples/broken` fails with exactly the rule that its first line names |
| `crates/mm-check/tests/copied_mistakes.rs` | The 16 mistakes that were fixed in both checkers, and what the fresh reader found: each test fails on the code from before its fix |
| `crates/mm-check/tests/rule_names.rs` | The list of rule names holds each name once; [rules.md](rules.md) describes the 24 rules, and each of its sentences says where it comes from. All other tests check that a name in use is in the list, because debug builds refuse an unknown name |
| `crates/mm-format/tests/any_text.rs` | The reader never panics: 48,000 random texts |
| `crates/mm-check/tests/damaged_files.rs` | The checker never panics: 750 damaged copies of the examples and the core library. `view` runs on the same copies: no panic, the same findings as `check`, and every finding and every end of a link leads to something that exists |
| `crates/mm-check/tests/strangers_files.rs` | Files that try to read elsewhere, to fill the memory, or to take a very long time |
| `crates/mechmesh/tests/command_line.rs` | The command itself: a closed pipe, control characters, exit codes |
| `crates/mechmesh/tests/view.rs` | `mechmesh view` against the 16 prepared examples of the app (`app/fixtures/`), its exit codes, a file that cannot be read, a system that is too large, strange text |
| Unit tests in each crate | The helpers: numbers in messages, units, addresses, paths and so on |

The expected files under `tests/data/` were written by the reference. The reference and the scripts that run it are not in this repository yet. Until they are, the expected files can only be made again by the maintainers.

## The parts of the code

| Stage | Where | What it does |
|---|---|---|
| Strict reading | `crates/mm-format/src/strict.rs` | Reads the part of YAML that every parser reads alike, and refuses the rest with a line number |
| Shape | `crates/mm-format/src/schema.rs`, `format/schema/` | Keys and kinds of value, from JSON Schema files |
| Files | `crates/mm-check/src/folders.rs` | Where a name in a file may lead, and how much is read |
| Libraries and definitions | `crates/mm-check/src/library.rs`, `definition.rs`, `ports.rs`, `registers.rs`, `protocols.rs`, `handed_on.rs` | A part alone: its ports, settings, registers, messages; the protocol names that a library knows; the ports that an assembly hands on |
| Evidence | `crates/mm-check/src/evidence.rs`, `quotes.rs`, `written_units.rs` | Every value of a real part has a source line, and the line holds the value, with its unit |
| The project | `crates/mm-check/src/model.rs` and the files beside it | Parts joined by links: speeds, levels, addresses, power, radio, bodies, networks, data flows, scenarios and tests |
