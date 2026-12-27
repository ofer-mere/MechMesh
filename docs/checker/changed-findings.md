# Changed lines in the expected findings

The files in `crates/mm-check/tests/data/findings/` say what the checker prints for each file of `library/` and `examples/`. The Python prototype wrote them. It is frozen now, and **the Rust checker is the reference**. So such a file changes only when somebody decides that the checker shall say something else, and each changed line is listed here with its reason.

A test (`the_list_of_changes_is_complete` in `reference_findings.rs`) takes these entries back, one by one, and must then find exactly the lines that the prototype wrote. So no line can change without an entry, and no entry can be wrong.

The files are written again with `cargo test -p mm-check --test reference_findings -- --ignored`.

**Entries: 60.** All of them come from one decision of 27 December 2026: a link whose code does not exist yet counts in the notice `cannot-run-yet`, as a part does. The other decisions of that day changed nothing in these files.

### examples/outside-library

- old: `notice[cannot-run-yet] examples/outside-library/project.yaml: can be checked, but not run: the code of 4 parts does not exist yet (gripper, register-device, renode)`
  - new: `notice[cannot-run-yet] examples/outside-library/project.yaml: can be checked, but not run: the code of 4 parts and 3 links does not exist yet (gripper, i2c-bus, register-device, renode, rs485-bus, serial-wire)`
  - why: a link whose code does not exist yet counts too

### examples/arm/project.yaml

- old: `notice[cannot-run-yet] examples/arm/project.yaml: can be checked, but not run: the code of 12 parts does not exist yet (contact, ethercat-servo, modbus-device, motor-drive, mujoco, test-pattern-camera)`
  - new: `notice[cannot-run-yet] examples/arm/project.yaml: can be checked, but not run: the code of 12 parts and 11 links does not exist yet (can-bus, contact, ethercat-servo, ethercat-wire, ethernet-wire, modbus-device, motor-drive, mujoco, rs485-bus, signal-wire, test-pattern-camera, usb-wire)`
  - why: a link whose code does not exist yet counts too

### examples/draft4/project.yaml

- old: `notice[cannot-run-yet] examples/draft4/project.yaml: can be checked, but not run: the code of 4 parts does not exist yet (differential-drive, gnss-receiver, motor-drive)`
  - new: `notice[cannot-run-yet] examples/draft4/project.yaml: can be checked, but not run: the code of 4 parts and 3 links does not exist yet (can-bus, differential-drive, distance-and-airtime, gnss-receiver, motor-drive, serial-wire)`
  - why: a link whose code does not exist yet counts too

### examples/ground-robot/project.yaml

- old: `notice[cannot-run-yet] examples/ground-robot/project.yaml: can be checked, but not run: the code of 16 parts does not exist yet (battery, contact, differential-drive, ethernet-switch, gnss-receiver, imu-registers, lidar-udp, motor-drive, register-device, renode, serial-ip-bridge, test-pattern-camera, transparent-serial-radio, wifi-station)`
  - new: `notice[cannot-run-yet] examples/ground-robot/project.yaml: can be checked, but not run: the code of 16 parts and 13 links does not exist yet (battery, can-bus, contact, differential-drive, distance-and-airtime, ethernet-switch, ethernet-wire, gnss-receiver, i2c-bus, imu-registers, lidar-udp, motor-drive, register-device, renode, serial-ip-bridge, serial-wire, signal-wire, test-pattern-camera, transparent-serial-radio, usb-wire, wifi-station)`
  - why: a link whose code does not exist yet counts too

### examples/outside-library/project.yaml

- old: `notice[cannot-run-yet] examples/outside-library/project.yaml: can be checked, but not run: the code of 4 parts does not exist yet (gripper, register-device, renode)`
  - new: `notice[cannot-run-yet] examples/outside-library/project.yaml: can be checked, but not run: the code of 4 parts and 3 links does not exist yet (gripper, i2c-bus, register-device, renode, rs485-bus, serial-wire)`
  - why: a link whose code does not exist yet counts too

### examples/team/project.yaml

- old: `notice[cannot-run-yet] examples/team/project.yaml: can be checked, but not run: the code of 23 parts does not exist yet (differential-drive, gnss-receiver, ip-mesh-radio, motor-drive, noise-source)`
  - new: `notice[cannot-run-yet] examples/team/project.yaml: can be checked, but not run: the code of 23 parts and 17 links does not exist yet (can-bus, differential-drive, distance-and-airtime, ethernet-wire, gnss-receiver, ip-mesh-radio, motor-drive, noise-source, serial-wire)`
  - why: a link whose code does not exist yet counts too

### examples/broken/08-wrong-unit.yaml

- old: `notice[cannot-run-yet] examples/broken/08-wrong-unit.yaml: can be checked, but not run: the code of 2 parts does not exist yet (ethernet-switch)`
  - new: `notice[cannot-run-yet] examples/broken/08-wrong-unit.yaml: can be checked, but not run: the code of 2 parts and 1 links does not exist yet (ethernet-switch, ethernet-wire)`
  - why: a link whose code does not exist yet counts too

### examples/broken/09-baud-mismatch.yaml

- old: `notice[cannot-run-yet] examples/broken/09-baud-mismatch.yaml: can be checked, but not run: the code of 2 parts does not exist yet (gnss-receiver, serial-ip-bridge)`
  - new: `notice[cannot-run-yet] examples/broken/09-baud-mismatch.yaml: can be checked, but not run: the code of 2 parts and 1 links does not exist yet (gnss-receiver, serial-ip-bridge, serial-wire)`
  - why: a link whose code does not exist yet counts too

### examples/broken/10-same-node-id.yaml

- old: `notice[cannot-run-yet] examples/broken/10-same-node-id.yaml: can be checked, but not run: the code of 3 parts does not exist yet (differential-drive, motor-drive)`
  - new: `notice[cannot-run-yet] examples/broken/10-same-node-id.yaml: can be checked, but not run: the code of 3 parts and 1 links does not exist yet (can-bus, differential-drive, motor-drive)`
  - why: a link whose code does not exist yet counts too

### examples/broken/11-wrong-port-kind.yaml

- old: `notice[cannot-run-yet] examples/broken/11-wrong-port-kind.yaml: can be checked, but not run: the code of 2 parts does not exist yet (ethernet-switch, gnss-receiver)`
  - new: `notice[cannot-run-yet] examples/broken/11-wrong-port-kind.yaml: can be checked, but not run: the code of 2 parts and 1 links does not exist yet (ethernet-switch, ethernet-wire, gnss-receiver)`
  - why: a link whose code does not exist yet counts too

### examples/broken/14-ip-through-switch.yaml

- old: `notice[cannot-run-yet] examples/broken/14-ip-through-switch.yaml: can be checked, but not run: the code of 3 parts does not exist yet (ethernet-switch, lidar-udp)`
  - new: `notice[cannot-run-yet] examples/broken/14-ip-through-switch.yaml: can be checked, but not run: the code of 3 parts and 2 links does not exist yet (ethernet-switch, ethernet-wire, lidar-udp)`
  - why: a link whose code does not exist yet counts too

### examples/broken/16-loss-on-can.yaml

- old: `notice[cannot-run-yet] examples/broken/16-loss-on-can.yaml: can be checked, but not run: the code of 2 parts does not exist yet (renode)`
  - new: `notice[cannot-run-yet] examples/broken/16-loss-on-can.yaml: can be checked, but not run: the code of 2 parts and 1 links does not exist yet (can-bus, renode)`
  - why: a link whose code does not exist yet counts too

### examples/broken/29-fault-not-declared.yaml

- old: `notice[cannot-run-yet] examples/broken/29-fault-not-declared.yaml: can be checked, but not run: the code of 1 parts does not exist yet (imu-registers)`
  - new: `notice[cannot-run-yet] examples/broken/29-fault-not-declared.yaml: can be checked, but not run: the code of 1 parts and 1 links does not exist yet (i2c-bus, imu-registers)`
  - why: a link whose code does not exist yet counts too

### examples/broken/30-chain-on-ordinary-cable.yaml

- old: `notice[cannot-run-yet] examples/broken/30-chain-on-ordinary-cable.yaml: can be checked, but not run: the code of 3 parts does not exist yet (ethercat-servo, mujoco)`
  - new: `notice[cannot-run-yet] examples/broken/30-chain-on-ordinary-cable.yaml: can be checked, but not run: the code of 3 parts and 1 links does not exist yet (ethercat-servo, ethernet-wire, mujoco)`
  - why: a link whose code does not exist yet counts too

### examples/broken/34-events-clash.yaml

- old: `notice[cannot-run-yet] examples/broken/34-events-clash.yaml: can be checked, but not run: the code of 2 parts does not exist yet (ethernet-switch)`
  - new: `notice[cannot-run-yet] examples/broken/34-events-clash.yaml: can be checked, but not run: the code of 2 parts and 1 links does not exist yet (ethernet-switch, ethernet-wire)`
  - why: a link whose code does not exist yet counts too

### examples/broken/42-parity-differs.yaml

- old: `notice[cannot-run-yet] examples/broken/42-parity-differs.yaml: can be checked, but not run: the code of 2 parts does not exist yet (gripper, mujoco)`
  - new: `notice[cannot-run-yet] examples/broken/42-parity-differs.yaml: can be checked, but not run: the code of 2 parts and 1 links does not exist yet (gripper, mujoco, rs485-bus)`
  - why: a link whose code does not exist yet counts too

### examples/broken/43-not-the-intended-speed.yaml

- old: `notice[cannot-run-yet] examples/broken/43-not-the-intended-speed.yaml: can be checked, but not run: the code of 2 parts does not exist yet (renode)`
  - new: `notice[cannot-run-yet] examples/broken/43-not-the-intended-speed.yaml: can be checked, but not run: the code of 2 parts and 1 links does not exist yet (can-bus, renode)`
  - why: a link whose code does not exist yet counts too

### examples/broken/44-three-terminators.yaml

- old: `notice[cannot-run-yet] examples/broken/44-three-terminators.yaml: can be checked, but not run: the code of 3 parts does not exist yet (renode)`
  - new: `notice[cannot-run-yet] examples/broken/44-three-terminators.yaml: can be checked, but not run: the code of 3 parts and 1 links does not exist yet (can-bus, renode)`
  - why: a link whose code does not exist yet counts too

### examples/broken/45-terminator-in-the-middle.yaml

- old: `notice[cannot-run-yet] examples/broken/45-terminator-in-the-middle.yaml: can be checked, but not run: the code of 3 parts does not exist yet (renode)`
  - new: `notice[cannot-run-yet] examples/broken/45-terminator-in-the-middle.yaml: can be checked, but not run: the code of 3 parts and 1 links does not exist yet (can-bus, renode)`
  - why: a link whose code does not exist yet counts too

### examples/broken/46-direction-on-a-bus.yaml

- old: `notice[cannot-run-yet] examples/broken/46-direction-on-a-bus.yaml: can be checked, but not run: the code of 2 parts does not exist yet (gripper, mujoco)`
  - new: `notice[cannot-run-yet] examples/broken/46-direction-on-a-bus.yaml: can be checked, but not run: the code of 2 parts and 1 links does not exist yet (gripper, mujoco, rs485-bus)`
  - why: a link whose code does not exist yet counts too

### examples/broken/48-queue-on-a-cable.yaml

- old: `notice[cannot-run-yet] examples/broken/48-queue-on-a-cable.yaml: can be checked, but not run: the code of 2 parts does not exist yet (ethernet-switch)`
  - new: `notice[cannot-run-yet] examples/broken/48-queue-on-a-cable.yaml: can be checked, but not run: the code of 2 parts and 1 links does not exist yet (ethernet-switch, ethernet-wire)`
  - why: a link whose code does not exist yet counts too

### examples/broken/51-too-much-data.yaml

- old: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 1 to know`
  - new: `notice[cannot-run-yet] examples/broken/51-too-much-data.yaml: can be checked, but not run: the code of 1 links does not exist yet (serial-wire)`
  - why: a link whose code does not exist yet counts too
- old: nothing
  - new: `1 errors, 0 warnings, 0 not checked, 1 about invented values, 2 to know`
  - why: the line above this one changes the sum

### examples/broken/55-shared-pins.yaml

- old: `notice[cannot-run-yet] examples/broken/55-shared-pins.yaml: can be checked, but not run: the code of 1 parts does not exist yet (ardupilot-sitl)`
  - new: `notice[cannot-run-yet] examples/broken/55-shared-pins.yaml: can be checked, but not run: the code of 1 parts and 2 links does not exist yet (ardupilot-sitl, signal-wire)`
  - why: a link whose code does not exist yet counts too

### examples/broken/56-low-voltage-serial.yaml

- old: `notice[cannot-run-yet] examples/broken/56-low-voltage-serial.yaml: can be checked, but not run: the code of 1 parts does not exist yet (renode)`
  - new: `notice[cannot-run-yet] examples/broken/56-low-voltage-serial.yaml: can be checked, but not run: the code of 1 parts and 1 links does not exist yet (renode, serial-wire)`
  - why: a link whose code does not exist yet counts too

### examples/broken/60-parity-not-written.yaml

- old: `notice[cannot-run-yet] examples/broken/60-parity-not-written.yaml: can be checked, but not run: the code of 2 parts does not exist yet (gripper, mujoco)`
  - new: `notice[cannot-run-yet] examples/broken/60-parity-not-written.yaml: can be checked, but not run: the code of 2 parts and 1 links does not exist yet (gripper, mujoco, rs485-bus)`
  - why: a link whose code does not exist yet counts too

### examples/broken/62-limited-link-without-queue.yaml

- old: `0 errors, 0 warnings, 2 not checked, 1 about invented values, 1 to know`
  - new: `notice[cannot-run-yet] examples/broken/62-limited-link-without-queue.yaml: can be checked, but not run: the code of 1 links does not exist yet (ethernet-wire)`
  - why: a link whose code does not exist yet counts too
- old: nothing
  - new: `0 errors, 0 warnings, 2 not checked, 1 about invented values, 2 to know`
  - why: the line above this one changes the sum

### examples/broken/63-speed-nobody-found.yaml

- old: `notice[cannot-run-yet] examples/broken/63-speed-nobody-found.yaml: can be checked, but not run: the code of 1 parts does not exist yet (imu-registers)`
  - new: `notice[cannot-run-yet] examples/broken/63-speed-nobody-found.yaml: can be checked, but not run: the code of 1 parts and 1 links does not exist yet (i2c-bus, imu-registers)`
  - why: a link whose code does not exist yet counts too

### examples/broken/65-voltage-nobody-found.yaml

- old: `0 errors, 2 warnings, 1 not checked, 0 about invented values, 1 to know`
  - new: `notice[cannot-run-yet] examples/broken/65-voltage-nobody-found.yaml: can be checked, but not run: the code of 1 links does not exist yet (serial-wire)`
  - why: a link whose code does not exist yet counts too
- old: nothing
  - new: `0 errors, 2 warnings, 1 not checked, 0 about invented values, 2 to know`
  - why: the line above this one changes the sum

### examples/broken/68-same-number-on-a-board.yaml

- old: `1 errors, 0 warnings, 1 not checked, 2 about invented values, 1 to know`
  - new: `notice[cannot-run-yet] examples/broken/68-same-number-on-a-board.yaml: can be checked, but not run: the code of 1 links does not exist yet (can-bus)`
  - why: a link whose code does not exist yet counts too
- old: nothing
  - new: `1 errors, 0 warnings, 1 not checked, 2 about invented values, 2 to know`
  - why: the line above this one changes the sum

### examples/broken/74-ethernet-speed-nobody-found.yaml

- old: `notice[cannot-run-yet] examples/broken/74-ethernet-speed-nobody-found.yaml: can be checked, but not run: the code of 1 parts does not exist yet (ethernet-switch)`
  - new: `notice[cannot-run-yet] examples/broken/74-ethernet-speed-nobody-found.yaml: can be checked, but not run: the code of 1 parts and 1 links does not exist yet (ethernet-switch, ethernet-wire)`
  - why: a link whose code does not exist yet counts too

### examples/broken/76-clock-too-fast.yaml

- old: `notice[cannot-run-yet] examples/broken/76-clock-too-fast.yaml: can be checked, but not run: the code of 2 parts does not exist yet (imu-registers, renode)`
  - new: `notice[cannot-run-yet] examples/broken/76-clock-too-fast.yaml: can be checked, but not run: the code of 2 parts and 1 links does not exist yet (i2c-bus, imu-registers, renode)`
  - why: a link whose code does not exist yet counts too

### examples/broken/80-role-not-chosen.yaml

- old: `notice[cannot-run-yet] examples/broken/80-role-not-chosen.yaml: can be checked, but not run: the code of 1 parts does not exist yet (renode)`
  - new: `notice[cannot-run-yet] examples/broken/80-role-not-chosen.yaml: can be checked, but not run: the code of 1 parts and 1 links does not exist yet (i2c-bus, renode)`
  - why: a link whose code does not exist yet counts too

### examples/broken/93-pause-gets-lost.yaml

- old: `1 errors, 1 warnings, 0 not checked, 1 about invented values, 1 to know`
  - new: `notice[cannot-run-yet] examples/broken/93-pause-gets-lost.yaml: can be checked, but not run: the code of 1 links does not exist yet (rs485-bus)`
  - why: a link whose code does not exist yet counts too
- old: nothing
  - new: `1 errors, 1 warnings, 0 not checked, 1 about invented values, 2 to know`
  - why: the line above this one changes the sum

### examples/broken/99-radios-on-two-channels.yaml

- old: `notice[cannot-run-yet] examples/broken/99-radios-on-two-channels.yaml: can be checked, but not run: the code of 2 parts does not exist yet (transparent-serial-radio)`
  - new: `notice[cannot-run-yet] examples/broken/99-radios-on-two-channels.yaml: can be checked, but not run: the code of 2 parts and 1 links does not exist yet (distance-and-airtime, transparent-serial-radio)`
  - why: a link whose code does not exist yet counts too

### examples/broken/105-channel-and-frequency.yaml

- old: `notice[cannot-run-yet] examples/broken/105-channel-and-frequency.yaml: can be checked, but not run: the code of 2 parts does not exist yet (transparent-serial-radio)`
  - new: `notice[cannot-run-yet] examples/broken/105-channel-and-frequency.yaml: can be checked, but not run: the code of 2 parts and 1 links does not exist yet (distance-and-airtime, transparent-serial-radio)`
  - why: a link whose code does not exist yet counts too

### examples/broken/106-voltages-without-a-rule.yaml

- old: `notice[cannot-run-yet] examples/broken/106-voltages-without-a-rule.yaml: can be checked, but not run: the code of 1 parts does not exist yet (renode)`
  - new: `notice[cannot-run-yet] examples/broken/106-voltages-without-a-rule.yaml: can be checked, but not run: the code of 1 parts and 1 links does not exist yet (renode, serial-wire)`
  - why: a link whose code does not exist yet counts too

### examples/broken/113-new-channel-in-a-variant.yaml

- old: `notice[cannot-run-yet] examples/broken/113-new-channel-in-a-variant.yaml: can be checked, but not run: the code of 2 parts does not exist yet (transparent-serial-radio)`
  - new: `notice[cannot-run-yet] examples/broken/113-new-channel-in-a-variant.yaml: can be checked, but not run: the code of 2 parts and 1 links does not exist yet (distance-and-airtime, transparent-serial-radio)`
  - why: a link whose code does not exist yet counts too

### examples/broken/115-two-pairs-in-one-air.yaml

- old: `notice[cannot-run-yet] examples/broken/115-two-pairs-in-one-air.yaml: can be checked, but not run: the code of 4 parts does not exist yet (framed-telemetry-radio)`
  - new: `notice[cannot-run-yet] examples/broken/115-two-pairs-in-one-air.yaml: can be checked, but not run: the code of 4 parts and 1 links does not exist yet (distance-and-airtime, framed-telemetry-radio)`
  - why: a link whose code does not exist yet counts too

### examples/broken/116-can-in-the-program-layer.yaml

- old: `notice[cannot-run-yet] examples/broken/116-can-in-the-program-layer.yaml: can be checked, but not run: the code of 1 parts does not exist yet (motor-drive)`
  - new: `notice[cannot-run-yet] examples/broken/116-can-in-the-program-layer.yaml: can be checked, but not run: the code of 1 parts and 1 links does not exist yet (can-bus, motor-drive)`
  - why: a link whose code does not exist yet counts too

### examples/broken/118-nobody-moves-the-robot.yaml

- old: `notice[cannot-run-yet] examples/broken/118-nobody-moves-the-robot.yaml: can be checked, but not run: the code of 4 parts does not exist yet (gnss-receiver, ip-mesh-radio, motor-drive)`
  - new: `notice[cannot-run-yet] examples/broken/118-nobody-moves-the-robot.yaml: can be checked, but not run: the code of 4 parts and 3 links does not exist yet (can-bus, ethernet-wire, gnss-receiver, ip-mesh-radio, motor-drive, serial-wire)`
  - why: a link whose code does not exist yet counts too

### examples/broken/128-too-much-voltage-for-an-input.yaml

- old: `1 errors, 2 warnings, 0 not checked, 0 about invented values, 1 to know`
  - new: `notice[cannot-run-yet] examples/broken/128-too-much-voltage-for-an-input.yaml: can be checked, but not run: the code of 1 links does not exist yet (serial-wire)`
  - why: a link whose code does not exist yet counts too
- old: nothing
  - new: `1 errors, 2 warnings, 0 not checked, 0 about invented values, 2 to know`
  - why: the line above this one changes the sum

### examples/broken/132-how-far-does-it-hear.yaml

- old: `notice[cannot-run-yet] examples/broken/132-how-far-does-it-hear.yaml: can be checked, but not run: the code of 2 parts does not exist yet (framed-telemetry-radio)`
  - new: `notice[cannot-run-yet] examples/broken/132-how-far-does-it-hear.yaml: can be checked, but not run: the code of 2 parts and 1 links does not exist yet (distance-and-airtime, framed-telemetry-radio)`
  - why: a link whose code does not exist yet counts too

### examples/broken/138-second-input-gets-too-little.yaml

- old: `1 errors, 2 warnings, 0 not checked, 0 about invented values, 0 to know`
  - new: `notice[cannot-run-yet] examples/broken/138-second-input-gets-too-little.yaml: can be checked, but not run: the code of 1 links does not exist yet (signal-wire)`
  - why: a link whose code does not exist yet counts too
- old: nothing
  - new: `1 errors, 2 warnings, 0 not checked, 0 about invented values, 1 to know`
  - why: the line above this one changes the sum

### examples/broken/150-two-ports-send-on-one-bus.yaml

- old: `1 errors, 1 warnings, 1 not checked, 0 about invented values, 1 to know`
  - new: `notice[cannot-run-yet] examples/broken/150-two-ports-send-on-one-bus.yaml: can be checked, but not run: the code of 1 links does not exist yet (rs485-bus)`
  - why: a link whose code does not exist yet counts too
- old: nothing
  - new: `1 errors, 1 warnings, 1 not checked, 0 about invented values, 2 to know`
  - why: the line above this one changes the sum

### examples/broken/152-more-than-its-own-kind-stands.yaml

- old: `1 errors, 2 warnings, 0 not checked, 0 about invented values, 0 to know`
  - new: `notice[cannot-run-yet] examples/broken/152-more-than-its-own-kind-stands.yaml: can be checked, but not run: the code of 1 links does not exist yet (signal-wire)`
  - why: a link whose code does not exist yet counts too
- old: nothing
  - new: `1 errors, 2 warnings, 0 not checked, 0 about invented values, 1 to know`
  - why: the line above this one changes the sum

### examples/broken/155-too-much-voltage-and-no-level.yaml

- old: `1 errors, 2 warnings, 1 not checked, 0 about invented values, 0 to know`
  - new: `notice[cannot-run-yet] examples/broken/155-too-much-voltage-and-no-level.yaml: can be checked, but not run: the code of 1 links does not exist yet (signal-wire)`
  - why: a link whose code does not exist yet counts too
- old: nothing
  - new: `1 errors, 2 warnings, 1 not checked, 0 about invented values, 1 to know`
  - why: the line above this one changes the sum

### examples/broken/157-assembly-without-this-port.yaml

- old: `notice[cannot-run-yet] examples/broken/157-assembly-without-this-port.yaml: can be checked, but not run: the code of 4 parts does not exist yet (gnss-receiver, ip-mesh-radio, motor-drive)`
  - new: `notice[cannot-run-yet] examples/broken/157-assembly-without-this-port.yaml: can be checked, but not run: the code of 4 parts and 4 links does not exist yet (can-bus, ethernet-wire, gnss-receiver, ip-mesh-radio, motor-drive, serial-wire)`
  - why: a link whose code does not exist yet counts too

### examples/broken/162-assembly-that-is-turned.yaml

- old: `notice[cannot-run-yet] examples/broken/162-assembly-that-is-turned.yaml: can be checked, but not run: the code of 4 parts does not exist yet (gnss-receiver, ip-mesh-radio, motor-drive)`
  - new: `notice[cannot-run-yet] examples/broken/162-assembly-that-is-turned.yaml: can be checked, but not run: the code of 4 parts and 3 links does not exist yet (can-bus, ethernet-wire, gnss-receiver, ip-mesh-radio, motor-drive, serial-wire)`
  - why: a link whose code does not exist yet counts too

### examples/broken/164-loses-more-than-everything.yaml

- old: `1 errors, 2 warnings, 0 not checked, 0 about invented values, 1 to know`
  - new: `notice[cannot-run-yet] examples/broken/164-loses-more-than-everything.yaml: can be checked, but not run: the code of 1 links does not exist yet (distance-and-airtime)`
  - why: a link whose code does not exist yet counts too
- old: nothing
  - new: `1 errors, 2 warnings, 0 not checked, 0 about invented values, 2 to know`
  - why: the line above this one changes the sum

