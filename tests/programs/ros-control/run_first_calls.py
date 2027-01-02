#!/usr/bin/env python3
"""How often does the first call of a service get no answer, on plain Linux? Needs root. See run_plain.py for the two computers.

  run_first_calls.py --calls 200 --out calls-5.jsonl --loss 5

One service runs on the robot's side. Each call comes from a new program on the operator's side, which calls as soon as it
sees the service and waits 8 s. --at-once pairs work side by side, each in a ROS domain of its own.
Compare two files with: run_first_calls.py --compare plain.jsonl board.jsonl (Fisher's exact test, limit 0.01)
It ends with 0 (agrees), 1 (differs), 3 (fewer than 200 calls) or 4 (not valid: a file is missing, or a line is no call).
"""
import argparse
import concurrent.futures
import json
import math
import signal
import sys
import threading

import run_plain


def fisher(bad_a, all_a, bad_b, all_b):
    """Chance of a split at least as unlikely as this one, if both sides have the same rate."""
    bad, every = bad_a + bad_b, all_a + all_b
    chance = [math.comb(all_a, k) * math.comb(all_b, bad - k) / math.comb(every, bad) if 0 <= bad - k <= all_b and k <= all_a else 0 for k in range(bad + 1)]
    return min(1.0, sum(one for one in chance if one <= chance[bad_a] * (1 + 1e-9)))


def compare(paths):
    counts = []
    for path in paths:
        with open(path) as file:
            calls = [json.loads(line) for line in file if line.strip()]
        for n, call in enumerate(calls):
            if not isinstance(call, dict) or not isinstance(call.get("answered"), bool) or call.get("found") is not True:
                raise ValueError(f"{path}, call {n}: the service was not seen or the caller did not end, so this is no call without an answer")
        counts += [sum(not call.get("answered") for call in calls), len(calls)]
        print(f"{path}: {counts[-2]} of {counts[-1]} without an answer")
    if min(counts[1], counts[3]) < 200:
        print("cannot judge: each side needs 200 calls")
        return 3
    chance = fisher(*counts)
    print(f"p = {chance:.4f}: {'agrees' if chance >= 0.01 else 'differs'}")
    return 0 if chance >= 0.01 else 1


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--calls", type=int, default=200)
    options.add_argument("--out")
    options.add_argument("--loss", type=float, default=0)
    options.add_argument("--setup", default="/opt/ros/jazzy/setup.bash")
    options.add_argument("--at-once", type=int, default=4)
    options.add_argument("--service", default="ros2 run demo_nodes_cpp add_two_ints_server")
    options.add_argument("--compare", nargs=2)
    args = options.parse_args()
    if args.compare:
        try:
            return compare(args.compare)
        except (OSError, ValueError) as error:
            print(f"not valid: {error}")
            return 4
    if not args.out:
        options.error("--out is needed")
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    computers = run_plain.TwoComputers("calls", args.loss, 0)
    half = {"robot": "0,1", "operator": "2,3"}
    stopped, pool = threading.Event(), concurrent.futures.ThreadPoolExecutor(args.at_once)
    with open(args.out, "w") as out, open(args.out + ".log", "w") as log:
        def work(pair):
            env = {"RMW_IMPLEMENTATION": "rmw_cyclonedds_cpp", "ROS_DOMAIN_ID": str(pair + 1)}
            service = computers.start("robot", args.service.split(), half["robot"], args.setup, env, log)
            for _ in range(pair, args.calls, args.at_once):
                if stopped.is_set():
                    return
                call = computers.start("operator", ["python3", str(run_plain.HERE / "first_call.py")], half["operator"], args.setup, env, log)
                print(json.dumps(run_plain.last_json(call.communicate()[0])), file=out, flush=True)
            run_plain.end_group(service)
        try:
            list(pool.map(work, range(args.at_once)))
        finally:
            stopped.set()
            computers.remove()
            pool.shutdown()
    return 0


if __name__ == "__main__":
    sys.exit(main())
