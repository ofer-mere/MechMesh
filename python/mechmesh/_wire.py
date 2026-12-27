"""The written form of messages: 4 bytes of length, lowest first, and that many bytes of JSON.

This is the only place on this side that knows the form. crates/mm-host/src/wire.rs is the other side, and
proto/contract.schema.json describes it. Fields that are not known are refused, as on the other side.
"""

import json
import math
import operator
import re
from decimal import Decimal

CONTRACT = 1
LONGEST = 16 * 1024 * 1024
LARGEST_WHOLE = 2**53


class NotAMessage(ValueError):
    """Something came that is not a message of the contract."""


class TooLong(ValueError):
    """A message has more than LONGEST bytes."""


# ---------------------------------------------------------------- bytes


def read(stream):
    """The next message as Python data, not checked yet. None: the engine is gone."""
    length = stream.read(4)
    if not length:
        return None
    if len(length) == 4:
        size = int.from_bytes(length, "little")
        if size > LONGEST:
            raise TooLong(f"a message has {size} bytes, and at most {LONGEST} are allowed")
        body = stream.read(size)
        if len(body) == size:
            return parse(body)
    raise NotAMessage("the connection ended in the middle of a message")


def write(stream, message):
    """Writes one message completely. TooLong is raised before anything is written."""
    body = json.dumps(message, ensure_ascii=False, allow_nan=False, separators=(",", ":")).encode()
    if len(body) > LONGEST:
        raise TooLong(f"a message has {len(body)} bytes, and at most {LONGEST} are allowed")
    stream.write(len(body).to_bytes(4, "little") + body)
    stream.flush()


def parse(body):
    """JSON to Python data. A name that is given twice and a number that is not whole are refused."""

    def once(pairs):
        found = dict(pairs)
        if len(found) != len(pairs):
            raise NotAMessage("a name is given twice")
        return found

    def not_whole(text):
        raise NotAMessage(f"{text} is not a whole number, written with digits only")

    try:
        return json.loads(body.decode(), object_pairs_hook=once, parse_float=not_whole, parse_constant=not_whole)
    except (UnicodeDecodeError, json.JSONDecodeError, RecursionError) as e:
        raise NotAMessage(f"this is not JSON: {e}") from None


# ---------------------------------------------------------------- the shape of a message


def _whole(low, high):
    def check(x):
        if type(x) is not int or not low <= x <= high:
            raise NotAMessage(f"{x!r:.80} is not a whole number from {low} to {high}")

    return check


def _text(pattern=".*"):
    form = re.compile(pattern, re.DOTALL)

    def check(x):
        if type(x) is not str or not form.fullmatch(x):
            raise NotAMessage(f"{x!r:.80} does not have the form {pattern}")

    return check


def _switch(x):
    if type(x) is not bool:
        raise NotAMessage(f"{x!r:.80} is neither true nor false")


def _word(*words):
    return _text("|".join(words))


def _list(entry):
    def check(x):
        if type(x) is not list:
            raise NotAMessage(f"{x!r:.80} is not a list")
        for one in x:
            entry(one)

    return check


def _table(entry):
    def check(x):
        if type(x) is not dict:
            raise NotAMessage(f"{x!r:.80} is not an object")
        for one in x.values():
            entry(one)

    return check


def _object(may_be_missing=(), **fields):
    needed = fields.keys() - set(may_be_missing)

    def check(x):
        if type(x) is not dict:
            raise NotAMessage(f"{x!r:.80} is not an object")
        if missing := needed - x.keys():
            raise NotAMessage(f"these fields are missing: {', '.join(sorted(missing))}")
        if unknown := x.keys() - fields.keys():
            raise NotAMessage(f"these fields are not known: {', '.join(sorted(unknown))}")
        for name, one in x.items():
            fields[name](one)

    return check


def _one_of(**kinds):
    def check(x):
        if type(x) is not dict or len(x) != 1 or not x.keys() <= kinds.keys():
            raise NotAMessage(f"{x!r:.80} must be an object with exactly one of: {', '.join(kinds)}")
        for name, one in x.items():
            kinds[name](one)

    return check


def _next(x):
    if x != "only_on_arrival":
        _one_of(wake_ns=_NS)(x)


NUMBER = r"-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][-+]?[0-9]+)?"
_NS = _COUNT = _whole(0, LARGEST_WHOLE)
_U32 = _whole(0, 2**32 - 1)
_NUMBER = _text(NUMBER)
_ANY = _text()
_HEX = _text("([0-9a-f]{2})*")
_BAUD = _whole(1, 10**9)
_VALUE = _one_of(whole=_whole(-LARGEST_WHOLE, LARGEST_WHOLE), decimal=_NUMBER, number=_NUMBER, text=_ANY, switch=_switch)
_TIMING = _object(run_ns=_NS, first=_COUNT, half_bits=_whole(1, 2**32 - 1), baud=_BAUD)
_ITEM = _one_of(bytes=_object(("timing", "next_by_ns"), data=_HEX, timing=_TIMING, next_by_ns=_NS))
_OFFER = _one_of(bytes=_object(data=_HEX))
_SERIAL = _object(baud=_BAUD, data_bits=_whole(5, 9), parity=_word("none", "even", "odd"), half_stop_bits=_whole(2, 4), longest_piece_ns=_COUNT)
_PORT = _object(("protocol", "line"), **{"class": _ANY}, protocol=_ANY, connected=_switch, line=_one_of(serial=_SERIAL))
_MESSAGE = _object(port=_ANY, protocol=_ANY, sends=_table(_NUMBER))
_TIMED_TEXT = _object(at_ns=_NS, text=_ANY)

_TO_PART = _one_of(
    start=_object(
        contract=_U32, part=_U32, name=_ANY, behaviour=_ANY, seed=_text("0|[1-9][0-9]*"), settings=_table(_VALUE), ports=_table(_PORT),
        messages=_table(_MESSAGE), start_offset_ns=_NS, until_ns=_NS, echo=_table(_COUNT),
    ),
    advance=_object(part=_U32, time_ns=_NS, arrivals=_list(_object(port=_ANY, item=_ITEM)), until_ns=_NS, echo=_table(_COUNT)),
    stop=_object(part=_U32, reason=_word("finished", "stopped", "failed")),
)  # fmt: skip
_FROM_PART = _one_of(
    done=_object(
        ("error",), part=_U32, sent=_list(_object(port=_ANY, at_ns=_NS, item=_OFFER)), next=_next,
        outputs=_list(_object(at_ns=_NS, name=_ANY, value=_VALUE)), text=_list(_TIMED_TEXT), notes=_list(_TIMED_TEXT),
        error=_object(at_ns=_NS, kind=_text("[A-Za-z0-9_]{1,64}|broke-contract"), text=_ANY),
    ),
    refuse=_object(part=_U32, reason=_ANY),
    stopped=_object(part=_U32),
)  # fmt: skip


_NUMBERED = _object(turn=_COUNT, message=lambda x: None)


def numbered(line):
    """The number and the message of what came through the pipe. The answer goes back with the same number."""
    _NUMBERED(line)
    return line["turn"], line["message"]


def check_to_part(message):
    """Refuses with NotAMessage what the engine may not say."""
    _TO_PART(message)


def check_from_part(message):
    """Refuses with NotAMessage what a part may not say. Only the tests need it: this package makes these messages itself."""
    _FROM_PART(message)
    done = message.get("done", {})
    for output in done.get("outputs", ()):
        if "number" in output["value"]:
            from_value(output["value"])
    if "error" in done and (done["sent"] or done["outputs"] or done["text"] or done["notes"] or done["next"] != "only_on_arrival"):
        raise NotAMessage("an answer with an error must carry nothing else")


# ---------------------------------------------------------------- values


def number_text(x):
    """A finite float in the one form of the contract, which is that of Rust: 1e-7, 1e22, 1.0, -0.0."""
    if not math.isfinite(x):
        raise ValueError(f"{x} is not a number that can be recorded. An output must be finite")
    text = float.__repr__(x)  # the shortest text that reads back to the same number. A subclass could have its own
    digits, e, power = text.partition("e")
    return f"{digits}e{int(power)}" if e else text


def from_value(value):
    """A value of a message as Python has it: int, Decimal, float, str or bool."""
    ((kind, x),) = value.items()
    if kind == "decimal":
        return Decimal(x)
    if kind == "number":
        x = float(x)
        if not math.isfinite(x):
            raise NotAMessage("a number is too large")
    return x


def to_value(x):
    """A Python value as a value of a message."""
    if isinstance(x, bool):  # first: a bool is an int too
        return {"switch": x}
    if isinstance(x, str):
        x.encode()  # half a character pair cannot be written, and this error says so
        return {"text": str.__str__(x)}
    if isinstance(x, float):
        return {"number": number_text(x)}
    if isinstance(x, Decimal):
        return {"decimal": _decimal_text(x)}
    try:
        whole = operator.index(x)  # int, and the whole numbers of other packages
    except TypeError:
        raise TypeError(f"a value must be a whole number, a float, a Decimal, a text or a bool, not {type(x).__name__}") from None
    if abs(whole) > LARGEST_WHOLE:
        raise ValueError(f"the whole number {whole} is beyond 2^53, and not every program can read it exactly. Use a text")
    return {"whole": whole}


def _decimal_text(x):
    if not x.is_finite():
        raise ValueError(f"{x} is not a number that can be recorded. An output must be finite")
    sign, digits, power = x.as_tuple()
    digits = "".join(map(str, digits)).lstrip("0")
    while digits.endswith("0"):
        digits, power = digits[:-1], power + 1
    if not digits:
        return "0"
    if power < -28 or len(digits) + max(power, 0) > 28:
        raise ValueError(f"{x} has more than 28 digits and cannot be kept exactly")
    return ("-" if sign else "") + format(Decimal((0, tuple(map(int, digits)), power)), "f")
