"""Sends MAVLink heartbeats for 20 s, then goes silent."""
import time
from pymavlink import mavutil
m = mavutil.mavlink_connection("udpout:127.0.0.1:14550", source_system=1)
for i in range(20):
    m.mav.heartbeat_send(mavutil.mavlink.MAV_TYPE_QUADROTOR, mavutil.mavlink.MAV_AUTOPILOT_ARDUPILOTMEGA, 0, i, 0)
    time.sleep(1)
print(f"{time.time():.6f} drone stops", flush=True)
time.sleep(15)
