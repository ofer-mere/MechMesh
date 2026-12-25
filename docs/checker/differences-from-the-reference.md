# Differences from the reference checker

The checker in `crates/` was ported from a prototype in Python, called **the reference** here (`tools/validate.py` of the format work).
Both must give the same findings: the same level, rule, place, words and order.
This file lists every place where they differ on purpose, and every mistake in the reference that is known.

How to read an entry:

- **Differs**: the Rust checker does something else. The entry says whether a finding can change.
- **Copied, to fix**: the reference looks wrong here. The Rust checker does the same, so that both can be compared. It should be fixed later, in both.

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
    | The same for all variants of a project together | 1,000,000 |
    | Memory for the values of a written out system | about 512 MiB |
    | Ports on one link | 10,000 |
    | Assemblies inside each other | 16 |
    | Libraries that use each other in a row | 16 |
    | Memory for all definitions | about 1 GiB |
    | Memory for all versions of one definition, written out | about 512 MiB |
    | Quotes of one definition, counted once for each value | 64 MiB |
    | Findings in one report | 1,000,000, and 128 MiB of text |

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

## Copied, to fix

16. **A quote supports a value that is wrong by a factor of 1000.** [measured]
    A number counts as found if the quote holds it multiplied by 0.000000001, 0.000001 and so on up to 1000000000. This is there so that "1 Mbit/s" supports `1000000`.
    But the quote "5 V" also supports `level: 5mV`. The checker knows the units on both sides and could compare them.
17. **The digits of a hexadecimal number count as a decimal number too.** [measured]
    "0x68" holds 104, but also 0 and 68. So `address: 68` is accepted where 104 is right.
18. **A way with `checked` that comes from a base has no evidence.** [measured]
    `based_on` does not take the evidence of the base along. If the base says `checked: documentation` and has the evidence for it, the new part still gets `error[evidence]`.
19. **Limits of a setting are checked only through its default.** [from the code]
    `min: 5V` for a setting of type `whole` is a mistake, but without a `default` nobody says so. A `min` above `max` is not found either.
21. **Protocol names of one library count for all.** [from the code]
    Names that a library adds in `library.yaml` are known in every library that is read after it, also in those that do not use it. So a finding can depend on the order of the files.
22. **Only `protocols` counts for `answer-delay`.** [from the code]
    A port that writes `protocol: modbus-rtu` and not `protocols: [modbus-rtu]` does not get this remark, although its model answers at once too.
23. **Words from the time of the prototype.** [measured]
    "this prototype can only read folders and core" is not right for a product.

Open design point: **which folders may a project or library name under `libraries`?** Today it is any relative folder, also `../elsewhere`, in both checkers. A project of a stranger can so make the checker read YAML files elsewhere on the PC, and a message can quote a few words of them. To forbid `..` would be too strict: the folder of a shared library often lies beside the project. The limits above hold for these folders too.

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

### Copied, to fix

P17. **A port of an assembly inside an assembly cannot be handed on.** [measured]
    `ports: { out: box.out }`, where `box` is an assembly itself, gives "there is no component 'a/box'". The name is looked up only once. Such an assembly is right and should work.
P18. **An assembly file that uses another library gets a wrong error when it is checked alone.** [measured]
    Only `this` is known then, not the `libraries` of its `library.yaml`. The result is `unknown-library`.
P19. **An assembly file alone has an empty world.** [from the code]
    A satellite receiver in it gives `needs-origin`, although only a project can give the origin.
P20. **Only the first port with `accepts_level` is checked.** [measured]
    An output of 3.3 V that accepts 0 V to 5 V is joined to an input that accepts 4 V to 5 V. Nobody notices, because the check stops after the output. This hides a real fault, so it should be fixed first.
P21. **A variant can set values that the file itself could not.** [measured for `speeds`]
    `g.uart.baud: 12345` is an error (`speeds`) in the component, but not in `variants`, in `set` or in an event. Only the unit is checked. The same goes for `speed_range` and `roles` [from the code].
P22. **Some values are never checked.** [measured]
    `at` and `facing` of parts and bodies, and `time.start_offset`: `at: [5V, 0m, 0m]` gives no finding.
P23. **A part with two ports on one bus.** [from the code]
    It clashes with itself for a setting such as `node_id`, and its `sends` counts for its last port only.
P24. **The example in "Name one, for example ..."** can be wrong if the name also occurs earlier in the path. [from the code]
P26. **A speed below 0, written as text.** [measured]
    `baud: -9600bit/s` gives no finding. The shape check refuses only plain numbers below 0.
