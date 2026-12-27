"""A part that reads lines of text from its serial port."""

import os

import mechmesh


def build(part):
    waiting = bytearray()  # the beginning of a line that is not complete yet
    received = lines = 0
    copy_to, copy = part.settings["copy_to"], None
    if copy_to and os.path.isdir(os.path.dirname(copy_to)):
        copy = open(copy_to, "w", encoding="utf-8")

    def got(data):
        # Bytes arrive in pieces of any size: a piece can end in the middle of a line, and a line in the middle of a piece
        nonlocal received, lines, copy
        received += len(data)
        waiting.extend(data)
        while b"\n" in waiting:
            line, _, rest = waiting.partition(b"\n")
            waiting[:] = rest
            lines += 1
            text = line.decode(errors="replace")
            part.output("last_line", text)
            if copy_to:
                # If its folder did not exist at the start and still does not, the part crashes here. The rest of the project goes on
                copy = copy or open(copy_to, "w", encoding="utf-8")
                print(text, file=copy, flush=True)
        part.output("bytes_received", received)
        part.output("lines_received", lines)

    part.output("bytes_received", 0)
    part.output("lines_received", 0)
    part.on_bytes("uart", got)


mechmesh.run(build)
