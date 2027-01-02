# Data of other people that our comparisons need

| File | What it is |
|---|---|
| `manifest.yaml` | The list: 17 recordings of real receivers (gpsd project), two more for the message NAV-CLOCK, and the daily orbit files of the IGS for their days and for the example's days. For each: address, size, SHA-256, licence, and what must be cited |
| `fetch.py` | Fetches the files of the list into `fetched/`, which Git ignores, and checks each one. Only Python's standard library |
| `test_fetch.py` | Checks of `fetch.py` against a small server on this PC. Needs no network |
| `measured.py` | What the receivers in the recordings report: accuracy against DOP and signal, growth without a fix, signal by elevation, flags, versions, and how many recordings agree. Run it after `fetch.py`; it counts nothing while a recording is missing. Its tests are `test_measured.py` |
| `directions-gps.csv` | Where the GPS satellites stand for 5 places and 4 times on 1 January 2027: 246 readings, by the program Skyfield and orbits of CelesTrak. CelesTrak's usage policy (<https://celestrak.org/usage-policy.php>, updated 16 November 2026, read on 2 January 2027) asks to download only what is needed and only once; it says nothing about values computed from its data. The orbits themselves are not in this repository. Our own sky has no part in it. To compare, take the IGS's orbit file of that day. It is not in `manifest.yaml` yet, because the IGS still makes it again; it can come in from about 15 January 2027 |
| `directions.py` | The script that made it. It needs `skyfield` from PyPI. Nobody has to run it again |
| `leap-seconds.list` | The leap second table of the IERS, unchanged. "This file is in the public domain" (its line 50). Good until 28 June 2027 |

```
python3 tools/data/fetch.py                       # about 2 minutes, 195 MB
python3 -m unittest discover -s tools/data
```

`fetch.py` has four results. **Passed:** every file is there and right. **Failed:** a file is not what the list says, or its server says that it does not exist; nothing of it is kept, and a person decides whether the list changes. **Not run:** a server did not answer; then the comparison was not made, and an automatic run shows a warning and goes on. **Mistake:** the fault is on this side, for example an address that cannot be used or a full disk. A name of a server that is spelled wrong cannot be told from a server that does not answer; it ends as "not run".

Before an archive is given to other people, `fetch.py` has to end with "passed". Nothing checks that by itself yet.

`leap-seconds.list` was taken from the package `tzdata` 2026f of Ubuntu, because the server of the IERS could not be reached. The check line in the file (`#h`, a SHA-1 of its data) was computed again and is right.
