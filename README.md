# MechMesh

**Simulate your whole robot network, with your real code running inside it.**

MechMesh is an open source simulator for the networks in and around robots. You place components such as computers, flight controllers, GPS receivers, switches, radios and satellite modems. You connect them with links such as serial cables, CAN buses, Ethernet, fiber, radio and satellite. Then you run the whole system on your PC and see how it behaves.

> **Status: early, with first working pieces.** A [checker](docs/checker/README.md) finds what does not fit in a project file. A small engine [runs projects](docs/run/README.md) with serial cables and simple parts, also from the [desktop app](docs/app/README.md). Your own programs on simulated boards, and all other links, cannot run yet. Everything is built from source. See [Status](#status).

## What makes it different

Simulating cables and protocols is the easy part. MechMesh aims at the hard part:

1. **Devices that run code run your real code, unchanged.** A simulated Raspberry Pi or Jetson runs your own programs. They open the same ports as on the real board and never know they are in a simulation.
2. **Devices that produce data produce valid data.** A simulated GPS should report what a real receiver would report at that place and time, not just correctly formatted packets.
3. **Everything passes through links** that you can watch, record, slow down and cut.
4. **Runs repeat exactly.** Simulated time is controlled, so the same project gives the same result every time and can run faster than real time.

It is meant for every kind of robot: drones, ground robots, arms, boats and teams of robots. It is not tied to one autopilot, one framework or one vendor.

## How it works

The engine is built around four pieces. The full design is in [docs/design/architecture.md](docs/design/architecture.md).

| Piece | What it is |
|---|---|
| **Project file** | One readable text file describes your components, links, world, failure scenarios and tests. The desktop app is an editor for this file. |
| **Clock** | One small protocol moves simulated time for everything: models, your own programs, outside simulators and real hardware. |
| **Links** | Cables, buses, the air between antennas, and outside services such as a satellite network. A link has its own behaviour, and all data passes through one. |
| **Component contract** | The one interface every component plugs into. Most new parts need only a short definition file. |

A project file will look roughly like this (the syntax is not final):

```yaml
name: warehouse-robot

components:
  computer:
    type: lib/linux-computer
    run:
      as: program                 # your real code, unchanged
      system: ros:jazzy
      files: ./robot_ws
      start: ros2 launch my_robot bringup.launch.py
  gps:    { type: lib/gps-receiver, settings: { baud: 115200 } }
  bridge: { type: lib/serial-to-ethernet }
  switch: { type: lib/ethernet-switch }

links:
  - cable: [gps.uart, bridge.serial]
    name: gps_cable
  - cable: [bridge.eth, switch.p1]
  - cable: [computer.eth0, switch.p2]

scenario:
  - { at: 90s, cut: gps_cable }
```

## Status

| Part | State |
|---|---|
| Architecture | Written and accepted as the base. It will change when experiments show something is wrong. |
| Experiment 1: unchanged programs under simulated time with fake ports | Done. See [the results](experiments/01-program-layer/RESULTS.md). |
| Experiments 2 to 27: boards with their own kernel, links, valid GPS data, ROS 2 on boards, recorder, real-time mode and others | Done, as small throwaway tests. Not published yet: their folders must first be checked for quality and for code under other licences. [The roadmap](docs/roadmap.md) says for each feature which experiment tried it. |
| Checker (Rust), `mechmesh check` | First version, in `crates/`. It agrees with its Python prototype on every test. [What that proves and what it does not](docs/checker/README.md). |
| Engine (Rust): the clock, the links, running parts | Started (milestone 1 of the roadmap). `mechmesh run` runs a project from its start to its end in simulated time and writes a recording of everything on the links; `mechmesh compare` says whether two recordings are equal. So far there is one link, the serial cable, and the parts are a built-in sender and reader of text lines and parts written in Python, which run only after you said that you trust them. The first example (`examples/first-run`) gives the same recording, byte for byte, with all parts in one process and with each part in a process of its own. A run can be paused, stepped and slowed down, from the app or by any program that speaks the control interface (`mechmesh engine`). [What it does and what is proven](docs/run/README.md). Not there yet: every other link, and boards that run real programs. |
| Editing from the command line: `mechmesh new`, `mechmesh edit`, `mechmesh fits` | First version. An edit changes only the lines that must change, and undo gives back the same bytes. [What it does and what is proven](docs/edit/README.md). No second reader has tried to break it yet. |
| Component library | A core library for the examples (`library/`): generic parts with invented values, and six real products whose port values each carry a quoted line from the maker's document. No second person has read those values yet. A larger library of real products is not published yet. |
| Desktop app | First pieces, in `app/`: a window that draws a project as a map and shows the checker's findings on it. It opens a project folder of your own (it starts the `mechmesh` program for that) and prepared examples. It runs projects: Run, Pause, Step, Stop, speed, and the bytes of a chosen cable. It changes projects: parts from a list, lines from port to port with the verdict of the checker, values, names, places, undo and redo, from an empty folder on ([Drawing a project](docs/app/drawing.md)). Not there yet: dragging the end of a bus, a radio channel or a service to another port, and the programs, scenarios and tests of a project. [What it does and what is proven](docs/app/README.md). |

What experiment 1 showed: a small test program ran ordinary Python, MAVLink and ROS 2 programs under simulated time, with a serial port and an I2C device that do not exist on the machine. Five workloads gave byte-identical output in 12 of 12 runs, including on an overloaded PC. It also found real limits, which are listed in the results.

### What MechMesh will not claim

- How fast your code runs on the real board.
- Electrical faults, such as a bad crimp or a noisy power supply.
- Exact radio range.

Every component and link will show how realistic it is, and every accuracy claim must be backed by evidence.

## The road to version 1

Version 1 has every feature working, with a small set of parts and protocols. [The roadmap](docs/roadmap.md) lists the features, the twelve milestones on the way, and what is proven for each.

| Milestone | A user can |
|---|---|
| 1. First run | Press Run and watch bytes travel over a serial cable in simulated time |
| 2. Draw it | Build a system by drag and drop; the checker answers while drawing |
| 3. Wires and faults | Run CAN, I2C, Ethernet and signal wires, break any link, write pass-or-fail tests |
| 4. Networks | Use a bridge, a shared radio channel and a satellite service |
| 5. The first board | Run unchanged programs on a simulated Linux computer |
| 6. Valid data | Read a GPS receiver that reports what a real one would |
| 7. Boards on buses and pins | Drive motors over CAN from an unchanged program |
| 8. ROS 2 | Run ROS 2 nodes on two simulated computers |
| 9. Author kit | Add a part with a definition file and one test command |
| 10. An outside simulator | Put an autopilot simulator on the map as one part |
| 11. Replay and a real device | Replace a part by its recording; plug in one real serial device |
| 12. Version 1 | Install one archive and do all of it, with unchanged programs on every simulated computer |

## Repository layout

| Path | Content |
|---|---|
| `docs/roadmap.md` | The road to version 1: features, milestones, and what is proven |
| `docs/design/` | The architecture |
| `crates/`, `format/`, `library/`, `examples/` | The checker and the engine in Rust, the file format, the core library of parts, example projects |
| `python/` | The helper for parts written in Python |
| `app/`, `proto/` | The desktop app, and the form of the data it gets from the engine side |
| `experiments/` | Small throwaway experiments with their code and measured results |
| `CLAUDE.md` | Project guide for AI coding assistants and new contributors |

## Contributing

The project is at the design stage, so the most useful contributions now are feedback on the architecture, real integration problems you have met, and facts about components with their sources. See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MechMesh is licensed under the [Apache License 2.0](LICENSE).
