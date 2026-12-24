# MechMesh architecture

*Version of 24 December 2026. Accepted as the base of the project. It will change when experiments show that something is wrong.*

This design is built around the four pieces at the centre of the engine: the **project file**, the **clock**, the **links** and the **component contract**. Everything else is described by how it connects to those four.

**Labels.** Everything here is a design proposal unless it carries a label. **[decided]** a project decision. **[measured]** seen in one of this project's experiments. **[checked]** read in documentation or source code on the date above. **[to prove]** believed, but it needs an experiment.

## 1. The model on one page

The whole product rests on a small vocabulary. If these words are right, a drone, a warehouse robot and a robot arm are all "just a project".

| Word | Meaning | Examples |
|---|---|---|
| **Component** | A thing you place on the canvas | Raspberry Pi, Jetson, switch, GPS, Pixhawk, radio, modem, motor drive |
| **Port** | A place on a component where something connects | UART, Ethernet socket, CAN connector, antenna |
| **Link** | The thing between ports. It has its own behaviour | Cable, fiber, CAN bus, the air between antennas, a satellite service |
| **Payload** | What the user loads into a component that runs code | A folder with their programs, a firmware file, a settings file |
| **World** | The one shared truth | Positions, time, satellites in the sky, obstacles |
| **Body** | Something that moves in the world and carries components | A drone, a rover, a ground station table |
| **Assembly** | A group of components and links saved as one reusable block | "My drone", used 10 times for a swarm |
| **Project** | Components, links, world and tests, described in text files | |

```
   component                    link                     component
 +-----------+  port      +-------------+      port   +-----------+
 | runs code |o-----------| cable / bus |------------o| makes data|
 | (payload) |            | air / service|            | (model)   |
 +-----------+            +-------------+             +-----------+
       \                         |                         /
        +------------------ the world --------------------+
                  (positions, time, sky, obstacles)
```

**Three rules hold everywhere:**

1. **Components only reach each other through links.** So every exchange can be seen, recorded, delayed and broken.
2. **Components only learn about reality from the world.** So two GPS units, a radio and a satellite modem on one drone always agree about where it is.
3. **Only the clock moves time.** So a run can be paused, repeated exactly, or run faster than real time.

## 2. The project file

The project file is the single description of a system. The canvas, the command line and automated tests all read and write the same files [decided].

### Example: a warehouse robot

This is an illustration. Names and exact syntax are not final.

```yaml
name: warehouse-robot

world:
  start: 2026-06-01T10:00:00Z        # simulated date and time
  seed: 42                           # same seed, same run

bodies:
  robot:    { motion: lib/two-wheel-physics }
  operator: { motion: fixed, at: [10, 0, 0] }

components:
  computer:
    type: lib/linux-computer         # for example a Jetson
    on: robot
    run:
      as: program                    # the user's real code, unchanged
      system: ros:jazzy              # the operating system image the code needs
      files: ./robot_ws
      start: ros2 launch my_robot bringup.launch.py
  lidar:         { type: lib/ethernet-lidar, on: robot }
  switch:        { type: lib/ethernet-switch, on: robot }
  drive_left:    { type: lib/can-motor-drive, on: robot, settings: { node_id: 11 } }
  drive_right:   { type: lib/can-motor-drive, on: robot, settings: { node_id: 12 } }
  gps:           { type: lib/gps-receiver, on: robot, settings: { baud: 115200 } }
  serial_bridge: { type: lib/serial-to-ethernet, on: robot, settings: { baud: 115200 } }
  wifi:          { type: lib/wifi-radio, on: robot }
  laptop:
    type: lib/linux-computer
    on: operator
    run: { as: program, system: ros:jazzy, files: ./operator, start: python3 teleop.py }

links:
  - cable: [computer.eth0, switch.p1]
  - cable: [lidar.eth, switch.p2]
  - cable: [serial_bridge.eth, switch.p3]
  - cable: [wifi.eth, switch.p4]
  - cable: [gps.uart, serial_bridge.serial]
    name: gps_cable
  - bus:  { kind: can, bitrate: 500000, ports: [computer.can0, drive_left.can, drive_right.can] }
  - air:  { kind: wifi, ports: [wifi.antenna, laptop.wlan0] }
    name: wifi_air

scenario:
  - { at: 60s, set: wifi_air.loss, to: 80% }
  - { at: 90s, cut: gps_cable }
```

Things to notice:

- **No drone and no autopilot.** The same file format describes a very different system.
- **`run:` is the payload.** It says what the user's code is, which operating system image it needs, and how to start it. Leaving it out means "use the built-in behaviour model".
- **`serial_bridge` is a bridge component:** one serial port and one Ethernet port. A serial-to-Ethernet adapter is a common example. A bridge needs nothing special; it is a component with two different kinds of port.
- **The scenario is in the file too,** so a failure test is repeatable and can be shared.

### What a project contains

| Part | Content |
|---|---|
| Components | Type from the library, settings, payload, which body it is on |
| Links | Which ports they join, and their own settings (length, speed, loss) |
| World and bodies | Place, start time, seed, how each body moves |
| Assemblies | Reusable groups, with a count for many copies |
| Scenario | Timed events: faults, cuts, changes |
| Tests | Conditions that must hold, giving pass or fail |

### Choices

- **Format: YAML, with a strict schema.** Robotics people already read it daily (ROS, Docker). The schema gives error messages and auto-completion, and lets us forbid YAML's known traps.
- **Canvas positions live in a separate file.** Moving a box on the canvas must not change the system description.
- **Every component and link has a stable name**, such as `robot/gps.uart`. The same name is used in the file, in recordings, in tests and in the app.
- **A lock file records exact library versions,** so the same project gives the same run next year.
- **Simple scenarios and tests are in the file. Complex ones are Python scripts** that use the same engine functions. Python is what robotics users know.
- **The checker reads the file before anything runs.** It answers "does it all fit together?" [decided]: port types, speeds, protocols, addresses, bandwidth. Each component type and protocol can add its own rules.

## 3. The clock

### One protocol for everything

Simulated time is a whole number of nanoseconds. Each thing that takes part in a run follows the same small protocol:

| Direction | Message | Meaning |
|---|---|---|
| Engine to participant | `advance(time, arrivals)` | "Simulated time is now this. Here is what arrived on your ports. Act." |
| Participant to engine | `done(sent, next)` | "Here is what I sent on my ports. Wake me at this time if nothing arrives sooner." |

How time moves:

1. The engine takes the earliest pending thing: an arrival on a link, a participant's own next time, or a scenario event.
2. It moves simulated time to that moment.
3. It tells each affected participant to advance, in a fixed order, and collects what they send.
4. It hands the sent data to the links. Each link decides who receives it, when, and in what condition. Those become new pending arrivals.

Time never moves while anyone is still working. That is what makes a run repeatable.

### Four kinds of participant

| Kind | Examples | How it follows the protocol |
|---|---|---|
| **Model** | GPS, switch, radio, motor drive | Directly. It is written for the contract |
| **Managed program** | The user's code on a Pi or Jetson | The program layer runs it until every thread waits, then reports `done`. The program never knows |
| **Stepped engine** | Renode, Gazebo, an autopilot simulator | A small adapter translates between its own time steps and ours |
| **Real-time thing** | A real board, GPU code, a person at a ground station | It cannot wait. See "Modes" below |

### Rules

- **Code takes no simulated time.** While a program computes, the clock stands still. This matches the promise not to predict processing speed [decided]. A per-board "computing delay" setting can be added later.
- **Fixed order.** Events at the same instant are handled in a fixed order based on names, never on which process answered first.
- **Seeds.** Each component gets its random numbers from the project seed and its own name.
- **No real clock inside models.** A model that reads the PC's clock breaks repeatability. The helper library makes that hard to do by accident.
- **Every link has a small delay, never zero.** Without it, two components could answer each other forever at the same instant. The one exception is the immediate question and answer on I2C and SPI. This delay is also the bound for running in parallel later.

### Modes

| Mode | When | Repeatable? |
|---|---|---|
| **Fast** | Everything is simulated. Runs as fast as the PC allows | Yes |
| **Paced** | Same, but held at 1x (or any factor) so a person can watch | Yes, unless a person gives input |
| **Real time** | A real board or GPU code is attached [decided] | No. Clearly marked |

In real-time mode the simulation must keep up with the wall clock. If it falls behind by more than a set limit, the run is marked **invalid from that moment**: not passed, not failed.

### Proven and open

- **[measured]** A managed program can follow this protocol without knowing it. Five workloads gave identical output in 12 of 12 runs.
- **Limit of that proof:** all program threads shared one CPU core, one running at a time.
- **Open:** running participants in parallel. The standard method lets participants run ahead by the smallest delay of the links between them. The protocol above allows it, but it is not designed in detail.
- **Open:** speed. Camera-sized data ran at less than half of real time [measured].
- **A free benefit:** because runs repeat exactly, "rewind" does not need saved snapshots. The engine can re-run to any moment.

## 4. Links

### Four shapes

| Shape | Joins | Examples |
|---|---|---|
| **Cable** | Two ports | Serial wire, Ethernet cable, optical fiber |
| **Bus** | Many ports on one wire | CAN, I2C, RS-485 |
| **Air** | Every antenna in range | Telemetry radio, Wi-Fi, a jammer |
| **Service** | Ports through an outside network | Satellite service, cellular network, the Internet |

A link is a model too. It follows the same clock protocol, with one main job: given a transmission, decide **who receives it, when, and in what condition**.

### What travels on a link

| Class | Unit | Used by |
|---|---|---|
| Byte stream | A chunk of bytes with a start time and a speed | UART, RS-232, USB serial |
| Frames | One frame | Ethernet, CAN |
| Request and reply | One transaction | I2C, SPI |
| Signal | A level change | GPIO, PWM |
| Air | One transmission with frequency, power and duration | All radio |
| Power | Checked by rules first | Battery, 5 V rail |

Chunks, not single bytes: sending each byte as its own event would be far too slow.

The engine does not need to understand what is inside the data. **Protocol decoders** (MAVLink, NMEA, UBX, DroneCAN, IP) are separate plug-ins. The recorder, the checker and the fault tools use them, for example to drop only one message type.

### Simple first, realistic later [decided]

| Link | Simple model | Later |
|---|---|---|
| Serial cable | Speed, delay, lost bytes, wrong baud rate | Buffer overflow, flow control |
| Ethernet cable, fiber | Speed, delay, loss, cut | Fiber bend loss, port speed negotiation |
| CAN bus | Bitrate, bus load, lost frames | Priority between senders, error states |
| Air | Range from distance, shared airtime, loss | Terrain, antennas, interference |
| Satellite service | Delay, message size limits, outages | Satellite passes, blocked sky from the world |

Each level is labelled, so users always know how realistic a link is. A link model can also be an adapter to an outside simulator, such as ns-3 or EMANE for detailed radio.

**Air and service links read the world.** Range depends on positions. A blocked sky can hurt a satellite link and a GPS at the same moment. A jammer is simply a component with an antenna.

### Who carries the data

This is the least proven of the four pieces. **Experiment 1 never sent data through a link.** Its programs reached each other through Linux's own local network, and the ROS 2 camera images through shared memory [measured].

When the same camera test was limited to the network, 3 or 4 of the first 30 images were lost and two runs differed [measured]. Data inside Linux's network is invisible to the clock.

**Each simulated board must be isolated.** It needs its own network, its own device files and its own shared memory. Otherwise two programs on "different boards" can reach each other behind the engine's back.

**Serial, CAN, I2C and GPIO: the engine owns the port.** The program's reads and writes go to the engine, which is how the clock knows what is still on its way.

**IP networking has two possible designs:**

| | A: real Linux networking per board | B: the engine answers network calls itself |
|---|---|---|
| How | Each board keeps Linux's own network software. The engine carries frames between boards | The program layer catches network calls. The engine runs a network stack for each board |
| Good | Best compatibility: everything behaves as on a real Linux board | Time is fully controlled and repeatable |
| Bad | Linux's own network timers probably keep following the real clock **[to prove]**, which breaks controlled time | A very large amount of behaviour to imitate correctly |
| Existing code | Standard Linux features | Shadow does this for its own purposes. smoltcp is a network stack in Rust; its TCP lacks one common feature (selective acknowledgements) [checked] |

A likely result is B for controlled time and A for real-time mode. **This is the first experiment** (section 10). It is a technical question that a test must answer.

### Faults, recording and real hardware

- **Faults are the same everywhere:** any link can be cut, slowed, made lossy or made to corrupt data, by hand or from the scenario.
- **Every link is recorded:** what was sent, what arrived, what was lost and why.
- **Real hardware joins through a link.** A USB serial adapter, a CAN adapter or a network card becomes one end of a simulated link. That forces real-time mode.

## 5. The component contract

The contract is the one interface every component uses. It has two halves: a **definition** (data) and a **running protocol** (code).

### The definition

A text file that says what a component is. Illustration only; the numbers are placeholders, not real values:

```yaml
id: lib/gps-receiver
ports:
  uart:    { type: uart-3v3, speeds: [9600, 38400, 115200], protocols: [ubx, nmea] }
  antenna: { type: gnss-antenna }
needs: [world.position, world.satellites]
settings:
  rate_hz:     { default: 5, max: 25 }
  noise_m:     { default: 1.5 }
  cold_start_s: { default: 25 }
faults: [no_fix, jammed, wrong_position, power_loss]
ways_to_run:
  model:  { behaviour: gnss-receiver }       # simulated behaviour
  replay: { behaviour: serial-replay }       # play back a recording
  real:   { bridge: host-serial-port }       # a real receiver, plugged in
realism: behaviour
evidence: []                                 # sources for every number
```

- **Ports** carry a type, so the checker can compare both ends of a link.
- **`needs`** says what the component reads from the world. A part that acts on the world, such as a motor drive, declares that the same way. This is how valid data stays inside the contract: a GPS cannot invent a position, it must ask for the true one and add its own errors.
- **`ways_to_run`** lets one component exist at several levels. A Pixhawk could offer an autopilot simulator, the exact firmware in an emulator, or the real board. The project file picks one.
- **`evidence`** holds the sources for every number, following the project's evidence rule [decided].

### The running protocol

It is the clock protocol from section 3, plus start, stop and two services:

| Message | Meaning |
|---|---|
| `start(settings, seed, ports)` | Get ready |
| `advance(time, arrivals)` / `done(sent, next)` | The clock protocol. Arrivals include data on ports, world changes and faults |
| `ask_world(question)` | For example: my position now, visible satellites, distance to another antenna |
| `tell_world(effect)` | For parts that act on the world. For example: a motor drive reports its torque |
| `transact(port, request)` | Immediate question and answer, for I2C and SPI |
| `stop()` | Shut down |

**Closing the loop.** Each body has one **motion source**: the only thing allowed to move it. It takes the effects reported with `tell_world`, computes the motion, and writes the new position into the world. A motion source is itself a component: a simple built-in physics model, Gazebo, or an autopilot simulator that brings its own flight physics. Sensors then read the result with `ask_world`. So the chain is: actuators, motion source, world, sensors, and through links back to the code that commands the actuators.

A **helper library** turns this into simple functions such as "when data arrives", "every 200 ms" and "when a fault is set". Python comes first [decided].

### Who writes what

| Component | The library provides | The user provides |
|---|---|---|
| GPS, switch, radio | Definition and behaviour | Settings only |
| Raspberry Pi, Jetson | Definition, ports, the program layer | Their programs (payload) |
| Pixhawk | Definition, adapter to the autopilot simulator | Their firmware build, settings and scripts |
| A part nobody has added yet | Nothing | A definition file; a behaviour only if it is a new kind |

### Rules

- **A part is not a behaviour.** Fifty GPS models share one behaviour with different settings. Most new components are a definition file and no code.
- **Unknown-device box.** A component with only ports and a name is allowed, so a whole system can be drawn before every part exists.
- **Separate processes.** A crash in one component must not stop the run, and any language must work. Many small models may share one host process to save memory.
- **Shared components run in a sandbox.** Code downloaded from a public library must not get free access to the user's PC.
- **One command tests a component** against the contract.
- **The contract has a version, and stays "unstable"** until very different components work with it.

## 6. Does everything fit?

### Components

| Component | Ports | How it runs | Data from the world |
|---|---|---|---|
| Raspberry Pi with the user's code | Ethernet, UART, I2C, GPIO, USB | Managed program (limits below) | None |
| Jetson with GPU code | Ethernet, CAN, UART | Managed program with the PC's GPU, or the real board [decided] (limits below) | None |
| Pixhawk with ArduPilot | UARTs, CAN, Ethernet | Stepped engine through an adapter. Possibly a managed program **[to prove]** | Motion and sensors |
| GPS receiver | UART or CAN, antenna | Model | Position, satellites |
| Ethernet switch | Ethernet ports | Model | None |
| Serial-to-Ethernet bridge | UART, Ethernet | Model | None |
| Telemetry radio | UART, antenna | Model | Position, for range |
| Satellite modem | UART or Ethernet, antenna | Model | Position, sky |
| Lidar | Ethernet | Model | Surroundings (later) |
| CAN motor drive | CAN | Model | Feeds motion back to the world |
| Any real device | Its real ports | Real, through a bridge link | The real world |

**Limits of "real, unchanged code" on a simulated board:**

- **The code is built for the PC's processor, not for ARM.** Python and ROS 2 code usually needs no change. C and C++ code is recompiled. Running true ARM programs needs a full emulator, which is slower.
- **Some GPIO libraries are swapped** for a simulated version with the same name and functions, because they write straight to the chip's memory [checked]. The user's code stays unchanged.
- **Jetson GPU code** runs on the PC's own NVIDIA card or on the real board [decided].

### Whole systems

| System | Hardest thing it asks of the core | Fits? |
|---|---|---|
| Drone with a radio link, a satellite link and a GPS | Service links, shared sky, an autopilot adapter | Yes on paper |
| Ground robot with ROS 2, lidar, Wi-Fi | Heavy IP data between managed programs | Depends on the IP experiment |
| Robot with many motors on CAN | Many frames with tight timing | Yes on paper; speed not measured |
| Several robots on one radio | Assemblies with a count; shared air | Yes on paper; needs parallel running for speed |

"Yes on paper" means the model has a place for it. It does not mean it has been built or tested.

## 7. The pieces around the core

| Piece | Job | Connection to the core |
|---|---|---|
| **Checker** | Finds what does not fit, before the run | Reads the project file and the definitions |
| **World** | Owns positions, time, satellites, obstacles | Answers `ask_world`; bodies are moved by a physics source |
| **Recorder** | Stores all link traffic, events and the truth | Listens to every link. Proposed file format: MCAP, an open robotics format (MIT licence [checked]), with export for Wireshark |
| **Program layer** | Runs normal programs unchanged | A participant kind for the clock; owns the fake ports |
| **Test runner** | Pass or fail from scenario and conditions | Uses the recorder and the clock |
| **Desktop app** | Canvas, live traffic, time controls [decided] | Edits the project file; talks to the engine like any other client |

The engine runs without the app. So it can also run on a lab server or in automated testing, with the app connecting from another machine.

## 8. What we reuse and what we build

| Candidate | Use | Status |
|---|---|---|
| Shadow | Possible base for the program layer and design B | Licence text is BSD-style and permissive [checked, first part of the file only]. Not tested by us |
| smoltcp | Network stack in Rust for design B | 0BSD licence, active [checked]. TCP has no selective acknowledgements |
| MCAP | Recording format | MIT, active [checked] |
| ArduPilot SITL, Renode, Gazebo | Stepped engines, each behind an adapter | Run as separate programs because of their licences |
| ns-3, EMANE | Detailed radio models behind a link adapter, later | Same |
| SIL Kit | Not used as the clock: its time sync works in fixed steps per participant [checked], and it has no serial, I2C or radio. An adapter stays possible | |
| FMI and SSP standards | Not used as the contract: they are built around C libraries, not around running programs and device ports. An adapter stays possible | From the research notes |

**We build ourselves:** the project file and checker, the clock, the link models, the contract and helper library, the world, the recorder, and the app. These are the product.

## 9. Proven and not proven

| Claim | Status |
|---|---|
| Unchanged programs can run under controlled time with fake serial and I2C ports | **[measured]** |
| Runs repeat exactly | **[measured]** for five workloads on one CPU core |
| Heavy ROS 2 data works under the layer | **[measured]** through shared memory on one board, when the PC is not busy. Fails when the PC is busy or when the layer shares a CPU core with the programs |
| Heavy ROS 2 data over the network | **[measured]** small losses at start and runs differ, using Linux's own network |
| Data through engine-owned links | Not tested |
| Isolated boards | Not tested |
| IP networking under controlled time | Not tested. Design A or B is open |
| The clock protocol with all four kinds of participant in one run | Not tested |
| The contract fits very different components | On paper only |
| Speed for large systems | Not measured |

## 10. Order of work

**Two experiments first. Both are small and thrown away afterwards.**

| # | Question | Decides |
|---|---|---|
| 2 | **Links for IP.** Two programs on two isolated boards exchange MAVLink, ROS 2 messages and camera images through a link with delay, loss and a 10 second outage. Try design A first, then Shadow as it is. We write our own design B only if both fall short | How IP data is carried, and whether we build the program layer or extend Shadow |
| 3 | **The core in miniature.** One project file, the clock, one cable and one bus, with a model, a managed program and a stepped engine in the same run | Whether the clock protocol and the contract hold for different kinds of participant |

**Experiment 2 passes** if the output is identical on an idle and on an overloaded PC, the link's delay, loss and outage show up correctly in the programs, and the speed is measured. For Shadow, the first check is whether ROS 2 can find its partners at all, which needs a network feature called multicast.

**Then the real build:**

| Step | Result |
|---|---|
| 1. Core | Project file, checker, clock, cable and bus links, contract, Python helper library, recorder, command line. A small mixed network runs and repeats exactly |
| 2. Real code and valid data | Managed programs on isolated boards with IP links. The world. A GPS with valid data. The first stepped-engine adapter |
| 3. Whole systems, simple models [decided] | Two very different example systems run from one project file each, with every link breakable |
| 4. Desktop app [decided] | Canvas, live traffic, time controls, editing the same files |
| 5. Realism with evidence [decided] | Air and service links that read the world. Each correction backed by sources |
| 6. Real things | Real boards, GPU code, exact firmware in an emulator |
| 7. Community | Public component library, sandbox, contribution tools |

## 11. Notable choices in this design

1. **Links are first-class things with their own behaviour**, not just lines between boxes.
2. **Code takes no simulated time** by default.
3. **YAML** for the project file, with canvas positions in a separate file.
4. **We build our own clock** and do not adopt SIL Kit or the FMI standard for it.
5. **A component can offer several ways to run** (model, replay, real), chosen in the project file.

## 12. Open questions

- IP networking design (experiment 2).
- Build the program layer ourselves or extend Shadow (experiment 2).
- Parallel running for large systems.
- The app's framework. "Built like VS Code" is decided [decided]; the exact toolkit is not.
- How shared components are published and trusted.
- The product's name.
