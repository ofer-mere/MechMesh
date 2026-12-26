# The data between the engine side and the app

The app has no rules and reads no project file. It asks the engine side, and draws what it gets. Two JSON files hold what the map shows:

| File | Form | What it says |
|---|---|---|
| `system-view.schema.json` | `system-view-1` | The project written out: every part with its ports, every link with its ends, every body, the names of variants and scenarios, and the places that a person chose |
| `findings.schema.json` | `findings-1` | What the checker found, the number of findings per level, and the thing that each finding is about |

Three more files describe the engine, which is being built (milestone 1 of [the roadmap](../docs/roadmap.md)). They are at version 0 and may change:

| File | What it says |
|---|---|
| `contract.schema.json` | The messages between the engine and a part: `start`, `advance`, `stop`, and the part's answer |
| `control.schema.json` | The calls and events between a client (the app, a script) and a running engine: start, pause, step, speed, the traffic of one link |
| `recording.schema.json` | One line of a recording: what was sent, what arrived, what a part put out, and how the run ended |

`samples/m1/` holds good and bad samples of each of them. `node proto/samples/check.mjs app` (from the root of the repository, after `npm ci` in `app`) checks every sample against its schema; the Rust tests read the same samples. A bad sample must be refused for its own reason, which `reasons.json` names.

The schemas (JSON Schema, draft 2020-12) describe every field. They refuse fields that they do not know, so a change of the form is always seen.

## Rules that the schemas cannot say

- **Paths.** A thing inside an assembly has the path of the assembly in front: `robot1/gps`. A port is `robot1/gps.uart`. Copies are written out: `robot1`, `robot2`.
- **Parts and bodies have separate names.** A body and a part may both be called `gps`. So a finding says the kind and the path: `"on": {"kind": "body", "path": "gps"}`.
- **`on` and `place` are different.** `on` is for the map: a part, port, link, body or the project. `place` is the text that the command line prints.
- **A file that cannot be read** still gives a system view, with `readable: false` and no parts. The findings say why.
- **Counts** are the numbers of findings in the same file, for each level.
- **Every variant is in one file.** `variant` is null for the project as written. The system view shows the project as written.

## Who writes this today

The files in `app/fixtures/` were made from the model of the reference checker (the Python prototype), by a script that is not in this repository yet, like the reference itself. `app/scripts/make-fixtures.sh` runs it; until both are here, only the maintainers can make the fixtures again. The Rust checker prints this form with `mechmesh view` (see `docs/checker/README.md`). A test compares its output with these fixtures (`crates/mechmesh/tests/view.rs`).

The types in `app/src/shared/*.gen.ts` are made from the schemas with `npm run types`.
