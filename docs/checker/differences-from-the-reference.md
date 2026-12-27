# Differences from the reference checker

The checker in `crates/` was ported from a prototype in Python, called **the reference** here (`tools/validate.py` of the format work).
While it was ported, both had to give the same findings: the same level, rule, place, words and order.
This file lists every place where they differ on purpose, and every mistake in the reference that is known.

**The prototype is frozen since 27 December 2026: it is not changed and not run any more, and the checker in `crates/` is the reference from then on.** What the checker says differently since that day is decided in [rules.md](rules.md), and each changed line of the expected files is in [changed-findings.md](changed-findings.md). The word "reference" in this file still means the prototype.

How to read an entry:

- **Differs**: the Rust checker does something else. The entry says whether a finding can change.
- **Fixed in both**: the reference was wrong here, and the Rust checker had copied the mistake on purpose so that both could be compared ("copied, to fix"). Both are changed now. The entry says what the rule is today.
- **Known in both, closed in the checker**: both were wrong or weak here in the same way, so no comparison between them showed it. The prototype still is.

Labels: **[measured]** means that both checkers ran on a file with this case. **[from the code]** means that the case was read in the code and not run.

## Differs

### Numbers

1. **Quantities are exact decimals.** [measured]
   - Reference: binary fractions. `3300mV` becomes 3.3000000000000003 V, which is more than `3.3V`.
   - Rust: exact decimals. `3300mV` equals `3.3V`.
   - Why: with fractions, a value that sits exactly on a limit can be refused.
   - Can a finding change? Yes. `voltage: [3V, 3.3V], nominal: 3300mV` is an error in the reference and right in Rust. The same goes for `min` and `max` of settings and for `speeds`.
   - The comparison of values with quotes is not affected. It uses binary fractions in both checkers.
2. **`true` is not the number 1.** [measured]
   - Reference: a choice of `[1, 2]` accepts the default `true`, because Python says that `True` equals 1.
   - Rust: a switch never equals a number, so this is `bad-value`.
   - Can a finding change? Yes, one more error in this case. The same goes for a port address.
3. **Very small and very large decimal numbers in messages.** [measured]
   - Reference: `0.00001` is written `1e-05`.
   - Rust: it is written `0.00001`, as in the file.
   - Can a finding change? Only its words.

### Rules

4. **The ports of an assembly need no evidence.** [measured]
   - Reference: an assembly names ports of parts inside it (`out: one.type`). With `placeholder_values: false`, the reference takes this text for a map. It asks for evidence for each letter: `ports.out.o`, `ports.out.n` and so on.
   - Rust: these names hold no values, so no evidence is needed.
   - Can a finding change? Yes. The wrong errors are gone.
5. **Register addresses that several tables share.** [from the code]
   - Reference: if one register is in two tables and meets a different register in each, the two errors come in an order that changes from run to run (a Python set of text).
   - Rust: the order in which the file lists the tables.
   - Can a finding change? Only the order.
   - The shape check of the reference has the same weakness: several wrong ports or settings of one definition come in an order that changes from run to run. [measured, with different values of `PYTHONHASHSEED`]
6. **Something else in the place of a list of two voltages.** [measured for a text, a map and a single value; from the code for a list with the wrong length]
   - Reference: a text is taken apart into letters, so `accepts_level: sitl` gives "'s' is not a voltage". For a map it names the first key. For a list with the wrong length, words of Python itself reach the user, such as "too many values to unpack (expected 2)". A single number or `true` stops the reference.
   - Rust: "'...' must be a list of two voltages: the lowest and the highest".
   - Can a finding change? Only its words. In a definition file the shape check finds this first, so only values that a project writes can lead here.

### Files that stop the reference

The reference ends with a Python error for these files and says nothing useful. The Rust checker goes on.

7. **A file of another kind in `components`, `links` or `assemblies`,** for example a project. Rust: `error[schema]`, "'kind' must be component, link or assembly in this folder of a library". [measured]
8. **A `min` or `max` that is no number, for a setting of type `whole` or `number`.** Rust: `error[bad-value]`, "1 cannot be compared with 'min', because '5V' is not a number". [measured]
9. **`one_network` or `passes_on` in a definition without `ports`.** Rust: `error[unknown-port]` for each name. [measured for `one_network`]
10. **A setting, list of messages or register that is called `channels` and has evidence.** The reference takes every path that ends in `.channels` for the channels of a radio port. Rust does this only if the value has `first` and `step`. Otherwise it compares the value like any other. [measured for a setting]
11. **A map where a protocol name is expected in the evidence rules** (evidence for `messages.protocol`). Rust: it is reported as a word that the quote does not hold. [from the code]
12. **A source copy that exists but cannot be read.** Rust: `not-checked[source-copy]`, "... cannot be read: ...". [from the code]

### Surroundings

13. **Where stored copies of sources are.** [from the code]
    - Reference: `<library>/sources`, then the folder in `MECHMESH_SOURCES` (or `/sources`), then `sources` in the repository of the prototype.
    - Rust: `<library>/sources`, then the folder that the user names with `--sources` or `MECHMESH_SOURCES`. There is no fixed folder.
    - Can a finding change? Yes, `source-copy` appears if the user names no folder.
14. **Symbolic links in a path that does not exist.** [from the code]
    - Reference: follows links in the part of the path that exists.
    - Rust: a name that leaves the folder by its text alone (`..`, or an absolute path) is refused before the disk is looked at. Links are followed only if the whole path exists.
    - Can a finding change? Only the words of `library-file`: "is outside the folder" or "there is no file". A file that exists is always judged by its real place.
15. **Characters that are new in Unicode.** [from the code]
    - The two programs have Unicode tables of different years. A character that only the newer table knows counts as text in one and as a space in the other.
    - Can a finding change? Only for a quote with such a character.

### Files that could harm the PC

Libraries and projects come from strangers. The reference was written for its own files and does not defend itself against others. No file of the libraries or examples is affected by these entries.

20. **Limits on sizes.** [measured for deep assemblies; from the code for the reference in the other cases]
    - Reference: no limits. A port with `count: 1000000000` is written out one by one until the memory is full. Deep assemblies end with a Python error (`RecursionError`).
    - Rust: a new rule `too-large`, always an error. The message says which limit was passed:

    | What | Limit |
    |---|---|
    | A YAML file | 8 MiB |
    | A stored copy of a source, or a file with a list of messages | 64 MiB. All of them for one definition: 128 MiB |
    | Ports of one part, all counts together | 10,000, and 64 MiB of values |
    | Addresses of one register (`size`) | 4,096 |
    | Addresses and bits of all registers of one definition | 1,000,000 |
    | Parts, assemblies and links of a system, with everything written out | 100,000 |
    | Memory for the values of a written out system | about 512 MiB |
    | Ports on one link | 10,000 |
    | Assemblies inside each other | 16 |
    | Libraries that use each other in a row | 16 |
    | Memory for all definitions | about 1 GiB |
    | Memory for all versions of one definition, written out | about 512 MiB |
    | Quotes of one definition, counted once for each value | 64 MiB |
    | Findings in one report | 1,000,000, and 128 MiB of text |
    | One quote | 4 KiB |
    | The work for a project, counted in steps | 100,000,000. The same again for all its libraries together (see `too-large` in [rules.md](rules.md)) |

    - A port of an assembly that hands on ports counts as all the ends that stand behind it, through every level and every copy, towards the limit of ports on one link.
    - The protocol names that a library knows are counted in the memory for all definitions, because each library has its own list.
    - The strict reader has limits too; see R7.
    - A system that is too large is not checked further. Nothing true can be said about half of a system.
24. **A file that a definition names must stay in its folder, or it is not read.** [measured]
    - Reference: reports `messages.x.file: ../../secret.txt` as outside the library, but reads the file all the same and says which words are not in it. The reference has the same defect for the `file` of a source: `../../secret.txt` is read, and the findings tell on which line a text stands.
    - Rust: such a file is never opened. For a source: `error[source-copy]`, "... leads out of the folder with the stored copies". The answer is the same if the file does not exist.
25. **Symbolic links that lead out of a library.** [measured]
    - Reference: follows them. A definition that is a link to another file is read, and the message can show a part of that file.
    - Rust: `error[library-file]`, for `library.yaml`, for a definition and for the folders `components`, `links` and `assemblies`. Links inside the library are allowed, and the library folder itself may be a link.
26. **Only normal files are read.** [measured]
    - Reference: reads a device such as `/dev/zero` until the memory is full.
    - Rust: "it is not a normal file".
27. **Control characters in a finding.** [measured]
    - Reference: writes them as they are. A text in a file can so add lines that look like findings, or clear the screen.
    - Rust: writes them as `\n`, `\t`, `\u{1b}`. One finding is always one line. No file of the harness has a finding with such a character.

### Mistakes that the reference passes over in silence

28. **A whole number with a point.** [measured]
    - Reference: the shape check accepts `count: 2.0` or `address: 5.0` as a whole number. The rules then stop with a Python error.
    - Rust: `error[schema]`, "2.0 must be a whole number, and a whole number is written without a point: 2".
    - Can a finding change? Yes, one more error. For `2.5` both give the same words.
29. **A value with more digits than can be kept.** [measured]
    - Reference: rounds it. `10.00000000000000000000000000000001ms` passes a `max` of `10ms`.
    - Rust: "'...' has more digits than MechMesh can keep exactly". Up to 28 places, counted in the base unit, are kept.
    - Can a finding change? Yes, `bad-value` for such a value.
30. **`library.yaml` or `project.yaml` with another `kind`.** [measured]
    - Reference: a `library.yaml` of `kind: component` is taken as a library without content, and there is no finding.
    - Rust: `error[schema]`, "'kind' must be library in a file with this name". A part may still be called `library`.
31. **A folder of a library that cannot be read.** [from the code]
    - Rust: `error[library-file]`, "the folder cannot be read: ...". A folder that is not there is no error.

## Fixed in both checkers (26 December 2026)

These seven entries were "copied, to fix": mistakes of the reference that the Rust checker had copied on purpose. Both checkers are now changed. Three helpers did it apart from each other, so that the two agreeing again is a real test:

- one wrote small test files for every entry, each with the finding it must give and a near twin that must stay clean, from the text of the entry alone and before any fix existed (392 files in the end);
- one changed the reference, one entry at a time, and tied every changed output line to its entry;
- one changed the Rust checker from the written decisions and those test files, without reading the changed reference.

A fresh reader then attacked the changed rules with hostile inputs, twice. What that found is fixed too, or stands under "Known in both checkers" below.

16. **A quote and a value in other units.** Fixed. The rule now:
    - A number in a quote that is followed by a unit of the quantity of the value counts only if number times unit is the value. "5 V" does not support `5mV`; "3.3 V" supports `3300mV`.
    - Units are read as makers write them (`Mbps`, `VDC`, `°C`: the list `also_written` in `vocabulary/units.yaml`, each spelling found in a stored source), and with the SI prefixes also where the format has no such unit ("800 µA" is a current, with either of the two micro signs).
    - A run of numbers shares the unit behind its last number: "3.0 to 3.6 V", "3.0~3.6V", "868/915 MHz", "57.6(default), 115.2 kbps", "-5 to +20 mA".
    - Each quoted line is read alone. If a line speaks in units of the quantity, a number of that line without such a unit is **unclear**: it cannot be an error by itself, and it does not pass in silence. A value that only such a number supports gets `not-checked[weak-evidence]`, "... this number has no unit of length, but other numbers there have one. A person must judge what it means" ("Size 5 x 7 x 2 mm" for `5mm`). Only a plain data rate counts fully ("2.4kbps 9600 8N1" supports a speed of `9600`). A number that has a unit, the digits of the value and another size stays an error ("+5 V±5%" does not support `5mV`).
    - If no number of the line has a unit of the quantity, the line counts as before: the number as written, steps of 1000 allowed.
    - "500 mA/port" is 500 mA. "5 V/µs" is another quantity and no voltage.
    - Measured before the change: of 499 accepted values in the two libraries, none was accepted through this mistake. After it, one entry of the library of real products had to say `how: derived` (a source that writes "1 Mbits").
17. **Hexadecimal numbers.** Fixed. The digits inside a token that starts with `0x` or `0X` are no decimal numbers. Such a token starts at the start of a word: "10x45" is a size. A token with `H` at its end (`68H`, `24h`) keeps both readings, because it can mean hours.
18. **A way that comes from a base.** Fixed. A way that a file takes from its base unchanged is supported by the evidence entry of the base for `ways.<name>.checked`. A file that writes `checked` itself needs its own entry.
19. **Limits of a setting.** Fixed. `min` and `max` are checked as values of the type of the setting, with or without `default`. `min` above `max` is an error, and so is a limit for a type without an order.
21. **Protocol names of a library.** Fixed. There is no global list. A library knows the names of the vocabulary, its own, and those of the libraries it names. A project knows the names of its libraries. One name with two different definitions is `error[name-clash]`; texts for people and the order of lists do not count as a difference. A library may not define a name that the vocabulary lists as unclear or as another name of a protocol.
22. **`answer-delay`** looks at `protocol` and at `protocols`. Fixed.
23. **Words from the time of the prototype.** Fixed. No message says "prototype", and "a angle" is "an angle".

## Known in both checkers, and closed in one

Nobody copied these on purpose. They were found while the entries above were fixed, by the helpers and by the fresh reader. The checker in `crates/` closes all of them since 27 December 2026 but O15, which stays open on purpose. The frozen prototype has all of them. The cases are in `crates/mm-check/tests/data/own/s72`: for each point one or more that must give the finding, and one or more that must not.

O1. **Units that were not read** ("500 mN·m", "5 mm/s²", "5 Vdc"). Raised dots and raised signs are read. If the number of a value stands before a unit that the checker cannot read, it says `not-checked[quote]`.
O2. **The minus sign in a quote.** "-40 °C" is no evidence for `40degC` any more. Where nobody can tell a minus from a hyphen, the quote counts for both.
O3. **"±50 ppm" behind a frequency** is read as a share of the value, as % is.
O4. **One unit at the end of a list** ("2400, 4800, 115200, 460kbps") counts for the numbers that it can belong to.
O5. **A plain number whose type is written only in the base** gets the unit of that type.
O6. **A tolerance over two quoted lines** ("9 V" in one, "± 4 V" in the next) is read as one.
O7. **Values that cannot be below 0** (a mass, a size, a current, the times of events and tests, a temperature below absolute zero) are refused. The limits are data in `format/vocabulary/`.
O8. **A test that can never be true** (`below: -1ms` for a delay) gives a warning.
O9. **A wrong unit in `speeds` or `speed_range`** gives one line and does not blame `baud`.
O10. **Two library folders with one name** are told apart by their folders in the message.
O11. **"The same" protocol definition:** an empty `also_called` and none are equal, and a name that is listed twice counts once.
O12. **A handed-on port that does not exist** is reported once, at the assembly.
O13. **`role` can be set by a path** in `set` and in variants, and it is checked.
O14. **"is a voltages"** is gone.
O15. **Open on purpose: a run gives its unit to numbers that are no quantities.** [measured] "Pins 1 and 2, 5 V" is evidence for `1V`. The first try to be clever here refused 7 real parts, and 5 of them were right. A wrong finding on a right part is worse than this gap, so a person has to see it. Two cases keep the behaviour as it is.
O16. **One name for two protocols in two libraries** (one defines `zap`, also called `zip`; another defines `zip`) is a `name-clash`.
O17. **Time.** The ports of a link are compared in groups and not pair by pair, a quote has at most 4 KiB and is read once, and the work of a check is counted and has a limit. The times are in the README of this folder.

**Open since the review of 27 December 2026.** An independent reader found these; none of them lets a wrong project pass without a word.

- An unknown type inside an assembly is not reported when the whole library is checked, only when the assembly file itself is checked or a project uses the assembly.
- An en dash before a number ("–40 °C") is read as a sign that nobody can tell from a hyphen, so the quote is evidence for 40 and for -40.
- With `by: range`, the quote "±5%" alone is evidence for `5V`.
- "2400, 4800, 460kbps" is no evidence for a plain `2400` in a list of serial speeds, because the unit at the end counts for each number.
- The lowest value of a quantity also holds for a setting that means a difference, such as a frequency error below 0. No real part has one.
- Signs that change the direction or the look of a text (such as U+202E) are written out in the lines that `mechmesh check` prints. `mechmesh view` gives the text of a finding to the app as it is, and the app shows it so.
- The question which link fits between two ports does not know which other parts could not be read.

**Which folders may a project or library name under `libraries`?** Decided: any folder, also `../my-library`, because a shared library often lies beside the project. A project of a stranger can so make the checker read YAML files elsewhere on the PC, and a message can quote a few words of them. So a finding about such a library names the folder where it really is. The limits above hold for these folders too.

**Helper files that are symbolic links** (`project.lock.yaml` and the others) must lead to a file inside the folder of the project, or they are not read.

## The strict reader and the shape check

These two stages come before the rules. They were compared with the reference on their own: the reader on 265 real files and 8,149 generated texts, the shape check on 3,263 real and damaged files. The tests `crates/mm-format/tests/reference_reader.rs` and `reference_schema.rs` keep a part of that comparison in the repository.

### Differs

R1. **The reader sits on a YAML 1.2 parser, the reference on a YAML 1.1 parser.** [measured]
   - Reference: PyYAML. It refuses a tab outside quotes, and many texts inside `[ ]` and `{ }` that start with or hold `|`, `>`, `?` or `:`, as "not valid YAML".
   - Rust: `saphyr-parser` would read these. So the reader refuses them itself, with a reason: a tab outside quotes, block text or a comment; text without quotes that starts with `?`, `:`, `|`, `>`, `@`, a backtick or `%`; text with a question mark inside `[ ]` or `{ }`.
   - Result on the 8,149 texts: Rust reads none that the reference refuses. Where both read, the data is the same.
   - Can a finding change? The rule stays `yaml`. The words differ, and for texts that are not valid YAML the line can differ by one.
R2. **Stricter than the reference in five cases.** [measured, 146 of the 8,149 texts]
   - Text without quotes that starts with `:` or `?` outside brackets (the reference reads it as text).
   - A lone `-` inside `[ ]` or `{ }` (the reference reads the text `-`).
   - A comment glued to a closing bracket, `]#` (the reference reads it).
   - A decimal number with more digits than can be kept exactly (28 places) (the reference rounds it to a binary fraction).
   - Why: each of these is read differently by some parser, or cannot be kept exactly. In quotes they are all allowed.
   - Can a finding change? Yes: a `yaml` error where the reference has none. No file of the libraries or examples is affected.
R3. **Decimal numbers are kept exactly.** [measured]
   - Reference: `1.50` becomes the binary fraction 1.5.
   - Rust: an exact decimal. A whole number that does not fit into 128 bits is refused; the reference has no limit.
R4. **Names in "not allowed" messages.** [measured]
   - For `&name:` used as a key and for a tag that is followed by a comma, the name in the message can differ by the last character. The rule and the line are the same.
R5. **A file that is not UTF-8 text.** [from the code]
   - Reference: crashes.
   - Rust: a `yaml` error that says so.
R6. **The shape check is our own.** [measured]
   - Reference: the Python package `jsonschema`.
   - Rust: `crates/mm-format/src/schema.rs` evaluates exactly the keywords that our schema files use, and gives the same errors with the same words. The ready-made Rust package would have brought about 70 other packages with it.
   - Can a finding change? On the 3,263 cases: no. One case came in another order, because the reference walks a set of unknown keys in an order that changes from run to run; Rust uses the order of the file.
   - Not compared: a key that ends with a line break. In Python a pattern's `$` also matches before a final line break; in Rust it does not.

R7. **Limits of the strict reader.** [measured]
   - Reference: a file with 10,000 levels of nesting ends with a Python error (`RecursionError`). There is no other limit.
   - Rust: a `yaml` error for more than 64 lists and maps inside each other, more than 200,000 keys and values, or more than 500,000 of the marks `, : [ ] { }` in one file.
R8. **Whole numbers with a point.** See entry 28. None of the kept 995 comparison files has such a case.

## Projects and the insides of assemblies

These rules look at a whole system. They were compared with the reference on the 256 files of the harness and on thousands of damaged projects. The cases below that are marked [measured] are kept as small files beside the scripts of that comparison. Those scripts are not in this repository yet (see the README of this folder).
Entries 1, 3 and 6 above also apply here. They cause most of the differences that the random comparison finds.

### Differs

P1. **Sums and times are exact.** [measured]
   - Reference: binary fractions. An event `at: 0.1s, for: 0.2s` in a scenario of `0.3s` ends "after the end". Loads of 0.1 A and 0.2 A are too much for a source of 0.3 A.
   - Rust: exact decimals. Both fit. A quotient that never ends (1 W at 6 V) is cut off after 18 places.
   - Can a finding change? Yes. The wrong errors (`after-the-end`, `power-current`) are gone. Also `3.3V` and `3300mV` on one wire are the same level, where the reference says "There is no rule for these two voltages".
P2. **Unknown names in `copies` and wrong sides of a service.** [measured, with different values of `PYTHONHASHSEED`]
   - Reference: several of them come in an order that changes from run to run.
   - Rust: the order of the file. For a service, first the sides that do not exist, then the sides that are missing.
   - Can a finding change? Only the order.
P3. **Several files in one command.** [measured]
   - Reference: a project removes the findings of all files that were named before it, also errors. The command then ends without an error.
   - Rust: all findings stay.
   - Can a finding change? Yes, findings that were lost are now shown.
P4. **A helper file with the wrong `kind`,** for example `kind: layout` in `project.lock.yaml`. [measured]
   - Reference: stops with a Python error, or says nothing (for `project.layout.yaml`).
   - Rust: `error[schema]`, "'kind' must be lock in a file with this name".
   - Can a finding change? Yes, one more error.
P5. **A project file whose name does not end in `.yaml`.** [from the code]
   - Reference: takes the project itself for its own helper file.
   - Rust: looks for no helper files.

### Projects that stop the reference

The reference ends with a Python error for these files. The Rust checker goes on. It gives an error where a value is wrong. P8, P12 and P13 are no mistakes of the user, so they give no error.

P6. **A value that cannot be read, where it is compared with others.** [measured]
   - Examples: `baud: 5V`, a wrong IP address on a cable network, `parity: x` on a link with `intended`, a wrong `accepts_level`.
   - Rust: the value has its error where it is written, and the comparison leaves it out. If the port cannot have this setting at all (`parity` on a CAN port), the error says that, and not what is wrong with the value.
P7. **A value in `intended` that cannot be read.** Rust: `error[bad-value]`, "intended.baud: '5V' is a voltage, but a data-rate is needed". [measured]
P8. **`intended.parity` for ports that have a parity.** The reference forgets the list of allowed values. Rust compares the values. [measured]
P9. **A motion that is no motion,** set by a variant or by `set`. Rust: `error[bad-path]`, "'hello' is not a motion. Write fixed or free, or by: the part that moves it". [measured]
P10. **An assembly that contains itself.** Rust: `error[assembly-circle]`, "the assembly circle contains itself, so it would never end". This is a new rule name. [measured]
P11. **A power port without `role`.** Rust: the error `port-role` stays, and the wiring is only partly checked. [measured]
P12. **A protocol with a pause at the end of a message, on a link without serial ports** (`modbus-rtu` on Ethernet). Rust: no pause is checked, and nothing is reported, because such a link can be right. [measured]
P13. **`pause_ends_message: true` in a library,** without the number of characters. Rust: `not-checked[max-chunk]`, "... nobody says how many characters that takes". [measured]
P14. **A speed of 0.** The reference divides by zero. Rust: `error[bad-value]`, "a.p: baud is 0, so no data can ever pass", and the check goes on without this speed. [measured]
P15. **A setting of an assembly with an unknown type, when the assembly file is checked alone.** Rust: the type has its error, and the check goes on with a text as example value. [measured]
P16. **A `way` that is a map or list,** set by a variant. Rust: `error[unknown-way]`, "... has no way '...'". A part that has no ways at all gets only `warning[silent]`, as with any other wrong way in both checkers. [measured]

P27. **Two parts with one full name.** [measured]
   - `a: { type: lib/one, count: 1 }` and `a1: ...` both make a part `a1`. The reference reports `name-clash`, lets the second replace the first, and then stops with a Python error (`KeyError`) if a link needs a port of the first.
   - Rust: `error[name-clash]`, "two components have this name: a copy of 'a' and the component 'a1'. Only the first one is checked". Both are named, and the first one in the file stays.
   - Can a finding change? Yes: the words, and the findings of the second part are not shown until the name is changed. For a component and a link with one name, and for reserved names, both checkers say the same.
   - Because the first one stays, Rust also reports a handed-on port of an assembly that only the second one has.
P28. **A pin pool that names a port type without pins** (for example `can`). The reference ends with a Python error (`KeyError`). Rust gives its findings and goes on. [measured]

### Fixed in both checkers (26 December 2026)

These nine entries were "copied, to fix". How they were fixed and tested is said above, under the same heading.

P17. **A port of an assembly inside an assembly** can be handed on, as deep as assemblies may go. Every entry under `ports` of an assembly must lead to a part and a port that exist, also when no link uses it and when the assembly is checked alone. A counted part behind such a port behaves as if it were named directly: a cable needs one copy, a bus joins all.
P18. **An assembly file that is checked alone** sees the libraries that its `library.yaml` names.
P19. **An assembly alone has no world and no time.** The checks that need them are not reported. If one of them would have had something to say, there is one line in their place: `not-checked[needs-project]`. This is a new rule name in both checkers.
P20. **Signal voltages.** Every port that has `accepts_level` is checked against the `level` of each other port that can drive the wire, also when both levels are equal and when the port itself has no `level`. A port with the role `input` drives nothing. The rule for a pair of voltages speaks about the port with the lower voltage; it is skipped when that port has `accepts_level`, and when the port with the higher voltage is an input.
P21. **A value set by a variant, by `set` or by an event** gets the same port rules as a value written in the part. The finding stands at the place of the change.
P22. **`at` and `facing`** of parts, bodies, frames, obstacles and ports, and `time.start_offset`, are checked as values. `facing` on an assembly is `wrong-kind`, as `at` is.
P23. **A part with two ports on one bus** counts once for a setting that must differ or match, and its `sends` counts for each port.
P24. **The example in "Name one, for example ..."** is built from the parts of the name.
P26. **Values below 0.** Every value that the shape check refuses below 0 as a plain number is refused below 0 with a unit too. The limits are data in `vocabulary/port-types.yaml` (speeds, clocks, frequencies, queues, buffers, timeouts, delays, pauses, the conditions of a link), and a share cannot be above 100 %. The rest is closed by O7 above.
