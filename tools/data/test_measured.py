"""Tests of measured.py with messages made by hand: python3 -m unittest discover -s tools/data"""
import contextlib
import hashlib
import io
import struct
import tempfile
import unittest
from pathlib import Path

import measured


def frame(group, kind, body):
    a = b = 0
    inner = bytes([group, kind]) + struct.pack("<H", len(body)) + body
    for byte in inner:
        a = (a + byte) & 255
        b = (b + a) & 255
    return b"\xb5\x62" + inner + bytes([a, b])


def pvt(tow, fix, speed, flags=1):
    body = bytearray(92)
    struct.pack_into("<I", body, 0, tow)
    struct.pack_into("<I", body, 12, 20)
    body[11], body[20], body[21], body[22] = 0x37, fix, flags, 0xEA
    struct.pack_into("<II", body, 40, 3000, 4000)
    struct.pack_into("<I", body, 68, speed)
    return frame(1, 7, bytes(body))


def dop(tow):
    return frame(1, 4, struct.pack("<I7H", tow, 300, 250, 100, 200, 150, 90, 90))


def sat(tow, *sats):
    return frame(1, 0x35, struct.pack("<IBB2x", tow, 1, len(sats)) + b"".join(struct.pack("<BBBbhhI", s, 7, cno, el, 90, 0, 8 if used else 0) for s, cno, el, used in sats))


class Measured(unittest.TestCase):
    def test_accuracy_over_dop_and_the_used_satellites_only(self):
        data = pvt(1000, 3, 500) + dop(1000) + sat(1000, (0, 30, 50, True), (2, 40, 50, True), (3, 10, 50, False), (1, 50, 50, True))
        self.assertEqual(measured.accuracy(measured.read(data)[0]), (1, 0, 35, 2.0, 2.0, 0.2, 20))

    def test_carrier_phase_is_counted_apart_and_other_corrections_are_not(self):
        for flags, aided in ((0x01, 0), (0x03, 0), (0x43, 1), (0x83, 1)):
            data = pvt(1000, 3, 500, flags) + dop(1000) + sat(1000, (0, 30, 50, True))
            self.assertEqual(measured.accuracy(measured.read(data)[0])[1], aided, hex(flags))

    def test_accuracy_looks_at_3d_fixes_only(self):
        for fix in (0, 1, 2, 4, 5):
            data = pvt(1000, fix, 500) + dop(1000) + sat(1000, (0, 30, 50, True))
            self.assertIsNone(measured.accuracy(measured.read(data)[0]), fix)

    def test_growth_needs_five_epochs_without_any_fix(self):
        run = b"".join(pvt(1000 * i, 0, 500 * i) for i in range(1, 7))
        (row,) = measured.growth(measured.read(pvt(0, 3, 100) + run)[0])
        self.assertEqual(row, (5.0, 0.5, 3.0, 3.0, 4.0))
        self.assertEqual(measured.growth(measured.read(run[: 4 * 100] + pvt(9000, 2, 100))[0]), [])
        self.assertEqual(measured.growth(measured.read(b"".join(pvt(1000 * i, 2, 500 * i) for i in range(1, 7)))[0]), [])

    def test_signal_by_elevation(self):
        rows = measured.signal(measured.read(sat(1, (0, 30, 15, True), (0, 40, 29, False), (0, 0, 20, False), (0, 44, 90, True)))[0])
        self.assertEqual(rows, [None, (35, 2), None, None, None, (44, 1)])

    def test_a_message_with_a_wrong_checksum_does_not_count(self):
        bad = bytearray(pvt(1000, 3, 500))
        bad[30] ^= 1
        self.assertEqual(list(measured.frames(bytes(bad) + b"\xb5\x62\x01")), [])
        self.assertEqual(len(list(measured.frames(b"noise\xb5" + bytes(bad) + dop(1000)))), 1)

    def test_agree_names_the_largest_group(self):
        self.assertEqual(measured.agree([1, 10, 10.5, 11, 30]), (3, 10.5))
        self.assertEqual(measured.agree([2, 2, 10, 10]), (2, 2))  # of two equal groups the first

    def test_the_head_gives_versions_and_no_serial_number(self):
        head = b'# Chipset: u-blox  ZED-F9P\n# "sernum":"12345","subtype1":"FWVER=HPG 1.32,PROTVER=27.31"\n$GPGGA,FWVER=NO\n'
        self.assertEqual(measured.named(head), ["Chipset: u-blox  ZED-F9P", "FWVER=HPG 1.32", "PROTVER=27.31"])

    def test_a_dop_of_zero_is_no_reading(self):
        zero = frame(1, 4, struct.pack("<I7H", 1000, 300, 250, 100, 0, 0, 90, 90))
        self.assertIsNone(measured.accuracy(measured.read(pvt(1000, 3, 500) + zero + sat(1000, (0, 30, 50, True)))[0]))

    def test_clock_with_and_without_a_fix(self):
        def clk(tow, t, f):
            return frame(1, 0x22, struct.pack("<IiiII", tow, -5, 7, t, f))

        status = frame(1, 3, struct.pack("<IBBBBII", 2000, 0, 0, 0, 0, 0, 0))
        sol = frame(1, 6, struct.pack("<IiHBB36x", 3000, 0, 0, 3, 1))
        dead_reckoning = pvt(4000, 1, 0)
        data = b"abc" + clk(1000, 22, 1572) + pvt(1000, 3, 0) + clk(2000, 77, 5661) + status + clk(3000, 22, 1572) + sol + clk(4000, 9, 9) + dead_reckoning + clk(5000, 1, 1)
        self.assertEqual(measured.clock(data), {True: [(22, 1572, 3), (22, 1572, data.index(clk(3000, 22, 1572)))],
                                                False: [(77, 5661, data.index(clk(2000, 77, 5661))), (9, 9, data.index(clk(4000, 9, 9)))]})


class AllOrNothing(unittest.TestCase):
    """Counts like "4 of 7" are printed for the whole set of recordings only."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder, self.files = Path(folder.name), [{"file": "orbits/day.rnx", "source": "igs", "sha256": "not looked at"}]
        for name in ("recordings/a.log", "recordings/b.log", "clock/c.log"):
            content = name.encode() + pvt(1000, 3, 500) + dop(1000) + sat(1000, (0, 30, 50, True))
            (self.folder / name).parent.mkdir(exist_ok=True)
            (self.folder / name).write_bytes(content)
            self.files.append({"file": name, "source": "gpsd", "sha256": hashlib.sha256(content).hexdigest()})

    def run_main(self):
        out, self.err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(self.err):
            return measured.main(self.folder, self.files), out.getvalue()

    def test_the_whole_set_is_counted_and_the_clock_recordings_are_not_among_it(self):
        code, said = self.run_main()
        self.assertEqual(code, 0)
        self.assertIn("h 2 of 2 at", said)

    def test_a_missing_recording_is_named_and_nothing_is_counted(self):
        for name in ("recordings/b.log", "clock/c.log"):
            self.setUp()
            (self.folder / name).unlink()
            self.assertEqual(self.run_main(), (3, ""))
            self.assertIn(name, self.err.getvalue())

    def test_a_cut_recording_is_named_and_nothing_is_counted(self):
        for cut, gone in (("a", "b"), ("b", "a")):  # a wrong one weighs more than a missing one, in any order
            self.setUp()
            (self.folder / f"recordings/{gone}.log").unlink()
            path = self.folder / f"recordings/{cut}.log"
            path.write_bytes(path.read_bytes()[:-20])
            self.assertEqual(self.run_main(), (1, ""))
            self.assertIn(f"{cut}.log", self.err.getvalue())

    def test_recordings_in_which_nothing_can_be_counted(self):
        for file in self.files[1:]:
            (self.folder / file["file"]).write_bytes(b"nothing")
            file["sha256"] = hashlib.sha256(b"nothing").hexdigest()
        self.assertEqual(self.run_main()[0], 0)


if __name__ == "__main__":
    unittest.main()
