"""One part from its start to its end: the connection to the engine, and the file of the author."""

import io
import os
import re
import signal
import sys
import traceback
import types
from importlib import machinery

from . import _wire
from ._part import Part, Refuse

_KEPT = 256 * 1024  # characters of an error text or a print that go to the report
_build = None
_started_by_the_engine = False


def run(build):
    """The last line of a part's file: says which function builds the part. It returns at once."""
    global _build
    if not _started_by_the_engine:
        sys.exit("This file is a part for MechMesh, and MechMesh starts it. Try: mechmesh run <the folder of the project>")
    if not callable(build):
        raise TypeError("mechmesh.run needs the function that builds the part: mechmesh.run(build)")
    if _build is not None:
        raise RuntimeError("mechmesh.run was called twice. One file is one part")
    _build = build


def main(file):
    global _started_by_the_engine
    _started_by_the_engine = True
    _end_with_the_engine()
    from_engine, to_engine = _take_the_connection()
    printed = io.BytesIO()
    sys.stdout = io.TextIOWrapper(printed, encoding="utf-8", errors="replace", newline="\n", write_through=True)
    part = None
    while (line := _wire.read(from_engine)) is not None:
        turn, message = _wire.numbered(line)

        def say(answer, turn=turn):
            _wire.write(to_engine, {"turn": turn, "message": answer})

        start = message.get("start") if isinstance(message, dict) else None
        if isinstance(start, dict) and start.get("contract") != _wire.CONTRACT:
            # Before the check of the fields: another contract has other fields
            why = f"the engine speaks contract {start.get('contract')}, and this Python helper {_wire.CONTRACT}. They must come from one MechMesh"
            say({"refuse": {"part": start.get("part"), "reason": why}})
            return
        _wire.check_to_part(message)
        ((kind, said),) = message.items()
        if kind == "stop":
            say({"stopped": {"part": said["part"]}})
            return
        now = said["at_ns"] if kind == "start" else said["time_ns"]
        try:
            if kind == "start":
                part = Part(said)
                _load(file)(part)
                part._turn(now, ())
            else:
                part._turn(now, said["arrivals"], said.get("changes", ()))
            answer = {"done": part._done(_lines(printed))}
            last = False
        except BaseException as e:  # also SystemExit: a part that ends itself has crashed
            last = True
            if kind == "start" and isinstance(e, Refuse):
                answer = {"refuse": {"part": said["part"], "reason": _plain(str(e))}}
            else:
                answer = _error(said["part"], now, _kind(type(e)), _story(e, _lines(printed)))
        try:
            say(answer)
        except _wire.TooLong as e:
            last = True
            say(_error(said["part"], now, "broke-contract", f"what this part sent, printed and put out in one moment is too much: {e}"))
        if last:
            return


def _error(part, now, kind, text):
    return {"done": {"part": part, "sent": [], "next": "only_on_arrival", "outputs": [], "text": [], "notes": [], "error": {"at_ns": now, "kind": kind, "text": text}}}


def _kind(error):
    """The name of an exception for the recording: the class's own name, with `_` for every other character, cut at 64."""
    name = re.sub("[^A-Za-z0-9_]", "_", error.__name__)[:64] or "_"
    return name + "_" if name in ("panic", "ended") else name  # these two are words of the engine


def _story(error, printed):
    text = "".join(traceback.format_exception(error))[-_KEPT:]
    if printed:
        text += "\nIt printed in this moment:\n" + "\n".join(printed)[-_KEPT:]
    return _plain(text)


def _plain(text):
    return text.encode(errors="replace").decode()


def _lines(printed):
    """What was printed since the last time, line by line."""
    text = printed.getvalue().decode(errors="replace")
    printed.seek(0)
    printed.truncate()
    return text.removesuffix("\n").split("\n") if text else []


# ---------------------------------------------------------------- the process


def _end_with_the_engine():
    """Linux ends this process when the engine is gone, also in the middle of an endless loop."""
    engine = os.environ.pop("MECHMESH_PARENT", None)
    if engine is None:
        sys.exit("only MechMesh itself starts a part this way")
    if sys.platform != "linux":
        return
    import ctypes

    libc = ctypes.CDLL(None, use_errno=True)
    pr_set_pdeathsig = 1  # linux/prctl.h
    if libc.prctl(pr_set_pdeathsig, *(ctypes.c_ulong(x) for x in (signal.SIGKILL, 0, 0, 0))) != 0:
        sys.exit(f"Linux does not end this part with the engine: {os.strerror(ctypes.get_errno())}")
    if os.getppid() != int(engine):
        # The engine ended before the line above, or `python3` is a script that starts the real one and stays in between
        sys.exit("this part was not started by MechMesh itself. Is your python3 a script around Python? Name the real one with MECHMESH_PYTHON")


def _take_the_connection():
    """Keeps the two pipes to the engine for this package alone.

    Whatever writes to standard output below Python, for example a library in C, writes to standard error from now on. Whatever reads
    standard input finds its end. A process that the part starts gets none of the two pipes.
    """
    from_engine, to_engine = os.dup(0), os.dup(1)
    nothing = os.open(os.devnull, os.O_RDONLY)
    os.dup2(nothing, 0)
    os.close(nothing)
    os.dup2(2, 1)
    if hasattr(os, "register_at_fork"):
        os.register_at_fork(after_in_child=lambda: (os.close(from_engine), os.close(to_engine)))
    return os.fdopen(from_engine, "rb"), os.fdopen(to_engine, "wb")


# ---------------------------------------------------------------- the author's file


class _FromSource(machinery.SourceFileLoader):
    """Loads a module from its source and never from `__pycache__`: that is not in the fingerprint of the code, so nobody would see what
    runs from there."""

    def get_code(self, fullname):
        path = self.get_filename(fullname)
        return self.source_to_code(self.get_data(path), path)


def _load(file):
    """Runs the author's file as the main program, and gives the function that it handed to `run`."""
    folder = os.path.dirname(file)
    find = machinery.FileFinder.path_hook((machinery.ExtensionFileLoader, machinery.EXTENSION_SUFFIXES), (_FromSource, machinery.SOURCE_SUFFIXES))

    def only_here(path):
        real = os.path.realpath(path)
        if real != folder and not real.startswith(os.path.join(folder, "")):
            raise ImportError
        return find(path)

    sys.path_hooks.insert(0, only_here)
    sys.path_importer_cache.clear()
    sys.path[0] = folder  # in place of the folder of this package, which is loaded already
    sys.argv = [file]
    module = types.ModuleType("__main__")
    module.__file__ = file
    sys.modules["__main__"] = module
    with open(file, "rb") as source:
        code = compile(source.read(), file, "exec", dont_inherit=True)
    exec(code, module.__dict__)
    if _build is None:
        raise Refuse(f"{os.path.basename(file)} does not say which function builds the part. Its last line must be: mechmesh.run(build)")
    return _build
