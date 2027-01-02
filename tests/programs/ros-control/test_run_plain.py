"""The two computers of run_plain.py, without ROS. Needs root and a Linux with `ip`, `iptables` and `ethtool`; else the
tests that build the computers are left out. Run: sudo python3 -m unittest test_run_plain"""
import json
import os
import pathlib
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest

import run_first_calls
import run_plain

CAN_BUILD = os.geteuid() == 0 and all(shutil.which(tool) for tool in ("ip", "iptables", "ethtool"))
LANE = f"test{os.getpid()}"
HEAR = """
import socket, struct, sys
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.bind(("", 7400))
s.setsockopt(socket.IPPROTO_IP, socket.IP_ADD_MEMBERSHIP, socket.inet_aton("239.255.0.1") + socket.inet_aton("192.168.8.20"))
s.settimeout(2); print("ready", flush=True); n = 0
try:
    while n < 20: s.recv(100); n += 1
except TimeoutError: pass
print(n, flush=True)
"""
SAY = """
import socket
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
s.setsockopt(socket.IPPROTO_IP, socket.IP_MULTICAST_IF, socket.inet_aton("192.168.8.10"))
for n in range(20): s.sendto(b"x", ("239.255.0.1", 7400))
"""


def network_of_the_pc():
    """All settings of the PC's own network, its interfaces and its filters. Not counters and not addresses that run out."""
    settings = {}
    for top in ("bridge", "core", "ipv4/conf/all", "ipv4/conf/default", "ipv4/ip_forward", "netfilter"):
        path = pathlib.Path("/proc/sys/net", top)
        for file in [path] if path.is_file() else sorted(path.glob("*")):
            try:
                settings[str(file)] = file.read_text()
            except OSError:
                pass
    settings.pop("/proc/sys/net/netfilter/nf_conntrack_count", None)
    return settings, sorted(os.listdir("/sys/class/net")), run_plain.sh("iptables -S", check=False).stdout


def heard(computers):
    """How many of 20 multicast packets from the robot reach the operator."""
    hear = subprocess.Popen(["ip", "netns", "exec", computers.names["operator"], sys.executable, "-c", HEAR], stdout=subprocess.PIPE, text=True)
    hear.stdout.readline()
    subprocess.run(["ip", "netns", "exec", computers.names["robot"], sys.executable, "-c", SAY], check=True)
    return int(hear.communicate()[0])


def name_spaces():
    return [line for line in run_plain.sh("ip netns list").stdout.splitlines() if LANE in line]


@unittest.skipUnless(CAN_BUILD, "needs root, ip, iptables and ethtool")
class TwoComputers(unittest.TestCase):
    def test_they_hear_each_other_and_the_pc_is_left_alone(self):
        before = network_of_the_pc()
        for loss, delay_ms, expected in ((0, 0, 20), (0, 2, 20), (100, 0, 0)):
            with self.subTest(loss=loss, delay_ms=delay_ms):
                computers = run_plain.TwoComputers(LANE, loss, delay_ms)
                try:
                    time.sleep(0.5)
                    computers.packets()
                    self.assertEqual(heard(computers), expected)
                    arrived, lost = computers.packets()
                    self.assertGreaterEqual(arrived, 20)
                    self.assertEqual(lost, arrived if loss else 0)
                    self.assertEqual(network_of_the_pc(), before)
                finally:
                    computers.remove()
                self.assertEqual(network_of_the_pc(), before)
                self.assertEqual(name_spaces(), [])

    def test_nothing_is_left_when_it_is_stopped_or_cannot_be_built(self):
        with self.assertRaises(subprocess.CalledProcessError):
            run_plain.TwoComputers(LANE, 1000, 0)  # iptables refuses this share
        self.assertEqual(name_spaces(), [])
        with tempfile.TemporaryDirectory() as folder:
            setup = pathlib.Path(folder, "setup")
            setup.write_text("sleep 600\n")
            program = subprocess.Popen([sys.executable, "-B", run_plain.__file__, "--lane", LANE, "--setup", str(setup), "--out", folder + "/out", "--processors", "0,0"])
            time.sleep(1.5)
            self.assertEqual(len(name_spaces()), 3)
            program.send_signal(signal.SIGTERM)
            self.assertEqual(program.wait(20), 143)
            self.assertEqual(name_spaces(), [])


class RunWith(unittest.TestCase):
    """Runs of another command, for example boards."""

    def lines(self, command, *more):
        with tempfile.TemporaryDirectory() as folder:
            out = os.path.join(folder, "out")
            subprocess.run([sys.executable, "-B", run_plain.__file__, "--runs", "3", "--out", out, "--run-with", command, *more], check=True)
            with open(out) as file:
                return [json.loads(line) for line in file]

    def test_a_repeat_counts_on(self):
        self.assertEqual([line["seed"] for line in self.lines("""echo '{"seed": {n}}'""")], [0, 1, 2])
        lines = self.lines("""echo '{"seed": {n}}'""", "--first", "10")
        self.assertEqual([(line["seed"], line["run"]) for line in lines], [(10, 10), (11, 11), (12, 12)])

    def test_a_command_that_hangs_or_prints_rubbish_is_a_run_that_did_not_end(self):
        self.assertEqual(self.lines("echo '{rubbish'"), [{"ended": False, "run": n} for n in range(3)])
        self.assertEqual(self.lines("sleep 600", "--at-most", "0.2"), [{"ended": False, "run": n} for n in range(3)])


class FirstCalls(unittest.TestCase):
    def ends(self, *calls):
        with tempfile.TemporaryDirectory() as folder:
            paths = []
            for n, lines in enumerate(calls):
                paths.append(os.path.join(folder, str(n)))
                if lines is not None:
                    pathlib.Path(paths[-1]).write_text("".join(json.dumps(line) + "\n" for line in lines))
            return subprocess.run([sys.executable, "-B", run_first_calls.__file__, "--compare", *paths], stdout=subprocess.DEVNULL).returncode

    def test_end_codes(self):
        good, bad = {"found": True, "answered": True}, {"found": True, "answered": False}
        self.assertEqual(self.ends([good] * 200, [good] * 199 + [bad]), 0)
        self.assertEqual(self.ends([good] * 200, [good] * 180 + [bad] * 20), 1)
        self.assertEqual(self.ends([good] * 200, [good] * 199), 3)
        for wrong in (None, [good] * 199 + [{"ended": False}], [good] * 199 + [{"found": False, "answered": False}], [[]] * 200):
            self.assertEqual(self.ends([good] * 200, wrong), 4)


if __name__ == "__main__":
    unittest.main()
