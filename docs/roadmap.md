# MechMesh: the road to version 1

*Written 26 December 2026 and corrected the same day after two independent reviews. This page replaces the older "planned order of work".*

## What version 1 is

**Version 1 has every feature of the product working, with a small set of components and protocols.** After version 1 the work is mostly adding more parts, more protocols and more realism.

So this plan is cut by feature, not by the number of parts. For every feature it names **one representative** that must work in version 1. If the representative works, the feature exists.

Two honest limits on that sentence:

1. **Six pieces of machinery are left out of version 1.** They are named below with their reasons: programs that exist only for ARM processors; code for the graphics card; firmware files in an emulated microcontroller; a fast path for large data such as camera images; real devices on the PC's CAN or network adapter, which includes a whole real computer; and parts written in languages other than Python.
2. **A release is called version 1 only if the user's unchanged programs run on every simulated computer of the four example systems, and their runs repeat.** If that cannot be reached, the release gets another name and this plan stays open.

Words used here:

- **Board:** a simulated computer that runs real programs.
- **Stand-in:** a simple model in the place of a part that is not simulated yet. It always carries that label.
- **Fence:** a sandbox. It stops a program inside the simulation from reading or changing the user's files.
- **Gate:** a measured condition that must hold before a milestone is released.
- **Acceptance program:** an existing program that we did not write, used unchanged to test a simulated part. For each milestone they are named, with their versions, on the milestone's page before the work starts.
- **Size** S, M, L compares milestones with each other. It is a guess, not a promise of time.

Labels for evidence:

- **[built]** product code in this repository, with tests.
- **[tried N]** shown in the project's small throwaway experiment number N, almost always on one PC. Only experiment 1 is published so far.
- **[to prove]** nobody has shown it.

## Where the project is today

| Piece | State |
|---|---|
| Project file and definition files, as readable text | [built] |
| The checker: "do the parts fit together?" | [built], 112 rules. Open duties are listed under milestone 2 |
| A core library: generic parts and six real products with quoted sources | [built]. No second person has read the values |
| Desktop app: a map of a project with the checker's findings and realism labels | [built]. Read-only: it cannot edit or run. Never run on a real Linux desktop |
| The engine: clock, links, running parts | Not started. Its main ideas were tried in experiments, in throwaway code |
| Real programs on boards | Not started. Tried in experiments, with the open gates listed under milestones 5, 7 and 8 |

## The features of version 1

Each row is one feature. "In version 1" names the representative.

### Describe and check

| Feature | In version 1 | Today |
|---|---|---|
| One readable project file. The app, the command line and tests all use it | As today, plus edits by the app that change only the intended lines | File [built]. Edits [tried 12] |
| The checker finds what does not fit before anything runs | As today, plus a limit on the time of a check | [built]. Limit [to prove] |
| A part is a definition file, not code. Many parts share one behaviour | Definitions as today; the behaviours themselves run from milestone 1 | Definitions [built]. An engine that runs them [tried 24], in Python |
| Groups of parts, and several copies of one group | As in the file format today; the engine writes them out | Format [built]. Running [tried 15, 27] |
| A box for a device that nobody has described yet | As today | [built] |
| A lock file: the exact versions and fingerprints of the parts and images of a project | First form | [to prove] |

### Build and watch in the app

| Feature | In version 1 | Today |
|---|---|---|
| The system as a map, with findings and realism labels | As today | [built] |
| Drag and drop: add a part from the library, connect ports, rename, delete, undo | All of these. The checker answers while you draw | [tried 12] for add, connect, change, delete, move. Rename and undo [to prove] |
| Run from the app: start, pause, single step, speed, simulated time | All of these | Not started |
| Watch the traffic of any link, live | Raw bytes and frames, and decoded messages for the protocols of version 1 | Not started |
| See what a program on a board prints, and when it crashes | A text view for each program | Not started |
| Where the bodies are | A simple top view with positions and radio range. No map pictures | Not started |
| Break things by hand: cut, slow down, repair a link; switch a part off | By a click, during a run | Not started |
| Results: which tests passed, what was late, what was not modelled | A report page | Not started |
| One archive to install | From milestone 1 on, for Linux | Not started |

### The engine

| Feature | In version 1 | Today |
|---|---|---|
| Controlled simulated time that programs cannot notice. Equal runs give equal recordings | The clock, with one protocol for every participant | [tried 3, 5, 15, 16, 25] |
| Speed | As fast as the PC allows, or at the pace of real time. Boards work at the same time on several processor cores | [tried 13] |
| **Four kinds of participant** | | |
| 1. A model | Built-in models in Rust, and models that an author writes in Python | In Python [tried 24, 26]. In Rust [to prove] |
| 2. A managed program | A Linux board that runs the user's unchanged programs | [tried 4 to 7, 13, 19], with open gates |
| 3. An outside simulator behind an adapter | Two different ones: an autopilot simulator (ArduPilot's own) and a physics simulator (MuJoCo), each as a separate program | MuJoCo [tried 16]. The autopilot under our clock [to prove] |
| 4. A real-time thing | One real serial device on the PC's adapter. The run is marked "real time" | [tried 18] with programs in the place of the device. One board with one outside program stayed inside 5 ms; a mixed robot did so in 0 of 8 runs |
| **Four shapes of link** | | |
| Cable | Serial wire, Ethernet cable (fiber is the same model with other numbers) | [tried 3, 15] |
| Bus | CAN, I2C | [tried 6, 25]. I2C questions in their final form [to prove] |
| Air | One simple packet radio, with range and collisions | [tried 15, 27] |
| Service | One satellite or Internet service: delay, loss, data rate | [tried 15] |
| **Six kinds of port** | Byte stream (serial), frames (CAN, Ethernet), request and reply (I2C), signal (a stop button), shared air (radio), power (checked, not simulated) | As the links above |
| A shared world: position, time, sky. Each body is moved by exactly one part | A small world and one simple built-in motion model: wheels, joints, and a body that follows a written path | Wheels and joints [tried 16, 27] |
| Faults on links | Cut, slow, lose, corrupt, repair, at a set time or by hand | Cut, slow, lose, repair [tried 15, 27]. Corrupt [to prove] |
| Faults of parts | Power off and on; one fault of its own for each sensor and drive (GPS without a fix, a jammed drive) | Models [tried 27]. Power off and on for boards [to prove] |
| Scenarios and tests | In the project file, and as a Python script that drives a run. One command for automated testing | [tried 15, 27] |
| A recorder for all traffic and events | Record, replay, compare two runs, export for Wireshark | [tried 17], in Python |
| Several ways to run one part | Model, replay of a recording, real device | Replay [tried 18]. Real device: see above |
| Realism labels | On every part and link, in the app and in the report | Format and display [built]. The report not started |

### The three properties

| Feature | In version 1 | Today |
|---|---|---|
| **The user's real code runs, unchanged** | Python programs and programs built for a PC, on boards with their own Linux kernel and their own system image. Ports: serial (also through a USB serial adapter), I2C, Ethernet with IP, CAN, pins. ROS 2 nodes on two boards that talk through the simulated network | [tried 4 to 7, 13, 19, 23]. The gates are listed under milestones 5, 7 and 8 |
| **Valid data** | A GPS receiver that reports what a real one would from real satellite orbits, in two message formats, that answers set-up requests, and that loses satellites behind a simple sky mask. One inertial sensor on I2C. One motor drive on CAN with real message content | GPS [tried 8], in real time only. Drives [tried 21]. Sensors [tried 22] on serial only; the inertial sensor on I2C [to prove] |
| **Transparent** | The same port names and the same time calls as on the real computer. Nothing is added to the user's programs | [tried 1, 5, 6]. Two known limits: a program that opens its port late still reads old lines [tried 5]; and pins work through Linux's own pin device, so two Raspberry Pi libraries that write to the chip directly (`RPi.GPIO`, `pigpio`) need a replacement library |

### Growing it

| Feature | In version 1 | Today |
|---|---|---|
| Adding a part of a known kind is quick | A definition file, a template, and a command that tests the part | [tried 11, 26] by AI agents, never by a person |
| Adding a new kind of part | A Python helper library and a guide | [tried 11, 26] |
| Safety | A project runs code only after the user has marked it as trusted. The fence around boards, and around parts that somebody else wrote | Boards [tried 23], one PC, with the unchanged kernel. Parts of others [to prove] |
| Sharing parts | By a reviewed change to this repository | Works today for definition files |

### The protocols of version 1

| Protocol | What MechMesh does with it |
|---|---|
| Serial bytes; NMEA 0183 and UBX on top | Carries the bytes with their timing. The GPS model speaks both formats. Decoded in the app |
| I2C | Carries questions and answers. Register devices answer |
| CAN 2.0 | Carries frames with arbitration and bus load. One motor drive protocol, chosen in milestone 3: it needs public documentation, three independent programs that speak it, and an existing `ros2_control` hardware interface |
| Ethernet, ARP, IPv4, UDP, TCP | MechMesh carries Ethernet frames. On a board everything above comes from its real Linux. A model with an IP address (the bridge, the satellite terminal) uses one small built-in block for this [to prove]. Decoded in the app |
| One generic packet radio format | Time on air, range, collisions |
| MAVLink, ROS 2 | Not modelled: they are the traffic of the user's own programs and pass through unchanged. Wireshark decodes them from an export |

### Not in version 1, and why

| Left out | Why | When |
|---|---|---|
| Programs that exist only for ARM processors | Python and programs that can be built for a PC run in version 1. The ARM way needs a changed emulator, and its loops freeze the board today [tried 9] | First release after version 1 |
| Code for the graphics card (Jetson) | No way has been tried. One small experiment is done before version 1, so that the project page says the truth | After that experiment |
| Firmware files in an emulated microcontroller | A third outside simulator. Two chip families ran [tried 10] | After version 1 |
| A fast path for large data: camera images, lidar scans | About 20 times slower than real time today [tried 19] | After version 1 |
| Real devices on the PC's CAN or network adapter; a whole real computer plugged in | Version 1 has the real-time mode with a serial device only | After version 1 |
| Parts written in other languages than Python | The contract does not depend on a language, but only the Python helper library is shipped | By need |
| IP over radio: Wi-Fi, mesh radios | The radio of version 1 carries serial bytes. IP goes through cables and the satellite service | By need |
| Gazebo, a second controller simulator | More content for machinery that version 1 has | By need |
| Motion by thrust in the built-in model | Left out if the autopilot simulator flies the drone with its own physics. The experiment before milestone 4 decides | See milestone 10 |
| RS-485, SPI, EtherCAT, USB devices other than serial adapters | More content of kinds that exist. This is the main work after version 1 | By need |
| Obstacles for radio, signal strength, terrain, exact range | Realism work, done with evidence for each correction | Goes on for ever |
| Decoders for more protocols in the app | The export for Wireshark covers them | By need |
| A public site where strangers upload parts | Needs an outside security review and people to watch it | Later |
| 3D view, two people editing at once, Windows and macOS | Not part of the core | Later |

## The small set of parts

Fifteen parts. Together they use every feature above and build four different systems. One of them, the telemetry radio, is written in Python on purpose, so that the path for authors is used by the project itself.

| Part | Uses |
|---|---|
| Linux computer (board) | Real code; serial, I2C, Ethernet, CAN, pins |
| Laptop (board) | Real code on the far side of a network, radio or service link; a USB serial adapter |
| GPS receiver | Valid data, serial, the sky |
| Inertial sensor | Valid data, I2C |
| Motor drive | Valid data, CAN; turns a wheel or a joint; a stop input |
| Stop button | Signal port |
| Wheel base | The built-in motion model: moves a body from its wheels |
| Battery | Power ports. Checked, not simulated |
| Ethernet switch | Frames between several ports |
| Serial-to-Ethernet bridge | A part with two different kinds of port |
| Telemetry radio | Air; serial on its other side |
| Satellite terminal and its service | Service; Ethernet on its other side |
| Autopilot | Outside simulator that flies a body |
| Physics simulator | Outside simulator that moves a body |
| Unknown-device box | Drawing before every part exists |

**The four example systems.** All are new projects made from these parts only. The larger example projects in this repository today stay as tests for the checker.

| Example | Made of | Shows |
|---|---|---|
| **Drone** | Autopilot; GPS on serial; a computer; a bridge between the autopilot's serial port and the switch; a telemetry radio pair to the laptop on the ground; a satellite terminal as the second way to the ground; a battery; an unknown box as payload | Outside simulator, air, service, bridge, switch, two ways to the ground |
| **Ground robot** | A computer and a laptop, both with ROS 2, joined by a switch; GPS; inertial sensor; a wheel base with two motor drives on CAN; a stop button wired to the drives and to a pin of the computer; a battery | Real code on two boards, ROS 2, CAN, I2C, signal, valid data. Also: the GPS replaced by a recording and by a real receiver; a GPS without a fix; loss on the cable to the laptop |
| **Arm** | A controller computer; three motor drives on CAN as joints; a stop button; the physics simulator moves the joints | Outside physics, a control loop over a bus, a jammed drive |
| **Team** | Three copies of a small robot (computer, GPS, wheel base with two drives, radio) on one radio channel, and a laptop with a radio as base station | Copies of a group, shared air, collisions, range |

## The milestones

Every milestone ends in something that a person can open in the app and look at. Every milestone is released as one archive, with a page that says what was not checked and not modelled.

**"Done" always includes:**

- The tests pass in a clean copy and in the CI.
- From milestone 1 on, every run in simulated time gives the same recording 12 times out of 12. Runs in real time are marked and are not counted here.
- A reader who did not write the code has attacked it with hostile inputs. Each finding is fixed, or listed as open on the release page.
- The page for the release is written.

### Milestone 1. First run (L)

**You can:** open an example with two parts on a serial cable, press Run, and watch the bytes travel in simulated time. Pause, step, change the speed.

**Built:** the clock; the contract between engine and parts; the serial cable; one serial device; the recorder in its first form, with the comparison of two runs; the control interface between engine and app; `mechmesh run`; a minimal Python helper, so that a part can be written in Python from the first day; the trust mark: the engine starts no code of a project that the user has not marked as trusted on this PC; the first archive. **In the app:** the run controls and the traffic view of one link.

**Done when:** the same run gives the same recording in one process and in several, and with the parts in reversed order. A part that crashes is reported, never passed. A project that is not marked as trusted starts no code. The archive was unpacked and run on a real Linux desktop.

**Beside it, from the first day:** the work on boards. Its first job is one Linux kernel that holds all repairs found in the experiments, and a run of the old board tests on it. At the end of this milestone there is a **written decision** about boards: go on, change the way, or fall back.

### Milestone 2. Draw it (L, at the same time as milestone 1)

**You can:** build a small system in the app without opening the text file. Drag parts from the library, connect ports, rename, delete, undo. The checker answers while you draw.

**Built:** edit operations on the engine side, which change only the intended lines of the file; `mechmesh new`. **In the app:** the parts list, a panel for settings, a simple automatic layout.

**Duties of the checker that are closed here:** a limit on the time of a check; the 17 open points in its documents; a test target for each of the 24 rules that no fixed test triggers today; the expected findings corrected by hand, not copied from the prototype.

**Done when:** the owner of the project, who did not build the app, builds a small robot on a real Linux desktop, finds a planted mistake and fixes it, without the text file. Every action also exists on the command line.

### Milestone 3. Wires, faults and a robot that moves (L)

**You can:** run a robot with CAN, I2C, Ethernet and a stop button, see it drive in the top view, cut or slow any link by a click or by a scenario, and write a test that passes or fails.

**Built:** CAN, I2C, signal wires, the Ethernet cable and the switch; the kinds of device that sit on them, with a stop input on the drive; the small world and the built-in motion model; groups and copies; the faults of links and of parts; the **stand-in computer**, which sends the traffic and the written commands that the project declares, with the label "traffic only, not your code"; scenarios and tests, in the file and as a Python script; `mechmesh test`, the one command for automated testing. **In the app:** the top view, faults by a click, the report page with the test results.

**Before it:** one small experiment: can a built-in block call a short Python function of a part's author 1,000 times a second, in equal runs?

**Done when:** the ground robot and the arm run with stand-in computers and simple devices. The robot has moved before any test about stopping counts, and the stop button stops the drives. A generated scenario cuts, slows and repairs every link. Bus load, the delay of a frame, a late answer and the time until recovery are each equal to a hand calculation.

### Milestone 4. Networks: bridge, air and services (L)

**You can:** reach a serial device through a bridge on the network, let robots talk over a shared radio channel and see who hears whom, and send data through a satellite service with its delay and loss.

**Built:** the block for models with an IP address; the serial-to-Ethernet bridge; the air link with range and collisions, and the packet radio, written in Python; the service link and the satellite terminal; the export for Wireshark. **In the app:** radio range in the top view, and the decoders of version 1 in the traffic view.

**Before it:** one small experiment about the autopilot simulator under our clock.

**Done when:** the team of three robots and the drone's two ways to the ground run with stand-in computers and can be broken at every link. The drone follows a written path. Time on air, a collision and the edge of the range are each equal to a hand calculation. Two radios with different settings do not hear each other.

### Milestone 5. The first board: real code (L, the largest risk)

**You can:** put your own unchanged Python program, or a program built for a PC, on a simulated computer. It opens the same serial port, I2C port and network address as on the real computer. You see what it prints, and you see when it crashes.

**Built:** the board with its own Linux kernel, one board and then several, working on several processor cores; serial, USB serial adapters, I2C and Ethernet as the kernel sees them; the system image of a board, built on the user's PC from the distribution's own servers and kept with a fingerprint; the user's files loaded into it; the fence, from the first version; a watchdog that names a program that loops for ever; the lock file; **the mixed computer:** real programs on the ports that boards have so far, the stand-in on the others, and a report that says which port is served by what. **In the app:** the output of each program, its state, and its crash.

**The gates:**

| Gate | Passed when | Today |
|---|---|---|
| Owner decision: where our kernel changes live | Decided | Open |
| One repaired kernel | The two repairs and the faster scheduler tick are in one kernel, and the old board tests pass on it | Repairs exist in one experiment's folder; device tests were never run on that kernel [tried 19] |
| Start-up hang | The cause is found, and 0 of 1,000 starts hang | 8 of 280 with controller and kernel on different processor cores, 0 of 380 on the same core. Cause unknown [tried 23] |
| Equal runs | 12 of 12 equal, idle and under load, on two makes of processor | One PC only [tried 13] |
| Speed, light traffic | Five boards are not slower than real time | Passed on the unchanged kernel: about 15 times faster [tried 13]. On the repaired kernel not measured |
| The fence with the changed kernel, on other PC kernels | All attack tests are refused, on three kernel versions | Tested with the unchanged kernel on few versions [tried 23] |
| The watchdog needs a call that some PCs forbid | It works without that call, or refuses with a clear message | Not solved |
| Late programs | A program that opens its port at 3 s reads nothing older, as on real Linux | It reads old lines [tried 5] |
| Power off and on | 100 times in a run, recordings equal | Not built |
| The system image | A board refuses an image whose fingerprint differs from the lock file | Not built |

**The acceptance programs of this milestone,** all unchanged, in the ground robot and the drone:

1. `gpsd` reads the simple serial device on the computer.
2. `i2cdetect` and `i2cget` from `i2c-tools` find and read the simple I2C device.
3. `nc` on the laptop reaches the autopilot's serial port through the bridge, over TCP. `iperf3` runs between the computer and the laptop, once through the switch and once through the satellite service.
4. MAVProxy on the laptop hears the stand-in autopilot through the radio pair, on a USB serial adapter.

Short programs of our own with `pyserial`, `smbus2` and `pymavlink` run beside them, but they do not count as acceptance: in an earlier test our own programs all worked, and the first four programs from outside failed [tried 27].

**If a gate cannot be passed,** the choice is fixed in this order:

1. Release boards and mark the kinds of program that do not repeat. **The acceptance programs of milestones 5, 7 and 8 must repeat in any case.** Only this choice can still lead to version 1.
2. Boards in real time on the PC's own Linux, clearly marked. The code runs unchanged, but runs do not repeat.
3. A small layer under the program, without a kernel of our own [tried 1, 24]. It gives up part of real Linux behaviour. Until then this layer is only a test tool inside the project.

There is no choice "wait and see". A second written decision about boards is made when this milestone is released.

**Our changes to the Linux kernel are GPL-2.0.** They can never be copied into this repository. Where they live is a decision of the project's owner. The kernel always runs as a separate program.

**Done when:** the four acceptance programs run, 12 of 12 equal, and all gates are passed for them.

### Milestone 6. Valid data (M)

**You can:** read a GPS receiver whose messages hold what a real receiver would report at that place and time, set it up with the usual tools, let the robot drive under a blocked sky and watch the receiver lose its fix.

**Built:** the GPS receiver with a shared sky and a sky mask, on the engine's clock, with its fault "no fix"; the inertial sensor with values that follow the motion in the world. **In the app:** the satellites that a receiver sees.

**Done when:** three independent acceptance programs, each on a board, set the receiver up and read it, as in the experiment [tried 8]: `gpsd` with `ubxtool`, the GPS driver of PX4 and the GPS driver of ArduPilot. Two readers, `pynmeagps` and `pyubx2`, read every byte of both formats without an error. An existing I2C driver that needs no ROS 2 accepts the inertial sensor; if only ROS 2 drivers exist for the chosen sensor, this check moves to milestone 8, and the page says so. The robot is moved by the stand-in while the program reads the receiver. The directions of the satellites are compared with the 17 real recordings of the experiment [tried 8]; the allowed difference is written down, with its reason, before the work starts, and a difference that nobody can explain stays open. Every number in the two models has a source that somebody opened.

### Milestone 7. Boards on buses and pins (L)

**You can:** let your program on a board drive motors over CAN and read the stop button on a pin, with the same device names as on the real computer.

**Built:** CAN and pins for boards; the motor drive with real message content and its fault "jammed". **In the app:** CAN frames decoded in the traffic view, and the state of each pin.

**The gates:**

| Gate | Passed when | Today |
|---|---|---|
| Bus devices with the changed kernel and the fence | All 18 device tests, 12 of 12 | Not done |
| Speed, seven drives at 1 kHz | Not slower than 5 real seconds for 1 simulated second | About 35 to 1, estimated from a short run with a Python controller [tried 6] |
| 1 kHz timers hold | No gap longer than 2 ms while other programs start | Not passed: gaps up to 9 ms; 5.4 ms remain unexplained with the faster tick [tried 19] |
| A full send queue; the control lines of a serial port | The sender feels the full queue, as on a real chip; a line can start a motor | Not in the board [tried 21, 22] |

**Done when:** all four gates are passed. `candump` and `cansend` from `can-utils`, and a program with `python-can`, work unchanged on a board. Three acceptance programs accept the motor drive. The arm's controller program, unchanged, moves the three joints through CAN; the program reads the stop button on its pin, and the button stops the joints.

### Milestone 8. ROS 2 (L)

**You can:** start your ROS 2 nodes on two simulated computers. They find each other through the simulated network and work as on real Linux.

**Built:** what ROS 2 needs from a board and from the network between boards. **In the app:** the list of programs on each board with their state.

**The gates:**

| Gate | Passed when | Today |
|---|---|---|
| ROS 2 repeats | The larger ROS 2 test is equal in content 12 of 12 times, on two makes of processor | Passed on one PC: 6 idle and 6 loaded runs equal in every byte [tried 19] |
| A board behaves like plain Linux | The wheel and arm control task, 10 runs on a board and 10 on plain Linux: the same results inside their spread. Then the same with 1 % loss on the cable | **Never compared with plain Linux.** On boards alone the task repeated in 3 idle and 3 loaded runs. With 1 % loss another task hung in 1 of 3 seeds [tried 19] |

The experiment's navigation task needs a lidar, which is left out of version 1. So the comparison uses the control task.

**Done when:** both gates are passed. The ground robot runs the `ros2_control` controller nodes on the computer and an operator node on the laptop, both unchanged; the operator drives the robot to a place and the test checks the place.

### Milestone 9. Author kit (M, can be built beside milestones 5 to 8)

**You can:** add a part. For a known kind: copy a template, fill in the values with their sources, run one command that tests it, and see the new part in the app's parts list with its test result. For a new kind: write a short Python file with the helper library.

**Built:** the full helper library, a guide, templates, `mechmesh test-part`, and the fence around parts that somebody else wrote. **In the app:** the result of a part's test in the parts list.

**Done when:** the owner of the project, not an AI agent, adds a part of a known kind with only the guide. Hostile test parts that try to read files, reach the network or fill the memory are refused. A second reader has checked every value of the real products in the library.

### Milestone 10. Outside simulators (L)

**You can:** put a real autopilot simulator on the map as one part, and let a physics simulator move the arm.

**Built:** the adapter for outside simulators, used by two very different ones: ArduPilot's simulator, which flies the drone's body, and MuJoCo, which moves the arm's joints from the drives' torques; cutting a physics step when a command arrives in the middle of it. Which physics the autopilot uses is decided by the experiment before milestone 4: its own, or ours through its interface for an outside physics program. In the second case a small model of motion by thrust becomes part of version 1. **In the app:** the state of each outside simulator.

**The gates:**

| Gate | Passed when | Today |
|---|---|---|
| The autopilot simulator under our clock | It waits for our clock, and 12 of 12 runs are equal | [to prove]. Its documents describe an interface in which an outside physics program gives it its time. No way is known to hold its clock while it uses its own physics |
| A simulator that moves a body and also has ports | The autopilot's serial ports and its motion follow one clock | [to prove] |
| MuJoCo under our clock | Bit for bit the result of MuJoCo alone | Passed when torques fall on its steps [tried 16] |
| Cutting a physics step | A torque in the middle of a step gives the true result inside a written limit | [to prove]. With whole steps the arm was stable only up to about half the speed [tried 16] |

**If the autopilot gate cannot be passed:** this milestone is released with MuJoCo only, and the autopilot may be offered in real time, clearly marked. **The road to version 1 is then not finished:** the drone would not repeat, and only one outside simulator would have used the adapter. A second simulator that follows the clock must take the autopilot's place first, and a new decision is written about which one.

**Done when:** the drone takes off, flies to two places and lands, commanded over MAVLink by an unchanged program on the laptop. The arm moves under MuJoCo, and with half the physics step the joint angles at the end of the task differ by less than a limit that is written down before the work starts.

ArduPilot is GPL-3.0. Its simulator runs as a separate program that the user installs, and none of its code is copied here.

### Milestone 11. Replay and a real device (M)

**You can:** replace any part by a recording of it. Plug one real serial device into the simulated rest.

**Built:** the replay way of running a part; the real-time mode with a bridge to the PC's serial adapter. A real-time run is marked as such, and its report says how long real time was kept. **In the app:** the mark "real time", and the moment from which a run is invalid.

**The gates:**

| Gate | Passed when | Today |
|---|---|---|
| Replay | A replay equals the live run, in every one of 18 tries | Passed with programs in the place of devices [tried 18] |
| Real time is kept | One computer with a real device: no answer later than 5 ms in ten minutes | Runs of 13 s stayed inside 5 ms, with a program in the place of the device [tried 18] |
| An overloaded PC | Gives "invalid from T", never "passed" | [to prove]. On an overloaded PC the delays were far above the limit [tried 18]; the verdict itself was not built |

**Known limit, said on the page:** a robot with several boards did not keep real time in any of 8 runs [tried 18]. Version 1 promises the real-time mode for one board and one real device.

**Done when:** in the ground robot the GPS is replaced first by its recording and then by a real receiver on a serial adapter, with one computer as a board, and the gates are passed.

### Milestone 12. Version 1 (M)

**You can:** download one archive, unpack it on Linux, and build, check, run, break and test the four example systems, or your own system from the parts of version 1.

**Built:** the first-hour guide; the four examples as released projects; the upgrade command for project files; the experiment about graphics-card code, with its result on the project page.

**Done when:**

1. **Each of the four examples runs with unchanged programs on every computer and laptop, 12 of 12 equal,** also across the radio and the satellite service.
2. Every row of the feature tables has a named check. Rows that need hardware or a person have a written record of who did it and when; all others have a test that anyone can run.
3. A person from outside the project describes a robot that we have never seen, adds the one or two parts it needs with the author kit, and gets a run.
4. The whole of it was run on a second PC with another make of processor, on a real Linux desktop.
5. The project file and the contract are declared "version 1" only now: after boards and two different outside simulators have used them. From then on they change only with the upgrade command.

## What is a stand-in, and until when

| In the examples | Stand-in | Replaced in |
|---|---|---|
| Every computer and laptop | "Traffic only, not your code": declared traffic and written commands | Milestone 5 for serial, I2C and network; 7 for CAN and pins; 8 for ROS 2 |
| GPS receiver, inertial sensor | A simple device that sends fixed messages | Milestone 6 |
| Motor drive | A simple device with a message format of our own | Milestone 7 |
| Autopilot | A box that follows a written path and sends fixed messages | Milestone 10 |
| The arm's motion | Joints that follow commands at once | Milestone 10 |

## Needed from outside the code

| What | For | Who |
|---|---|---|
| A decision: where the GPL kernel changes live | Before any board work is published; the work itself starts with milestone 1 | The owner |
| A PC with a real Linux desktop | Milestone 1, then every release | The owner, or somebody the owner names |
| A second PC with another make of processor | Milestone 5 on | Open |
| A person who did not build it | Milestones 2 and 9 | The owner |
| A second reader for the values of real products | Milestone 9 | Open |
| A real GPS receiver and a serial adapter | Milestone 11 | Open |
| A person from outside with a robot we have not seen | Milestone 12 | Open |

## Order and sizes

```
1 First run --+--> 3 Wires, faults --> 4 Networks --> 5 First board --> 6 Valid data --> 7 Boards on buses --> 8 ROS 2
2 Draw it ----+                                                         9 Author kit, beside 5 to 8
Boards: the kernel and its gates, from the first day --^

8 --> 10 Outside simulators --> 11 Replay, real device --> 12 Version 1
```

Eight milestones are large and four are medium. Milestones 1 and 2 touch different code and are built at the same time.

**How long?** Nobody can promise it. Milestones 1 and 2 are the next thing to look at. Milestones 5, 7, 8, 10 and 11 can slip, because each depends on something that is not proven yet.

## What can go wrong

| Risk | What keeps it small |
|---|---|
| The gates of the boards never pass, and the product stays without real code | Board work from the first day; real code is milestone 5, not the last one; two written decisions; a fixed list of fallbacks; named acceptance programs; no "version 1" without them |
| The simulator repeats well and is wrong | Hand calculations, acceptance programs and recordings of real devices in every "done"; realism labels; differences that nobody can explain stay open and listed |
| A large plan and few people | Every milestone is usable alone; one way of doing each thing |
| Other PCs behave differently. Nearly everything was measured on one PC | A real Linux desktop from milestone 1, a second PC from milestone 5 |
| An interface is fixed too early | The contract and the file format stay "version 0" until milestone 12 |
| A program inside the simulation harms the user's PC | No code starts for a project that the user has not marked as trusted; boards never run without the fence; a PC that cannot run the fence does not start boards; parts from other people get their own fence in milestone 9 |
| The plan leans on one autopilot | The adapter is not accepted before a second, different simulator uses it; if the autopilot cannot follow the clock, it is not allowed to bend the clock |
