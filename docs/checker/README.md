# The checker

The checker answers one question before anything runs: **does it all fit together?**
It reads a project file and the definitions of its parts and links, and reports what does not fit: a speed that differs at the two ends of a cable, an address used twice, a supply that is too weak, a port that cannot speak a protocol, and more. It has 116 rule names, all listed in `crates/mm-check/src/rules.rs`. Earlier texts said 113 (112 of the reference and `too-large`); `assembly-circle`, `port-types-differ` and `unknown-frame` were not counted there. [What 24 rules mean](rules.md) describes the rules that no fixed test triggered before 27 December 2026, and what changed in nine others on that day.

It reads files. **It never starts code.**

The files may come from strangers. So the checker reads only normal files, up to a fixed size, and a name inside a library can never lead out of the folder of that library. It refuses files and systems that could fill the memory of the PC, with the rule `too-large`. The limits are in entry 20 of [the differences file](differences-from-the-reference.md). They are far above the size of real systems. A project may name any folder as a library, also one beside it; a finding then names the folder where it really is. The helper files beside a project must be inside its folder, also when they are symbolic links.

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

A finding is always one line. Control characters in it are written out, for example `\n`, and so are the signs that turn the direction of the text, have no width, or break a line, for example `\u{202e}`.

The core library is looked for in the folder given with `--core`, then in the folder named by the environment variable `MECHMESH_CORE`, then in `./library`.

Stored copies of makers' documents are needed to compare the quotes in definitions with their sources. They are not part of this repository. Give their folder with `--sources` or `MECHMESH_SOURCES`. Without them the checker says for each source that its quotes were not compared.

## State: what is proven and what is not

The checker was first written as a prototype in Python ("the reference"). The code in `crates/` is a port of it, made function by function. **Since 27 December 2026 the prototype is frozen, and the checker in `crates/` is the reference.** What follows about "both" was measured before that day. What the checker says differently since then is decided in [rules.md](rules.md) and listed in [changed-findings.md](changed-findings.md).

- **Measured:** on 378 targets both give the same findings, in level, rule, place, words and order: the core library, a library of 88 real products, every definition file on its own, 7 example projects and 165 files that are each wrong in exactly one way. 94 of these targets were not used while the port was written.
- **Measured:** every one of the 112 rule names of the reference exists in the Rust code. The fixed targets trigger 88 of them. The other 24 were compared only by the random runs below, or not at all. Each of them now has a small case of its own in `crates/mm-check/tests/data/own`, with a twin in which the mistake is repaired. The cases were written from [rules.md](rules.md) by somebody who had not seen the code, and each case was seen to fail when its rule was switched off: `after-the-end`, `attached-to`, `duplicate-id`, `id-is-file-name`, `ip-networks-differ`, `library`, `lock`, `missing-setting`, `name-clash`, `needs-body`, `port-used-twice`, `power-voltage`, `service-side`, `stale-layout`, `unknown-body`, `unknown-component`, `unknown-copy`, `unknown-library`, `unknown-port-type`, `unknown-substitution`, `unknown-type`, `unknown-value-type`, `unknown-way`, `unknown-world-item`.
- **Measured, random runs:** about 12,000 randomly damaged definitions and projects went through both checkers. Both give the same findings for about 98 % of them. Of the rest, about 110 files make the reference crash, and Rust reports an error there; the others differ in the ways that [the differences file](differences-from-the-reference.md) lists (the words of one message, exact decimals, order). Rust never crashed in these runs. After the corrections of the next point, two seeded runs of 1,500 files each were repeated: the projects differ from the run before in one file (the new words for two parts with one name), and for the definitions the program gives the same output as before the corrections, byte for byte. After the 16 mistakes were fixed in both, the two seeded runs were repeated once more. Of 1,500 damaged projects, 1,459 are equal, 20 differ in words that the differences file lists (a range of voltages that is no list; two parts with one name), 21 stop the reference and none stops Rust. Of 1,500 damaged definitions, 1,496 are equal, 2 differ only in order and 2 in the exact decimals of entry 1.
- **Measured:** an independent reading of the code then found 14 mistakes that these comparisons could not show, among them crashes and files that were read outside their folder. They are corrected, each with a test where one can be written; the inputs of the reader were run again on the program from before and after. The reader and the checker are also run on random and damaged input in the tests below.
- **Measured:** the strict reader agrees with the reference on 8,149 awkward texts, and the shape check on 3,263 files, with the differences listed in the same file.
- **Measured:** with only the files of this repository (no stored documents, no prototype), the format check, the lint and all tests pass.
- **Measured:** the reference itself had 16 known mistakes, which the port had copied on purpose so that both could be compared. They are fixed in both. Because agreement proves nothing when both change together, three helpers worked apart: one wrote 392 small test files with the finding each must give, from the description of each mistake and before any fix existed; one changed the reference; one changed the Rust code without reading the changed reference. Both checkers give the expected result on all 392, and the same findings on all but one (a system 17 assemblies deep, where only Rust has a limit). No real part of the two libraries got a new error; one evidence entry had to say that its value is derived.
- **Measured:** a fresh reader then attacked the changed rules with hostile inputs, twice. The first read found two new defects of the fix (a limit that could be passed, and work that was repeated for every event), a gap in one rule (an input pin drives nothing) and holes that were left in the worst mistake. The second read found that one new rule refused right values. All of this is corrected. What both reads found and nobody fixed then were 17 points. 16 are closed since 27 December 2026, each with cases that must give the finding and cases that must not. O15 stays open on purpose. The list is in the differences file under "Known in both checkers".
- **Not proven:** that the reference itself is right. The port shows that the two agree, not that they are correct. The list above is what is known; a comparison between the two can never show a mistake that both have.
- **Limited:** the work of a check is counted in steps, and a project or its libraries that need too many get one error `too-large` (the numbers are in [rules.md](rules.md)). The count is the same on every PC; the time is not.
- **Measured on 27 December 2026, on one desktop PC** (checker built for release, no other build running): a search over 200 made-up large inputs of 20 shapes, from a written seed. No input needed more than 10 s, and that is the goal. Times are those of the processor. The five slowest: 6.5 s and 4.8 s (a part with thousands of settings, hundreds of times on one bus), 4.4 s (one wire with thousands of supplies and loads), 3.8 s and 3.7 s (thousands of tests in many scenarios). On another PC, or on one that is busy, the times differ: the same search beside many other builds and a load test needed up to 10.6 s, and so missed the goal once.
- **A check that stops with 0 steps can still take seconds:** reading the files and writing out the system, with every assembly and every `count`, come first and are not counted in steps. They have limits of their own, for the size of the files, the number of parts and the memory (512 MiB), and the check ends when one of them is reached. The input of 4.8 s above is such a case.
- **Not proven:** that no other input is slower. The search covers the shapes that we thought of.
- **Not proven:** that `view` fits the two schemas for every input. It was compared once with a schema checker (342 outputs, none broke the form), and the app checks every answer before it draws; no test in this repository repeats the comparison. A very large system needs more memory for `view` than for `check`: 20,000 computers worked with 2 GB and failed with 1.5 GB, and a program that runs out of memory ends without an answer.
- **Not proven:** anything about real hardware. A project that passes the checker has no known mismatch in what its files say. Whether the files say the truth about the parts is a separate question; see the evidence rule in `CONTRIBUTING.md`.
- **Not done:** no person has yet corrected the list of expected findings by hand, as the build plan asks before a first release.

## Tests in this repository

| Test | Checks |
|---|---|
| `crates/mm-format/tests/reference_reader.rs` | The strict reader against the reference, 8,149 texts; and the same texts again with a comment in Hebrew, Japanese and an emoji in front, which must change nothing |
| `crates/mm-format/tests/reference_schema.rs` | The shape check against the reference, 995 files. They are copies from the day when the reference ran; three definitions that left the library since then are in it under made-up names |
| `crates/mm-check/tests/reference_findings.rs` | The whole checker against the expected findings of 229 targets from `library/` and `examples/`; each file of `examples/broken` fails with exactly the rule that its first line names; and every line that differs from what the prototype said has an entry in [changed-findings.md](changed-findings.md) |
| `crates/mm-check/tests/own_cases.rs` | The cases of the 24 rules, of the decisions of 27 December 2026 and of the points O1 to O17. A list of cases that wait for a repair exists (`known-red.txt`); it is empty |
| `crates/mm-check/tests/work_limit.rs` | The limit on the work: it names the largest part, what was said before it is true, the same project needs the same steps, and no file of the checker looks at a clock |
| `crates/mm-check/tests/work_worst_case.rs` | The search for the slowest input. In every run: small inputs of its 20 shapes are right files. When asked for: the 200 large ones |
| `crates/mm-check/tests/copied_mistakes.rs` | The 16 mistakes that were fixed in both checkers, and what the fresh reader found: each test fails on the code from before its fix |
| `crates/mm-check/tests/rule_names.rs` | The list of rule names holds each name once; [rules.md](rules.md) describes the 24 rules, and each of its sentences says where it comes from. All other tests check that a name in use is in the list, because debug builds refuse an unknown name |
| `crates/mm-format/tests/any_text.rs` | The reader never panics: 48,000 random texts |
| `crates/mm-check/tests/damaged_files.rs` | The checker never panics: 750 damaged copies of the examples and the core library. `view` runs on the same copies: no panic, the same findings as `check`, and every finding and every end of a link leads to something that exists |
| `crates/mm-check/tests/strangers_files.rs` | Files that try to read elsewhere, to fill the memory, or to take a very long time |
| `crates/mechmesh/tests/command_line.rs` | The command itself: a closed pipe, control characters, exit codes |
| `crates/mechmesh/tests/view.rs` | `mechmesh view` against the 16 prepared examples of the app (`app/fixtures/`), its exit codes, a file that cannot be read, a system that is too large, strange text |
| Unit tests in each crate | The helpers: numbers in messages, units, addresses, paths and so on |

The expected files of the reader and of the shape check were written by the prototype, which is not in this repository. The expected findings in `crates/mm-check/tests/data/findings` were written by it too, and are kept by the Rust checker now. When a decision changes them, write them again with `cargo test -p mm-check --test reference_findings -- --ignored`, read each changed line, and give it an entry in [changed-findings.md](changed-findings.md) with the reason.

## The parts of the code

| Stage | Where | What it does |
|---|---|---|
| Strict reading | `crates/mm-format/src/strict.rs` | Reads the part of YAML that every parser reads alike, and refuses the rest with a line number |
| Shape | `crates/mm-format/src/schema.rs`, `format/schema/` | Keys and kinds of value, from JSON Schema files |
| Files | `crates/mm-check/src/folders.rs` | Where a name in a file may lead, and how much is read |
| Libraries and definitions | `crates/mm-check/src/library.rs`, `definition.rs`, `ports.rs`, `registers.rs`, `protocols.rs`, `handed_on.rs` | A part alone: its ports, settings, registers, messages; the protocol names that a library knows; the ports that an assembly hands on |
| Evidence | `crates/mm-check/src/evidence.rs`, `quotes.rs`, `written_units.rs` | Every value of a real part has a source line, and the line holds the value, with its unit |
| The project | `crates/mm-check/src/model.rs` and the files beside it | Parts joined by links: speeds, levels, addresses, power, radio, bodies, networks, data flows, scenarios and tests |
