cd /exp; source /opt/ros/jazzy/setup.bash; O=/tmp/cam; rm -rf $O; mkdir -p $O; export ROS_LOG_DIR=/tmp/roslog
c(){ ROS_DOMAIN_ID=$((60+$2)) timeout 55 $3 layer -l 4 -- python3 programs/ros_camera.py sub --- python3 programs/ros_camera.py pub > $O/$1.$2.txt 2>$O/$1.$2.err; }
for i in 1 2 3 4; do c idle $i "taskset -c $i" & done; wait
taskset -c 1-4 stress-ng --cpu 4 --timeout 40 -q & for i in 5 6 7 8; do c load $i "taskset -c $((i-4))" & P="$P $!"; done; wait $P; pkill stress-ng
md5sum $O/*.txt | sed 's/  .*\// /'; grep -h -o "simulated.*real=[0-9.]*s" $O/*.err; tail -2 $O/idle.1.txt; diff $O/idle.1.txt $O/idle.2.txt | head -4; diff $O/idle.1.txt $O/load.5.txt | head -6
