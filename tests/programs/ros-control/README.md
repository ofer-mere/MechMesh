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
| `test_run_plain.py` | Tests of the two computers and of both programs that run things. Needs no ROS |

**What it does to your PC:** nothing that stays. The two computers and the bridge between them live in three network name spaces named `ros-control-...`, which are taken away at the end, also after an error or a stop. No setting of your PC's network is changed. (The bridge has a name space of its own because on the PC's own network Docker's filter can drop its packets.)

Needs root, `iproute2`, `iptables`, `ethtool`, and ROS 2 Jazzy with `rmw_cyclonedds_cpp`, `ros2_control` and `ros2_controllers`.

```
sudo ./run_plain.py --runs 10 --out plain.jsonl
sudo ./run_plain.py --runs 10 --out plain-loss.jsonl --loss 1
./compare.py plain.jsonl board.jsonl
./compare.py --loss plain-loss.jsonl board-loss.jsonl
```

**The rule.** Exact values must be right in every run. Of each measured number, two things must hold: all ten values of the board lie near the range of plain Linux, and the middle value lies near the middle value of plain Linux. A number that fails is looked at once more with ten new runs on each side; it differs if it fails twice.

With loss the range is wider, because a lost first command makes the robot start one command later, 50 ms. That happened in 2 of 60 runs on plain Linux. The middle value is judged as strictly as without loss. The lost packets are counted too, and must fit 1 %: a board on which nothing was lost would otherwise pass.

**The end code:** 0 agrees, 1 differs, 2 repeat, 3 cannot judge, 4 not valid. Only 0 is a pass. "Not valid" says nothing about the board: a file is missing or is not ten runs, a number is empty, packets were not counted (under 2,000 in a run), or a run is there twice.

**A repeat on boards needs new seeds.** One seed gives the same run again, so use `--first 10` for it: the runs then count from 10 to 19.

If plain Linux itself spreads too wide, the answer is "cannot judge". Then the machine was busy, or the ROS 2 is another one, and no step is made longer to let it pass.

Each line of a run holds `packets_arrived` and `packets_lost`, counted from just before the robot starts. A command given to `--run-with` must print them too if it is to be compared with `--loss`.

**State:** plain Linux was measured. No run on a board has been compared yet. The steps in `compare.py` were chosen from runs on plain Linux, before any run on a board.

**What `--loss` means:** `iptables` drops a packet where it arrives, after Linux has put its pieces together. A cable loses single frames. For this task it is the same, because none of its packets is cut into pieces.
