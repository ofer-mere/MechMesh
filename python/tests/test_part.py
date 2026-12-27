"""What a part can do, without an engine."""

import ast
import unittest
from decimal import Decimal
from pathlib import Path

from mechmesh import MS, SECOND, _wire
from mechmesh._part import Part

SERIAL = {"baud": 9600, "data_bits": 8, "parity": "none", "half_stop_bits": 2, "longest_piece_ns": 1 * MS}


def part(name="gps", offset=0, serial=SERIAL, **settings):
    port = {"class": "uart", "connected": True, "line": {"serial": serial}}
    start = {
        "contract": 1, "part": 0, "name": name, "behaviour": "b", "seed": "1", "settings": settings, "ports": {"uart": port, "free": {"class": "uart", "connected": False}},
        "messages": {}, "start_offset_ns": offset, "until_ns": 1, "echo": {},
    }  # fmt: skip
    _wire.check_to_part({"start": start})
    return Part(start)


class OnlySimulatedTime(unittest.TestCase):
    def test_no_clock_and_no_unseeded_luck_in_the_package(self):
        files = list((Path(__file__).parents[1] / "mechmesh").glob("*.py"))
        self.assertGreater(len(files), 3)
        for file in files:
            for node in ast.walk(ast.parse(file.read_bytes())):
                names = [n.name for n in node.names] if isinstance(node, ast.Import) else [node.module] if isinstance(node, ast.ImportFrom) else []
                self.assertFalse({"time", "random", "secrets", "uuid", "datetime"} & set(names), file.name)


def piece(data, run_ns, first, baud=9600, next_by=None):
    timing = {"run_ns": run_ns, "first": first, "half_bits": 20, "baud": baud}
    return {"port": "uart", "item": {"bytes": {"data": data.hex(), "timing": timing, **({"next_by_ns": next_by} if next_by else {})}}}


def answer(part, printed=()):
    done = part._done(printed)
    _wire.check_from_part({"done": done})
    return done


def run(part, until, arrivals=()):
    """A small engine: gives the part its turns up to `until`. `arrivals` is a list of (time, arrival)."""
    waiting = sorted(arrivals, key=lambda a: a[0])
    now, turns = 0, []
    part._turn(0, ())
    while True:
        done = answer(part)
        turns.append((now, done))
        wake = done["next"]["wake_ns"] if done["next"] != "only_on_arrival" else until + 1
        now = min(wake, waiting[0][0] if waiting else until + 1)
        if now > until:
            return turns
        here = [a for t, a in waiting if t == now]
        waiting = [(t, a) for t, a in waiting if t != now]
        part._turn(now, here)


class Time(unittest.TestCase):
    def test_beats(self):
        # The same numbers as in crates/mm-types/src/time.rs
        for offset in (0, 7):
            p, times = part(offset=offset), []
            timer = p.every(Decimal("3"), lambda: times.append(p.now_ns))
            run(p, SECOND + offset)
            self.assertEqual(times, [t + offset for t in (0, 333_333_333, 666_666_666, 1_000_000_000)])
            self.assertEqual(timer._beat(1000), 333_333_333_333 + offset)
        p = part()
        for rate, k, t in [("0.1", 1, 10 * SECOND), ("0.1", 3, 30 * SECOND), ("1.5", 1, 666_666_666), (1.5, 2, 1_333_333_333), (10**9, 7, 7)]:
            self.assertEqual(p.every(Decimal(rate) if isinstance(rate, str) else rate, print)._beat(k), t)

    def test_a_rhythm_that_begins_later_and_one_that_ends(self):
        p, times = part(), []
        timers = []

        def tick():
            times.append(p.now_ns)
            if len(times) == 3:
                timers[0].cancel()

        p.at(5, lambda: timers.append(p.every(10**9, tick)))
        self.assertEqual(run(p, 100)[-1][1]["next"], "only_on_arrival")
        self.assertEqual(times, [5, 6, 7])

    def test_the_order_at_one_moment(self):
        p, seen = part(), []
        p.on_bytes("uart", lambda data: seen.append(data))
        p.at(5, lambda: (seen.append("a"), p.at(5, lambda: seen.append("d"))))
        p.after(5, lambda: seen.append("b"))
        p.at(5, lambda: seen.append("no")).cancel()
        p.at(5, lambda: seen.append("c"))
        run(p, 10, [(5, piece(b"x", 0, 0))])
        self.assertEqual(seen, [b"x", "a", "b", "c", "d"])

    def test_a_beat_after_every_run_is_not_asked_for(self):
        p = part()
        p.every(Decimal("0.00000001"), lambda: None)
        p._turn(0, ())
        self.assertEqual(answer(p)["next"], "only_on_arrival")

    def test_mistakes_are_named(self):
        p = part()
        p.now_ns = 10
        for error, call in [
            (ValueError, lambda: p.at(9, print)),
            (ValueError, lambda: p.after(-1, print)),
            (TypeError, lambda: p.after(0.5, print)),
            (TypeError, lambda: p.at(True, print)),
            (ValueError, lambda: p.every(0, print)),
            (ValueError, lambda: p.every(-1, print)),
            (ValueError, lambda: p.every(10**9 + 1, print)),
            (ValueError, lambda: p.every(float("nan"), print)),
            (ValueError, lambda: p.on_bytes("can", print)),
            (ValueError, lambda: p.send("can", b"")),
            (TypeError, lambda: p.send("uart", "text")),
            (TypeError, lambda: p.send("uart", 5)),
            (TypeError, lambda: p.output(5, 5)),
            (ValueError, lambda: p.output("\ud800", 5)),
        ]:
            with self.assertRaises(error):
                call()
        p.on_bytes("uart", print)
        with self.assertRaises(ValueError):
            p.on_message("uart", 5, print)


class Luck(unittest.TestCase):
    def test_the_draws_of_the_design(self):
        self.assertEqual(part("gps").random("start_offset"), 4470327418856133984)
        p = part("robot1/gps")
        self.assertEqual([p.random("noise"), p.random("noise")], [327401321996458404, 2094298707309195568])
        self.assertEqual(part("gps").random("start_offset", 10_000_000), 2_423_369)

    def test_mistakes(self):
        for name in ["", "a\nb", "Noise", "a b", "a-b", "ä", 5]:
            with self.subTest(name), self.assertRaises(ValueError):
                part().random(name)
        for below in [0, -1, 2**64 + 1, 1.0, True]:
            with self.subTest(below), self.assertRaises(ValueError):
                part().random("a", below)


class Outputs(unittest.TestCase):
    def test_only_what_changed(self):
        p = part()
        seen = []
        for value in [1, 1, 1.0, -0.0, 0.0, True, "a", "a"]:
            p.output("x", value)
            seen.append([o["value"] for o in answer(p)["outputs"]])
        self.assertEqual(seen, [[{"whole": 1}], [], [{"number": "1.0"}], [{"number": "-0.0"}], [{"number": "0.0"}], [{"switch": True}], [{"text": "a"}], []])
        p.output("x", "b")
        p.output("x", "a")
        self.assertEqual(answer(p)["outputs"], [], "it ends as it was")

    def test_everything_has_the_time_of_the_turn_and_is_said_once(self):
        p = part()
        p.on_bytes("uart", lambda data: (p.send("uart", bytearray(data)), p.send("uart", b""), p.send("free", b"\xff"), p.note("n")))
        p._turn(7, [piece(b"\x01", 0, 0)])
        done = answer(p, ["printed"])
        item = lambda port, data: {"port": port, "at_ns": 7, "item": {"bytes": {"data": data}}}  # noqa: E731
        self.assertEqual(done["sent"], [item("uart", "01"), item("free", "ff")])
        self.assertEqual((done["text"], done["notes"]), ([{"at_ns": 7, "text": "printed"}], [{"at_ns": 7, "text": "n"}]))
        self.assertEqual([answer(p)[x] for x in ("sent", "text", "notes")], [[], [], []])


class Messages(unittest.TestCase):
    """At 9600 bit/s a byte lasts 1,041,666 ns, and each piece holds one byte."""

    BYTE = 1_041_666

    def bytes(self, data, run_ns):
        """An unbroken run of bytes, each a piece of its own, as a cable hands them over."""

        def end(n):
            return run_ns + (n + 1) * 20 * (SECOND // 2) // 9600

        return [(end(n), piece(data[n : n + 1], run_ns, n, next_by=end(n + 1) if n + 1 < len(data) else None)) for n in range(len(data))]

    def groups(self, arrivals, pause):
        p, seen = part(), []
        p.on_message("uart", pause, lambda data: seen.append((p.now_ns, data)))
        run(p, SECOND, arrivals)
        return seen

    def test_byte_times(self):
        # The same numbers as in crates/mm-types/src/serial.rs, through the end of the message
        serial = {**SERIAL, "baud": 115200, "longest_piece_ns": 0}
        p, seen = part(serial=serial), []
        p.on_message("uart", 10, lambda data: seen.append(p.now_ns))
        run(p, SECOND, [(86_805_555, piece(bytes(1000), 0, 0, baud=115200))])
        self.assertEqual(seen, [86_805_555 + 10 + 86_805 + 1])

    def test_a_pause_ends_a_message(self):
        pause = 5 * MS
        first = self.bytes(b"abc", 0)
        end = 3 * 10 * SECOND // 9600
        for gap, expected in [(1, [b"abcde"]), (pause - 1, [b"abcde"]), (pause, [b"abc", b"de"]), (pause + 1, [b"abc", b"de"])]:
            seen = self.groups(first + self.bytes(b"de", end + gap), pause)
            self.assertEqual([data for _, data in seen], expected, gap)

    def test_the_wait_is_short(self):
        ((when, _),) = self.groups(self.bytes(b"abc", 0), 5 * MS)
        self.assertLessEqual(when, 3 * 10 * SECOND // 9600 + 5 * MS + self.BYTE + 1)

    def test_a_long_piece_is_no_pause(self):
        # Pieces of 20 bytes last 20.8 ms, longer than the pause of 5 ms
        serial = {**SERIAL, "longest_piece_ns": 21 * MS}
        p, seen = part(serial=serial), []
        p.on_message("uart", 5 * MS, lambda data: seen.append(data))

        def end(n):
            return n * 20 * (SECOND // 2) // 9600

        run(p, SECOND, [(end(20), piece(b"a" * 20, 0, 0, next_by=end(40))), (end(40), piece(b"b" * 20, 0, 20))])
        self.assertEqual(seen, [b"a" * 20 + b"b" * 20])

    def test_lost_bytes_leave_a_gap(self):
        # Bytes 1 to 8 are lost: 8.3 ms without a byte
        pieces = [a for n, a in enumerate(self.bytes(b"0123456789", 0)) if n in (0, 9)]
        self.assertEqual([d for _, d in self.groups(pieces, 5 * MS)], [b"0", b"9"])
        self.assertEqual([d for _, d in self.groups(pieces, 9 * MS)], [b"09"])
