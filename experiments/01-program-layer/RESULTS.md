# Experiment 1: faking time and ports for unmodified programs

*24 December 2026. Throwaway code: `layer.c`, 428 lines of C.*

**Question:** can normal programs run unchanged while we control their time and their ports?

**Answer: yes for serial, I2C, MAVLink and ROS 2, including heavy camera data when the PC is not overloaded. Heavy data is slow, and it stops being repeatable when the PC is busy. Two kinds of program break it.**

## How it works

The layer runs programs from the outside and catches 18 of their requests to Linux: reading the clock, waiting, and opening or controlling ports. Nothing is added to the program, and no Linux module is needed. The clock moves only when every thread of every program is waiting. It then jumps to the next deadline.

Setup: Docker container on WSL2, Ubuntu 24.04, ROS 2 Jazzy, Python 3.12, pyserial 3.5, smbus2 0.6.1, pymavlink 2.4.50.

## What worked

| Program | What was fake | Simulated / real time |
|---|---|---|
| Python with `pyserial` reading a GPS on `/dev/ttyAMA0` | Time and port | 30 s / 2.9 s |
| Python with `smbus2` reading a sensor on `/dev/i2c-1` | Time and port | 30 s / 0.2 s |
| Two `pymavlink` programs: drone and ground station, with link loss | Time | 35 s / 1.1 s |
| ROS 2 demo talker and listener, C++, 30 threads | Time | 20 s / 1.0 s |
| Python threads, queues, asyncio and a child process | Time | 7.5 s / 0.4 s |
| A statically linked C program (Shadow cannot run these) | Time | Correct |

- **Wrong baud rate behaves realistically.** At 115200 instead of 9600, the GPS script received only garbage. It also never stopped: it waits for the end of a line that never comes. That is a real weakness in the test script, found by the simulator.
- **A missing I2C device** gave the normal Linux error.

**Repeatability:** each of the five workloads (serial, I2C, MAVLink, ROS 2 talker, threads) ran 12 times: 6 on an idle PC and 6 with the CPU overloaded. **All 12 outputs were identical, byte for byte**, including timestamps, even when a run took 16 times longer.

**Heavy ROS 2 data, run alone:** the camera test (900 kB images at 30 Hz plus a 200 Hz IMU) delivered 90 of 90 images, and three runs in a row gave identical output. Without the layer, ROS 2 itself lost 7 to 24 of the first 90 images in three runs.

**That result used shared memory, not the network.** ROS 2 created shared-memory files for it. Limited to the network (UDP only), two runs lost 3 and 4 of the first 30 images, lost none after that, and differed from each other. Results: `results/camera_udp_only/`.

*Correction, same day: the first version of this file reported the camera test as a failure. That measurement ran four copies at once, which caused the losses.*

## What did not work

| Test | Result | Likely fix |
|---|---|---|
| ROS 2 camera, 900 kB images at 30 Hz, plus 200 Hz IMU, **on a busy PC** | With four copies running at once, or with the layer forced onto the same CPU core as the programs, only 14 to 26 of 90 images arrived and every run differed (11 runs) | The layer must know when data is still on its way. Carrying the data in our own links would give it that. **This cause is a guess, not proven** |
| Same test, speed | Slower than real time: 4 simulated seconds took 8.9 s when run alone | Catch requests in a faster way |
| Program that waits in a tight loop without asking Linux anything | Froze forever | Detect it and warn, or interrupt it |
| Program that waits in a tight loop by reading the clock | Correct, but 0.5 s took 22 s | Easy to tune |
| Program that reads the processor's own counter | Saw real time, so the illusion broke | Linux has a setting to catch this; not tried |

## Not tested

Data through engine-owned links, isolated boards, CAN, GPIO, cameras, GPU code, ArduPilot, Renode, ARM programs, ROS 2 with other network layers (Cyclone DDS, Zenoh), ROS 2 actions and services, long runs, and native Linux. All programs shared one CPU core.

## Run it again

```
docker start robolab-exp01
docker exec robolab-exp01 bash /exp/run_break.sh
docker exec robolab-exp01 bash /exp/run_repeat.sh idle
docker exec robolab-exp01 bash /exp/run_repeat.sh load
docker exec robolab-exp01 bash /exp/run_camera.sh   # four copies at once: the busy-PC case
```

The camera runs made alone are saved in `results/camera_single_unpinned/` (clean) and `results/camera_single/` (forced onto one core).
