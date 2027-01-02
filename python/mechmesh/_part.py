"""What the author of a part works with."""

import hashlib
import heapq
import re
from fractions import Fraction

from . import _wire

_SECOND = 1_000_000_000

# How a request ends that no link carries: `Line::unanswered` in crates/mm-contract/src/system.rs, with the same numbers
_NOBODY_ANSWERS_PERIODS = 11
_REFUSED_AFTER_NS = 1000


class Refuse(Exception):
    """Raise it in `build` with a sentence for the user: this part cannot run like this. No run starts then."""


class CanFrame:
    """A frame that arrived from a CAN bus.

    id, extended            the identifier, and whether it has 29 bits in place of 11
    remote                  it asks for data and carries none
    data                    bytes, at most 8
    starts_ns, ends_ns      its first bit and the end of its last bit on the wire, as this port saw them. A receiver takes a frame one bit
                            before it ends, so `ends_ns` can be a little later than now
    """

    def __init__(self, item):
        self.id, self.extended, self.remote = item["id"], item["extended"], item["remote"]
        self.data = bytes.fromhex(item["data"]["data"])
        self.starts_ns, self.ends_ns = item["starts_ns"], item["ends_ns"]


class Request:
    """Another device asks this one. Call `answer` or `refuse` once, before your function returns: a device that says nothing now is silent for
    the one that asks.

    address     the address that it used
    write       bytes that it wrote
    read        how many bytes it wants. `answer` must give exactly so many
    starts_ns   when the exchange began on the wire. It goes on after now
    """

    def __init__(self, part, port, item):
        self.address, self.write, self.read = item["address"], bytes.fromhex(item["write"]["data"]), item["read"]
        self.starts_ns = item["starts_ns"]
        self._part, self._port, self._id = part, port, item["id"]
        self._turn = part._turns
        self._open = True

    def answer(self, data=b"", hold_ns=0):
        """Takes what was written, and gives these bytes. `hold_ns`: the device lets the other one wait for so long first."""
        data = _bytes(data)
        if len(data) != self.read:
            raise ValueError(f"the request reads {self.read} bytes, and the answer has {len(data)}")
        self._say("ok", data, hold_ns)

    def refuse(self, hold_ns=0):
        """Does not take a byte that was written."""
        self._say("refused_byte", b"", hold_ns)

    def _say(self, status, data, hold_ns):
        hold = Part._ns(hold_ns, "a time to hold")
        if not self._open:
            raise ValueError("this request has its answer already")
        if self._turn != self._part._turns:
            raise ValueError("this request is over. A device must answer before its function returns; `hold_ns` makes the other one wait")
        self._open = False
        self._part._give(self._port, {"response": {"id": self._id, "status": status, "data": {"data": data.hex()}, "hold_ns": hold}})


class Response:
    """How a request of this part ended.

    status      "ok", or why not: "no_address", "device_silent", "refused_byte", "bus_stuck", "queue_full"
    data        the bytes that were read. Empty if the status is not "ok"
    """

    def __init__(self, status, data=b""):
        self.status, self.data = status, data

    @property
    def ok(self):
        return self.status == "ok"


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

    now_ns      the time now. In `build` it is the moment at which this part starts: 0, or later if it was started again
    life        how often this part has started before in this run
    name        the full name in the project, "robot3/gps"
    settings    name to value: int (whole numbers, and times in ns), Decimal, str or bool. An event can change them: read them when you need them
    faults      name to value of the faults that an event has set. Empty as long as nothing is wrong
    ports       name to facts: {"class": "uart", "connected": True, "protocol": ..., "line": {"serial": {"baud": 9600, ...}}}
                After an event a port also has "plugged" (False: the plug is out) or "values" (key to the new value). "line" stays as it was at
                the start: a changed value stands only in "values"
    messages    name to {"port", "protocol", "sends"}; "sends" is the name of a message to its rate, a Decimal
    payload     what the project loaded into this part, in the form of the contract, or None
    """

    def __init__(self, start):
        self.now_ns = self._start = start["at_ns"]
        self.life = start["life"]
        self.payload = start.get("payload")
        self.name = start["name"]
        self.settings = {name: _wire.from_value(value) for name, value in start["settings"].items()}
        self.faults = {}
        self.ports = start["ports"]
        self.messages = {
            name: {**message, "sends": {what: _wire.from_value({"decimal": rate}) for what, rate in message["sends"].items()}}
            for name, message in start["messages"].items()
        }
        self._id = start["part"]
        self._seed = start["seed"]
        self._start_offset = start["start_offset_ns"]
        self._readers = {}  # (port, kind of item) to the function that gets the item
        self._changed = None
        self._turns = 0
        self._asked = 0
        self._waiting = {}  # (port, number of the request) to the function that gets its end
        self._set = set()  # those of `_waiting` whose end is set already: a plug that is pulled changes nothing for them
        self._ending = set()  # those of `_waiting` whose end the link has sent for this very moment
        self._alone = {}  # port to the moment at which the last of its requests that no link ends is over
        self._timers = []  # a heap of (time, number of the timer, timer): at one moment the older timer goes first
        self._made = 0
        self._draws = {}
        self._sent, self._outputs, self._notes = [], {}, []
        self._told = {}
        for change in start.get("changes", ()):
            self._apply(change)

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
        first = max(self.now_ns, self._start + self._start_offset)
        timer = Timer(fn, lambda k: first + k * _SECOND * exact.denominator // exact.numerator)
        self._put(first, timer)
        return timer

    # ---------------------------------------------------------------- what arrives

    def on_bytes(self, port, fn):
        """Calls `fn(data)` when bytes arrive. They come in pieces of any size: the end of a piece is **not** the end of a message."""
        self._read(port, lambda piece: fn(bytes.fromhex(piece["data"])))

    def on_message(self, port, pause_ns, fn):
        """Calls `fn(data)` for each group of bytes that ends with a quiet line of at least `pause_ns`.

        The pause is measured with the times of the bytes on the wire, never with the moments at which pieces arrive. `fn` is called a little
        after the end of the pause: only when no piece can be on its way any more that began before it.
        """
        self._read(port, _Messages(self, port, self._ns(pause_ns, "a pause"), fn).piece)

    def on_can(self, port, fn):
        """Calls `fn(frame)` for each frame that arrives from a CAN bus, with a `CanFrame`. The frames of this part itself do not come back."""
        self._read(port, lambda item: fn(CanFrame(item)), "can")

    def on_ethernet(self, port, fn):
        """Calls `fn(frame)` with the bytes of each Ethernet frame, from the destination to the end of what it carries, without the checksum."""
        self._read(port, lambda item: fn(bytes.fromhex(item["frame"]["data"])), "ethernet")

    def on_level(self, port, fn):
        """Calls `fn(level)` once whenever the pin sees something new: "high", "low" or "open" (nothing drives it).

        It makes no difference why: another device drives the wire, or the wire was cut. After a plug was put back or the power came
        back, the level is told again, also if it is the same as before, and so is a level that the other device set again. At the start of the run nobody tells it: begin with what your pin sees by itself.
        """
        self._read(port, fn, "level")

    def on_request(self, port, fn):
        """Calls `fn(request)` when another device asks this one, with a `Request`. Answer it before `fn` returns."""
        self._read(port, lambda item: fn(Request(self, port, item)), "request")

    def on_link(self, port, fn):
        """Calls `fn(up)` when the plug notices that its cable works (True) or does not work any more (False). Only plugs that can notice it, such
        as Ethernet, say so. At the start of the run it works, and nobody says so."""
        self._read(port, fn, "up")

    def on_queue_full(self, port, fn):
        """Calls `fn(count)` when the port did not take so many frames, because too many were waiting there."""
        self._read(port, lambda what: fn(what["count"]), "queue_full")

    def on_change(self, fn):
        """Calls `fn(what, name, value)` after an event of the scenario has changed this part itself. `settings`, `faults` and `ports` have the new
        value already. Without this function they change all the same.

        what "setting" or "fault"   the name of the setting or the fault, and its value
        what "plug"                 the name of the port, and whether the plug is inside. A real device often does not notice this
        what "port"                 "port.key", and the value of that port
        """
        if self._changed:
            raise ValueError("this part already has a function for changes")
        self._changed = fn

    # ---------------------------------------------------------------- what it does

    def send(self, port, data):
        """Sends bytes. On a port that is not connected they are lost, as with a real device."""
        data = _bytes(data)
        self._port(port, "serial")
        if data:
            self._give(port, {"bytes": {"data": data.hex()}})

    def send_can(self, port, id, data=b"", extended=False, remote=False, replace=False):
        """Sends one CAN frame. `replace`: throw away what still waits in this port with the same identifier."""
        data = _bytes(data)
        self._port(port, "can")
        extended, remote, replace = bool(extended), bool(remote), bool(replace)
        if isinstance(id, bool) or not isinstance(id, int) or not 0 <= id < (2**29 if extended else 2**11):
            raise ValueError(f"{id!r} is no identifier of {29 if extended else 11} bits")
        if len(data) > 8 or remote and data:
            raise ValueError(f"a frame has at most 8 bytes, and none if it is remote, not {len(data)}")
        self._give(port, {"can": {"id": id, "extended": extended, "remote": remote, "data": {"data": data.hex()}, "replace": replace}})

    def send_ethernet(self, port, frame):
        """Sends one Ethernet frame, from the destination to the end of what it carries, without the checksum."""
        frame = _bytes(frame)
        self._port(port, "ethernet")
        if len(frame) > 1514:
            raise ValueError(f"an Ethernet frame has at most 1514 bytes here, not {len(frame)}")
        self._give(port, {"ethernet": {"frame": {"data": frame.hex()}}})

    def set_level(self, port, level):
        """Drives a pin: "high", "low", or "open" for nothing. The same level again is sent again. Of two levels at one moment only the last one
        is seen."""
        self._port(port, "signal")
        if level not in ("high", "low", "open"):
            raise ValueError(f'a level is "high", "low" or "open", not {level!r}')
        self._give(port, {"level": level})

    def request(self, port, address, fn, write=b"", read=0):
        """Asks the device with this address: writes these bytes, then reads so many. Calls `fn(response)` exactly once, with a `Response`, also if
        no device answers.

        A port that is not connected, or whose plug is out, is like a bus without devices: the status is "no_address", and it comes after the time
        that such a request takes on the wire. A request that waits when the plug is pulled ends so too. One port can have one request at a time:
        a second one ends with "queue_full" after 1 us.
        """
        write = _bytes(write)
        self._port(port, "i2c")
        if not self._clock(port):
            raise ValueError(f"the port {port!r} cannot ask: only a controller with a clock can")
        for name, x, limit in [("an address of 7 bits", address, 2**7), ("a number of bytes to read", read, 2**32)]:
            if isinstance(x, bool) or not isinstance(x, int) or not 0 <= x < limit:
                raise ValueError(f"{x!r} is not {name}")
        number, self._asked = self._asked, self._asked + 1
        alone = self._alone.get(port, 0) > self.now_ns  # the port is busy until that request has ended, also if its plug is back
        busy = alone or any(key[0] == port and key not in self._set and key not in self._ending for key in self._waiting)
        self._waiting[port, number] = fn
        if not self.ports[port]["connected"] or not self.ports[port].get("plugged", True):
            if alone:
                self._end_alone(port, number, "queue_full", self.now_ns + _REFUSED_AFTER_NS)
            else:
                self._nobody_answers(port, number)
        elif busy:
            self._set.add((port, number))  # the link refuses it, and says so
        self._give(port, {"request": {"id": number, "address": address, "write": {"data": write.hex()}, "read": read}})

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
        different names do not disturb each other. A part that is started again draws other numbers. Never use Python's own `random` in a part: its numbers differ from run to run.
        """
        if not isinstance(name, str) or not re.fullmatch("[a-z0-9_]+", name):
            raise ValueError(f"{name!r} cannot name a random number. Use only a-z, 0-9 and _")
        if isinstance(below, bool) or not isinstance(below, int) or not 1 <= below <= 2**64:
            raise ValueError(f"the limit of a random number is a whole number from 1 to 2^64, not {below!r}")
        count = self._draws.get(name, 0)
        self._draws[name] = count + 1
        owner = f"component/{self.name}" + (f"#{self.life}" if self.life else "")
        text = f"mechmesh-luck-1\n{self._seed}\n{owner}\n{name}\n\n{count}"
        return int.from_bytes(hashlib.sha256(text.encode()).digest()[:8], "big") * below >> 64

    # ---------------------------------------------------------------- below: MechMesh's side. Authors do not need it

    @staticmethod
    def _ns(x, what):
        if isinstance(x, bool) or not isinstance(x, int):
            raise TypeError(f"{what} is a whole number of nanoseconds, not {x!r}. For example 5 * mechmesh.MS")
        if x < 0:
            raise ValueError(f"{what} cannot be below 0, and {x} is")
        return x

    def _port(self, port, line=None):
        """`line`: the kind of line that this needs, if the port says what it has."""
        if port not in self.ports:
            raise ValueError(f"this part has no port {port!r}. Its ports are: {', '.join(sorted(self.ports)) or 'none'}")
        has = self.ports[port].get("line")
        if line and has and line not in has:
            raise ValueError(f"the port {port!r} is of the kind {self.ports[port]['class']!r} and cannot do this")

    def _clock(self, port):
        return self.ports[port].get("line", {}).get("i2c", {}).get("clock")

    def _nobody_answers(self, port, number):
        """No link ends this request: this part does it, when a bus without devices would."""
        self._alone[port] = self.now_ns + max(1, _NOBODY_ANSWERS_PERIODS * _SECOND // self._clock(port))
        self._end_alone(port, number, "no_address", self._alone[port])

    def _end_alone(self, port, number, status, at):
        self._set.add((port, number))
        self.at(at, lambda: self._ended(port, number, Response(status)))

    def _ended(self, port, number, response):
        self._set.discard((port, number))
        fn = self._waiting.pop((port, number), None)
        if fn:
            fn(response)

    def _read(self, port, fn, kind="bytes"):
        self._port(port, {"bytes": "serial", "can": "can", "ethernet": "ethernet", "level": "signal", "request": "i2c"}.get(kind))
        if (port, kind) in self._readers:
            raise ValueError(f"the port {port!r} already has a function that reads it")
        self._readers[port, kind] = fn

    def _give(self, port, item):
        self._sent.append({"port": port, "at_ns": self.now_ns, "item": item})

    def _apply(self, change):
        """Changes what the author reads, and gives what `on_change` gets."""
        ((kind, change),) = change.items()
        if kind == "part":
            ((what, one),) = change.items()
            value = _wire.from_value(one["value"])
            (self.settings if what == "setting" else self.faults)[one["key"]] = value
            return what, one["key"], value
        port = self.ports.setdefault(change["port"], {})
        ((what, one),) = change["change"].items()
        if what == "plug":
            if not one["inside"]:
                # The link has given up what waits here, and says nothing about it. An end that is set stays
                for name, number in [key for key in self._waiting if key[0] == change["port"] and key not in self._set]:
                    self._nobody_answers(name, number)
            port["plugged"] = one["inside"]
            return "plug", change["port"], one["inside"]
        value = _wire.from_value(one["value"])
        port.setdefault("values", {})[one["key"]] = value
        return "port", f"{change['port']}.{one['key']}", value

    @staticmethod
    def _news(item):
        ((kind, one),) = item.items()
        if kind == "report":
            ((kind, one),) = one.items()
        return kind, one

    def _arrive(self, port, item):
        """One item, or what the link says by itself: for the author these are the same kind of news, and each comes once."""
        kind, one = self._news(item)
        if kind == "response":
            self._ended(port, one["id"], Response(one["status"], bytes.fromhex(one["data"]["data"]) if "data" in one else b""))
            return
        reader = self._readers.get((port, kind))
        if reader:
            reader(one)

    def _put(self, time, timer):
        self._made += 1
        heapq.heappush(self._timers, (time, self._made, timer))

    def _turn(self, now, arrivals, changes=()):
        """Everything that happens now: first what has changed, then what arrives, then the timers that are due."""
        self.now_ns = now
        self._turns += 1
        # The link has freed the port of a request that ends now, also for a function that is called before that end is told
        self._ending = {(a["port"], one["id"]) for a in arrivals for kind, one in [self._news(a["item"])] if kind == "response"}
        # All changes first: a function then sees the part as it is after this moment's events, not half of them
        for news in [self._apply(change) for change in changes]:
            if self._changed:
                self._changed(*news)
        for arrival in arrivals:
            self._arrive(arrival["port"], arrival["item"])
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


def _bytes(data):
    """Bytes of the author, as a copy."""
    try:
        return memoryview(data).tobytes()
    except TypeError:
        hint = " A text becomes bytes with text.encode()" if isinstance(data, str) else ""
        raise TypeError(f"only bytes can be sent, not {type(data).__name__}.{hint}") from None


class _Messages:
    """Puts pieces together until the line was quiet for long enough."""

    def __init__(self, part, port, pause, fn):
        self._part, self._pause, self._fn = part, pause, fn
        line = part.ports.get(port, {}).get("line", {}).get("serial", {})
        self._longest = line.get("longest_piece_ns", 0)
        self._data = bytearray()
        self._end = 0
        self._timer = None

    def piece(self, item):
        data, timing, next_by = bytes.fromhex(item["data"]), item.get("timing"), item.get("next_by_ns")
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
