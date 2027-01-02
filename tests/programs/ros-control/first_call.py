"""One new program, one first call of a service as soon as it is seen. Prints one line of JSON."""
import json
import os
import time

import rclpy
from example_interfaces.srv import AddTwoInts

rclpy.init()
node = rclpy.create_node("first_call")
client = node.create_client(AddTwoInts, "add_two_ints")
began = time.monotonic()
found = client.wait_for_service(timeout_sec=20)
called = time.monotonic()
answer = client.call_async(AddTwoInts.Request(a=1, b=2))
rclpy.spin_until_future_complete(node, answer, timeout_sec=8)
print(json.dumps({"found": found, "found_after": round(called - began, 3), "answered": answer.done(), "answered_after": round(time.monotonic() - called, 4)}), flush=True)
os._exit(0)
