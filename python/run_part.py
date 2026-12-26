"""Runs one part written in Python. The engine starts it as: python3 run_part.py <the file of the part>

It is not meant to be started by hand. python/README.md says how a part is written.
"""

import sys

if sys.version_info < (3, 10):
    sys.exit("MechMesh needs Python 3.10 or newer for its parts. This is Python %d.%d: %s" % (*sys.version_info[:2], sys.executable))

from mechmesh import _run  # noqa: E402  (an old Python may not even be able to read that file)

_run.main(sys.argv[1])
