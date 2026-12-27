# MechMesh: project guide

This file is for AI coding assistants and for people new to the project. It says what MechMesh is, what has been decided, and how to work here.

Personal or machine-specific notes belong in `CLAUDE.local.md`, which is not committed.

## What MechMesh is

An open source app and engine for the robotics community that simulates **networks and the components on them**.

- You build any network by drag and drop.
- **Links** are things like cables, optical fiber, satellite, radio, serial and CAN bus.
- **Components** are things like a Raspberry Pi, a Jetson, switches, GPS units, flight controllers, radios, modems and whole robots. There are thousands of them.
- Then you test and simulate the whole thing.

A picture of it: what Packet Tracer or GNS3 are for IT networks, but for robot systems, and with the three properties below. Those properties are the real product.

### What makes it different, and hard

Simulating networks and protocols is easy. The hard part is giving users the experience that **their actual network and components** are simulated and can be tested.

1. **Devices that run code must run the user's real code.** A Raspberry Pi or Jetson is worthless as a protocol endpoint. The user's own programs must run on it.
2. **Devices that produce data must produce valid data.** A GPS is not a packet generator. Its packets must carry what a real receiver would report from real satellites.
3. **It must be transparent.** Users are never asked to change their programs to fit the simulation. Time and ports are faked at a level the program cannot notice.

The software design decides whether this project succeeds. Think at the level of the software that must exist for all this to work, not at the level of lists of components and protocols.

### Scope and attitude

- **The full vision, built in steps.** Each step should be usable alone.
- **For the whole robotics community.** It is not built for one robot, one autopilot or one framework.
- **Components are added when someone needs them.** So adding a component must be quick and easy.
- **Quality over speed.** There is no deadline.
- **Reliability is key.** A simulator that is wrong is worse than none.

## Ways this project can drift. Avoid them

1. **Shrinking the vision** into one small tool. Small steps are fine; replacing the product with one is not.
2. **Turning it into a simulator for one autopilot or one robot.** An autopilot simulator is one component on the canvas.
3. **Designing around one example system.** Examples test that the design is general. They are never the specification.
4. **Asking users to change their programs,** or supporting real time only.
5. **A browser page as the product.** The app is a desktop app of its own.

A test for any plan: does it serve "build any robot network from components and links, with real code and valid data"? If it only serves one robot, one autopilot or one link type, it belongs in a component, not at the centre.

## Decisions

| Topic | Decision |
|---|---|
| Promise | The user's code runs unchanged, on the same ports, with believable data. MechMesh does not claim to predict processing speed, electrical faults or exact radio range |
| Time | Controlled simulated time by default, invisible to programs. Real time only when real hardware or GPU code joins, clearly marked |
| Platform | Linux |
| App | A desktop app, not a browser page. Built like VS Code: its own window, web technology inside |
| Engine language | Rust |
| Components | Written in Python or any other language |
| Project file | Readable text. The engine comes first; the canvas then edits the same file |
| First milestone | A whole system on one map with simple models first, then more realism step by step. It must also answer "does it all fit together?" |
| Accuracy | Compare with public logs and datasets, find the differences, research them, fix the engine |
| License | Apache-2.0 |

## The design

The architecture is in `docs/design/architecture.md`. It is built around four pieces: the **project file**, the **clock**, the **links** and the **component contract**. Read it before proposing structural changes.

Main ideas:

- **Three rules:** components only reach each other through links; components only learn about reality from the shared world; only the clock moves time.
- **One clock protocol:** the engine says "time is now T, here is what arrived"; each participant answers "here is what I sent, wake me at T2". Models, managed programs, outside simulators behind an adapter, and real-time things all follow it.
- **Links have four shapes:** cable, bus, air, service. Every link has a small delay, never zero.
- **A part is not a behaviour:** many parts share one behaviour with different settings. Most new components are a definition file, not code.
- **Payload:** what the user loads into a component that runs code.
- **Realism labels:** every component and link shows how realistic it is.

## How to work here

- **Commits are authored by the person who makes them.** Never set an AI tool as author or co-author of a commit, and add no "Co-Authored-By" or "Generated with" lines for one.
- **Evidence rule.** Every accuracy claim and every number in a model needs a source that someone actually opened: a datasheet, a standard, source code, a measurement. Record the difference seen, the evidence, the cause and the result. Differences nobody can explain stay open. No tuning by guess.
- **Say what is proven and what is not.** Use labels such as "measured", "checked in documentation" and "to prove". Never present a search summary as a checked fact.
- **Experiments are small and thrown away.** Each lives in `experiments/NN-name/` with its code, a script to run it again, and a `RESULTS.md` that reports failures as plainly as successes.
- **Licences.** MechMesh's own code is Apache-2.0. GPL and AGPL software (for example ArduPilot, QEMU, ns-3) may run as a separate program but its code must never be copied into this repository. Check the licence of anything before reusing it.
- **Write in plain English.** Many readers are not native speakers. Define specialist terms on first use.
- **Keep it general.** Cover drones, ground robots, arms and teams of robots when designing or testing anything.

## Status

See the status table in `README.md`. In short: the architecture is written, experiment 1 is published, experiments 2 to 27 are done but not published yet, and the first product code exists: the checker in `crates/` (see `docs/checker/README.md` and `docs/development.md`) and the first piece of the desktop app in `app/` (see `docs/app/README.md`). The engine is started: `mechmesh run` runs a project with serial cables, simple built-in parts and parts in Python from start to end and writes a recording; it can be paused, stepped and slowed down, from the app or through `mechmesh engine` (see `docs/run/README.md`). Every other link and boards with real programs are not there yet. `mechmesh new` and `mechmesh edit` change a project from the command line (see `docs/edit/README.md`). The plan from here to version 1 is `docs/roadmap.md`.

## Layout

| Path | Content |
|---|---|
| `README.md` | What the project is and its status |
| `docs/roadmap.md` | The road to version 1: features, milestones, what is proven |
| `docs/design/architecture.md` | The architecture |
| `docs/design/exact-rules.md` | The timing rules of the engine, as a working paper |
| `experiments/` | Experiments with code and measured results |
| `crates/` | The Rust code: values and units, the strict reader, the checker, the command line, and the engine so far (the contract between engine and parts, time and luck, the clock, the serial cable, the recorder, the hosts that run parts, the session) |
| `python/` | The helper that runs a part written in Python, and the small package such a part uses |
| `format/` | The file format as data: JSON Schema files and the vocabulary |
| `library/` | The core library: generic parts and links with invented values, and six real products with quoted sources |
| `examples/` | Example projects, and `examples/broken` with files that are each wrong in one way |
| `docs/checker/` | What the checker does, how far it is proven, and where it differs from its prototype |
| `docs/development.md` | How to build and test |
| `app/` | The desktop app (Electron, React, TypeScript): a map of a project with the checker's findings, editing on that map (parts, lines, values, names, places, undo; not yet: dragging the end of a bus, a radio channel or a service), and the controls to run it |
| `proto/` | The form of the data that the engine side gives to the app, as JSON Schema |
| `docs/app/` | What the app does, how to build it, and what is proven |
| `docs/run/` | What `mechmesh run`, `compare`, `engine` and `trust` do, and what is proven |
| `docs/release/` | The page that comes with the archive for Linux |
| `scripts/` | Making and testing the archive for Linux, and measurements |
| `docs/edit/` | What `mechmesh new` and `mechmesh edit` do, and what is proven |
| `CONTRIBUTING.md` | How to contribute |
| `CLAUDE.local.md` | Your own local notes. Not committed |
