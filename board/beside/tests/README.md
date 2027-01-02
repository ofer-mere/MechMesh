# Rule tests for the library beside the kernel

Tests for `noise.so`. They were written from the rules below, before the repairs that they ask for and without looking at
the library's source. No kernel and no special right is needed: a small C program stands in the kernel's place.

```
gcc -std=gnu11 -O2 -shared -fPIC -o /tmp/noise.so board/beside/noise.c -ldl
bash board/beside/tests/run.sh /tmp/noise.so     # every case: ok or FAILED, with what was expected and what was seen
bash board/beside/tests/run.sh --controls        # are the tests able to fail?
```

## The rules

- **R1. A name is used once.** After `connect` has handed over the socket of a name, a second `connect` with that name
  fails with `ENOENT` and the line `noise.so: a socket was not handed over: <name>`. It never gets another partner's
  socket, and the other sockets stay as they are. A number that the list gives to two names belongs to the name that
  is used first; the other name counts as not handed over.
- **R2. A seed is a whole number in decimal, 0 to 18446744073709551615.** `010` is ten. Anything else counts as a missing
  seed: a line on the console and exit code 2, before the program's `main` begins.
- **R3. A descriptor is a whole number in decimal,** in `MECHMESH_MEMORY` and in `MECHMESH_SOCKETS`. Anything else counts as
  "not handed over", and so does a number with nothing or the wrong kind of thing behind it: `ENOENT` and the line of R1
  for a socket, "not permitted" and a line for the memory. The other entries of the list still work.
- **R4. What was right stays:** the known bytes of seeds 1 and 2, each name with its own socket, the starter's memory in
  place of the program's own, a missing seed ends with code 2.

**A limit that R1 states and does not solve:** on a real board a program may close a device, bind it again, and go on. Here
the second `connect` is refused in clear words. That is better than a wrong partner, but it is not yet what a real board
does.

## The files

| File | What it is |
|---|---|
| `cases.c` | the starter and the program beside the library, in one file, with all cases |
| `run.sh` | builds and runs them |
| `wrong.c` | a library of its own, written from the same rules, with one fault at a time built in; never shipped |
| `controls.txt` | which case must catch which fault |
