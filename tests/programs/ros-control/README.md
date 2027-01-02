# The wheel and arm task: does a simulated computer behave like plain Linux?

Two computers. On one, ROS 2's `ros2_control` runs a robot with two wheels and two arm joints at 200 Hz; the hardware is `ros2_control`'s own stand-in. On the other, an operator drives for 3 seconds, sends the arm to a goal, and prints what it saw and when. The same files run on plain Linux and on two boards.

| File | What it is |
|---|---|
| `robot.urdf`, `controllers.yaml`, `robot.launch.py` | The robot's side, started with `ros2 launch` |
| `operator_node.py` | The operator. Prints one line of JSON |
| `first_call.py` | A new program that calls a service once, as soon as it sees it |
| `run_plain.py` | Runs the task again and again on plain Linux, with two network name spaces as the two computers; with loss or more delay if asked. With `--run-with` it runs any other command in their place, for example two boards |
| `run_first_calls.py` | Counts first calls without an answer, and compares two such counts |
| `hold_frames.py` | Holds every frame back for a fixed time |
| `compare.py` | The rule that says "agrees", "repeat", "differs" or "cannot judge". Its tests: `test_compare.py` |

Needs root, `iproute2`, `iptables`, `ethtool`, and ROS 2 Jazzy with `rmw_cyclonedds_cpp`, `ros2_control` and `ros2_controllers`.

```
sudo ./run_plain.py --runs 10 --out plain.jsonl
sudo ./run_plain.py --runs 10 --out plain-loss.jsonl --loss 1
./compare.py plain.jsonl board.jsonl
./compare.py --loss plain-loss.jsonl board-loss.jsonl
```

With loss the steps of `compare.py` are longer: if the first command is lost, the robot starts one command later, 50 ms. That happened in 1 of 40 runs on plain Linux.

**State:** plain Linux was measured. No run on a board has been compared yet. The steps in `compare.py` were chosen from runs on plain Linux, before any run on a board.

**What `--loss` means:** `iptables` drops a packet where it arrives, after Linux has put its pieces together. A cable loses single frames. For this task it is the same, because none of its packets is cut into pieces.
