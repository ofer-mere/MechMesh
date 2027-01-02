"""What a part can do, without an engine."""

import copy
import ast
import unittest
from decimal import Decimal
from pathlib import Path

from mechmesh import MS, SECOND, _wire
from mechmesh._part import Part

SERIAL = {"baud": 9600, "data_bits": 8, "parity": "none", "half_stop_bits": 2, "longest_piece_ns": 1 * MS}


def part(name="gps", offset=0, serial=SERIAL, at=0, life=0, ports=None, **settings):
    port = {"class": "uart", "connected": True, "line": {"serial": serial}}
    start = {
        "contract": 1, "part": 0, "at_ns": at, "life": life, "name": name, "behaviour": "b", "seed": "1", "settings": settings,
        "ports": ports or {"uart": port, "free": {"class": "uart", "connected": False}}, "messages": {}, "start_offset_ns": offset, "until_ns": at + 1, "echo": {},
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

    def test_a_part_that_is_started_later(self):
        p, times = part(offset=7, at=5 * SECOND, life=1), []
        self.assertEqual((p.now_ns, p.life), (5 * SECOND, 1))
        p.every(10, lambda: times.append(p.now_ns))
        with self.assertRaises(ValueError):
            p.at(SECOND, print)
        p._turn(5 * SECOND, ())
        self.assertEqual(answer(p)["next"], {"wake_ns": 5 * SECOND + 7})
        p._turn(5 * SECOND + 7, ())
        p._turn(5 * SECOND + 7 + 100 * MS, ())
        self.assertEqual(times, [5 * SECOND + 7, 5 * SECOND + 7 + 100 * MS])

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

    def test_a_part_that_is_started_again_draws_other_numbers(self):
        # The same numbers as in crates/mm-types/src/luck.rs, and those of sha256sum
        draws = [part("robot1/gps", life=life).random("noise") for life in (0, 1, 2)]
        self.assertEqual(draws, [327401321996458404, 13113280969472065891, 16641151597701496287])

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


BUS = {
    "can": {"class": "can", "connected": True, "line": {"can": {"bitrate": 1000000, "longest_queue": 16}}},
    "eth": {"class": "ethernet", "connected": True, "line": {"ethernet": {"rate": 100000000, "mac": "02:00:00:00:00:01"}}},
    "i2c": {"class": "i2c", "connected": True, "line": {"i2c": {"role": "controller", "clock": 400000, "answer_delay_ns": 0}}},
    "i2c_in": {"class": "i2c", "connected": True, "line": {"i2c": {"role": "target", "address": 118, "answer_delay_ns": 0}}},
    "pin": {"class": "gpio", "connected": True, "line": {"signal": {"role": "input", "pull": "up"}}},
    "off": {"class": "i2c", "connected": False, "line": {"i2c": {"role": "controller", "clock": 300000, "answer_delay_ns": 0}}},
}
TIMES = {"starts_ns": 3, "ends_ns": 7}


class Buses(unittest.TestCase):
    def setUp(self):
        self.part = part(ports=copy.deepcopy(BUS))  # a test may change a port
        self.seen = []

    def turn(self, *arrivals, changes=(), now=7):
        """One turn with these (port, item), checked as the engine writes them. Gives what the part sent."""
        message = {"part": 0, "time_ns": now, "arrivals": [{"port": port, "item": item} for port, item in arrivals], "until_ns": now + 1, "echo": {}, "changes": list(changes)}
        _wire.check_to_part({"advance": message})
        self.part._turn(now, message["arrivals"], message["changes"])
        said = answer(self.part)
        self.wake = said["next"]
        return [(one["port"], one["item"]) for one in said["sent"]]

    def test_frames(self):
        p = self.part
        p.on_can("can", lambda f: self.seen.append((f.id, f.extended, f.remote, f.data, f.starts_ns, f.ends_ns)))
        p.on_ethernet("eth", self.seen.append)
        p.on_queue_full("can", self.seen.append)
        frame = {"id": 5, "extended": False, "remote": False, "data": {"data": "0102"}}
        self.turn(("can", {"can": {**frame, **TIMES}}), ("can", {"report": {"queue_full": {"count": 3}}}), ("eth", {"ethernet": {"frame": {"data": "ff00"}, **TIMES}}))
        self.assertEqual(self.seen, [(5, False, False, b"\1\2", 3, 7), 3, b"\xff\0"])
        p.send_can("can", 5, b"\1\2")
        p.send_can("can", 2**29 - 1, extended=True, remote=True, replace=True)
        p.send_ethernet("eth", bytes(14))
        self.assertEqual(self.turn(), [
            ("can", {"can": {**frame, "replace": False}}),
            ("can", {"can": {"id": 2**29 - 1, "extended": True, "remote": True, "data": {"data": ""}, "replace": True}}),
            ("eth", {"ethernet": {"frame": {"data": "00" * 14}}}),
        ])  # fmt: skip

    def test_a_level_comes_once_whoever_made_it(self):
        """A driver changed the wire, or the wire was cut. In both cases exactly one call."""
        self.part.on_level("pin", self.seen.append)
        self.turn(("pin", {"level": "low"}))
        self.assertEqual(self.seen, ["low"])
        self.turn(("pin", {"report": {"level": "high"}}))
        self.assertEqual(self.seen, ["low", "high"])
        self.part.set_level("pin", "open")
        self.assertEqual(self.turn(), [("pin", {"level": "open"})])

    def test_a_request_ends_once_whoever_ended_it(self):
        """A device answered, or the link ended the request. In both cases exactly one call, each to its own function."""
        p = self.part
        for name, write, read in [("a", b"\0", 2), ("b", b"", 1), ("c", b"\1\2", 0)]:
            p.request("i2c", 118, lambda r, name=name: self.seen.append((name, r.status, r.ok, r.data)), write, read)
        asked = self.turn()
        self.assertEqual([item["request"] for _, item in asked], [
            {"id": 0, "address": 118, "write": {"data": "00"}, "read": 2},
            {"id": 1, "address": 118, "write": {"data": ""}, "read": 1},
            {"id": 2, "address": 118, "write": {"data": "0102"}, "read": 0},
        ])  # fmt: skip
        end = {"response": {"id": 0, "status": "ok", "data": {"data": "0a0b"}, **TIMES}}
        self.turn(("i2c", {"report": {"response": {"id": 1, "status": "no_address"}}}), ("i2c", end))
        self.assertEqual(self.seen, [("b", "no_address", False, b""), ("a", "ok", True, b"\x0a\x0b")])
        self.turn(("i2c", end), ("i2c", {"response": {"id": 2, "status": "refused_byte", "data": {"data": ""}, **TIMES}}))
        self.assertEqual(self.seen[2:], [("c", "refused_byte", False, b"")], "what has ended does not end again")

    def ends(self, port, name):
        """Asks, and keeps the name, the moment and the status of the end."""
        self.part.request(port, 1, lambda r: self.seen.append((name, self.part.now_ns, r.status, r.data)))

    def run_to(self, now):
        """Turns at every moment at which the part wants to wake, up to `now`."""
        while "wake_ns" in self.wake and self.wake["wake_ns"] <= now:
            self.turn(now=self.wake["wake_ns"])

    def test_a_port_without_a_bus_is_like_a_bus_without_devices(self):
        """11 periods of 300 kHz are 36,666.7 ns: the same numbers as in `without_a_link` of mm-contract."""
        self.turn()
        self.ends("off", "a")
        self.assertEqual(self.seen, [], "never at once: a part that asks again would never leave this moment")
        self.ends("off", "b")
        self.assertEqual(len(self.turn()), 2, "both are sent, so that the recording has them")
        self.run_to(2000)
        self.assertEqual(self.seen, [("b", 1007, "queue_full", b"")])
        self.run_to(10**6)
        self.assertEqual(self.seen[1:], [("a", 36673, "no_address", b"")])
        self.assertEqual((self.part._waiting, self.wake), ({}, "only_on_arrival"), "nothing is kept")
        self.turn(now=2 * 10**6)
        self.ends("off", "c")
        self.turn(now=2 * 10**6)
        self.run_to(3 * 10**6)
        self.assertEqual(self.seen[2:], [("c", 2036666, "no_address", b"")])

    def test_an_end_that_is_set_stays_when_the_plug_is_pulled(self):
        """Of two requests the link refuses the second, or on an empty port this part does. The plug adds no end and takes none away."""
        plug = lambda inside: [{"port": {"port": "i2c", "change": {"plug": {"inside": inside}}}}]  # noqa: E731
        # 11 periods are 110 ns: an end that the plug added would come before the 1 us of the one that is set
        self.part.ports["i2c"]["line"]["i2c"]["clock"] = 100_000_000
        self.turn()
        self.ends("i2c", "a")
        self.ends("i2c", "refused by the link")
        self.turn()
        self.turn(now=500, changes=plug(False))
        self.run_to(1006)
        self.turn(("i2c", {"report": {"response": {"id": 1, "status": "queue_full"}}}), now=1007)
        self.run_to(10**6)
        self.assertEqual(self.seen, [("a", 610, "no_address", b""), ("refused by the link", 1007, "queue_full", b"")])
        self.seen.clear()
        self.turn(now=10**6)
        self.ends("i2c", "c")
        self.ends("i2c", "d")
        self.turn(now=10**6)
        self.turn(now=10**6 + 50, changes=plug(True))
        self.turn(now=10**6 + 100, changes=plug(False))
        self.run_to(2 * 10**6)
        self.assertEqual(self.seen, [("c", 1000110, "no_address", b""), ("d", 1001000, "queue_full", b"")])
        self.assertEqual((self.part._waiting, self.part._set), ({}, set()), "nothing is kept")

    def test_a_request_never_ends_at_once(self):
        """Also with a clock that no bus has: a part that asks again would never leave the instant."""
        self.part.ports["off"]["line"] = {"i2c": {"role": "controller", "clock": 10**12, "answer_delay_ns": 0}}
        self.turn()
        self.ends("off", "a")
        self.turn()
        self.assertEqual((self.seen, self.wake), ([], {"wake_ns": 8}))

    def test_a_request_whose_plug_is_pulled(self):
        """At 400 kHz 11 periods are 27,500 ns. What waited ends so long after the pull, and what is asked later so long after it was asked."""
        plug = lambda inside: [{"port": {"port": "i2c", "change": {"plug": {"inside": inside}}}}]  # noqa: E731
        self.turn()
        self.ends("i2c", "waited")
        self.turn()
        self.turn(now=1000, changes=plug(False))
        self.turn(now=2000, changes=plug(False))
        self.ends("i2c", "refused")
        self.turn(now=2000)
        self.run_to(50000)
        self.assertEqual(self.seen, [("refused", 3000, "queue_full", b""), ("waited", 28500, "no_address", b"")])
        self.turn(now=29000)
        self.ends("i2c", "out")
        self.turn(now=29000)
        self.run_to(99999)
        self.assertEqual(self.seen[2:], [("out", 56500, "no_address", b"")], "the second pull changed nothing: the port is free since 28,500")
        self.turn(now=100000, changes=plug(True))
        self.ends("i2c", "in")
        self.turn(now=100000)
        self.assertEqual(self.wake, "only_on_arrival", "the link ends this one")
        self.turn(("i2c", {"report": {"response": {"id": 3, "status": "no_address"}}}), now=127500)
        self.assertEqual(self.seen[3:], [("in", 127500, "no_address", b"")])

    def test_the_plug_is_back_before_the_request_has_ended(self):
        """At 400 kHz 11 periods are 27,500 ns. The port is busy until then, so the link refuses the next one. A refused one makes no port busy."""
        plug = lambda inside: [{"port": {"port": "i2c", "change": {"plug": {"inside": inside}}}}]  # noqa: E731
        self.turn(now=0, changes=plug(False))
        self.ends("i2c", "out")
        self.turn(now=0)
        self.turn(now=1000, changes=plug(True))
        self.ends("i2c", "early")
        self.turn(now=27499)
        # The plug once more: this part adds no end to the one that the link refuses
        self.turn(now=27499, changes=plug(False))
        self.turn(now=27499, changes=plug(True))
        self.run_to(27500)
        self.ends("i2c", "in time")
        self.turn(now=27500)
        self.turn(("i2c", {"report": {"response": {"id": 1, "status": "queue_full"}}}), now=28499)
        self.assertEqual(self.wake, "only_on_arrival", "the link ends the last one")
        self.turn(("i2c", {"report": {"response": {"id": 2, "status": "no_address"}}}), now=55000)
        self.assertEqual(self.seen, [("out", 27500, "no_address", b""), ("early", 28499, "queue_full", b""), ("in time", 55000, "no_address", b"")])
        self.assertEqual((self.part._waiting, self.part._set), ({}, set()), "nothing is kept")

    def test_asked_in_the_moment_in_which_the_older_request_ends(self):
        """The link has freed the port by then, also if what calls the function stands before that end. So a plug that is pulled later ends the new one."""
        plug = {"port": {"port": "i2c", "change": {"plug": {"inside": False}}}}
        value = {"part": {"setting": {"key": "k", "value": {"whole": 1}}}}
        frame = ("can", {"can": {"id": 1, "extended": False, "remote": False, "data": {"data": ""}, **TIMES}})
        ok, nobody = {"response": {"id": 0, "status": "ok", "data": {"data": "05"}, **TIMES}}, {"report": {"response": {"id": 0, "status": "no_address"}}}
        for end, status, data in [(ok, "ok", b"\5"), (nobody, "no_address", b"")]:
            for arrivals, changes in [([frame, ("i2c", end)], []), ([("i2c", end)], [value])]:
                self.setUp()
                self.part.on_can("can", lambda _: self.ends("i2c", "new"))
                self.part.on_change(lambda what, *_: what == "setting" and self.ends("i2c", "new"))
                self.ends("i2c", "old")
                self.turn(now=0)
                self.turn(*arrivals, changes=changes, now=100_000)
                self.turn(changes=[plug], now=150_000)
                self.run_to(10**6)
                self.assertEqual(self.seen, [("old", 100_000, status, data), ("new", 177_500, "no_address", b"")])

    def ask(self, number, read=2):
        return "i2c_in", {"request": {"id": number, "address": 118, "write": {"data": "00"}, "read": read, **TIMES}}

    def test_a_device_answers_in_the_same_turn(self):
        p, kept = self.part, []

        def device(request):
            kept.append(request)
            self.seen.append((request.address, request.write, request.read))
            if len(kept) == 1:
                request.answer(b"\1\2", hold_ns=20)
            elif len(kept) == 2:
                request.refuse()

        p.on_request("i2c_in", device)
        said = lambda number, status, data, hold: ("i2c_in", {"response": {"id": number, "status": status, "data": {"data": data}, "hold_ns": hold}})  # noqa: E731
        self.assertEqual(self.turn(self.ask(4)), [said(4, "ok", "0102", 20)])
        self.assertEqual(self.turn(self.ask(5)), [said(5, "refused_byte", "", 0)])
        self.assertEqual(self.turn(self.ask(6)), [], "a device that says nothing is silent")
        self.assertEqual(self.seen, [(118, b"\0", 2)] * 3)
        self.turn()
        for request, words in [(kept[0], "has its answer already"), (kept[2], "before its function returns")]:
            with self.assertRaisesRegex(ValueError, words):
                request.answer(b"\1\2")
        self.assertEqual(self.turn(), [])

    def test_an_answer_of_another_length_is_named(self):
        self.part.on_request("i2c_in", lambda request: request.answer(b"\1"))
        with self.assertRaisesRegex(ValueError, "reads 2 bytes, and the answer has 1"):
            self.turn(self.ask(1))

    def test_a_link_that_goes_down(self):
        self.part.on_link("eth", self.seen.append)
        self.turn(("eth", {"report": {"up": False}}))
        self.turn(("eth", {"report": {"up": True}}))
        self.assertEqual(self.seen, [False, True])

    def test_news_that_nobody_reads(self):
        self.turn(("pin", {"level": "low"}), ("eth", {"report": {"up": False}}), ("can", {"report": {"queue_full": {"count": 1}}}), self.ask(1))

    CHANGES = [
        {"part": {"setting": {"key": "rate", "value": {"decimal": "2.5"}}}},
        {"part": {"fault": {"key": "stuck", "value": {"switch": True}}}},
        {"port": {"port": "can", "change": {"plug": {"inside": False}}}},
        {"port": {"port": "i2c_in", "change": {"value": {"key": "answer_delay", "value": {"whole": 5}}}}},
    ]

    def state(self, p):
        return p.settings, p.faults, p.ports["can"]["plugged"], p.ports["i2c_in"]["values"]

    AFTER = ({"rate": Decimal("2.5")}, {"stuck": True}, False, {"answer_delay": 5})

    def test_changes_come_before_arrivals(self):
        p = self.part
        p.on_level("pin", lambda level: self.seen.append(dict(p.settings)))
        p.on_change(lambda *news: self.seen.append((news, self.state(p) == self.AFTER)))
        self.turn(("pin", {"level": "low"}), changes=self.CHANGES)
        news = [("setting", "rate", Decimal("2.5")), ("fault", "stuck", True), ("plug", "can", False), ("port", "i2c_in.answer_delay", 5)]
        self.assertEqual(self.seen, [*((one, True) for one in news), {"rate": Decimal("2.5")}])

    def test_a_part_that_is_started_again_knows_what_was_changed(self):
        start = {
            "contract": 1, "part": 0, "at_ns": 9, "life": 1, "name": "a", "behaviour": "b", "seed": "1", "settings": {"rate": {"whole": 1}}, "ports": {k: dict(v) for k, v in BUS.items()},
            "messages": {}, "start_offset_ns": 0, "until_ns": 10, "echo": {}, "changes": self.CHANGES,
        }  # fmt: skip
        _wire.check_to_part({"start": start})
        self.assertEqual(self.state(Part(start)), self.AFTER)

    def test_mistakes_are_named(self):
        p = self.part
        for error, call in [
            (ValueError, lambda: p.send_can("can", 2**11)),
            (ValueError, lambda: p.send_can("can", -1)),
            (ValueError, lambda: p.send_can("can", True)),
            (ValueError, lambda: p.send_can("can", 1, bytes(9))),
            (ValueError, lambda: p.send_can("can", 1, b"a", remote=True)),
            (TypeError, lambda: p.send_can("can", 1, "text")),
            (ValueError, lambda: p.send_can("cam", 1)),
            (ValueError, lambda: p.send_ethernet("eth", bytes(1515))),
            (ValueError, lambda: p.set_level("pin", True)),
            (ValueError, lambda: p.request("i2c", 2**7, print)),
            (ValueError, lambda: p.request("i2c_in", 1, print)),
            (ValueError, lambda: p.send("can", b"a")),
            (ValueError, lambda: p.set_level("can", "high")),
            (ValueError, lambda: p.on_can("eth", print)),
            (ValueError, lambda: p.request("i2c", 1, print, read=-1)),
            (ValueError, lambda: p.on_level("pen", print)),
        ]:
            with self.assertRaises(error):
                call()
        p.on_change(print)
        with self.assertRaises(ValueError):
            p.on_change(print)
        self.assertEqual(self.turn(), [], "nothing of it was sent")

    @unittest.skip("M3-W4d")
    def test_a_frame_has_14_bytes_in_front(self):
        """Two addresses and a type. A shorter one is the part's own mistake, and the sentence says how many it needs."""
        for length in [0, 1, 13]:
            with self.assertRaisesRegex(ValueError, r"\b14\b"):
                self.part.send_ethernet("eth", bytes(length))
        self.part.send_ethernet("eth", bytes(14))
        self.assertEqual(self.turn(), [("eth", {"ethernet": {"frame": {"data": "00" * 14}}})], "only the good one was sent")
