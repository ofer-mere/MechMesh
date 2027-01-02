# Changed lines in the expected findings

The files in `crates/mm-check/tests/data/findings/` say what the checker prints for each file of `library/` and `examples/`. The Python prototype wrote them. It is frozen now, and **the Rust checker is the reference**. So such a file changes only when somebody decides that the checker shall say something else, or changes the example itself, and each changed line is listed here with its reason.

A test (`the_list_of_changes_is_complete` in `reference_findings.rs`) takes these entries back, one by one, and must then find exactly the lines that the prototype wrote. So no line can change without an entry, and no entry can be wrong. A new line that says "nothing" is a line that is gone: the entry then names the line that it stood before, or says that the whole file is gone.

The files are written again with `cargo test -p mm-check --test reference_findings -- --ignored`.

**Entries: 142.** They come from these decisions since December 2026:

- **A link whose code does not exist yet counts** in the notice `cannot-run-yet`, as a part does (27 December). Since milestone 1 the library lists `serial-wire` as built in, so the serial cable is not counted there any more; where a line is the prototype's again because of that, it has no entry. The other decisions about rules of that day changed nothing in these files.
- **MechMesh simulates no motion** (26 December). So `wheeled-physics`, `multibody-physics` and `multirotor-physics` left the library with their code names (`differential-drive`, `rigid-body-thrust`, and the adapters `mujoco` and `gazebo`). In the examples a body now stands still or follows a written path. A broken example whose rule is about an outside simulator uses a stand-in from `examples/broken/stand-in`.
- **Two broken examples say what they show** (27 December). `28-bus-without-order` had two mistakes and has one now. `35-mass-changes-in-run` was never about a mass and is called `35-step-rate-changes-in-run` now.
- **Three more files have a name that fits their content** (27 December): `21-one-body-physics` is `21-one-path-two-bodies`, `117-assembly-with-its-own-physics` is `117-assembly-with-its-own-simulator`, and `119-switching-off-the-physics` is `119-switching-off-the-simulator`.
- **One thing that is missing gives one finding for one part** (27 December). A part that needs `world.origin` for two reasons has one finding that names both.
- **The word physics left the sentences that are also true for a written path** (27 December). They say "the part that moves it" or "moves a body" now.
- **Milestone 3** (27 December). What is not built is an error with the rule `cannot-run-yet`. The event `corrupt` of `examples/arm` was one, so that event sets `loss` now; its expected lines are the same. An assembly can bring the part that moves it, unless that part can move many bodies. In example 55 the autopilot is switched off. The examples 46, 138, 152 and 155 were changed so that they still have one mistake only; their expected lines are the same.
- **The code of milestone 3 is there** (2 January 2027). CAN bus, Ethernet cable, switch, I2C bus, signal wire, contact and written paths have code now, so the notice `cannot-run-yet` names them no more, and it is gone where nothing else was missing. Many lines are the prototype's again because of that and have no entry any more. Nobody simulates a battery, so its definition names no behaviour, and the checker says that it will be silent. Example 135 is about a part without code, so it has another part now.

### examples/outside-library

- old: `notice[cannot-run-yet] examples/outside-library/project.yaml: can be checked, but not run: the code of 4 parts does not exist yet (gripper, register-device, renode)`
  - new: `notice[cannot-run-yet] examples/outside-library/project.yaml: can be checked, but not run: the code of 4 parts and 1 links does not exist yet (gripper, register-device, renode, rs485-bus)`
  - why: a link whose code does not exist yet counts too

### examples/arm/project.yaml

- old: `placeholder[generic-parts] examples/arm/project.yaml: 14 parts are generic. All their values are invented: physics, controller, planner, joint1, joint2, joint3, joint4, joint5, joint6, wheel1, wheel2, force_sensor, wrist_camera, stop_button`
  - new: `placeholder[generic-parts] examples/arm/project.yaml: 13 parts are generic. All their values are invented: controller, planner, joint1, joint2, joint3, joint4, joint5, joint6, wheel1, wheel2, force_sensor, wrist_camera, stop_button`
  - why: the physics part is gone, and its body stands still
- old: `notice[cannot-run-yet] examples/arm/project.yaml: can be checked, but not run: the code of 12 parts does not exist yet (contact, ethercat-servo, modbus-device, motor-drive, mujoco, test-pattern-camera)`
  - new: `notice[cannot-run-yet] examples/arm/project.yaml: can be checked, but not run: the code of 10 parts and 8 links does not exist yet (ethercat-servo, ethercat-wire, modbus-device, motor-drive, rs485-bus, test-pattern-camera, usb-wire)`
  - why: a link whose code does not exist yet counts too; the code of contact exists now (milestone 3); the physics part is gone, and its body stands still

### examples/draft4/project.yaml

- old: `placeholder[generic-parts] examples/draft4/project.yaml: 6 parts are generic. All their values are invented: physics, computer, drive_left, drive_right, gps, laptop`
  - new: `placeholder[generic-parts] examples/draft4/project.yaml: 5 parts are generic. All their values are invented: computer, drive_left, drive_right, gps, laptop`
  - why: the physics part is gone, and its body stands still
- old: `notice[cannot-run-yet] examples/draft4/project.yaml: can be checked, but not run: the code of 4 parts does not exist yet (differential-drive, gnss-receiver, motor-drive)`
  - new: `notice[cannot-run-yet] examples/draft4/project.yaml: can be checked, but not run: the code of 3 parts and 1 links does not exist yet (distance-and-airtime, gnss-receiver, motor-drive)`
  - why: a link whose code does not exist yet counts too; the physics part is gone, and its body stands still

### examples/ground-robot/project.yaml

- old: `placeholder[generic-parts] examples/ground-robot/project.yaml: 15 parts are generic. All their values are invented: physics, computer, switch, lidar, camera, imu, drive_left, drive_right, gps, gps_bridge, wifi, battery, safety_board, bumper, laptop`
  - new: `placeholder[generic-parts] examples/ground-robot/project.yaml: 15 parts are generic. All their values are invented: path, computer, switch, lidar, camera, imu, drive_left, drive_right, gps, gps_bridge, wifi, battery, safety_board, bumper, laptop`
  - why: a written path moves the body now, not a physics part
- old: nothing
  - new: `warning[silent] examples/ground-robot/project.yaml battery: has no way to run yet. It will be silent in a run`
  - why: the definition of the battery has no behaviour any more: nobody simulates it, and the checker says so (milestone 3)
- old: `notice[cannot-run-yet] examples/ground-robot/project.yaml: can be checked, but not run: the code of 16 parts does not exist yet (battery, contact, differential-drive, ethernet-switch, gnss-receiver, imu-registers, lidar-udp, motor-drive, register-device, renode, serial-ip-bridge, test-pattern-camera, transparent-serial-radio, wifi-station)`
  - new: `notice[cannot-run-yet] examples/ground-robot/project.yaml: can be checked, but not run: the code of 12 parts and 3 links does not exist yet (distance-and-airtime, gnss-receiver, imu-registers, lidar-udp, motor-drive, register-device, renode, serial-ip-bridge, test-pattern-camera, transparent-serial-radio, usb-wire, wifi-station)`
  - why: a link whose code does not exist yet counts too; the code of contact, ethernet-switch exists now (milestone 3); the battery has no behaviour any more, so no code of it is missing; a written path moves the body now, not a physics part
- old: `0 errors, 0 warnings, 5 not checked, 2 about invented values, 2 to know`
  - new: `0 errors, 1 warnings, 5 not checked, 2 about invented values, 2 to know`
  - why: the lines above this one change the sum

### examples/outside-library/project.yaml

- old: `notice[cannot-run-yet] examples/outside-library/project.yaml: can be checked, but not run: the code of 4 parts does not exist yet (gripper, register-device, renode)`
  - new: `notice[cannot-run-yet] examples/outside-library/project.yaml: can be checked, but not run: the code of 4 parts and 1 links does not exist yet (gripper, register-device, renode, rs485-bus)`
  - why: a link whose code does not exist yet counts too

### examples/team/project.yaml

- old: `placeholder[generic-parts] examples/team/project.yaml: 29 parts are generic. All their values are invented: physics, robot1/computer, robot1/gps, robot1/wheel1, robot1/wheel2, robot1/radio, robot2/computer, robot2/gps, robot2/wheel1, robot2/wheel2, robot2/radio, robot3/computer, robot3/gps, robot3/wheel1, robot3/wheel2, robot3/radio, robot4/computer, robot4/gps, robot4/wheel1, robot4/wheel2, robot4/radio, robot5/computer, robot5/gps, robot5/wheel1, robot5/wheel2, robot5/radio, station_radio, station, jammer`
  - new: `placeholder[generic-parts] examples/team/project.yaml: 28 parts are generic. All their values are invented: robot1/computer, robot1/gps, robot1/wheel1, robot1/wheel2, robot1/radio, robot2/computer, robot2/gps, robot2/wheel1, robot2/wheel2, robot2/radio, robot3/computer, robot3/gps, robot3/wheel1, robot3/wheel2, robot3/radio, robot4/computer, robot4/gps, robot4/wheel1, robot4/wheel2, robot4/radio, robot5/computer, robot5/gps, robot5/wheel1, robot5/wheel2, robot5/radio, station_radio, station, jammer`
  - why: the physics part is gone, and its body stands still
- old: `notice[cannot-run-yet] examples/team/project.yaml: can be checked, but not run: the code of 23 parts does not exist yet (differential-drive, gnss-receiver, ip-mesh-radio, motor-drive, noise-source)`
  - new: `notice[cannot-run-yet] examples/team/project.yaml: can be checked, but not run: the code of 22 parts and 1 links does not exist yet (distance-and-airtime, gnss-receiver, ip-mesh-radio, motor-drive, noise-source)`
  - why: a link whose code does not exist yet counts too; the physics part is gone, and its body stands still

### examples/broken/08-wrong-unit.yaml

- old: `notice[cannot-run-yet] examples/broken/08-wrong-unit.yaml: can be checked, but not run: the code of 2 parts does not exist yet (ethernet-switch)`
  - new: nothing, it stood before `1 errors, 0 warnings, 0 not checked, 1 about invented values, 1 to know`
  - why: the code of ethernet-switch exists now (milestone 3)
- old: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 2 to know`
  - new: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 1 to know`
  - why: the line above this one changes the sum

### examples/broken/10-same-node-id.yaml

- old: `placeholder[generic-parts] examples/broken/10-same-node-id.yaml: 3 parts are generic. All their values are invented: physics, drive_left, drive_right`
  - new: `placeholder[generic-parts] examples/broken/10-same-node-id.yaml: 2 parts are generic. All their values are invented: drive_left, drive_right`
  - why: the physics part is gone, and its body stands still
- old: `not-checked[body-mass] examples/broken/10-same-node-id.yaml robot: has no 'mass' and no 'model', so physics must invent how heavy it is`
  - new: nothing, it stood before `notice[cannot-run-yet] examples/broken/10-same-node-id.yaml: can be checked, but not run: the code of 2 parts does not exist yet (motor-drive)`
  - why: nobody needs to know how heavy a body is that stands still
- old: `notice[cannot-run-yet] examples/broken/10-same-node-id.yaml: can be checked, but not run: the code of 3 parts does not exist yet (differential-drive, motor-drive)`
  - new: `notice[cannot-run-yet] examples/broken/10-same-node-id.yaml: can be checked, but not run: the code of 2 parts does not exist yet (motor-drive)`
  - why: the physics part is gone, and its body stands still
- old: `1 errors, 0 warnings, 2 not checked, 1 about invented values, 2 to know`
  - new: `1 errors, 0 warnings, 1 not checked, 1 about invented values, 2 to know`
  - why: the lines above this one change the sum

### examples/broken/11-wrong-port-kind.yaml

- old: `notice[cannot-run-yet] examples/broken/11-wrong-port-kind.yaml: can be checked, but not run: the code of 2 parts does not exist yet (ethernet-switch, gnss-receiver)`
  - new: `notice[cannot-run-yet] examples/broken/11-wrong-port-kind.yaml: can be checked, but not run: the code of 1 parts does not exist yet (gnss-receiver)`
  - why: the code of ethernet-switch exists now (milestone 3)

### examples/broken/14-ip-through-switch.yaml

- old: `notice[cannot-run-yet] examples/broken/14-ip-through-switch.yaml: can be checked, but not run: the code of 3 parts does not exist yet (ethernet-switch, lidar-udp)`
  - new: `notice[cannot-run-yet] examples/broken/14-ip-through-switch.yaml: can be checked, but not run: the code of 2 parts does not exist yet (lidar-udp)`
  - why: the code of ethernet-switch exists now (milestone 3)

### examples/broken/15-event-path.yaml

- old: `notice[cannot-run-yet] examples/broken/15-event-path.yaml: can be checked, but not run: the code of 1 parts does not exist yet (ethernet-switch)`
  - new: nothing, it stood before `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the code of ethernet-switch exists now (milestone 3)
- old: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 1 to know`
  - new: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the line above this one changes the sum

### examples/broken/17-power-overload.yaml

- old: nothing
  - new: `warning[silent] examples/broken/17-power-overload.yaml battery: has no way to run yet. It will be silent in a run`
  - why: the definition of the battery has no behaviour any more: nobody simulates it, and the checker says so (milestone 3)
- old: `notice[cannot-run-yet] examples/broken/17-power-overload.yaml: can be checked, but not run: the code of 2 parts does not exist yet (battery, renode)`
  - new: `notice[cannot-run-yet] examples/broken/17-power-overload.yaml: can be checked, but not run: the code of 1 parts does not exist yet (renode)`
  - why: the battery has no behaviour any more, so no code of it is missing
- old: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 1 to know`
  - new: `1 errors, 1 warnings, 0 not checked, 1 about invented values, 1 to know`
  - why: the lines above this one change the sum

### examples/broken/19-joined-bodies.yaml

- old: `placeholder[generic-parts] examples/broken/19-joined-bodies.yaml: 2 parts are generic. All their values are invented: rover_physics, arm_physics`
  - new: `placeholder[generic-parts] examples/broken/19-joined-bodies.yaml: 2 parts are generic. All their values are invented: rover_path, arm_path`
  - why: a written path moves the body now, not a physics part
- old: `not-checked[body-mass] examples/broken/19-joined-bodies.yaml rover: has no 'mass' and no 'model', so rover_physics must invent how heavy it is`
  - new: nothing, it stood before `error[joined-bodies] examples/broken/19-joined-bodies.yaml arm: is moved by arm_path, but it rides on rover, which is moved by rover_path. Joined bodies push on each other, so one part must move both`
  - why: nobody needs to know how heavy a body is that follows a written path
- old: `not-checked[body-mass] examples/broken/19-joined-bodies.yaml arm: has no 'mass' and no 'model', so arm_physics must invent how heavy it is`
  - new: nothing, it stood before `error[joined-bodies] examples/broken/19-joined-bodies.yaml arm: is moved by arm_path, but it rides on rover, which is moved by rover_path. Joined bodies push on each other, so one part must move both`
  - why: nobody needs to know how heavy a body is that follows a written path
- old: `error[joined-bodies] examples/broken/19-joined-bodies.yaml arm: is moved by arm_physics, but it rides on rover, which is moved by rover_physics. Joined bodies push on each other, so one physics part must move both`
  - new: `error[joined-bodies] examples/broken/19-joined-bodies.yaml arm: is moved by arm_path, but it rides on rover, which is moved by rover_path. Joined bodies push on each other, so one part must move both`
  - why: a written path moves the body now, not a physics part; the word physics left the sentence, because it is also true for a written path
- old: `notice[cannot-run-yet] examples/broken/19-joined-bodies.yaml: can be checked, but not run: the code of 2 parts does not exist yet (differential-drive, mujoco)`
  - new: nothing, it stood before `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: a written path moves the body now, not a physics part
- old: `1 errors, 0 warnings, 2 not checked, 1 about invented values, 1 to know`
  - new: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the lines above this one change the sum

### examples/broken/20-idle-motion-source.yaml

- old: `placeholder[generic-parts] examples/broken/20-idle-motion-source.yaml: 2 parts are generic. All their values are invented: airframe, fc`
  - new: `placeholder[generic-parts] examples/broken/20-idle-motion-source.yaml: 2 parts are generic. All their values are invented: path, fc`
  - why: a written path moves the body now, not a physics part
- old: `not-checked[body-mass] examples/broken/20-idle-motion-source.yaml drone: has no 'mass' and no 'model', so airframe must invent how heavy it is`
  - new: nothing, it stood before `error[motion-source] examples/broken/20-idle-motion-source.yaml fc: computes motion with way 'sitl_own_physics', but no body is moved by it. Name it in 'motion', or set its way to none`
  - why: nobody needs to know how heavy a body is that follows a written path
- old: `notice[cannot-run-yet] examples/broken/20-idle-motion-source.yaml: can be checked, but not run: the code of 2 parts does not exist yet (ardupilot-sitl, rigid-body-thrust)`
  - new: `notice[cannot-run-yet] examples/broken/20-idle-motion-source.yaml: can be checked, but not run: the code of 1 parts does not exist yet (ardupilot-sitl)`
  - why: a written path moves the body now, not a physics part
- old: `1 errors, 0 warnings, 3 not checked, 1 about invented values, 1 to know`
  - new: `1 errors, 0 warnings, 2 not checked, 1 about invented values, 1 to know`
  - why: the lines above this one change the sum

### examples/broken/21-one-path-two-bodies.yaml

- old: `placeholder[generic-parts] examples/broken/21-one-body-physics.yaml: 1 parts are generic. All their values are invented: physics`
  - new: `placeholder[generic-parts] examples/broken/21-one-path-two-bodies.yaml: 1 parts are generic. All their values are invented: path`
  - why: a written path moves the body now, not a physics part; the file has a new name
- old: `not-checked[body-mass] examples/broken/21-one-body-physics.yaml left: has no 'mass' and no 'model', so physics must invent how heavy it is`
  - new: nothing, it stood before `error[motion-source] examples/broken/21-one-path-two-bodies.yaml path: can move one body, but moves left, right`
  - why: nobody needs to know how heavy a body is that follows a written path
- old: `not-checked[body-mass] examples/broken/21-one-body-physics.yaml right: has no 'mass' and no 'model', so physics must invent how heavy it is`
  - new: nothing, it stood before `error[motion-source] examples/broken/21-one-path-two-bodies.yaml path: can move one body, but moves left, right`
  - why: nobody needs to know how heavy a body is that follows a written path
- old: `error[motion-source] examples/broken/21-one-body-physics.yaml physics: can move one body, but moves left, right`
  - new: `error[motion-source] examples/broken/21-one-path-two-bodies.yaml path: can move one body, but moves left, right`
  - why: a written path moves the body now, not a physics part; the file has a new name
- old: `notice[cannot-run-yet] examples/broken/21-one-body-physics.yaml: can be checked, but not run: the code of 1 parts does not exist yet (rigid-body-thrust)`
  - new: nothing, it stood before `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: a written path moves the body now, not a physics part; the file has a new name
- old: `1 errors, 0 warnings, 2 not checked, 1 about invented values, 1 to know`
  - new: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the lines above this one change the sum

### examples/broken/25-outside-simulator-without-steps.yaml

- old: `error[stepped-settings] 25-outside-simulator-without-steps: way 'gazebo' is an outside simulator, so the part needs the setting 'step_rate'`
  - new: `error[stepped-settings] 25-outside-simulator-without-steps: way 'outside' is an outside simulator, so the part needs the setting 'step_rate'`
  - why: the way is called 'outside', because the adapter of Gazebo left the library
- old: `error[stepped-settings] 25-outside-simulator-without-steps: way 'gazebo' is an outside simulator, so the part needs the setting 'steps_per_exchange'`
  - new: `error[stepped-settings] 25-outside-simulator-without-steps: way 'outside' is an outside simulator, so the part needs the setting 'steps_per_exchange'`
  - why: the way is called 'outside', because the adapter of Gazebo left the library

### examples/broken/28-bus-without-order.yaml

- old: `error[schema] examples/broken/28-bus-without-order.yaml:3: file: 'ports_notice_cut' is a required property`
  - new: nothing, it stood before `error[schema] examples/broken/28-bus-without-order.yaml:3: file: 'who_sends' is a required property`
  - why: the file has only the mistake that its first line names
- old: `2 errors, 0 warnings, 0 not checked, 0 about invented values, 0 to know`
  - new: `1 errors, 0 warnings, 0 not checked, 0 about invented values, 0 to know`
  - why: the line above this one changes the sum

### examples/broken/30-chain-on-ordinary-cable.yaml

- old: `placeholder[generic-parts] examples/broken/30-chain-on-ordinary-cable.yaml: 3 parts are generic. All their values are invented: physics, drive1, drive2`
  - new: `placeholder[generic-parts] examples/broken/30-chain-on-ordinary-cable.yaml: 2 parts are generic. All their values are invented: drive1, drive2`
  - why: the physics part is gone, and its body stands still
- old: `not-checked[body-mass] examples/broken/30-chain-on-ordinary-cable.yaml arm: has no 'mass' and no 'model', so physics must invent how heavy it is`
  - new: nothing, it stood before `error[tight-chain] examples/broken/30-chain-on-ordinary-cable.yaml wire: drive1 and drive2 pass frames on within a very short time. Join them with a link type that is a tight chain`
  - why: nobody needs to know how heavy a body is that stands still
- old: `notice[cannot-run-yet] examples/broken/30-chain-on-ordinary-cable.yaml: can be checked, but not run: the code of 3 parts does not exist yet (ethercat-servo, mujoco)`
  - new: `notice[cannot-run-yet] examples/broken/30-chain-on-ordinary-cable.yaml: can be checked, but not run: the code of 2 parts does not exist yet (ethercat-servo)`
  - why: the physics part is gone, and its body stands still
- old: `1 errors, 0 warnings, 1 not checked, 1 about invented values, 2 to know`
  - new: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 2 to know`
  - why: the lines above this one change the sum

### examples/broken/34-events-clash.yaml

- old: `notice[cannot-run-yet] examples/broken/34-events-clash.yaml: can be checked, but not run: the code of 2 parts does not exist yet (ethernet-switch)`
  - new: nothing, it stood before `1 errors, 0 warnings, 0 not checked, 1 about invented values, 1 to know`
  - why: the code of ethernet-switch exists now (milestone 3)
- old: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 2 to know`
  - new: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 1 to know`
  - why: the line above this one changes the sum

### examples/broken/35-step-rate-changes-in-run.yaml

- old: `placeholder[generic-parts] examples/broken/35-mass-changes-in-run.yaml: 1 parts are generic. All their values are invented: physics`
  - new: `placeholder[generic-parts] examples/broken/35-step-rate-changes-in-run.yaml: 1 parts are generic. All their values are invented: simulator`
  - why: a stand-in for an outside simulator is in the place of the physics part; the file has a new name
- old: `not-checked[body-mass] examples/broken/35-mass-changes-in-run.yaml robot: has no 'mass' and no 'model', so physics must invent how heavy it is`
  - new: `not-checked[body-mass] examples/broken/35-step-rate-changes-in-run.yaml robot: has no 'mass' and no 'model', so simulator must invent how heavy it is`
  - why: a stand-in for an outside simulator is in the place of the physics part; the file has a new name
- old: `error[fixed-in-run] examples/broken/35-mass-changes-in-run.yaml scenarios.one.events[1]: 'physics.step_rate' cannot change during a run. Use a variant`
  - new: `error[fixed-in-run] examples/broken/35-step-rate-changes-in-run.yaml scenarios.one.events[1]: 'simulator.step_rate' cannot change during a run. Use a variant`
  - why: a stand-in for an outside simulator is in the place of the physics part; the file has a new name
- old: `notice[cannot-run-yet] examples/broken/35-mass-changes-in-run.yaml: can be checked, but not run: the code of 1 parts does not exist yet (differential-drive)`
  - new: `notice[cannot-run-yet] examples/broken/35-step-rate-changes-in-run.yaml: can be checked, but not run: the code of 1 parts does not exist yet (some-simulator)`
  - why: a stand-in for an outside simulator is in the place of the physics part; the file has a new name

### examples/broken/36-restart-kind.yaml

- old: `placeholder[generic-parts] examples/broken/36-restart-kind.yaml: 2 parts are generic. All their values are invented: physics, drive`
  - new: `placeholder[generic-parts] examples/broken/36-restart-kind.yaml: 1 parts are generic. All their values are invented: drive`
  - why: the physics part is gone, and its body stands still
- old: `not-checked[body-mass] examples/broken/36-restart-kind.yaml robot: has no 'mass' and no 'model', so physics must invent how heavy it is`
  - new: nothing, it stood before `error[bad-value] examples/broken/36-restart-kind.yaml scenarios.one.events[1]: can-motor-drive can restart as cold, not as hot`
  - why: nobody needs to know how heavy a body is that stands still
- old: `notice[cannot-run-yet] examples/broken/36-restart-kind.yaml: can be checked, but not run: the code of 2 parts does not exist yet (differential-drive, motor-drive)`
  - new: `notice[cannot-run-yet] examples/broken/36-restart-kind.yaml: can be checked, but not run: the code of 1 parts does not exist yet (motor-drive)`
  - why: the physics part is gone, and its body stands still
- old: `1 errors, 0 warnings, 1 not checked, 1 about invented values, 1 to know`
  - new: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 1 to know`
  - why: the lines above this one change the sum

### examples/broken/41-part-of-a-nanosecond.yaml

- old: `notice[cannot-run-yet] examples/broken/41-part-of-a-nanosecond.yaml: can be checked, but not run: the code of 1 parts does not exist yet (ethernet-switch)`
  - new: nothing, it stood before `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the code of ethernet-switch exists now (milestone 3)
- old: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 1 to know`
  - new: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the line above this one changes the sum

### examples/broken/42-parity-differs.yaml

- old: `placeholder[generic-parts] examples/broken/42-parity-differs.yaml: 3 parts are generic. All their values are invented: physics, gripper, computer`
  - new: `placeholder[generic-parts] examples/broken/42-parity-differs.yaml: 2 parts are generic. All their values are invented: gripper, computer`
  - why: the physics part is gone, and its body stands still
- old: `not-checked[body-mass] examples/broken/42-parity-differs.yaml arm: has no 'mass' and no 'model', so physics must invent how heavy it is`
  - new: nothing, it stood before `notice[cannot-run-yet] examples/broken/42-parity-differs.yaml: can be checked, but not run: the code of 1 parts and 1 links does not exist yet (gripper, rs485-bus)`
  - why: nobody needs to know how heavy a body is that stands still
- old: `notice[cannot-run-yet] examples/broken/42-parity-differs.yaml: can be checked, but not run: the code of 2 parts does not exist yet (gripper, mujoco)`
  - new: `notice[cannot-run-yet] examples/broken/42-parity-differs.yaml: can be checked, but not run: the code of 1 parts and 1 links does not exist yet (gripper, rs485-bus)`
  - why: a link whose code does not exist yet counts too; the physics part is gone, and its body stands still
- old: `1 errors, 0 warnings, 2 not checked, 1 about invented values, 2 to know`
  - new: `1 errors, 0 warnings, 1 not checked, 1 about invented values, 2 to know`
  - why: the lines above this one change the sum

### examples/broken/46-direction-on-a-bus.yaml

- old: `placeholder[generic-parts] examples/broken/46-direction-on-a-bus.yaml: 3 parts are generic. All their values are invented: physics, gripper, computer`
  - new: `placeholder[generic-parts] examples/broken/46-direction-on-a-bus.yaml: 2 parts are generic. All their values are invented: gripper, computer`
  - why: the physics part is gone, and its body stands still
- old: `not-checked[body-mass] examples/broken/46-direction-on-a-bus.yaml arm: has no 'mass' and no 'model', so physics must invent how heavy it is`
  - new: nothing, it stood before `notice[cannot-run-yet] examples/broken/46-direction-on-a-bus.yaml: can be checked, but not run: the code of 1 parts and 1 links does not exist yet (gripper, rs485-bus)`
  - why: nobody needs to know how heavy a body is that stands still
- old: `notice[cannot-run-yet] examples/broken/46-direction-on-a-bus.yaml: can be checked, but not run: the code of 2 parts does not exist yet (gripper, mujoco)`
  - new: `notice[cannot-run-yet] examples/broken/46-direction-on-a-bus.yaml: can be checked, but not run: the code of 1 parts and 1 links does not exist yet (gripper, rs485-bus)`
  - why: a link whose code does not exist yet counts too; the physics part is gone, and its body stands still
- old: `1 errors, 0 warnings, 2 not checked, 1 about invented values, 2 to know`
  - new: `1 errors, 0 warnings, 1 not checked, 1 about invented values, 2 to know`
  - why: the lines above this one change the sum

### examples/broken/48-queue-on-a-cable.yaml

- old: `notice[cannot-run-yet] examples/broken/48-queue-on-a-cable.yaml: can be checked, but not run: the code of 2 parts does not exist yet (ethernet-switch)`
  - new: nothing, it stood before `1 errors, 0 warnings, 0 not checked, 1 about invented values, 1 to know`
  - why: the code of ethernet-switch exists now (milestone 3)
- old: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 2 to know`
  - new: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 1 to know`
  - why: the line above this one changes the sum

### examples/broken/49-gps-without-a-place.yaml

- old: `error[needs-origin] examples/broken/49-gps-without-a-place.yaml gps: receives positioning satellites, so world.origin must say where on Earth the world is`
  - new: `error[needs-origin] examples/broken/49-gps-without-a-place.yaml gps: receives positioning satellites and reads its place on Earth, so world.origin must say where on Earth the world is`
  - why: one missing origin is one mistake, and gives one finding for one part
- old: `error[needs-origin] examples/broken/49-gps-without-a-place.yaml gps: reads its place on Earth, so world.origin must say where the world is`
  - new: nothing, it stood before `notice[cannot-run-yet] examples/broken/49-gps-without-a-place.yaml: can be checked, but not run: the code of 1 parts does not exist yet (gnss-receiver)`
  - why: one missing origin is one mistake, and gives one finding for one part
- old: `2 errors, 0 warnings, 1 not checked, 1 about invented values, 1 to know`
  - new: `1 errors, 0 warnings, 1 not checked, 1 about invented values, 1 to know`
  - why: the line above this one changes the sum

### examples/broken/52-cannot-be-accepted.yaml

- old: `notice[cannot-run-yet] examples/broken/52-cannot-be-accepted.yaml: can be checked, but not run: the code of 1 parts does not exist yet (ethernet-switch)`
  - new: nothing, it stood before `error[not-acceptable] examples/broken/52-cannot-be-accepted.yaml accepted (unknown-type, switch): only these can be accepted: answer-delay, bandwidth, body-mass, built-in-physics, channel-overlap, clock-too-fast, ip-address-twice, ip-networks-differ, max-chunk, must-differ, must-match, no-route, not-set, open-input, port-not-reachable, port-types-differ, power-current, power-voltage, queue, radio-range, signal-level, silent, stop-input, termination, tight-chain, unknown-speed, world-value`
  - why: the code of ethernet-switch exists now (milestone 3)
- old: `error[not-acceptable] examples/broken/52-cannot-be-accepted.yaml accepted (unknown-type, switch): only these can be accepted: answer-delay, bandwidth, body-mass, built-in-physics, channel-overlap, clock-too-fast, ip-address-twice, ip-networks-differ, max-chunk, must-differ, must-match, no-route, not-set, port-not-reachable, port-types-differ, power-current, power-voltage, queue, radio-range, signal-level, silent, termination, tight-chain, unknown-speed, world-value`
  - new: `error[not-acceptable] examples/broken/52-cannot-be-accepted.yaml accepted (unknown-type, switch): only these can be accepted: answer-delay, bandwidth, body-mass, built-in-physics, channel-overlap, clock-too-fast, ip-address-twice, ip-networks-differ, max-chunk, must-differ, must-match, no-route, not-set, open-input, port-not-reachable, port-types-differ, power-current, power-voltage, queue, radio-range, signal-level, silent, stop-input, termination, tight-chain, unknown-speed, world-value`
  - why: the new warnings about open inputs are about whether things fit, so a user can accept them with a reason
- old: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 1 to know`
  - new: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the lines above this one change the sum

### examples/broken/53-accepted-but-gone.yaml

- old: `notice[cannot-run-yet] examples/broken/53-accepted-but-gone.yaml: can be checked, but not run: the code of 1 parts does not exist yet (ethernet-switch)`
  - new: nothing, it stood before `warning[accepted-unused] examples/broken/53-accepted-but-gone.yaml accepted (silent, switch): this finding does not exist any more. Remove the entry`
  - why: the code of ethernet-switch exists now (milestone 3)
- old: `0 errors, 1 warnings, 0 not checked, 1 about invented values, 1 to know`
  - new: `0 errors, 1 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the line above this one changes the sum

### examples/broken/55-shared-pins.yaml

- old: `warning[built-in-physics] examples/broken/55-shared-pins.yaml fc: moves its body with physics inside its own program. A fault in a motor, battery or bus on the canvas will not change the motion`
  - new: nothing, it stood before `1 errors, 1 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the autopilot is switched off in the example now, because a wire for `rc-signal` or `analog` to a part that runs is not built and would be two more mistakes
- old: `not-checked[world-value] examples/broken/55-shared-pins.yaml fc: measures the magnetic field, but neither world.origin nor world.magnetic_field is given`
  - new: nothing, it stood before `1 errors, 1 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the autopilot is switched off in the example now, because a wire for `rc-signal` or `analog` to a part that runs is not built and would be two more mistakes
- old: `not-checked[world-value] examples/broken/55-shared-pins.yaml fc: measures pressure of the air, but world.pressure is not given`
  - new: nothing, it stood before `1 errors, 1 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the autopilot is switched off in the example now, because a wire for `rc-signal` or `analog` to a part that runs is not built and would be two more mistakes
- old: `notice[cannot-run-yet] examples/broken/55-shared-pins.yaml: can be checked, but not run: the code of 1 parts does not exist yet (ardupilot-sitl)`
  - new: nothing, it stood before `1 errors, 1 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the autopilot is switched off in the example now, because a wire for `rc-signal` or `analog` to a part that runs is not built and would be two more mistakes
- old: `1 errors, 2 warnings, 2 not checked, 1 about invented values, 1 to know`
  - new: `1 errors, 1 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the lines above this one change the sum

### examples/broken/60-parity-not-written.yaml

- old: `placeholder[generic-parts] examples/broken/60-parity-not-written.yaml: 3 parts are generic. All their values are invented: physics, gripper, computer`
  - new: `placeholder[generic-parts] examples/broken/60-parity-not-written.yaml: 2 parts are generic. All their values are invented: gripper, computer`
  - why: the physics part is gone, and its body stands still
- old: `not-checked[body-mass] examples/broken/60-parity-not-written.yaml arm: has no 'mass' and no 'model', so physics must invent how heavy it is`
  - new: nothing, it stood before `notice[cannot-run-yet] examples/broken/60-parity-not-written.yaml: can be checked, but not run: the code of 1 parts and 1 links does not exist yet (gripper, rs485-bus)`
  - why: nobody needs to know how heavy a body is that stands still
- old: `notice[cannot-run-yet] examples/broken/60-parity-not-written.yaml: can be checked, but not run: the code of 2 parts does not exist yet (gripper, mujoco)`
  - new: `notice[cannot-run-yet] examples/broken/60-parity-not-written.yaml: can be checked, but not run: the code of 1 parts and 1 links does not exist yet (gripper, rs485-bus)`
  - why: a link whose code does not exist yet counts too; the physics part is gone, and its body stands still
- old: `0 errors, 1 warnings, 2 not checked, 1 about invented values, 2 to know`
  - new: `0 errors, 1 warnings, 1 not checked, 1 about invented values, 2 to know`
  - why: the lines above this one change the sum

### examples/broken/64-power-nobody-found.yaml

- old: `notice[cannot-run-yet] examples/broken/64-power-nobody-found.yaml: can be checked, but not run: the code of 1 parts does not exist yet (battery)`
  - new: nothing, it stood before `warning[silent] examples/broken/64-power-nobody-found.yaml battery: has no way to run yet. It will be silent in a run`
  - why: the battery has no behaviour any more, so no code of it is missing
- old: nothing
  - new: `warning[silent] examples/broken/64-power-nobody-found.yaml battery: has no way to run yet. It will be silent in a run`
  - why: the definition of the battery has no behaviour any more: nobody simulates it, and the checker says so (milestone 3)
- old: `0 errors, 0 warnings, 1 not checked, 2 about invented values, 1 to know`
  - new: `0 errors, 1 warnings, 1 not checked, 2 about invented values, 0 to know`
  - why: the lines above this one change the sum

### examples/broken/67-radio-rules-missing.yaml

- old: `notice[cannot-run-yet] examples/broken/67-radio-rules-missing.yaml: can be checked, but not run: the code of 1 parts does not exist yet (ethernet-switch)`
  - new: nothing, it stood before `0 errors, 0 warnings, 1 not checked, 1 about invented values, 0 to know`
  - why: the code of ethernet-switch exists now (milestone 3)
- old: `0 errors, 0 warnings, 1 not checked, 1 about invented values, 1 to know`
  - new: `0 errors, 0 warnings, 1 not checked, 1 about invented values, 0 to know`
  - why: the line above this one changes the sum

### examples/broken/74-ethernet-speed-nobody-found.yaml

- old: `notice[cannot-run-yet] examples/broken/74-ethernet-speed-nobody-found.yaml: can be checked, but not run: the code of 1 parts does not exist yet (ethernet-switch)`
  - new: nothing, it stood before `0 errors, 1 warnings, 1 not checked, 1 about invented values, 1 to know`
  - why: the code of ethernet-switch exists now (milestone 3)
- old: `0 errors, 1 warnings, 1 not checked, 1 about invented values, 2 to know`
  - new: `0 errors, 1 warnings, 1 not checked, 1 about invented values, 1 to know`
  - why: the line above this one changes the sum

### examples/broken/82-too-many-watts.yaml

- old: nothing
  - new: `warning[silent] examples/broken/82-too-many-watts.yaml battery: has no way to run yet. It will be silent in a run`
  - why: the definition of the battery has no behaviour any more: nobody simulates it, and the checker says so (milestone 3)
- old: `notice[cannot-run-yet] examples/broken/82-too-many-watts.yaml: can be checked, but not run: the code of 1 parts does not exist yet (battery)`
  - new: nothing, it stood before `1 errors, 2 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the battery has no behaviour any more, so no code of it is missing
- old: `1 errors, 1 warnings, 0 not checked, 1 about invented values, 1 to know`
  - new: `1 errors, 2 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the lines above this one change the sum

### examples/broken/83-supply-too-weak.yaml

- old: nothing
  - new: `warning[silent] examples/broken/83-supply-too-weak.yaml battery: has no way to run yet. It will be silent in a run`
  - why: the definition of the battery has no behaviour any more: nobody simulates it, and the checker says so (milestone 3)
- old: `notice[cannot-run-yet] examples/broken/83-supply-too-weak.yaml: can be checked, but not run: the code of 1 parts does not exist yet (battery)`
  - new: nothing, it stood before `1 errors, 2 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the battery has no behaviour any more, so no code of it is missing
- old: `1 errors, 1 warnings, 0 not checked, 1 about invented values, 1 to know`
  - new: `1 errors, 2 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the lines above this one change the sum

### examples/broken/93-pause-gets-lost.yaml

- old: nothing
  - new: `notice[cannot-run-yet] examples/broken/93-pause-gets-lost.yaml: can be checked, but not run: the code of 1 links does not exist yet (rs485-bus)`
  - why: a link whose code does not exist yet counts too
- old: `1 errors, 1 warnings, 0 not checked, 1 about invented values, 1 to know`
  - new: `1 errors, 1 warnings, 0 not checked, 1 about invented values, 2 to know`
  - why: the line above this one changes the sum

### examples/broken/99-radios-on-two-channels.yaml

- old: `notice[cannot-run-yet] examples/broken/99-radios-on-two-channels.yaml: can be checked, but not run: the code of 2 parts does not exist yet (transparent-serial-radio)`
  - new: `notice[cannot-run-yet] examples/broken/99-radios-on-two-channels.yaml: can be checked, but not run: the code of 2 parts and 1 links does not exist yet (distance-and-airtime, transparent-serial-radio)`
  - why: a link whose code does not exist yet counts too

### examples/broken/104-wall-in-metres-of-loss.yaml

- old: `notice[cannot-run-yet] examples/broken/104-wall-in-metres-of-loss.yaml: can be checked, but not run: the code of 1 parts does not exist yet (ethernet-switch)`
  - new: nothing, it stood before `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the code of ethernet-switch exists now (milestone 3)
- old: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 1 to know`
  - new: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the line above this one changes the sum

### examples/broken/105-channel-and-frequency.yaml

- old: `notice[cannot-run-yet] examples/broken/105-channel-and-frequency.yaml: can be checked, but not run: the code of 2 parts does not exist yet (transparent-serial-radio)`
  - new: `notice[cannot-run-yet] examples/broken/105-channel-and-frequency.yaml: can be checked, but not run: the code of 2 parts and 1 links does not exist yet (distance-and-airtime, transparent-serial-radio)`
  - why: a link whose code does not exist yet counts too

### examples/broken/113-new-channel-in-a-variant.yaml

- old: `notice[cannot-run-yet] examples/broken/113-new-channel-in-a-variant.yaml: can be checked, but not run: the code of 2 parts does not exist yet (transparent-serial-radio)`
  - new: `notice[cannot-run-yet] examples/broken/113-new-channel-in-a-variant.yaml: can be checked, but not run: the code of 2 parts and 1 links does not exist yet (distance-and-airtime, transparent-serial-radio)`
  - why: a link whose code does not exist yet counts too

### examples/broken/115-two-pairs-in-one-air.yaml

- old: `notice[cannot-run-yet] examples/broken/115-two-pairs-in-one-air.yaml: can be checked, but not run: the code of 4 parts does not exist yet (framed-telemetry-radio)`
  - new: `notice[cannot-run-yet] examples/broken/115-two-pairs-in-one-air.yaml: can be checked, but not run: the code of 4 parts and 1 links does not exist yet (distance-and-airtime, framed-telemetry-radio)`
  - why: a link whose code does not exist yet counts too

### examples/broken/117-assembly-with-its-own-simulator.yaml

- old: `error[assembly-motion] examples/broken/117-assembly-with-its-own-physics.yaml base: an assembly cannot bring its own physics: two robots could then never push each other. Write motion: free. The project names the physics`
  - new: nothing, it stood before `placeholder[generic-parts] examples/broken/117-assembly-with-its-own-simulator.yaml: 1 parts are generic. All their values are invented: robot/simulator`
  - why: it stands in its new form after the next line
- old: `placeholder[generic-parts] examples/broken/117-assembly-with-its-own-physics.yaml: 1 parts are generic. All their values are invented: physics`
  - new: `placeholder[generic-parts] examples/broken/117-assembly-with-its-own-simulator.yaml: 1 parts are generic. All their values are invented: robot/simulator`
  - why: a stand-in for an outside simulator is in the place of the physics part; the file has a new name
- old: nothing
  - new: `error[assembly-motion] examples/broken/117-assembly-with-its-own-simulator.yaml robot/base: is moved by robot/simulator, which can move many bodies, and an assembly cannot bring such a part: two robots could then never push each other. Write motion: free. The project names the part that moves it`
  - why: the part has `moves: many-bodies`, and only such a part cannot be inside an assembly now (milestone 3), so the finding stands at the body and names the part; the assembly is in a library beside the example, and a project uses it; the file has a new name
- old: nothing
  - new: `notice[cannot-run-yet] examples/broken/117-assembly-with-its-own-simulator.yaml: can be checked, but not run: the code of 1 parts does not exist yet (some-simulator)`
  - why: a project says whether it can run; a lone definition did not
- old: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - new: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 1 to know`
  - why: the lines above this one change the sum

### examples/broken/118-nobody-moves-the-robot.yaml

- old: `error[motion-source] examples/broken/118-nobody-moves-the-robot.yaml robot: nobody says who moves its body 'robot/base'. Write motion: { by: <the physics part> } on this assembly, or motion: fixed`
  - new: `error[motion-source] examples/broken/118-nobody-moves-the-robot.yaml robot: nobody says who moves its body 'robot/base'. Write motion: { by: <the part that moves it> } on this assembly, or motion: fixed`
  - why: the word physics left the sentence, because it is also true for a written path

### examples/broken/119-switching-off-the-simulator.yaml

- old: `placeholder[generic-parts] examples/broken/119-switching-off-the-physics.yaml: 1 parts are generic. All their values are invented: physics`
  - new: `placeholder[generic-parts] examples/broken/119-switching-off-the-simulator.yaml: 1 parts are generic. All their values are invented: simulator`
  - why: a stand-in for an outside simulator is in the place of the physics part; the file has a new name
- old: `error[motion-source] examples/broken/119-switching-off-the-physics.yaml scenarios.one.events[1]: 'physics' is physics and no device, so it cannot be switched off. The world would stand still`
  - new: `error[motion-source] examples/broken/119-switching-off-the-simulator.yaml scenarios.one.events[1]: 'simulator' moves a body and is no device, so it cannot be switched off. The world would stand still`
  - why: a stand-in for an outside simulator is in the place of the physics part; the file has a new name; the word physics left the sentence, because it is also true for a written path
- old: `notice[cannot-run-yet] examples/broken/119-switching-off-the-physics.yaml: can be checked, but not run: the code of 1 parts does not exist yet (differential-drive)`
  - new: `notice[cannot-run-yet] examples/broken/119-switching-off-the-simulator.yaml: can be checked, but not run: the code of 1 parts does not exist yet (some-simulator)`
  - why: a stand-in for an outside simulator is in the place of the physics part; the file has a new name

### examples/broken/130-how-heavy-is-it.yaml

- old: `placeholder[generic-parts] examples/broken/130-how-heavy-is-it.yaml: 1 parts are generic. All their values are invented: physics`
  - new: `placeholder[generic-parts] examples/broken/130-how-heavy-is-it.yaml: 1 parts are generic. All their values are invented: simulator`
  - why: a stand-in for an outside simulator is in the place of the physics part
- old: `not-checked[body-mass] examples/broken/130-how-heavy-is-it.yaml robot: has no 'mass' and no 'model', so physics must invent how heavy it is`
  - new: `not-checked[body-mass] examples/broken/130-how-heavy-is-it.yaml robot: has no 'mass' and no 'model', so simulator must invent how heavy it is`
  - why: a stand-in for an outside simulator is in the place of the physics part
- old: `notice[cannot-run-yet] examples/broken/130-how-heavy-is-it.yaml: can be checked, but not run: the code of 1 parts does not exist yet (differential-drive)`
  - new: `notice[cannot-run-yet] examples/broken/130-how-heavy-is-it.yaml: can be checked, but not run: the code of 1 parts does not exist yet (some-simulator)`
  - why: a stand-in for an outside simulator is in the place of the physics part

### examples/broken/132-how-far-does-it-hear.yaml

- old: `notice[cannot-run-yet] examples/broken/132-how-far-does-it-hear.yaml: can be checked, but not run: the code of 2 parts does not exist yet (framed-telemetry-radio)`
  - new: `notice[cannot-run-yet] examples/broken/132-how-far-does-it-hear.yaml: can be checked, but not run: the code of 2 parts and 1 links does not exist yet (distance-and-airtime, framed-telemetry-radio)`
  - why: a link whose code does not exist yet counts too

### examples/broken/135-code-does-not-exist-yet.yaml

- old: `placeholder[generic-parts] examples/broken/135-code-does-not-exist-yet.yaml: 1 parts are generic. All their values are invented: button`
  - new: `placeholder[generic-parts] examples/broken/135-code-does-not-exist-yet.yaml: 1 parts are generic. All their values are invented: bridge`
  - why: the code of the stop button exists now (milestone 3), so the example has another part
- old: `notice[cannot-run-yet] examples/broken/135-code-does-not-exist-yet.yaml: can be checked, but not run: the code of 1 parts does not exist yet (contact)`
  - new: `notice[cannot-run-yet] examples/broken/135-code-does-not-exist-yet.yaml: can be checked, but not run: the code of 1 parts does not exist yet (serial-ip-bridge)`
  - why: the code of the stop button exists now (milestone 3), so the example has another part

### examples/broken/136-moves-a-joint-that-is-not-there.yaml

- old: `notice[cannot-run-yet] examples/broken/136-moves-a-joint-that-is-not-there.yaml: can be checked, but not run: the code of 1 parts does not exist yet (contact)`
  - new: nothing, it stood before `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the code of contact exists now (milestone 3)
- old: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 1 to know`
  - new: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the line above this one changes the sum

### examples/broken/144-place-in-volts.yaml

- old: `notice[cannot-run-yet] examples/broken/144-place-in-volts.yaml: can be checked, but not run: the code of 1 parts does not exist yet (contact)`
  - new: nothing, it stood before `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the code of contact exists now (milestone 3)
- old: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 1 to know`
  - new: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the line above this one changes the sum

### examples/broken/145-turned-by-metres.yaml

- old: `notice[cannot-run-yet] examples/broken/145-turned-by-metres.yaml: can be checked, but not run: the code of 1 parts does not exist yet (contact)`
  - new: nothing, it stood before `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the code of contact exists now (milestone 3)
- old: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 1 to know`
  - new: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the line above this one changes the sum

### examples/broken/146-starts-before-the-start.yaml

- old: `notice[cannot-run-yet] examples/broken/146-starts-before-the-start.yaml: can be checked, but not run: the code of 1 parts does not exist yet (contact)`
  - new: nothing, it stood before `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the code of contact exists now (milestone 3)
- old: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 1 to know`
  - new: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 0 to know`
  - why: the line above this one changes the sum

### examples/broken/150-two-ports-send-on-one-bus.yaml

- old: nothing
  - new: `notice[cannot-run-yet] examples/broken/150-two-ports-send-on-one-bus.yaml: can be checked, but not run: the code of 1 links does not exist yet (rs485-bus)`
  - why: a link whose code does not exist yet counts too
- old: `1 errors, 1 warnings, 1 not checked, 0 about invented values, 1 to know`
  - new: `1 errors, 1 warnings, 1 not checked, 0 about invented values, 2 to know`
  - why: the line above this one changes the sum

### examples/broken/164-loses-more-than-everything.yaml

- old: nothing
  - new: `notice[cannot-run-yet] examples/broken/164-loses-more-than-everything.yaml: can be checked, but not run: the code of 1 links does not exist yet (distance-and-airtime)`
  - why: a link whose code does not exist yet counts too
- old: `1 errors, 2 warnings, 0 not checked, 0 about invented values, 1 to know`
  - new: `1 errors, 2 warnings, 0 not checked, 0 about invented values, 2 to know`
  - why: the line above this one changes the sum

### library/components/multibody-physics.yaml

- old: `0 errors, 0 warnings, 0 not checked, 0 about invented values, 0 to know`
  - new: nothing, the file is gone
  - why: MechMesh simulates no motion, so its physics parts left the library
- old: `exit 0`
  - new: nothing, the file is gone
  - why: MechMesh simulates no motion, so its physics parts left the library

### library/components/multirotor-physics.yaml

- old: `0 errors, 0 warnings, 0 not checked, 0 about invented values, 0 to know`
  - new: nothing, the file is gone
  - why: MechMesh simulates no motion, so its physics parts left the library
- old: `exit 0`
  - new: nothing, the file is gone
  - why: MechMesh simulates no motion, so its physics parts left the library

### library/components/wheeled-physics.yaml

- old: `0 errors, 0 warnings, 0 not checked, 0 about invented values, 0 to know`
  - new: nothing, the file is gone
  - why: MechMesh simulates no motion, so its physics parts left the library
- old: `exit 0`
  - new: nothing, the file is gone
  - why: MechMesh simulates no motion, so its physics parts left the library
