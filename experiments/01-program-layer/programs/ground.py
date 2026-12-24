"""Ground station: reports heartbeats and when the link is lost."""
import time
from pymavlink import mavutil
m = mavutil.mavlink_connection("udpin:127.0.0.1:14550")
last = time.monotonic(); lost = False
while time.monotonic() < last + 12:
    msg = m.recv_match(type="HEARTBEAT", blocking=True, timeout=0.5)
    if msg:
        last = time.monotonic()
        print(f"{time.time():.6f} heartbeat {msg.custom_mode}", flush=True)
    elif not lost and time.monotonic() - last > 5:
        lost = True
        print(f"{time.time():.6f} LINK LOST", flush=True)
