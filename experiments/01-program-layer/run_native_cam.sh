cd /exp; source /opt/ros/jazzy/setup.bash; O=/tmp/ncam; rm -rf $O; mkdir -p $O; export ROS_LOG_DIR=/tmp/roslog
n(){ export ROS_DOMAIN_ID=$((80+$1)); timeout 9 $2 python3 programs/ros_camera.py sub > $O/$1.sub 2>&1 & timeout 9 $2 python3 programs/ros_camera.py pub > $O/$1.pub 2>&1; wait; }
n 1 "taskset -c 1" & n 2 "taskset -c 2" & n 3 "taskset -c 4-7" & wait
for i in 1 2 3; do echo "native run $i: published $(tail -1 $O/$i.pub | cut -d' ' -f3,4) received $(tail -1 $O/$i.sub | cut -d' ' -f3,4)  (images imu)"; done
echo "simulated, 4 s, images and imu received of 90 / 600:"; for f in /tmp/cam/*.txt; do grep ^sub $f | tail -1 | cut -d' ' -f3,4; done | tr '\n' ';'; echo
mkdir -p results/repeat results/camera; cp /tmp/rep/*.txt results/repeat/ 2>/dev/null; cp /tmp/cam/* results/camera/; ls results
