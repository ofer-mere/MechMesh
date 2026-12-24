cd /exp; source /opt/ros/jazzy/setup.bash; B=/opt/ros/jazzy/lib/demo_nodes_cpp; O=/tmp/rep; rm -rf $O; mkdir -p $O
export ROS_LOG_DIR=/tmp/roslog RCUTILS_LOGGING_USE_STDOUT=1 RCUTILS_LOGGING_BUFFERED_STREAM=0
one(){ k=$1; i=$2; d=$3; t=${4:-}
 case $k in
 gps) $t timeout 50 layer -- python3 programs/gps_reader.py 9600;;
 i2c) $t timeout 50 layer -- python3 programs/temperature.py;;
 mav) $t timeout 50 unshare -rn sh -c 'ip link set lo up 2>/dev/null || true; exec layer -- python3 programs/ground.py --- python3 programs/drone.py';;
 ros) ROS_DOMAIN_ID=$d $t timeout 50 layer -l 20 -- $B/listener --- $B/talker;;
 threads) $t timeout 50 layer -- python3 programs/threads.py;;
 esac > $O/$k.$5.$i.txt 2>$O/$k.$5.$i.err; }
[ "$1" = load ] && { taskset -c 0-3 stress-ng --cpu 12 --timeout 45 -q & }
sleep 0.3
for k in gps i2c ros threads mavseq; do ( for i in 1 2 3 4 5 6; do
  if [ $k = mavseq ]; then timeout 50 taskset -c 0-3 layer -- python3 programs/ground.py --- python3 programs/drone.py > $O/mav.$1.$i.txt 2>$O/mav.$1.$i.err
  else one $k $i $((30+i)) "taskset -c 0-3" $1; fi; done ) & P="$P $!"; done
wait $P; pkill stress-ng
for k in gps i2c mav ros threads; do echo "$1 $k: runs=$(ls $O/$k.$1.*.txt | wc -l) different_outputs=$(md5sum $O/$k.$1.*.txt | cut -c1-32 | sort -u | wc -l) lines=$(wc -l < $O/$k.$1.1.txt) hash=$(md5sum < $O/$k.$1.1.txt | cut -c1-8) $(grep -ho 'real=[0-9.]*s' $O/$k.$1.*.err | sort -t= -k2 -n | tail -1)"; done
