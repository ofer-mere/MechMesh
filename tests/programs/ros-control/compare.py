#!/usr/bin/env python3
"""Does a board behave like plain Linux? The rule, fixed before the first run on a board.

  compare.py plain.jsonl board.jsonl                                 first round
  compare.py plain.jsonl board.jsonl again-plain.jsonl again-board.jsonl   after "repeat"

Each file holds ten runs. Ends with 0 (agrees), 1 (differs), 2 (repeat: make ten new runs on each side, once),
3 (cannot judge: plain Linux itself failed, or a file is not ten runs).

Exact values must be right in every run. A measured number agrees if
  1. all ten values of the board lie in the range of plain Linux, made wider on both sides by 1.1 times the larger of
     that range and one step of the loop that makes the number, and
  2. the middle value of the board lies in the range of plain Linux, made wider by 1.1 steps.
A number that does not agree is looked at once more, with new runs. It differs if it disagrees twice.
"""
import json
import statistics
import sys

RUNS, MARGIN = 10, 1.1
EXACT = {"ended": True, "result_code": 0, "j1": 1.0, "j2": 0.3, "controllers": ["arm: active", "joint_states: active", "wheels: active"]}
STEP = {  # one step of the loop that makes the number
    "first_move": 0.005,          # s: the controller's loop, 200 Hz
    "last_move": 0.005,
    "wheel": 0.015,               # rad: 5 ms at 3 rad/s
    "odom_x": 0.0015,             # m: 5 ms at 0.3 m/s
    "accepted": 0.005,
    "result_after": 0.05,         # s: how often the action is looked at, 20 Hz
    "joint_states_in_4s": 3,      # messages, of 800
    "odom_in_4s": 1,              # messages, of 200
}


def read(path):
    with open(path) as file:
        runs = [json.loads(line) for line in file if line.strip()]
    if len(runs) != RUNS:
        raise ValueError(f"{path}: {len(runs)} runs in place of {RUNS}")
    return runs


def wrong_exact(runs):
    """What is not as it must be: (number of the run, name, value)."""
    return [(n, name, run.get(name)) for n, run in enumerate(runs) for name, right in EXACT.items() if run.get(name) != right]


def agrees(name, plain, board):
    step = STEP[name]
    low, high = min(plain), max(plain)
    wide = MARGIN * max(high - low, step)
    inside = low - wide <= min(board) and max(board) <= high + wide
    return inside and low - MARGIN * step <= statistics.median(board) <= high + MARGIN * step


def disagreeing(plain, board, names=None):
    return [name for name in names or STEP if not agrees(name, [run[name] for run in plain], [run[name] for run in board])]


def judge(plain, board, again_plain=None, again_board=None):
    """(end code, sentences)"""
    for runs in (plain, again_plain or []):
        if wrong := wrong_exact(runs):
            return 3, [f"cannot judge: plain Linux itself, run {n}: {name} is {value}" for n, name, value in wrong]
    for runs in (board, again_board or []):
        if wrong := wrong_exact(runs):
            return 1, [f"differs: board, run {n}: {name} is {value}, not {EXACT[name]}" for n, name, value in wrong]
    names = disagreeing(plain, board)
    if not names:
        return 0, ["agrees in every number"]
    if again_plain is None:
        return 2, [f"repeat: {name} does not agree" for name in names]
    twice = disagreeing(again_plain, again_board, names)
    if twice:
        return 1, [f"differs: {name}, twice" for name in twice]
    return 0, [f"agrees; {', '.join(names)} only after the repeat"]


def show(plain, board):
    print(f"{'':20} {'plain Linux: smallest, middle, largest':44} board")
    for name in STEP:
        cells = []
        for runs in (plain, board):
            values = [run[name] for run in runs if run.get(name) is not None]
            cells.append(f"{min(values):g}  {statistics.median(values):g}  {max(values):g}" if values else "none")
        print(f"{name:20} {cells[0]:44} {cells[1]}")


def main(paths):
    if len(paths) not in (2, 4):
        print(__doc__)
        return 3
    try:
        sets = [read(path) for path in paths]
    except ValueError as error:
        print(f"cannot judge: {error}")
        return 3
    show(*sets[:2])
    code, sentences = judge(*sets)
    print("\n".join(sentences))
    return code


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
