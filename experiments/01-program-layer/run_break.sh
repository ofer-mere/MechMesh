cd /exp; R=results/break; mkdir -p $R /tmp/b; source /opt/ros/jazzy/setup.bash
for p in busyloop tsc; do gcc -O2 -o /tmp/b/$p programs/$p.c; done; gcc -O2 -pthread -o /tmp/b/flagloop programs/flagloop.c
gcc -O2 -static -o /tmp/b/busy_static programs/busyloop.c
one(){ n=$1; shift; ( s=$(date +%s.%N); timeout 25 "$@" > $R/$n.txt 2>&1; rc=$?; echo "rc $rc real $(echo "$(date +%s.%N)-$s"|bc -l 2>/dev/null)" >> $R/$n.txt ) & }
one busyloop layer -l 10 -- /tmp/b/busyloop
one static layer -l 10 -- /tmp/b/busy_static
one flagloop layer -l 10 -- /tmp/b/flagloop
one tsc layer -l 10 -- /tmp/b/tsc
one threads layer -l 30 -- python3 programs/threads.py
ROS_DOMAIN_ID=21 one camera layer -l 8 -- python3 programs/ros_camera.py sub --- python3 programs/ros_camera.py pub
wait; for f in $R/*.txt; do echo "=== $(basename $f .txt)"; tail -9 $f | cut -c1-150; done
