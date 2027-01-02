#!/usr/bin/env python3
"""Does a board behave like plain Linux? The rule, fixed before the first run on a board.

  compare.py plain.jsonl board.jsonl                                 first round
  compare.py plain.jsonl board.jsonl again-plain.jsonl again-board.jsonl   after "repeat"
  compare.py --loss ...                                              both sides had 1 % loss

Each file holds ten runs. Ends with 0 (agrees), 1 (differs), 2 (repeat: make ten new runs on each side, once),
3 (cannot judge: plain Linux itself failed or spreads too wide), 4 (not valid: a file is missing or is not ten runs, a number
is empty, packets were not counted, or runs are there twice). Only 0 is a pass, and only 1 is a verdict against the board.

Exact values must be right in every run. A measured number agrees if
  1. all ten values of the board lie in the range of plain Linux, made wider on both sides by 1.1 times the larger of
     that range and one step of what makes the number, and
  2. the middle value of the board is no further from the middle value of plain Linux than MIDDLE says.
A number that does not agree is looked at once more, with new runs. It differs if it disagrees twice.
With loss a rare lost command moves the smallest and the largest value, and not the middle one; so the steps are longer
and the middle is as strict as without. The loss itself is counted: the packets lost must fit 1 % of those that arrived.
"""
import json
import math
import statistics
import sys

RUNS, MARGIN = 10, 1.1
EXACT = {"ended": True, "result_code": 0, "j1": 1.0, "j2": 0.3, "controllers": ["arm: active", "joint_states: active", "wheels: active"]}
STEP = {  # one step of the loop that makes the number
    "first_move": 0.005,          # s: the controller's loop, 200 Hz
    "last_move": 0.005,
    "wheel": 0.015,               # rad: 5 ms at 3 rad/s
    "odom_x": 0.0015,             # m: 5 ms at 0.3 m/s
    "accepted": 0.003,            # s: there and back; no loop in it. Plain Linux needs 0.7 to 1.6 ms
    "result_after": 0.05,         # s: how often the action is looked at, 20 Hz
    "joint_states_in_4s": 10,     # messages, of 800: 50 ms in which a busy processor did not run the loop
    "odom_in_4s": 1,              # messages, of 200
}
STEP_WITH_LOSS = {  # one lost packet: the next command comes 50 ms later, a lost question is asked again after 100 ms
    "first_move": 0.05,
    "last_move": 0.05,
    "wheel": 0.15,                # rad: 50 ms at 3 rad/s
    "odom_x": 0.015,
    "accepted": 0.1,
    "result_after": 0.1,
    "joint_states_in_4s": 10,
    "odom_in_4s": 2,
}
MIDDLE = {  # how far apart the two middle values may be, with and without loss
    "first_move": 0.006,
    "last_move": 0.006,
    "wheel": 0.03,
    "odom_x": 0.003,
    "accepted": 0.003,
    "result_after": 0.055,
    "joint_states_in_4s": 11,
    "odom_in_4s": 2.2,
}
TOO_WIDE, TOO_WIDE_WITH_LOSS = 2.5, 4  # steps. If plain Linux spreads wider, nothing can be judged by it
LOSS, SURE = 0.01, 0.99                # the share lost, and how much of the binomial distribution is accepted
PACKETS = 2000                         # a run that counted fewer did not count them all: plain Linux has about 4,800


class NotValid(ValueError):
    """These files say nothing about the board."""


def read(path):
    with open(path) as file:
        runs = [json.loads(line) for line in file if line.strip()]
    if len(runs) != RUNS:
        raise NotValid(f"{path}: {len(runs)} runs in place of {RUNS}")
    if not all(isinstance(run, dict) for run in runs):
        raise NotValid(f"{path}: a line is not a run")
    return runs


def no_run_twice(paths, sets):
    """One seed gives the same run on a board again, so a forgotten number of the run looks like perfect agreement."""
    seen = {}
    for path, runs in zip(paths, sets):
        for n, run in enumerate(runs):
            text = json.dumps({name: value for name, value in run.items() if name not in ("began_at", "run")}, sort_keys=True)
            if text in seen:
                raise NotValid(f"{path}, run {n}, is the same run as {seen[text]}. Each run needs a seed of its own, and a repeat needs new ones")
            seen[text] = f"{path}, run {n}"


def must_be_number(who, n, run, name):
    value = run.get(name)
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value):
        raise NotValid(f"{who}, run {n}: {name} is {'empty' if value is None else value}, so nothing was measured")
    return value


def all_measured(who, runs, steps):
    for n, run in enumerate(runs):
        for name in steps:
            must_be_number(who, n, run, name)
        if steps is STEP_WITH_LOSS:
            arrived, lost = (must_be_number(who, n, run, name) for name in ("packets_arrived", "packets_lost"))
            if arrived < PACKETS or not 0 <= lost <= arrived:
                raise NotValid(f"{who}, run {n}: {lost} lost of {arrived} packets. A run has thousands, so they were not counted")


def wrong_exact(runs):
    """What is not as it must be: (number of the run, name, value)."""
    return [(n, name, run.get(name)) for n, run in enumerate(runs) for name, right in EXACT.items() if run.get(name) != right]


def agrees(name, steps, plain, board):
    low, high = min(plain), max(plain)
    wide = MARGIN * max(high - low, steps[name])
    inside = low - wide <= min(board) and max(board) <= high + wide
    return inside and abs(statistics.median(board) - statistics.median(plain)) <= MIDDLE[name]


def too_wide(plain, steps):
    limit = TOO_WIDE_WITH_LOSS if steps is STEP_WITH_LOSS else TOO_WIDE
    spread = {name: max(run[name] for run in plain) - min(run[name] for run in plain) for name in steps}
    return [name for name in steps if spread[name] > limit * steps[name] * (1 + 1e-6)]


def loss_fits(runs):
    """Do the packets lost in all runs fit the share LOSS? (yes or no, lost, arrived)"""
    arrived, lost = sum(run["packets_arrived"] for run in runs), sum(run["packets_lost"] for run in runs)

    def at_most(count):
        return sum(math.exp(math.lgamma(arrived + 1) - math.lgamma(k + 1) - math.lgamma(arrived - k + 1) + k * math.log(LOSS) + (arrived - k) * math.log1p(-LOSS)) for k in range(min(count, arrived) + 1))

    tail = (1 - SURE) / 2
    return at_most(lost) >= tail and 1 - at_most(lost - 1) >= tail, lost, arrived


def disagreeing(plain, board, names=None, steps=STEP):
    return [name for name in names or steps if not agrees(name, steps, [run[name] for run in plain], [run[name] for run in board])]


def judge(plain, board, again_plain=None, again_board=None, steps=STEP):
    """(end code, sentences). Raises NotValid if a run that ended did not measure or count."""
    for runs in (plain, again_plain or []):
        if wrong := wrong_exact(runs):
            return 3, [f"cannot judge: plain Linux itself, run {n}: {name} is {value}" for n, name, value in wrong]
    for runs in (board, again_board or []):
        if wrong := wrong_exact(runs):
            return 1, [f"differs: board, run {n}: {name} is {value}, not {EXACT[name]}" for n, name, value in wrong]
    for who, runs in (("plain Linux", plain), ("board", board), ("plain Linux, repeat", again_plain), ("board, repeat", again_board)):
        all_measured(who, runs or [], steps)
    for runs in (plain, again_plain or []):
        if names := too_wide(runs, steps) if runs else []:
            return 3, [f"cannot judge: {name} spreads too wide on plain Linux" for name in names]
    misfits = []
    if steps is STEP_WITH_LOSS:
        for two in ((plain, board), (again_plain, again_board)) if again_plain else ((plain, board),):
            fits = [(who, loss_fits(runs)) for who, runs in zip(("plain Linux", "board"), two)]
            misfits.append([(who, f"{who} lost {fit[1]} of {fit[2]} packets, which is not 1 %") for who, fit in fits if not fit[0]])
    wrong_loss = misfits and misfits[0]
    names = disagreeing(plain, board, steps=steps)
    if not names and not wrong_loss:
        return 0, ["agrees in every number"]
    if again_plain is None:
        return 2, [f"repeat: {name} does not agree" for name in names] + [f"repeat: {text}" for _, text in wrong_loss or []]
    for who, text in misfits[1] if wrong_loss else []:
        if who in [first for first, _ in wrong_loss]:
            return 1 if who == "board" else 3, [f"{'differs' if who == 'board' else 'cannot judge'}: {text}, twice"]
    twice = disagreeing(again_plain, again_board, names, steps)
    if twice:
        return 1, [f"differs: {name}, twice" for name in twice]
    return 0, [f"agrees; {', '.join(names + ['the loss'] * bool(wrong_loss))} only after the repeat"]


def show(plain, board):
    print(f"{'':20} {'plain Linux: smallest, middle, largest':44} board")
    for name in STEP:
        cells = []
        for runs in (plain, board):
            values = [run[name] for run in runs if isinstance(run.get(name), (int, float))]
            cells.append(f"{min(values):g}  {statistics.median(values):g}  {max(values):g}" if values else "none")
        print(f"{name:20} {cells[0]:44} {cells[1]}")


def main(paths):
    steps = STEP_WITH_LOSS if "--loss" in paths else STEP
    paths = [path for path in paths if path != "--loss"]
    if len(paths) not in (2, 4):
        print(__doc__)
        return 4
    try:
        sets = [read(path) for path in paths]
        no_run_twice(paths, sets)
        code, sentences = judge(*sets, steps=steps)
        show(*sets[:2])
    except (OSError, ValueError) as error:  # ValueError: also a line that is no JSON, or a file that is no text
        print(f"not valid: {error}")
        return 4
    print("\n".join(sentences))
    return code


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
