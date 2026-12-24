"""Reads a GPS on the Raspberry Pi serial port, like any normal robot script."""
import sys, time, serial
baud = int(sys.argv[1]) if len(sys.argv) > 1 else 9600
port = serial.Serial("/dev/ttyAMA0", baud, timeout=1)
good = bad = 0
start = time.monotonic()
while time.monotonic() - start < 30:
    line = port.readline()
    if line.startswith(b"$GPGGA") and line.endswith(b"\r\n"):
        good += 1
        print(f"{time.time():.6f} {line.decode().strip()}", flush=True)
    elif line:
        bad += 1
print("good", good, "bad", bad, flush=True)
