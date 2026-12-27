"""MechMesh: parts written in Python.

    import mechmesh

    def build(part):
        def beat():
            part.send("uart", b"hello\\n")
        part.every(part.settings["rate"], beat)

    mechmesh.run(build)

`build` is called once, at time 0. It says what the part does at which moment. `Part` lists everything that a part can do,
and python/README.md is the guide. This package needs only Python's own library.
"""

from ._part import Part, Refuse, Timer
from ._run import run

US = 1_000
"""A microsecond in nanoseconds."""
MS = 1_000_000
"""A millisecond in nanoseconds."""
SECOND = 1_000_000_000
"""A second in nanoseconds."""

__all__ = ["MS", "SECOND", "US", "Part", "Refuse", "Timer", "run"]
