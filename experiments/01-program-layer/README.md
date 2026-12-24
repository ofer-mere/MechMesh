# Experiment 1: unchanged programs under simulated time, with fake ports

A throwaway test of the hardest idea in MechMesh: can ordinary programs run unchanged while the simulator controls their time and their ports?

Read [RESULTS.md](RESULTS.md) for what was measured.

## Files

| File | Content |
|---|---|
| `layer.c` | The test program. It runs other programs and answers some of their requests to Linux itself |
| `programs/` | Ordinary test programs. None of them knows about the simulator |
| `run_*.sh` | Scripts that repeat the measurements |
| `results/` | Output of the runs behind `RESULTS.md` |

## Run it again

It was run in a Docker container from the public image `ros:jazzy-ros-base` (Ubuntu 24.04, ROS 2 Jazzy), with this folder mounted at `/exp`:

```
docker run -d --name robolab-exp01 --shm-size=256m -v "$PWD:/exp" -w /exp ros:jazzy-ros-base sleep infinity
docker exec robolab-exp01 bash -c "apt-get update && apt-get install -y --no-install-recommends ros-jazzy-demo-nodes-cpp python3-pip stress-ng"
docker exec robolab-exp01 pip3 install --break-system-packages pyserial smbus2 pymavlink
docker exec robolab-exp01 gcc -O2 -Wall -Wextra -o /usr/local/bin/layer layer.c -lm
```

Then use the commands at the end of `RESULTS.md`.
