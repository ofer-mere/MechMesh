# MechMesh

**Simulate your whole robot network, with your real code running inside it.**

MechMesh is an open source simulator for the networks in and around robots. You place components such as computers, flight controllers, GPS receivers, switches, radios and satellite modems. You connect them with links such as serial cables, CAN buses, Ethernet, fiber, radio and satellite. Then you run the whole system on your PC and see how it behaves.

> **Status: early design and experiments.** There is nothing to install yet. The design is written down, and small experiments are testing its riskiest ideas. See [Status](#status).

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
| Experiment 2: network data between two isolated simulated boards | In progress |
| Experiment 3: the core in miniature | In progress |
| Engine (Rust) | Not started |
| Component library | Not started |
| Desktop app | Not started |

What experiment 1 showed: a small test program ran ordinary Python, MAVLink and ROS 2 programs under simulated time, with a serial port and an I2C device that do not exist on the machine. Five workloads gave byte-identical output in 12 of 12 runs, including on an overloaded PC. It also found real limits, which are listed in the results.

### What MechMesh will not claim

- How fast your code runs on the real board.
- Electrical faults, such as a bad crimp or a noisy power supply.
- Exact radio range.

Every component and link will show how realistic it is, and every accuracy claim must be backed by evidence.

## Planned order of work

1. **Core:** project file, checker, clock, cable and bus links, component contract, Python helper library, recorder, command line.
2. **Real code and valid data:** unchanged programs on isolated simulated boards, IP links, the shared world, a GPS with valid data.
3. **Whole systems with simple models:** very different example systems, each from one project file, with every link breakable.
4. **Desktop app:** canvas, live traffic, time controls.
5. **More realism, with evidence** for each correction.
6. **Real things in the loop:** real boards, GPU code, exact firmware in an emulator.
7. **Community component library.**

## Repository layout

| Path | Content |
|---|---|
| `docs/design/` | The architecture |
| `experiments/` | Small throwaway experiments with their code and measured results |
| `CLAUDE.md` | Project guide for AI coding assistants and new contributors |

## Contributing

The project is at the design stage, so the most useful contributions now are feedback on the architecture, real integration problems you have met, and facts about components with their sources. See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MechMesh is licensed under the [Apache License 2.0](LICENSE).
