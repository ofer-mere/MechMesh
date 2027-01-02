#!/usr/bin/env python3
"""Joins two network interfaces and gives every frame to the other side a fixed time later. Used when the kernel has no `netem`."""
import collections
import select
import socket
import sys
import time

first, second, delay = sys.argv[1], sys.argv[2], float(sys.argv[3]) / 1000
ends = []
for name in (first, second):
    end = socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.htons(0x0003))
    end.bind((name, 0))
    end.setblocking(False)
    ends.append(end)
other = {ends[0]: ends[1], ends[1]: ends[0]}
held = collections.deque()  # one fixed delay, so the order of arrival is the order of leaving
while True:
    wait = max(0, held[0][0] - time.monotonic()) if held else None
    for end in select.select(ends, [], [], wait)[0]:
        try:
            while True:
                frame, source = end.recvfrom(65535)
                if source[2] != socket.PACKET_OUTGOING:
                    held.append((time.monotonic() + delay, other[end], frame))
        except BlockingIOError:
            pass
    while held and held[0][0] <= time.monotonic():
        _, end, frame = held.popleft()
        end.send(frame)
