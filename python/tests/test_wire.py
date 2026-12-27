"""The written form of messages, with the samples that Rust and the schemas are tested with too."""

import io
import json
import os
import struct
import subprocess
import sys
import unittest
from decimal import Decimal
from pathlib import Path

from mechmesh import _run, _wire

ALL = Path(__file__).parents[2] / "proto/samples"
SAMPLES = ALL / "m1"


def files(folder):
    """Those of milestone 1 and of milestone 3."""
    found = [sorted((ALL / of / folder).glob("*.json")) for of in ("m1", "m3")]
    assert all(found), folder
    return found[0] + found[1]


class Samples(unittest.TestCase):
    CHECKS = {"to-part": _wire.check_to_part, "from-part": _wire.check_from_part}

    def test_good_ones_are_read_and_written_as_the_same_data(self):
        for side, check in self.CHECKS.items():
            for file in files(f"contract/{side}/good"):
                with self.subTest(file.name):
                    message = _wire.parse(file.read_bytes())
                    check(message)
                    pipe = io.BytesIO()
                    _wire.write(pipe, message)
                    pipe.seek(0)
                    self.assertEqual(_wire.read(pipe), json.loads(file.read_text(encoding="utf-8")))
                    self.assertIsNone(_wire.read(pipe))

    def test_bad_ones_are_refused(self):
        for side, check in self.CHECKS.items():
            for file in files(f"contract/{side}/bad"):
                with self.subTest(file.name), self.assertRaises(_wire.NotAMessage) as refused:
                    check(_wire.parse(file.read_bytes()))
                if os.environ.get("SHOW_REASONS"):
                    print(f"{side}/{file.name}: {refused.exception}")

    def test_the_envelope(self):
        for side, check in self.CHECKS.items():
            for file in sorted((ALL / f"m3/contract/{side}-line").glob("*/*.json")):
                line = _wire.parse(file.read_bytes())
                with self.subTest(file.name):
                    if file.parent.name == "good":
                        number, message = _wire.numbered(line)
                        check(message)
                        self.assertEqual({"turn": number, "message": message}, line)
                    else:
                        with self.assertRaises(_wire.NotAMessage):
                            check(_wire.numbered(line)[1])

    def test_names_of_exceptions(self):
        for pair in json.loads((SAMPLES / "exception-names.json").read_text(encoding="utf-8")):
            self.assertEqual(_run._kind(type(pair["class"], (Exception,), {})), pair["kind"])
        self.assertEqual(_run._kind(type("", (Exception,), {})), "_")
        for name in ("panic", "ended"):
            self.assertEqual(_run._kind(type(name, (Exception,), {})), name + "_", "the engine's own words")

    def test_a_script_around_python_is_named(self):
        program = Path(__file__).parents[1] / "run_part.py"
        done = subprocess.run([sys.executable, "-B", program, "x.py"], env={"MECHMESH_PARENT": "1"}, input=b"", capture_output=True)
        self.assertEqual(done.returncode, 1)
        self.assertIn(b"MECHMESH_PYTHON", done.stderr)


class Numbers(unittest.TestCase):
    NUMBERS = json.loads((SAMPLES / "numbers.json").read_text(encoding="utf-8"))

    def test_written_as_rust_writes_them(self):
        for one in self.NUMBERS["written"]:
            x = struct.unpack(">d", bytes.fromhex(one["bits"]))[0]
            self.assertEqual(_wire.number_text(x), one["text"])
            back = _wire.from_value({"number": one["text"]})
            self.assertEqual(struct.pack(">d", back).hex(), one["bits"])

    def test_read(self):
        for one in self.NUMBERS["read"]:
            _wire._NUMBER(one["text"])
            self.assertEqual(_wire.number_text(_wire.from_value({"number": one["text"]})), one["written"])
        for text in self.NUMBERS["refused_by_form"]:
            with self.subTest(text), self.assertRaises(_wire.NotAMessage):
                _wire._NUMBER(text)
        for text in self.NUMBERS["refused_as_not_finite"]:
            with self.subTest(text), self.assertRaises(_wire.NotAMessage):
                _wire.from_value({"number": text})

    def test_values(self):
        class Own(float):
            def __repr__(self):
                return "something else"

        for x, value in [
            (True, {"switch": True}),
            (1, {"whole": 1}),
            (-(2**53), {"whole": -(2**53)}),
            (1.0, {"number": "1.0"}),
            (Own(0.5), {"number": "0.5"}),
            ("ä\n", {"text": "ä\n"}),
            (Decimal("0.050"), {"decimal": "0.05"}),
            (Decimal("-1.5E+3"), {"decimal": "-1500"}),
            (Decimal("-0.0"), {"decimal": "0"}),
            (Decimal("1E-28"), {"decimal": "0." + "0" * 27 + "1"}),
        ]:
            self.assertEqual(_wire.to_value(x), value)
            _wire._VALUE(value)
            self.assertEqual(_wire.from_value(value), x)
            self.assertIs(type(_wire.from_value(value)), float if isinstance(x, Own) else type(x))
        for x in [float("nan"), float("inf"), -float("inf"), 2**53 + 1, Decimal("NaN"), Decimal("1E-29"), Decimal("1E+28"), "\ud800"]:
            with self.subTest(x), self.assertRaises(ValueError):
                _wire.to_value(x)
        for x in [None, b"x", [1], 1j]:
            with self.subTest(x), self.assertRaises(TypeError):
                _wire.to_value(x)


class Pipe(unittest.TestCase):
    def read(self, data):
        return _wire.read(io.BytesIO(data))

    def test_what_is_no_message(self):
        good = b"\x02\0\0\0{}"
        self.assertEqual(self.read(good), {})
        for end in range(1, len(good)):
            with self.assertRaises(_wire.NotAMessage):
                self.read(good[:end])
        for body in [b"", b"x", b"\xff", b'{"a": 1, "a": 2}', b"[1.0]", b"[1e3]", b"[NaN]", b"[" * 100000]:
            with self.subTest(body[:20]), self.assertRaises(_wire.NotAMessage):
                self.read(len(body).to_bytes(4, "little") + body)

    def test_the_longest_message(self):
        with self.assertRaises(_wire.TooLong):
            self.read(b"\1\0\0\1")
        pipe = io.BytesIO()
        _wire.write(pipe, "x" * (_wire.LONGEST - 2))
        written = pipe.tell()
        with self.assertRaises(_wire.TooLong):
            _wire.write(pipe, "x" * (_wire.LONGEST - 1))
        self.assertEqual(pipe.tell(), written, "nothing of it was written")
