"""Reads a TMP102 temperature sensor over I2C."""
import time
from smbus2 import SMBus, i2c_msg
def celsius(hi, lo): return ((hi << 8 | lo) >> 4) * 0.0625
with SMBus(1) as bus:
    for _ in range(60):
        w = bus.read_word_data(0x48, 0)
        a = celsius(w & 0xFF, w >> 8)
        rd = i2c_msg.read(0x48, 2)
        bus.i2c_rdwr(i2c_msg.write(0x48, [0]), rd)
        b = celsius(*list(rd))
        print(f"{time.time():.6f} {a:.4f} {b:.4f}", flush=True)
        time.sleep(0.5)
    try:
        bus.read_word_data(0x50, 0)
    except OSError as e:
        print("no device at 0x50:", e, flush=True)
