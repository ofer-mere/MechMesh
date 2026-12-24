"""ROS 2 Python: a 30 Hz camera with 900 kB images and a 200 Hz IMU, one process each side."""
import sys, rclpy
from rclpy.node import Node
from rclpy.qos import qos_profile_sensor_data as Q
from sensor_msgs.msg import Image, Imu
rclpy.init(); n = Node("cam_" + sys.argv[1]); c = {"img": 0, "imu": 0}
if sys.argv[1] == "pub":
    pi, pu = n.create_publisher(Image, "img", Q), n.create_publisher(Imu, "imu", Q); data = bytes(640 * 480 * 3)
    def img():
        m = Image(height=480, width=640, encoding="rgb8", step=1920, data=data); m.header.stamp = n.get_clock().now().to_msg(); pi.publish(m); c["img"] += 1
    def imu():
        m = Imu(); m.header.stamp = n.get_clock().now().to_msg(); pu.publish(m); c["imu"] += 1
    n.create_timer(1 / 30, img); n.create_timer(1 / 200, imu)
else:
    n.create_subscription(Image, "img", lambda m: c.__setitem__("img", c["img"] + 1), Q)
    n.create_subscription(Imu, "imu", lambda m: c.__setitem__("imu", c["imu"] + 1), Q)
n.create_timer(1.0, lambda: print(sys.argv[1], n.get_clock().now().nanoseconds, c["img"], c["imu"], flush=True))
rclpy.spin(n)
