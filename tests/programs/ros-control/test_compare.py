"""The rule of compare.py, each part with a case that it must refuse. Run: python3 -m unittest test_compare"""
import json
import os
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
        uncounted = ten()
        del uncounted[0]["packets_lost"]
        self.assertEqual(compare.judge(ten(), uncounted, steps=compare.STEP_WITH_LOSS)[0], 3)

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

    def test_nine_lines_are_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            paths = []
            for name, runs in (("plain", ten()), ("board", ten()[:9])):
                paths.append(os.path.join(folder, name))
                with open(paths[-1], "w") as file:
                    file.writelines(json.dumps(one) + "\n" for one in runs)
            self.assertEqual(compare.main(paths), 3)


if __name__ == "__main__":
    unittest.main()
