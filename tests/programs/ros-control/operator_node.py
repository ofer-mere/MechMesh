"""The operator on the other computer: drives for 3 s, moves the arm, and prints one line of JSON about what it saw.

All times are this computer's own clock, from the moment at which the operator did something.
"""
import json
import os
import time

import rclpy
from control_msgs.action import FollowJointTrajectory
from controller_manager_msgs.srv import ListControllers
from geometry_msgs.msg import TwistStamped
from nav_msgs.msg import Odometry
from rclpy.action import ActionClient
from sensor_msgs.msg import JointState
from trajectory_msgs.msg import JointTrajectoryPoint

now = time.monotonic
COMMANDS, EVERY, SPEED = 60, 0.05, float(os.environ.get("OPERATOR_SPEED", "0.3"))

rclpy.init()
node = rclpy.create_node("operator")
joints, odometry, result = [], [], {"ended": False}


def heard_joints(message):
    joints.append((now(), dict(zip(message.name, message.position)), dict(zip(message.name, message.velocity))))


def spin(until, done=lambda: False):
    while now() < until and not done():
        rclpy.spin_once(node, timeout_sec=0.005)


node.create_subscription(JointState, "/joint_states", heard_joints, 100)
node.create_subscription(Odometry, "/wheels/odom", lambda m: odometry.append((now(), m.pose.pose.position.x)), 100)
drive = node.create_publisher(TwistStamped, "/wheels/cmd_vel", 10)
arm = ActionClient(node, FollowJointTrajectory, "/arm/follow_joint_trajectory")
listing = node.create_client(ListControllers, "/controller_manager/list_controllers")

# 1. Wait for the robot.
began = now()
spin(began + 30, lambda: arm.server_is_ready() and listing.service_is_ready() and joints and odometry and drive.get_subscription_count() > 0)
result["ready_after"] = now() - began
spin(now() + 1)

# 2. Drive: 60 commands at 20 Hz, then nothing, so the controller stops by itself.
start = now()
for number in range(1, COMMANDS + 1):
    message = TwistStamped()
    message.header.stamp = node.get_clock().now().to_msg()
    message.twist.linear.x = SPEED
    drive.publish(message)
    spin(start + number * EVERY)
spin(now() + 1.5)
moving = [at for at, _, speed in joints if at > start and speed.get("left", 0) > 1e-6]
result["first_move"] = moving[0] - start if moving else None
result["last_move"] = moving[-1] - start if moving else None
result["wheel"] = joints[-1][1]["left"] if joints else None
result["odom_x"] = odometry[-1][1] if odometry else None
heard = [at for at, _, _ in joints if start <= at <= start + 4]
result["joint_states_in_4s"] = len(heard)
result["joint_states_gap"] = max((b - a for a, b in zip(heard, heard[1:])), default=None)
result["odom_in_4s"] = sum(start <= at <= start + 4 for at, _ in odometry)

# 3. The arm: one goal with two points.
goal = FollowJointTrajectory.Goal()
goal.trajectory.joint_names = ["j1", "j2"]
for positions, seconds in (([0.5, -0.5], 1), ([1.0, 0.3], 2)):
    point = JointTrajectoryPoint()
    point.positions = positions
    point.time_from_start.sec = seconds
    goal.trajectory.points.append(point)
start = now()
sent = arm.send_goal_async(goal)
spin(start + 5, sent.done)
if sent.done():
    result["accepted"] = now() - start
    answer = sent.result().get_result_async()
    spin(now() + 8, answer.done)
    if answer.done():
        result["result_after"] = now() - start
        result["result_code"] = answer.result().result.error_code
spin(now() + 0.3)
result["j1"], result["j2"] = (round(joints[-1][1][name], 6) for name in ("j1", "j2")) if joints else (None, None)

# 4. Are the controllers still at work?
states = listing.call_async(ListControllers.Request())
spin(now() + 5, states.done)
if states.done():
    result["controllers"] = sorted(f"{c.name}: {c.state}" for c in states.result().controller)
    result["ended"] = "result_code" in result

print(json.dumps({key: round(value, 5) if isinstance(value, float) else value for key, value in result.items()}), flush=True)
os._exit(0)  # leave without waiting for the network software to say goodbye
