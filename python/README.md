# Parts written in Python

A part is something on your map that does something: a sensor, a reader, a motor drive. This folder holds the small package `mechmesh`, which a Python file needs to be such a part. It uses only Python's own library, and needs Python 3.10 or newer and Linux.

This is for **parts**. Your robot's own programs need none of this: they run unchanged.

## The smallest part

```python
import mechmesh

def build(part):
    def beat():
        part.send("uart", part.settings["line"].encode() + b"\n")
    part.every(part.settings["rate"], beat)

mechmesh.run(build)
```

`build` is called once, when the part starts: at time 0, and again in a new process if an event of the scenario restarts the part. It says what the part does at which moment, and then returns. A complete example with its definition file and its library is in `examples/first-run-python`.

In the library's `library.yaml` you name the behaviour and its file, and in the part's definition you use the name:

```yaml
behaviours:
  read-lines: { launch: python3 behaviours/read_lines.py }   # exactly this form: python3, a space, a file of this library
```

## Three rules

1. **Do not wait.** There is no `time.sleep` and no loop that waits. Say when something shall happen, and return. While your function runs, simulated time stands still. A function that takes longer than the limit of the project (30 seconds if it says nothing) ends the run.
2. **Take the time from `part.now_ns`, never from `time` or `datetime`.** They show your PC's clock, so every run would be different.
3. **Take random numbers from `part.random`, never from `random`, `secrets` or `uuid`.** Same reason.

## What a part can do

All times are whole nanoseconds of simulated time. `mechmesh.US`, `mechmesh.MS` and `mechmesh.SECOND` help: `5 * mechmesh.MS`.

| Call | What it does |
|---|---|
| `part.now_ns` | The time now |
| `part.name`, `part.settings`, `part.ports`, `part.messages` | What the project says about this part. A time is in ns, any other number with a unit is a `Decimal` |
| `part.at(time_ns, fn)`, `part.after(delay_ns, fn)` | Call `fn()` once, later |
| `part.every(rate, fn)` | Call `fn()` `rate` times a second. No error adds up |
| `part.on_bytes(port, fn)` | Call `fn(data)` when bytes arrive |
| `part.on_message(port, pause_ns, fn)` | Call `fn(data)` for bytes that are followed by a pause, for protocols that end a message this way |
| `part.send(port, data)` | Send bytes |
| `part.send_can(port, id, data, extended, remote, replace)`, `part.on_can(port, fn)` | Send a CAN frame; call `fn(frame)` for each that arrives, with `frame.id`, `frame.data` and more |
| `part.send_ethernet(port, frame)`, `part.on_ethernet(port, fn)` | The same for Ethernet frames, as bytes without the checksum |
| `part.set_level(port, level)`, `part.on_level(port, fn)` | Drive a pin; call `fn(level)` when the pin sees something new: `"high"`, `"low"` or `"open"` |
| `part.request(port, address, fn, write, read)` | Ask a device on an I2C bus. `fn(response)` is called once, with `response.status` and `response.data`, also if nobody answers or the port is not connected |
| `part.on_request(port, fn)` | Be such a device: call `request.answer(data)` or `request.refuse()` before `fn` returns |
| `part.on_link(port, fn)`, `part.on_queue_full(port, fn)` | What the plug itself notices: the cable works or not, frames that the port did not take |
| `part.on_change(fn)` | Call `fn(what, name, value)` when an event changed a setting, a fault, a plug or a value of a port |
| `part.faults`, `part.life`, `part.payload` | The faults that are set now; how often this part has started before; what the project loaded into it |
| `part.output(name, value)` | Set an output that the definition lists. Whole number, float, `Decimal`, text or bool |
| `part.note(text)`, `print(...)` | A line in the recording |
| `part.random(name, below)` | A whole number from 0 to `below` - 1. Give each use its own name |
| `raise mechmesh.Refuse("...")` | Only in `build`: this part cannot run like this. The user reads your sentence |

`at`, `after` and `every` give back a timer with `cancel()`.

## Good to know

- **A test that is a program reads the recording,** and knows what it holds: the outputs of the parts, what went over each link, and the counters at the end. An output of a link, such as the load of a bus, is not in it: look at that with a test in the project file.
- **Only `print` and `part.note` reach the recording.** What goes to standard error (`logging`, `warnings`) is kept only for the report of a crash.
- A set of texts has the same order in every run. A set of your own objects has not: sort it before you use it. The part's folder, `id()` and `os.getpid()` differ from run to run too.
- **Bytes arrive in pieces of any size.** The end of a piece is not the end of a message. Collect them until your message is complete.
- At one moment, changes come first, then arrivals, then timers in the order in which they were made.
- **One port can have one request at a time.** Ask again when `fn(response)` was called.
- **A CAN frame can arrive a little before its own `ends_ns`:** a receiver takes it as valid one bit before its last bit is over.
- **An event can change a setting.** Read `part.settings` when you need a value, and keep no copy of it.
- **A part that lost its power or was restarted begins anew**, in a new process, and remembers nothing. `part.now_ns` is then not 0.
- An exception ends the run, and the report shows where it was. Catch what you can handle.
- The part runs in an empty folder of its own, not in the folder of its code. For a file beside the code, use `os.path.dirname(__file__)`.
- Only a few environment variables reach the part, and `PYTHONPATH` is not one of them. Packages that are installed for `python3` can be imported.
- Do not start other programs or threads that outlive a function: their speed would be in your results. When the part ends, MechMesh ends every program that it has started, too. One that leaves its process group on purpose (`start_new_session=True`, `setsid`) is not caught in this version.
- A float is written with all its digits. `nan` and `inf` are refused, and so are whole numbers beyond 2^53.

## Before it runs

Code from a project can do on your PC what you can do. So MechMesh shows what would start, and starts nothing before you say yes. A new or changed `launch` line asks again. **A changed Python file does not ask again**; the recording holds a fingerprint of the code, so you can see that it changed.

## Tests

```
cd python && python3 -m unittest discover -s tests -t .
```

The tests with the real engine side are in `crates/mm-host/tests/children.rs`.
