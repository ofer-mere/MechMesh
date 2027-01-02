"""The rule of compare.py, each part with a case that it must refuse. Run: python3 -m unittest test_compare"""
import json
import os
import subprocess
import sys
import tempfile
import unittest

import compare


def run(**changed):
    right = {"first_move": 0.010, "last_move": 3.455, "wheel": 10.335, "odom_x": 1.0335, "accepted": 0.001, "result_after": 2.05, "joint_states_in_4s": 799, "odom_in_4s": 200, "packets_arrived": 3000, "packets_lost": 30}
    return {**compare.EXACT, **right, **changed}


def ten(**changed):
    return [run(**changed) for _ in range(10)]


class Rule(unittest.TestCase):
    def test_the_same_agrees(self):
        self.assertEqual(compare.judge(ten(), ten())[0], 0)

    def test_one_step_agrees_and_two_steps_do_not(self):
        self.assertEqual(compare.judge(ten(), ten(first_move=0.015))[0], 0)
        self.assertEqual(compare.judge(ten(), ten(first_move=0.020))[0], 2)

    def test_two_milliseconds_more_each_way_are_found(self):
        for steps in (compare.STEP, compare.STEP_WITH_LOSS):
            self.assertEqual(compare.judge(ten(), ten(accepted=0.0052), steps=steps)[0], 2)

    def test_plain_linux_that_spreads_too_wide_cannot_judge(self):
        plain = ten()
        plain[0] = run(first_move=0.0226)          # 2.52 steps
        self.assertEqual(compare.judge(plain, ten())[0], 3)
        self.assertEqual(compare.judge(ten(), ten(wheel=99.0), plain, ten())[0], 3)
        self.assertEqual(compare.judge(plain, ten(), steps=compare.STEP_WITH_LOSS)[0], 0)

    def test_the_loss_is_counted(self):
        def judge(**changed):
            return compare.judge(ten(), ten(**changed), steps=compare.STEP_WITH_LOSS)[0]
        self.assertEqual(judge(packets_lost=33), 0)
        self.assertEqual(judge(packets_lost=0), 2)
        self.assertEqual(judge(packets_lost=60), 2)
        nothing = ten(packets_lost=0)
        self.assertEqual(compare.judge(ten(), nothing, ten(), nothing, compare.STEP_WITH_LOSS)[0], 1)
        self.assertEqual(compare.judge(ten(), nothing, ten(), ten(), compare.STEP_WITH_LOSS)[0], 0)
        self.assertEqual(compare.judge(nothing, ten(), nothing, ten(), compare.STEP_WITH_LOSS)[0], 3)
        self.assertEqual(compare.judge(ten(), ten(packets_lost=0))[0], 0)   # asked only where loss was ordered

    def test_a_side_that_counted_no_packets_is_not_valid(self):
        few = [dict(packets_arrived=0, packets_lost=0), dict(packets_arrived=40, packets_lost=0), dict(packets_arrived=1999, packets_lost=20), dict(packets_arrived=3000, packets_lost=-1), dict(packets_arrived=None), dict(packets_lost=None)]
        for changed in few:
            for sets in ((ten(), ten(**changed)), (ten(**changed), ten()), (ten(), ten(packets_lost=0), ten(), ten(**changed))):
                with self.assertRaises(compare.NotValid, msg=str(changed)):
                    compare.judge(*sets, steps=compare.STEP_WITH_LOSS)
        one = ten()
        del one[7]["packets_arrived"]
        with self.assertRaises(compare.NotValid):
            compare.judge(ten(), one, steps=compare.STEP_WITH_LOSS)

    def test_an_empty_number_is_not_valid_and_no_verdict(self):
        for value in (None, "0.01", float("nan"), float("inf"), True):
            for side in (0, 1):
                sets = [ten(), ten()]
                sets[side][3]["first_move"] = value
                with self.assertRaisesRegex(compare.NotValid, "run 3: first_move"):
                    compare.judge(*sets)

    def test_a_single_value_far_away_is_found(self):
        board = ten()
        board[3] = run(wheel=10.335 + 0.017)
        self.assertEqual(compare.judge(ten(), board), (2, ["repeat: wheel does not agree"]))

    def test_all_inside_the_wide_range_but_the_middle_outside(self):
        plain = ten()
        plain[0] = run(first_move=0.020)           # range 0.010 to 0.020, wide range to 0.031
        self.assertEqual(compare.judge(plain, ten(first_move=0.017))[0], 2)
        board = ten()
        board[0] = run(first_move=0.030)           # once: the middle stays
        self.assertEqual(compare.judge(plain, board)[0], 0)

    def test_a_number_differs_only_if_it_disagrees_twice(self):
        bad = ten(odom_in_4s=190)
        self.assertEqual(compare.judge(ten(), bad, ten(), ten())[0], 0)
        self.assertEqual(compare.judge(ten(), bad, ten(), bad)[0], 1)

    def test_the_repeat_looks_only_at_what_disagreed(self):
        self.assertEqual(compare.judge(ten(), ten(odom_in_4s=190), ten(), ten(wheel=99.0))[0], 0)

    def test_a_run_that_did_not_end_is_a_difference_at_once(self):
        board = ten()
        board[9] = {"ended": False}
        self.assertEqual(compare.judge(ten(), board)[0], 1)
        self.assertEqual(compare.judge(ten(), ten(), ten(), board)[0], 1)

    def test_plain_linux_that_fails_cannot_judge(self):
        plain = ten()
        plain[0] = {"ended": False}
        self.assertEqual(compare.judge(plain, ten())[0], 3)

    def test_a_controller_that_is_off_is_a_difference(self):
        board = ten()
        board[2] = run(controllers=["arm: inactive", "joint_states: active", "wheels: active"])
        self.assertEqual(compare.judge(ten(), board)[0], 1)

    def test_one_lost_command_agrees_only_where_packets_are_lost(self):
        board = ten()
        board[4] = run(first_move=0.064, wheel=10.335 - 0.15, odom_x=1.0335 - 0.015)
        self.assertEqual(compare.judge(ten(), board)[0], 2)
        self.assertEqual(compare.judge(ten(), board, steps=compare.STEP_WITH_LOSS)[0], 0)
        board[4] = run(first_move=0.120)
        self.assertEqual(compare.judge(ten(), board, steps=compare.STEP_WITH_LOSS)[0], 2)


class Files(unittest.TestCase):
    """The end code of the program itself: what a script that calls it sees."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder, self.made = folder.name, 0

    def file(self, runs=None, text=None):
        self.made += 1
        path = os.path.join(self.folder, f"{self.made}.jsonl")
        if text is None:
            text = "".join(json.dumps({"ready_after": self.made + n / 100, **one}) + "\n" for n, one in enumerate(runs))
        with open(path, "w") as file:
            file.write(text)
        return path

    def ends(self, *arguments):
        done = subprocess.run([sys.executable, "-B", compare.__file__, *arguments], capture_output=True, text=True)
        self.assertEqual(done.stderr, "")
        return done.returncode, done.stdout

    def test_the_codes_of_verdicts(self):
        plain = self.file(ten())
        self.assertEqual(self.ends(plain, self.file(ten()))[0], 0)
        self.assertEqual(self.ends("--loss", plain, self.file(ten()))[0], 0)
        self.assertEqual(self.ends(plain, self.file(ten(j1=0.5)))[0], 1)
        self.assertEqual(self.ends(plain, self.file(ten(wheel=9.0)))[0], 2)
        self.assertEqual(self.ends(self.file(ten(j1=0.5)), plain)[0], 3)

    def test_what_is_not_valid_never_ends_as_a_verdict(self):
        plain = self.file(ten())
        nine, empty = self.file(ten()[:9]), self.file(ten(first_move=None))
        broken, list_, bytes_ = self.file(text="{\n" * 10), self.file(text="[]\n" * 10), self.file(text="")
        with open(bytes_, "wb") as file:
            file.write(b"\xff\xfe\n" * 10)
        for bad in (os.path.join(self.folder, "no-such-file"), self.folder, nine, empty, broken, list_, bytes_):
            for pair in ((plain, bad), (bad, plain)):
                code, said = self.ends(*pair)
                self.assertEqual(code, 4, bad)
                self.assertIn("not valid: ", said)
        self.assertEqual(self.ends(plain)[0], 4)
        self.assertEqual(self.ends("--loss", plain, self.file(ten(packets_arrived=0, packets_lost=0)))[0], 4)

    def test_the_same_runs_again_are_not_valid(self):
        plain, board, again = self.file(ten()), self.file(ten(wheel=9.0)), self.file(ten())
        self.assertEqual(self.ends(plain, plain)[0], 4)
        same = self.file(text="".join(json.dumps({"run": n, **run()}) + "\n" for n in range(10)))
        self.assertEqual(self.ends(plain, same)[0], 4)
        code, said = self.ends(plain, board, again, board)
        self.assertEqual(code, 4)
        self.assertIn("new ones", said)
        self.assertEqual(self.ends(plain, board, again, self.file(ten(wheel=9.0)))[0], 1)


if __name__ == "__main__":
    unittest.main()
