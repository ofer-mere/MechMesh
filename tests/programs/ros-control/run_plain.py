#!/usr/bin/env python3
"""Runs the control task again and again on plain Linux: two name spaces play the two computers. Needs root.

Each run prints one line of JSON, and that line goes to the file named with --out. A run that did not end is a line too.

  run_plain.py --runs 10 --out plain.jsonl                      on two name spaces
  run_plain.py --runs 10 --out plain-loss.jsonl --loss 1        1 % of what arrives is lost, on both sides
  run_plain.py --runs 10 --out board.jsonl --run-with "CMD {n}" each run is CMD, for example on two boards;
                                                                the operator's line is taken from what it prints

--setup names a file that is read by bash first, as a user does with ROS's setup.bash.
"""
import argparse
import json
import os
import pathlib
import shlex
import signal
import subprocess
import sys
import tempfile
import time

HERE = pathlib.Path(__file__).resolve().parent


def sh(command, check=True):
    return subprocess.run(command, shell=True, check=check, capture_output=True, text=True)


class TwoComputers:
    """robot 192.168.8.10 and operator 192.168.8.20 on a bridge, or joined by a program that holds each frame back."""

    def __init__(self, lane, loss, delay_ms):
        self.lane, self.names, self.holder = lane, {side: f"{side}{lane}" for side in ("robot", "operator")}, None
        self.remove()
        bridge = f"rosbr{lane}"
        sh(f"ip link add {bridge} type bridge mcast_snooping 0 && ip link set {bridge} up")
        for side, last in (("robot", 10), ("operator", 20)):
            space, outside = self.names[side], f"v{side[:2]}{lane}"
            sh(f"ip netns add {space} && ip link add {outside} type veth peer name eth0 netns {space} && ip link set {outside} up")
            sh(f"ip -n {space} link set lo up && ip -n {space} link set eth0 up && ip -n {space} addr add 192.168.8.{last}/24 dev eth0")
            if delay_ms:
                sh(f"ip netns exec {space} ethtool -K eth0 tx off gso off tso off")
            else:
                sh(f"ip link set {outside} master {bridge}")
            sh(f"ip netns exec {space} iptables -A INPUT -i eth0 -m comment --comment 'every packet'")
            if loss:
                sh(f"ip netns exec {space} iptables -A INPUT -i eth0 -m statistic --mode random --probability {loss / 100} -j DROP")
        if delay_ms:
            self.holder = subprocess.Popen([sys.executable, str(HERE / "hold_frames.py"), f"vro{lane}", f"vop{lane}", str(delay_ms)])
        # A bridge that hands its packets to the PC's own filter can lose all multicast without a word.
        sh("sysctl -q net.bridge.bridge-nf-call-iptables=0", check=False)

    def packets(self):
        """(arrived, lost) on both sides since the last call, as iptables counted them."""
        arrived = lost = 0
        for space in self.names.values():
            rows = sh(f"ip netns exec {space} iptables -L INPUT -v -x -n -Z").stdout.splitlines()
            lost += sum(int(row.split()[0]) for row in rows if " DROP " in row)
            arrived += sum(int(row.split()[0]) for row in rows if "every packet" in row)
        return arrived, lost

    def start(self, side, command, processor, setup, env, log):
        inside = f"source {shlex.quote(setup)}; " if setup else ""
        home = tempfile.mkdtemp(prefix="ros-control-")
        clean = {"HOME": home, "PATH": os.environ["PATH"], "LANG": "C.UTF-8", "PYTHONUNBUFFERED": "1", "ROS_LOG_DIR": home, **env}
        full = ["ip", "netns", "exec", self.names[side], "taskset", "-c", str(processor), "bash", "-c", inside + 'exec "$@"', "x", *command]
        return subprocess.Popen(full, env=clean, stdout=subprocess.PIPE if side == "operator" else log, stderr=log, text=True, start_new_session=True)

    def remove(self):
        if self.holder:
            self.holder.kill()
        for space in self.names.values():
            sh(f"ip netns del {space}", check=False)
        sh(f"ip link del rosbr{self.lane}", check=False)


def end_group(process):
    for number, patience in ((signal.SIGINT, 4), (signal.SIGKILL, 4)):
        try:
            os.killpg(process.pid, number)
            process.wait(patience)
        except (ProcessLookupError, subprocess.TimeoutExpired):
            pass
    try:
        os.killpg(process.pid, signal.SIGKILL)  # what ROS's launch left behind
    except ProcessLookupError:
        pass


def last_json(text):
    for line in reversed((text or "").splitlines()):
        if line.startswith("{"):
            return json.loads(line)
    return {"ended": False}


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--runs", type=int, default=10)
    options.add_argument("--out", required=True)
    options.add_argument("--loss", type=float, default=0, help="per cent, at each arrival")
    options.add_argument("--delay-ms", type=float, default=0, help="more delay in each direction")
    options.add_argument("--setup", default="/opt/ros/jazzy/setup.bash")
    options.add_argument("--task", default=str(HERE), help="folder of the robot's side (a control uses a changed copy)")
    options.add_argument("--operator-speed", help="only for a control that must be found")
    options.add_argument("--processors", default="0,1", help="one for the robot, one for the operator")
    options.add_argument("--lane", default="0", help="another word for a second set at the same time")
    options.add_argument("--run-with", help="a command in place of the two name spaces; {n} is the number of the run")
    args = options.parse_args()
    env = {"RMW_IMPLEMENTATION": "rmw_cyclonedds_cpp"}
    if args.operator_speed:
        env["OPERATOR_SPEED"] = args.operator_speed
    computers = None if args.run_with else TwoComputers(args.lane, args.loss, args.delay_ms)
    processors = args.processors.split(",")
    try:
        with open(args.out, "w") as out, open(args.out + ".log", "w") as log:
            for number in range(args.runs):
                if args.run_with:
                    done = subprocess.run(shlex.split(args.run_with.replace("{n}", str(number))), stdout=subprocess.PIPE, stderr=log, text=True)
                    line = last_json(done.stdout)
                else:
                    computers.packets()
                    began_at = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
                    robot = computers.start("robot", ["ros2", "launch", f"{args.task}/robot.launch.py"], processors[0], args.setup, env, log)
                    operator = computers.start("operator", ["python3", str(HERE / "operator_node.py")], processors[1], args.setup, env, log)
                    try:
                        line = last_json(operator.communicate(timeout=70)[0])
                    except subprocess.TimeoutExpired:
                        line = {"ended": False}
                    line["packets_arrived"], line["packets_lost"] = computers.packets()
                    line["began_at"] = began_at
                    end_group(operator)
                    end_group(robot)
                    time.sleep(0.2)
                print(json.dumps(line), file=out, flush=True)
    finally:
        if computers:
            computers.remove()


if __name__ == "__main__":
    main()
