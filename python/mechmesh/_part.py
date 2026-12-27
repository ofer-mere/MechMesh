"""What the author of a part works with."""

import hashlib
import heapq
import re
from fractions import Fraction

from . import _wire

_SECOND = 1_000_000_000


class Refuse(Exception):
    """Raise it in `build` with a sentence for the user: this part cannot run like this. No run starts then."""


class Timer:
    """Something that will happen. `cancel()` stops it, also a rhythm."""

    def __init__(self, fn, beat=None):
        self._fn = fn
        self._beat = beat  # None, or a function from the number of a beat to its time
        self._count = 0
        self._on = True

    def cancel(self):
        self._on = False


class Part:
    """One part in a run. MechMesh makes it and gives it to `build(part)`.

    All times are whole nanoseconds of simulated time, counted from the start of the run.

    now_ns      the time now
    name        the full name in the project, "robot3/gps"
    settings    name to value: int (whole numbers, and times in ns), Decimal, str or bool
    ports       name to facts: {"class": "uart", "connected": True, "protocol": ..., "line": {"serial": {"baud": 9600, ...}}}
    messages    name to {"port", "protocol", "sends"}; "sends" is the name of a message to its rate, a Decimal
    """

    def __init__(self, start):
        self.now_ns = 0
        self.name = start["name"]
        self.settings = {name: _wire.from_value(value) for name, value in start["settings"].items()}
        self.ports = start["ports"]
        self.messages = {
            name: {**message, "sends": {what: _wire.from_value({"decimal": rate}) for what, rate in message["sends"].items()}}
            for name, message in start["messages"].items()
        }
        self._id = start["part"]
        self._seed = start["seed"]
        self._start_offset = start["start_offset_ns"]
        self._readers = {}
        self._timers = []  # a heap of (time, number of the timer, timer): at one moment the older timer goes first
        self._made = 0
        self._draws = {}
        self._sent, self._outputs, self._notes = [], {}, []
        self._told = {}

    # ---------------------------------------------------------------- time

    def at(self, time_ns, fn):
        """Calls `fn()` at this moment. Now is allowed: `fn` is then called at the end of this turn."""
        self._ns(time_ns, "a time")
        if time_ns < self.now_ns:
            raise ValueError(f"{time_ns} ns is in the past. It is {self.now_ns} ns")
        timer = Timer(fn)
        self._put(time_ns, timer)
        return timer

    def after(self, delay_ns, fn):
        """Calls `fn()` this many nanoseconds from now."""
        return self.at(self.now_ns + self._ns(delay_ns, "a delay"), fn)

    def every(self, rate, fn):
        """Calls `fn()` `rate` times a second.

        `rate` is an int, a Decimal or a float above 0. The first call comes at the start offset of the part, or now if that is over. Call
        number k, counted from 0, comes at floor(k * 10^9 / rate) ns after the first one. So nothing is added up, and no error grows.
        """
        exact = Fraction(repr(float(rate)) if isinstance(rate, float) else rate)
        if exact <= 0:
            raise ValueError(f"a rate of {rate} Hz never happens. It must be above 0")
        if exact > _SECOND:
            raise ValueError(f"a rate of {rate} Hz is too fast. At most {_SECOND} Hz can be simulated")
        first = max(self.now_ns, self._start_offset)
        timer = Timer(fn, lambda k: first + k * _SECOND * exact.denominator // exact.numerator)
        self._put(first, timer)
        return timer

    # ---------------------------------------------------------------- what arrives

    def on_bytes(self, port, fn):
        """Calls `fn(data)` when bytes arrive. They come in pieces of any size: the end of a piece is **not** the end of a message."""
        self._read(port, lambda data, timing, next_by: fn(data))

    def on_message(self, port, pause_ns, fn):
        """Calls `fn(data)` for each group of bytes that ends with a quiet line of at least `pause_ns`.

        The pause is measured with the times of the bytes on the wire, never with the moments at which pieces arrive. `fn` is called a little
        after the end of the pause: only when no piece can be on its way any more that began before it.
        """
        self._read(port, _Messages(self, port, self._ns(pause_ns, "a pause"), fn).piece)

    # ---------------------------------------------------------------- what it does

    def send(self, port, data):
        """Sends bytes. On a port that is not connected they are lost, as with a real device."""
        self._port(port)
        try:
            data = memoryview(data).tobytes()
        except TypeError:
            hint = ' A text becomes bytes with text.encode()' if isinstance(data, str) else ""
            raise TypeError(f"only bytes can be sent, not {type(data).__name__}.{hint}") from None
        if data:
            self._sent.append({"port": port, "at_ns": self.now_ns, "item": {"bytes": {"data": data.hex()}}})

    def output(self, name, value):
        """Sets an output that the definition lists under `outputs:`. It is recorded when it differs from the last time."""
        if not isinstance(name, str):
            raise TypeError(f"the name of an output is a text, not {type(name).__name__}")
        _wire.to_value(name)  # a name that cannot be written is found here, in the author's line
        self._outputs[name] = _wire.to_value(value)

    def note(self, text):
        """Writes a line into the recording."""
        self._notes.append(_wire.to_value(str(text))["text"])

    def random(self, name, below=2**64):
        """The next random whole number from 0 to `below` - 1 of the draw `name`, for example "noise".

        It is computed from the project's seed, the name of the part, `name` and a count. So it is the same in every run, and two draws with
        different names do not disturb each other. Never use Python's own `random` in a part: its numbers differ from run to run.
        """
        if not isinstance(name, str) or not re.fullmatch("[a-z0-9_]+", name):
            raise ValueError(f"{name!r} cannot name a random number. Use only a-z, 0-9 and _")
        if isinstance(below, bool) or not isinstance(below, int) or not 1 <= below <= 2**64:
            raise ValueError(f"the limit of a random number is a whole number from 1 to 2^64, not {below!r}")
        count = self._draws.get(name, 0)
        self._draws[name] = count + 1
        text = f"mechmesh-luck-1\n{self._seed}\ncomponent/{self.name}\n{name}\n\n{count}"
        return int.from_bytes(hashlib.sha256(text.encode()).digest()[:8], "big") * below >> 64

    # ---------------------------------------------------------------- below: MechMesh's side. Authors do not need it

    @staticmethod
    def _ns(x, what):
        if isinstance(x, bool) or not isinstance(x, int):
            raise TypeError(f"{what} is a whole number of nanoseconds, not {x!r}. For example 5 * mechmesh.MS")
        if x < 0:
            raise ValueError(f"{what} cannot be below 0, and {x} is")
        return x

    def _port(self, port):
        if port not in self.ports:
            raise ValueError(f"this part has no port {port!r}. Its ports are: {', '.join(sorted(self.ports)) or 'none'}")

    def _read(self, port, piece):
        self._port(port)
        if port in self._readers:
            raise ValueError(f"the port {port!r} already has a function that reads it")
        self._readers[port] = piece

    def _put(self, time, timer):
        self._made += 1
        heapq.heappush(self._timers, (time, self._made, timer))

    def _turn(self, now, arrivals):
        """Everything that happens now: first what arrives, then the timers that are due."""
        self.now_ns = now
        for arrival in arrivals:
            reader = self._readers.get(arrival["port"])
            if reader:
                piece = arrival["item"]["bytes"]
                reader(bytes.fromhex(piece["data"]), piece.get("timing"), piece.get("next_by_ns"))
        while self._timers and self._timers[0][0] <= now:
            _, number, timer = heapq.heappop(self._timers)
            if timer._on:
                if timer._beat:
                    timer._count += 1
                    heapq.heappush(self._timers, (timer._beat(timer._count), number, timer))
                timer._fn()

    def _done(self, printed):
        """The answer after a turn."""
        now = self.now_ns
        while self._timers and not self._timers[0][2]._on:
            heapq.heappop(self._timers)
        wake = self._timers[0][0] if self._timers else None
        changed = {name: value for name, value in self._outputs.items() if self._told.get(name) != value}
        self._told.update(changed)
        done = {
            "part": self._id,
            "sent": self._sent,
            # A moment beyond the largest one is in no run
            "next": "only_on_arrival" if wake is None or wake > _wire.LARGEST_WHOLE else {"wake_ns": wake},
            "outputs": [{"at_ns": now, "name": name, "value": value} for name, value in changed.items()],
            "text": [{"at_ns": now, "text": line} for line in printed],
            "notes": [{"at_ns": now, "text": line} for line in self._notes],
        }
        self._sent, self._outputs, self._notes = [], {}, []
        return done


class _Messages:
    """Puts pieces together until the line was quiet for long enough."""

    def __init__(self, part, port, pause, fn):
        self._part, self._pause, self._fn = part, pause, fn
        line = part.ports.get(port, {}).get("line", {}).get("serial", {})
        self._longest = line.get("longest_piece_ns", 0)
        self._data = bytearray()
        self._end = 0
        self._timer = None

    def piece(self, data, timing, next_by):
        start = end = self._part.now_ns
        longest = self._longest
        if timing:
            # Byte n of a run starts at run_ns + floor(n * half_bits * 10^9 / (2 * baud))
            def byte(n):
                return timing["run_ns"] + n * timing["half_bits"] * (_SECOND // 2) // timing["baud"]

            start, end = byte(timing["first"]), byte(timing["first"] + len(data))
            longest = max(longest, byte(1) - byte(0) + 1)  # a piece holds at least one byte, however short the limit is
        if self._timer:
            self._timer.cancel()
        if self._data and start - self._end >= self._pause:
            self._give()
        self._data += data
        self._end = end
        # A piece that began before the end of the pause can still be on the wire. It lasts at most `longest`
        quiet = max(end, next_by or 0) + self._pause + longest
        self._timer = self._part.at(max(quiet, self._part.now_ns), self._give)

    def _give(self):
        self._timer = None
        data, self._data = bytes(self._data), bytearray()
        if data:
            self._fn(data)
