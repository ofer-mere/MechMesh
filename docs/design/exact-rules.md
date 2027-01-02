# MechMesh: the exact rules

*This is the project's working paper for the timing rules of the engine. The code cites it as "rule 5.3". It was written on 25 December 2026 for an earlier design draft and was published as it stands on 27 December 2026, with this note in front.*

**Read it with three things in mind:**

- **"Draft 5"** is an internal design draft that is not published. What the project has decided is in [the architecture](architecture.md) and [the roadmap](../roadmap.md); where this paper differs from them, they win.
- **MechMesh simulates no motion** (decided on 26 December 2026). The rules about motion and physics steps here (rule 3, 7.2 to 7.4, 9, 10.1 and the motion part of others) are not built and are not planned for version 1. They stay in the text because other rules refer to them.
- **The experiments named here by number** are small throwaway tests of the project. Only experiment 1 is published so far. A label such as "[measured 25, miniature]" says that a rule passed in a small test engine; it does not say that the rule is true to real hardware.

Milestone 1 of the roadmap builds rules 1, 5, 6, 8, 10, 13 and 14.6 for bytes on a serial cable. The tests in `crates/` name the rule that each of them shows.

---


*Draft of 25 December 2026. Revised after an independent review, and again after experiment 25 tested the rules. Belongs to `design/Architecture draft 5.md` and is valid only if that draft is approved.*

These are the rules that two careful engineers could read in different ways and then build two different engines. For each: the rule, what supports it, and a small test project with the result to expect.

**What experiment 25 did.** It wrote a small engine from this document, ran 61 tests and 26 pairs of rules on it, each in five orders of the participants, and ran rules 5, 11 and 13 also on real kernel boards. Engines that were made wrong on purpose had to fail. The lead ran it again with the same result. **Rule 14 failed as it was written, and several others were unclear. This version has the corrected texts.** The corrected tests should become the acceptance test of the core.

**Passing in a miniature engine shows that a rule is consistent and buildable. It does not show that it is true to real hardware.** The same author wrote the engine and the tests.

**Labels** are those of draft 5, and three more that stand at each rule:

- **[measured 25, miniature]**: the test passed in the small engine;
- **[measured 25, kernel boards]**: it passed with real Linux kernels and unchanged programs;
- **[argued]**: nobody tested it. **[choice 25]**: experiment 25 found the gap and proposed the text. It is a choice, not a fact, and stays open until somebody confirms it. Where a rule has a tested part and an untested part, both are named.

**In all tests below the start offset (rule 10) is set to 0,** unless the test says otherwise. Otherwise the exact moments would not hold.

**Words.** *Item*: one thing sent on a link (a chunk of bytes, a frame, a transmission, a question). *Instant*: one exact nanosecond in which something happens. *Leg*: the way of one item to one receiver.

## Part 1. Time and order

### Rule 1. Random numbers and seeds

1. The project seed is one whole number. Nothing else is random; the PC's own random numbers are never used.
2. Every stream of random numbers has a text key, made of the full path names it belongs to: `component/<name>` for a component, `link/<name>/loss`, `link/<name>/jitter` and so on for a link. A component that is started again in the run uses `component/<name>#<life>` from its second start on; `<life>` is 1 for the first restart.
3. **A decision about one item is not "the next number of a stream".** It is computed directly from: seed, link name, decision ("loss"), sending port, the sender's own item count (starting at 0), and on air and buses with own luck per receiver also the receiving port. So the order in which things are decided does not matter.
4. The item count goes up for every item offered, also when loss is 0 %, and also when the link is cut.
5. For a byte stream the count is per **byte**, not per chunk. Otherwise the length of the chunks would change the luck.
6. If Linux itself makes frames on the port (address lookups and similar), they have a count of their own per kind of frame.
7. **The text** is these fields, joined by a line feed (byte 10), in UTF-8: `mechmesh-luck-1`; the seed in decimal; the full link name; the decision; the full path of the sending port; the count from 0 in decimal; and, where each receiver has its own luck, the full path of the receiving port. For frames that Linux makes itself, the decision is `loss/arp` and so on. Otherwise they would share the luck of the program's frames.
8. **The number.** SHA-256 of that text; the first 8 bytes, highest first, are the whole number N. The item is lost if N < loss × 2^64, computed exactly and cut to a whole number. A change of method is a new format version, and a new first field.
9. On a link type whose ports send again by themselves (rule 2, point 7), a decision about one attempt uses, in points 3 and 7, the sending port's count of attempts (from 0) in place of the item count. An attempt that was lost for another reason counts too.

Test values (from experiment 25's program; the standard tool `sha256sum` gave the same four numbers). Link `air`, decision `loss`, seed 1, sender `a.r`:

| Item | N without receiver | N with receiver `c.r` |
|---|---|---|
| 0 | 13092691089538144399 | 5034225625077965958 |
| 1 | 7777106258274551419 | 10403891273322975762 |

*Stands on:* [measured 25, miniature], with the text of point 7. Seed, link, sender, frame number, receiver also [measured 15]. The exact text is a [choice 25]. How a component gets its numbers from `component/<name>` is **open**.

*Test.* Two senders A and B, one air link with 30 % loss, receivers C and D. Run 1: A sends 100 frames, B sends 100. Run 2: B sends nothing. **Expected:** which frames of A reach C and D is the same in both runs. Run 3: seed plus 1. **Expected:** it differs.

### Rule 2. Settings and data on its way

| Change | Item offered before the change | Item offered at or after it |
|---|---|---|
| Loss, delay, jitter, damage, rate limit | Old value. When a **byte** counts as offered: point 1 below | New value |
| Speed or tuning of the **sending** port | Bytes already handed to the port leave at the old speed. The change waits until they have left, if the program asked for that (as our GPS model does; what a real receiver does is open, so it is a setting of the part); otherwise bytes not yet on the wire use the new speed | New value |
| Speed, filter or tuning of the **receiving** port | Judged for each byte or frame with what the receiver has at the moment that byte or frame ends, not for a whole chunk. Otherwise the length of the chunks would decide the damage. On air: it must have been on and tuned from the first to the last moment | Same |
| Cut | On a wire: what has not arrived is lost, including the rest of a chunk. On air: a sender that is cut or loses power stops at that moment, and the item is damaged. **What has completely left an antenna travels on** | Lost (but see point 7) |
| Repair | Nothing comes back (but see point 7) | New items pass |
| Power for the **receiving** port | Lost there if its first bit had reached the port by then, and also if it arrives in that very instant; on a serial cable byte by byte. What reaches the port later is taken, except on a CAN bus, where the listeners are fixed when the frame begins [choice; argued: the check sum of a frame covers all of it, so who missed the beginning cannot know that it is good] | Same |

1. **When something counts as offered.** For loss and damage: a byte, when its first bit starts on the wire; a frame, when the port got it, also if it waits there. [choice 25, no source]
2. **A receiver at a wrong speed decodes the unbroken run of bits,** not each chunk. The state of its decoder goes on from chunk to chunk and starts again at a pause. Otherwise the damaged bytes depend on the length of the chunks.
3. Each item carries its own speed. So "send, then change speed" in one instant sends at the old speed, and the reverse at the new one.
4. A loss of 100 % is not a cut: items on their way still arrive.
5. A change by a scenario takes effect in step 1, before links deliver. So an item offered at the same instant (step 3) meets the new value; an item that would arrive in the instant of a **cut** is lost; an item that arrives in the instant of "loss 100 %" is delivered.
6. An antenna that is cut also hears nothing.
7. The table speaks of one sending of an item on the wire, an attempt. A link type whose ports send again by themselves declares it (`sends_again`); a lost attempt then does not lose the item, which stays in the sending port, counts as in flight, keeps its item count and raises its attempt count; an item offered during a cut waits there too, and after the repair what waits is sent. For loss and damage each attempt takes the value that holds when it begins. The type states when a waiting item is given up. [checked, Bosch CAN 2.0 part 4, for CAN] A cut here is a cut of the link: what a port offers while its own plug is out is lost. **Power is the other exception:** a port that loses its power loses what waits in it and what it is still sending, and nothing of that is sent again. An item that has completely left the port is not sent again either, also if nobody takes it. [choice]

*Stands on:* [measured 25, miniature] for **frames**, the cut, and points 3 to 6; point 6 with experiment 15's air link. **For bytes it is not settled:** 25 showed that the old text gave three different results, both for a change of loss inside a write and for a wrong speed. Points 1 and 2 are its proposed answers [choice 25]; that one decoder over all chunks removes the difference was not shown. Cut against "all lost" [measured 5]; what has left travels on [measured 15]; cut inside a chunk [measured 3]. Confirmation at the old speed: used in 8, open for real devices. Damage of data and rate limits with a full queue: [argued].

*Test.* A service link that does not keep order, 100 ms delay. A sends one frame each at 0.95 s and at 1.00 s. At 1.00 s the delay becomes 10 ms. **Expected arrivals** (transmission time left out): 1.05 s and 1.01 s, so the second overtakes the first. With loss 100 % at 1.00 s in place of the change: the first arrives at 1.05 s, the second is lost. The same project with a cable that is cut at 1.00 s: nothing arrives.

*Note:* on a real cable frames do not overtake. A link type that keeps order (cable, bus) holds the second back until the first has arrived. For a cable, the first test therefore gives 1.05 s for both, the first one first. **Each link type states "keeps order: yes or no".** Cables and buses: yes. Services: a setting. New, [argued].

### Rule 3. Reading the world between two steps

1. The engine holds the state at the last step at or before the moment, and the next one.
2. Exactly on a step: that state, unchanged.
3. Between: places, speeds and turn rates on a straight line; directions by the shortest turn; joint positions and speeds on a straight line.
4. Accelerations, joint torques and contact forces are constant in a step. **Exactly on a step they have the value of the step that ends there,** because that is the one that has happened.
5. The answer says for which time it is true. Asking never changes the motion.
6. A sensor that needs a mean over its own measuring time computes it itself.
7. At time 0 no step has ended. The motion source gives the acceleration for time 0 itself.
8. If two directions are exactly 180 degrees apart, turn in the positive sense.
9. **A body may not turn more than 180 degrees in one step.** Beyond that, the shortest turn goes the wrong way. The engine compares with the turn rate and warns. With a 10 ms step the limit is 314 rad/s, which is 3000 turns per minute [argued]. Joint angles are not wrapped at 360 degrees.
10. **A value that was read is not taken back.** If a step is cut (rule 7), answers given before the cut stay as they were, and later answers use the state at the cut. **So a sensor can see a body jump back:** 10.0 micrometres at 22 ms, then 4.5 at 23 ms, although the body only moved forward [measured 25, miniature]. This is one reason why cut steps are off by default.

*Stands on:* [measured 25, miniature], and [measured 16] with MuJoCo. Points 7 to 9 are proposals that were not tested [choice 25]. Point 10 comes from draft 5.

*Test.* A body with constant speed 1 m/s, physics step 10 ms, a sensor that asks every 3 ms. **Expected** at 3, 6, 9 and 12 ms: 3, 6, 9 and 12 mm. An engine that holds the last state gives 0, 0, 0 and 10 mm.

### Rule 4. When a device gives its value (I2C, SPI)

1. The question starts on the wire at t0, or when the bus is free.
2. The model states when the device takes its value. The choices are: "when the question has been understood" (default), "when the answer starts", or "own measuring rhythm", where the device returns its latest finished measurement.
3. The answer reaches the asker at the end of the whole exchange. A device that holds the clock line makes the exchange longer.
4. This is the same for a program and for a model that asks.
5. If the question ends exactly when the device measures, the answer is the **old** value. This follows from draft 5's order "data before timers" [choice 25].

*Stands on:* [measured 25, miniature] for "question understood" and "own measuring rhythm". "When the answer starts", and points 3 (a held clock line) and 4: [argued]. Experiment 3 read at the start and experiment 4 at the end [checked in the review].

*Test.* A thermometer whose value rises by 1 degree per ms. The question needs 0.2 ms on the wire and the answer 0.3 ms. A model asks at 10.0 ms. **Expected:** the value of 10.2 ms, received at 10.5 ms.

### Rule 5. Chunks of bytes, and rounding

1. **Rounding.** Byte number n of an unbroken run starts at `start + floor(n * bits_per_byte * 1,000,000,000 / baud)` nanoseconds, computed in whole numbers from the start of the run. Never add up a rounded byte time. The same form holds for frames: one division per item, at the end.
2. Bits per byte: 1 start bit, the data bits, the parity bit if there is one, and the stop bits. With 1.5 stop bits, count in half bits. A change of speed starts a new run at the rounded end of the last byte [choice 25; the exact end differs by 1 ns].
3. A chunk ends at a pause, at a change of speed or line format, and when it reaches the longest chunk length. **The end of a write does not end a chunk.** So the length of a chunk is known only when it ends.
4. A pause is any gap of more than 0 ns between the end of one byte and the start of the next.
5. **Longest chunk:** port value `max_chunk`. Default: the smaller of 1 ms and half of the shortest silence that means something in a protocol on this port. It is never less than one byte. If a project sets a longer one, the checker refuses it.
6. The arrival time of a chunk is the end of its last byte plus the delay. **The time of every byte can be computed from the chunk,** so a receiver that judges silence uses the byte times and not the arrival times.

*Stands on:* [measured 25, miniature] for the times, and [measured 25, kernel boards] for a Modbus write of 255 bytes with two unchanged Modbus programs at 9600 and 115200 baud. The problem: [measured 6, 11]. Modbus ends a message after 1.75 ms of silence at higher speeds [checked]. Experiment 5's cable breaks points 1 and 3: it makes two chunks of two writes, and rounds for each chunk (10 ns). The numbers "1 ms" and "half" are choices without a source; "half" is a margin, not a need.

*Test.* 115200 baud, 10 bits per byte, 1000 bytes without a pause from 0. **Expected** end of the last byte: 86,805,555 ns. An engine that adds up a byte time cut off to 86,805 ns gives 86,805,000; with 86,806 it gives 86,806,000. Both are wrong. Second part: an unchanged Modbus program sends a **write request** of 255 bytes at 115200 baud to a device model that ends a message after 1.75 ms of silence. **This model judges by the moment at which each chunk arrives, as a simple model would.** (One that uses the byte times of point 6 would accept any chunk length.) **Expected:** answered with chunks of 20 bytes, not answered with chunks of 21 bytes. (The earlier test, a long *answer* read by the program, could not fail: these programs accepted it even in pieces of 10 ms.)

### Rule 6. One pass per instant

1. An instant is one pass through the six steps. Nobody acts twice in it.
2. A wake time must be later than now. An arrival must be later than the moment it was offered. Both are errors otherwise.
3. A board or chip that runs ahead does not break this. What it does at T + 256 ns belongs to another instant, and carries that time (`at`).
4. All scenario events of an instant are done in step 1, before anything else. An undo of `for` goes before a new event. **Two events that change the same value in overlapping times, or the same thing in one instant, are refused by the file format** (`formats/README.md`). The engine relies on this: without it the result has no clear meaning.

*Stands on:* [measured 25, miniature]; used in 3, 5, 15 and 16.

*Test.* A sends to B over a 1 ns link, and B answers at once. A sends at 5 s. **Expected:** three instants: 5 s, 5 s + 1 ns, 5 s + 2 ns (transmission time left out). A link with delay 0: the project is refused before the run.

### Rule 7. The six steps, and motion

1. Step order: scenario, links deliver, participants act, links decide, effects visible, motion sources act.
2. The motion source runs in step 6 at each of its steps and computes the state for one step later. That state can be read as "next state" by rule 3 from the following instant on.
3. **A torque reported at the moment of a step acts in that step.** A torque reported between two steps acts from the next step. If a physics adapter declares that it can cut a step, the step is cut there, and rule 3, point 10 holds. That form is a candidate and off by default.
4. A part whose own way moves the body **and** has ports: open. Draft 5 names two candidates. Until one is tested, the checker gives a warning for such a part.

*Stands on:* [measured 25, miniature] with one wheel and its own simple physics, all three parts of the test; [measured 16] with MuJoCo. Point 4 is **open**.

*Test.* One wheel, inertia 1 kg m², physics step 10 ms. A drive reports 1 Nm at 20 ms. **Expected** speed: 0 at 20 ms, 0.01 rad/s at 30 ms. An engine with draft 4's order gives 0 at 30 ms. Second part: the drive reports at 23 ms. **Expected:** 0 at 30 ms, 0.01 rad/s at 40 ms. Third part: the drive has a rhythm of 10 ms and a start offset of 3.7 ms from the seed. **Expected:** the offset is rounded to a whole step, here 0, and the result is that of the first part. With a physics program that can cut its steps, the offset stays 3.7 ms.

### Rule 8. Order by name

1. Names are compared as text, character by character, by their numeric code. No natural sorting: `esc10` comes before `esc2`.
2. The compared text is the full path with its `/`, for example `robot3/gps`.
3. Order by name is used only where no better rule exists. On CAN the identifier decides. In time, the earlier one.
4. **Names decide only who goes first when two things are really simultaneous** (rules 12.2 and 13.4). Such a tie is written into the recording, so that a user can see it. The engine's own tests keep the names, change only the order in which participants are called, and expect an equal recording.
5. Renaming a part changes its random numbers and can change ties. The app says so.

*Stands on:* [measured 25, miniature]: five orders, one recording, in every test. An earlier version said that no result may depend on names. That was false: rules 12 and 13 use them. Names in the file format hold only `a-z`, `0-9` and `_`, so the comparison has no unclear cases.

*Test.* Two radios with a carrier check, `a` and `b`, look at the same moment and then send. **Expected:** both hear silence, both send, both frames are lost at a third radio. The same with the names exchanged: the same loss.

## Part 2. Runs, waiting and sharing

### Rule 9. Effects are levels

1. An effect (torque, force, thrust) holds until the same part changes it.
2. Two reports by the same part for the same target in one instant: the last one wins.
3. Reports by **different** parts for the same joint or body add up.
4. If a part crashes, is stopped or loses power, its effects become 0 at that instant. **A part without power does not act in that instant any more,** also if it was due. What a real motor does then (brake, free wheel) belongs to its model.
5. When the power comes back, the effect stays 0 until the part reports again.

*Stands on:* [measured 25, miniature]; level and "last one wins" also in 3 and 16. The bold sentence of point 4 is a [choice 25]: without it the torque of a dead drive stayed for ever.

*Test.* Rule 7's wheel, inertia 1 kg m². A drive reports 1 Nm at 0 s and then nothing. **Expected:** the wheel keeps speeding up. At 2 s, a moment at which the drive is due, it loses power. **Expected:** 2.00 rad/s at 2.00 s and at every later moment (no friction in the model).

### Rule 10. Start and end of a run

**Start:**

1. **The motion source starts first** and writes the state at 0 and the state one step later. It replaces the later one in step 6 of time 0, when the first torques are known.
2. **Events at 0 come next, before the other parts get `start`.** Then `start` goes to every other participant. Everybody is due at 0, so `start` carries `until` and `echo` (rule 14). Each answers `done` with its first wake time. Data sent in this answer has the time 0. A part whose rhythm has the offset 0 acts for the first time inside `start`. A slow starter says `ready` when it is up; real waiting has its own limit.
3. A Linux board has already booted. Its programs start at 0 plus the board's own start offset. "Power on at T" is a setting: the kernel then boots for its real boot time, as far as it is known.
4. Each board and radio has a small start offset from the seed. The project can set it to a fixed value, also to 0. The largest offset is a number we must choose [to prove]. Models with a rhythm start at their offset too. **Exception: the offset of a part that sends effects to the world is a whole number of physics steps** (rounded down), unless the physics program can cut its steps. If its period is not a whole number of steps, the checker warns that its torques wait for the next step. Support: [measured 16], one arm: highest stable gain 321 rad/s with an offset of 0.37 ms, 428 with the offset rounded. Rounding hides that drives which act at different moments are really more stable (741 against 472).

**End:**

5. A run with duration D works through the instant D completely, including events at D. Then it stops. Nothing later happens.
6. Tests look at the end of an instant. `at_end` looks at the end of the instant D.
7. Items still on their way at D are reported as "in flight", not as lost. That is also so for an item that is already drawn as lost: its loss is counted at the moment at which it would have arrived.

*Stands on:* [measured 25, miniature]; boot before 0 [measured 5]; "in flight" [measured 17]; offset recommended by 15. "Events at 0 before `start`" and the second half of point 7 are a [choice 25]; experiment 15 had the other order at 0. The largest offset is [to prove].

*Test.* Duration 10 s. An event at 10 s sets a value. A test `at_end` checks it. **Expected:** passed. A frame sent at 9.99 s over a 100 ms link: "in flight: 1, lost: 0".

### Rule 11. Waiting loops and clock reads

1. **On a kernel board:** each clock read costs 256 ns. Each call to Linux costs 1 microsecond, **always the same**. Experiment 7's kernel let this charge grow: after 1000 questions without news, one thousandth of the time already charged, at least 1 and at most 100 microseconds. Experiment 19 shows why that must go (point 8).
2. A loop that provably returns to the same state is put to sleep: for 1/64 of the time already waited, at least 10 microseconds, at most 1 ms. Recognition starts after 20 ms of processor time.
3. A loop that changes something while it waits is stopped by a watchdog, unless the slow mode is on.
4. **Under the program layer:** a fixed number of clock reads without another call turns into one short sleep.
5. All these numbers are part of the engine's version. Nobody may tune them for speed. They are written into the recording.
6. The watchdog uses real time, so *when* it stops a run does not repeat. The run is then "failed", never "passed". **It also stops an honest calculation that is longer than its limit.** The project can raise the limit (D10).
7. **The watchdog only sees programs that never call Linux.** A program that keeps calling Linux, without news and without simulated time moving, must be found too: count the calls at one simulated moment. **This is not built.** Until it exists, such a loop only leads to a time-out that names the board, not the program.
8. **Two faults of experiment 7's kernel, both repaired in experiment 19 [measured 19].** The growing charge stretched a start-up loop with 131,072 clock reads to 13 s; with a constant charge it takes 0.44 s. And the kernel counted real-time events, so the speed of the PC reached the scheduling; the repaired kernel does not count them. Every change of the kernel needs a test that changes its real-time behaviour on purpose and expects an equal recording.

*Stands on:* [measured 7]; [measured 25, kernel boards] for the test below, **with the growing charge, on the kernel before the repairs**. The 256 ns is the kernel's own [checked, 4]; the 1 microsecond is Shadow's default [checked, 7]. The numbers of points 2 to 4 were chosen without a source [to prove].

*Test.* (a) A program asks "how many bytes are waiting?" in a loop; one byte arrives at 0.2 s. **Expected:** the program sees it a little after 0.2 s, and 12 of 12 runs give the same moment. Experiment 25 saw 0.200200 s with the growing charge, after 6,602 questions. With the constant charge it should be about 0.200001 s after about 200,000 questions [measured in part, 25]; this test must be repeated on the repaired kernel. (b) A program only looks at a variable, which is set after 0.2 s. **Expected:** the same moment in 12 of 12 runs; 25 saw 0.200420 s. (c) With all charges off, loop (b) freezes and the watchdog names the program. Loop (a) freezes too, and today the watchdog stays silent. Experiment 7 saw waits of 0.2 s end up to 3 % late for its other kinds of loop; nobody has explained that.

### Rule 12. Two askers of one device in one instant

1. Questions are collected in step 3, and the bus decides in step 4.
2. They are served one after the other. **All questions that wait when the bus gets free take part. The lowest device address wins, then who asked first, then the asker's name by rule 8.** SPI has no address: there the number of the select line comes first. On a real I2C bus with several controllers the lower first byte also wins. That waiting questions compete again, in place of a queue, and that "who asked first" comes before the name, is a [choice 25].
3. Later questions wait until the wire is free, and the wait is real simulated time.
4. A question whose device is missing uses the wire for the address byte. Then the next question can start.
5. Only parts that declare an address on this bus can be asked.
6. If a device gives no answer, for example because it lost power, the bus reports an error at the moment at which the answer would have ended. Nobody waits for ever. [choice 25]
7. The smallest delay of the link type is not added to an exchange of question and answer. It is the delay of what the link says by itself, and the shortest way for rule 14.

*Stands on:* [measured 25, miniature], for questions of one instant. The problem: [measured 5]. SPI: [argued].

*Test.* A device counts how often it was asked. Parts `a` and `b` ask at 1 s; each question takes 0.5 ms. **Expected** in normal, reversed and random order: `a` gets 1 at 1.0005 s, `b` gets 2 at 1.0010 s.

### Rule 13. Boards due at the same instant

1. Boards that are due at T all act at T. They may run at the same time on different processors of the PC.
2. Each board has its own clock. If one has moved on to T + 256 ns, no other board sees that.
3. What a board sends carries the board's own time (`at`). The engine gives it to the link at that time and never earlier.
4. Two frames that arrive at one **part** at the same nanosecond: the one sent earlier first; then by the sender's name; then by the order in which that sender sent them. If they arrive at different ports: the one sent earlier first, then the name of the **receiving port**. The name of the cable never decides. [choice 25 for different ports]
5. A board that runs ahead stops before `until`, and after a send at s before s + `echo` of that port. This is a duty. **Two checks are needed.** The engine checks that no `at` is later than allowed. This cannot find a wrong `until`, because it compares with the same wrong value. The board checks that nothing it gets lies in its past. A board that stops for this reason must say so to the engine; how it says that is **open** (experiment 5's board only prints it).

*Stands on:* [measured 25, miniature] and [measured 25, kernel boards]: 6 of 6 orders and modes gave one recording. Also [measured 5, 10].

*Test.* Two boards joined by a 1 microsecond cable ask each other at the same instant and answer at once. **Expected:** one recording in strict, free, reversed and random order. Control: one board computes without a pause, the other sends after 0.1 s; `until` is 0.3 s too late. **Expected:** the board refuses the data, and the engine reports the board, its time and the time of the data. (The earlier control used the first project. There the false `until` changed nothing, on real kernels too, so it proved nothing.)

### Rule 14. `until` and `echo`

Words: the *look-ahead* of a link is its smallest delay plus the shortest time one item needs on the wire. If the link can also carry link state, it is the smallest delay alone. The *way* from X to Y is the smallest sum of look-aheads over all chains of links and parts from X to Y.

1. `until` for participant Y is the earliest of:
   - the next arrival at Y that a link has already decided;
   - the next scenario event, and the end of the run plus 1 ns;
   - for every link: its own next moment (`next()`), plus the way from its ports to Y;
   - for every item that a participant has sent with a later `at`: that `at`, plus the way from that participant to Y. The engine holds the item until then;
   - for every other participant X: its pending moment (its next arrival, or its wake time; "now" if it is due in this instant) plus the way from X to Y;
   - for every bridge B to a real thing: now plus the way from B to Y, because a real thing may speak at any moment;
   - if a person can act on the run by hand: now plus a set distance.
   A board always acts at the instant that `advance` gives it, also if its earlier `until` was that same instant. At the start of a run everybody is due, so `start` carries `until` and `echo` too.
2. `echo[P]` for Y is the look-ahead of the link on port P, plus the smallest way back from the parts at its other end to Y. A simpler safe value is the look-ahead of that link plus the smallest look-ahead of any link into Y. **If the link itself can send something back to the sender** (a delivery report, "no such device", a change of the bus state), `echo` is not later than the first moment at which it can do so. Each link type states this time. That a change of a port setting can also cause an echo is [argued] and **open**.
3. If a link can become faster during a run, its smallest value for the whole run counts, also when `over` changes it. Only a jump at one instant may be left out, because `until` never passes a scenario event.
4. **An action by hand** takes effect at the first moment that lies after every `until` already given. It is recorded as a scenario event at that moment.
5. **Input from a real thing** gets the time at which it came in: `at = max(at, last finished instant + 1 ns)`. The shift is recorded.
6. Everything in `done`, and `tell_world`, carries `at`. The engine uses an output, a note or a program end at the instant `at`, never when the message comes in. So a test sees an output change at its own time.

*Stands on:* [measured 25, miniature], **with the additions above. As it was written before, this rule failed:** it forgot a link's own next moment, items sent with a later `at`, and what a link sends back itself, so a board got data for its past. Also [measured 5] for the first parts and the safe `echo`, [measured 10] for the wire time, [measured 18] for ways over several links, bridges and point 5, little tested. Late input from a real thing (point 5) was not tested in 25. Not tested with several kinds of link on real boards.

*Test.* Boards A and B on a cable with 1 ms delay, whose plugs notice a cut. A computes without a pause and reads its clock. B sleeps until 5 s. Now is 1 s. (Times on the wire left out.) **Expected:** `until` for A is 5.001 s. With a bridge on B's other side, over a cable of 2 ms: 1.003 s. A cut by hand while A is running ahead: the recording holds the cut at a moment after A's `until`, A never gets data for its past, and a replay with this event gives the same recording.

### Rule 15. What a port notices in one instant

1. A port notices only what has reached it before step 4 of this instant. What is offered in this instant is never part of an answer in this instant.
2. An air link answers two different questions: "is there energy at my antenna?" and "is a frame arriving that I can recognise?".
3. The distance between a sender and a receiver is taken at the start of the transmission and does not change during it.
4. A radio that is sending hears nothing. The link marks the receptions of a sending antenna as lost; the radio's behaviour decides when it sends. **While it sends, a radio gets no answer to either question of point 2.** [choice 25; experiment 15's link did answer: its own signal did not count, a jammer did]
5. The answer uses the port as the part has just set it. A radio that tunes and asks in one act gets the answer for the new frequency. [choice 25]
6. An overlap of 1 ns spoils a frame. Two frames that only touch (0 ns) do not.

*Stands on:* [measured 25, miniature], with experiment 15's unchanged air link, and [measured 15]. Jitter on air was not tested.

*Test.* Two radios ask at 1 s and then send. **Expected:** both answers are "silence", in normal and reversed order, and a third radio receives neither frame. With a jammer on: "energy: yes, frame: no".

## Part 3. Which message carries what

Every verb of a scenario and every test path of the file format needs exactly one carrier. [argued]; no engine carries all of it yet. The messages are described in section 4 of draft 5, and the link contract in section 5.

| In the project file | Carried by |
|---|---|
| `set` on a setting, fault or port value of a part | `advance.changes`; at time 0 `start.changes`. A port value also goes to the link as `change` |
| `set`, `cut`, `restore`, and the faults of a link type (jamming, outage) | `change` of the link contract. A plug that notices gets a report of the link |
| `unplug`, `plug_in` | `change` to the link; `advance.changes` (at time 0 `start.changes`) to the part |
| `power_off`, `power_on`, `restart` + `as` | `change` to every link of the part. The part itself: after `power_off` it is not called; `restart`, and `power_on` of a part without power, are a fresh `start`; `power_on` of a part that has power changes nothing |
| `stop`, `start` of a program | `advance.changes` to its board. Not built for kernel boards |
| `set: bodies.x.sky_blocked` | The world, in step 1. Links that use the sky are told |
| `set` + `over` | The value is computed when it is used. No extra instants |
| `note` | The recorder |
| Test on `part.output` and on `part.port.dropped` | `done.outputs`, `done.notes` |
| Test on `link.load` | An output of the link |
| Test on `bodies.x.moved` | The world |
| Program ended or crashed; `expect_crash` | `done`, with name and exit code |

## Part 4. What must be equal for equal runs

A Linux board repeats only if all of this is the same in both runs:

| Condition | Status |
|---|---|
| Random numbers of the kernel come from the seed: a small preloaded library, and the kernel option `UML_RANDOM` off | Needed [measured 4, 5] |
| Kernel command line. It holds the paths, so paths must be the same too. Settings reach the board by a file or its device list, never by the command line | Needed [measured 4, 9] |
| Build date, build number and host name of the kernel | Needed [measured 7] |
| Size of the kernel's memory. With Linux's address randomisation on, it changed by hundreds of MB from run to run, without a message | Needed [measured 23] |
| Mode: fast or safe. Program output was equal, the recording was not | Needed [measured 23] |
| No real time inside the board's scheduling | Broken by experiment 7's kernel, met by the repaired one: 6 idle and 6 loaded runs of a complete ROS 2 test were equal [measured 19, not yet re-run by the lead; the repair was tested against one workload] |
| How the simulated network card reports "sent". With an interrupt, and without one, programs get other results: 39.4 against 45.2 s for one TCP transfer. Which is closer to real hardware is **open** | The version of the device model belongs in the recording [measured 13] |
| Files start fresh; nothing of an earlier run is visible. The board reads a frozen image with a checksum, never a folder that something else can write to: five compiled Python files, stored between two runs, changed the recording | Needed [measured 5; 19] |
| One processor per kernel | Needed by the kernel's time mode [checked, 4] |
| Own process space; fixed hardware address; IPv6 off; fixed start date | Used, not tested alone [5] |
| Boot scripts of the board. A changed script moved all bus times by 52 to 308 ns | [measured 6; the cause is argued] |
| Same image, kernel, emulator, physics program and type of processor | **Open** for other processors. The recording stores all versions |
| No program uses the processor's own random numbers | ROS 2's default network software does, through the C++ library. A library loaded into every program of the board repairs it: with it runs were equal, without it 3 of 3 (talker) and 2 of 2 (larger test) differed [measured 19]. Programs that use the instruction directly: **open** [measured 5] |
| No program sends uninitialised memory | One chip driver does. Program output was equal, the bus record was not [measured 11, under the program layer] |

*Tests.* (a) Equal runs print equal random numbers from Linux, Python and OpenSSL. (b) Without the seeded numbers the recordings differ. (c) The comparison looks at a checksum of every item on every link, not only at program text: in experiment 5, 3 leaking runs gave 3 recordings but only 2 different texts. (d) **Equal is not right.** Runs with a false `until` were wrong and often still equal to each other [measured 13, 25]. So the two checks of rule 13, point 5 are needed as well.

## Not settled

Experiment 25 found 15 pairs of rules that this document did not decide together.

**Six are decided,** because a rule, the file format, draft 5 or a found fault settles them: ties by name (8 with 12 and 13), overlapping `for` events (6 with 2), power off and on in one instant (6 with 9), the count for Linux's own frames (1), the speed that each item carries (2 with 14), and a value read before a cut (3 with 7).

**Nine are open. The text above holds experiment 25's proposal,** so that an engine can be built, but no measurement shows that it is the right one. (This split into six and nine is ours. Experiment 25 itself calls only the first one, and the order of waiting I2C questions, a free choice.)

| Proposed, open | Rule |
|---|---|
| When a byte counts as offered | 2.1 |
| A change of speed starts from the rounded end of the last byte | 5.2 |
| A part that loses power does not act in that instant | 9.4 |
| Events at 0 come before `start` | 10.2 |
| A lost item that is still on its way counts as "in flight" | 10.7 |
| A device that loses power during a question: an error at the planned end | 12.6 |
| Data on two ports in one instant: by the name of the receiving port | 13.4 |
| A sending radio gets no answer | 15.4 |
| A radio that tunes and asks in one act: answer for the new frequency | 15.5 |

Two more proposals came from single rules: waiting I2C questions compete again when the bus gets free (12.2), and a question that ends when the device measures gets the old value (4.5).

**Also open:**

- How a component gets random numbers from its own stream (rule 1).
- Whether a change of a port setting shortens `echo` (rule 14.2).
- How a board tells the engine that it refuses data (rule 13.5).
- A watchdog for programs that keep calling Linux (rule 11.7).
- Rule 11's test on the repaired kernel, with the constant charge.
- Rule 2, point 2: that one decoder over all chunks gives the same bytes for every chunk length.
- Rule 2 for a bus that is split in the middle.
- Rule 7.4: a motion source with ports.
- All chosen numbers in rules 5, 10 and 11.

**Not tested at all:** jitter on air, damaged data, rate limits with a full queue, SPI, copies of assemblies, rule 4.2 "when the answer starts", 4.3 and 4.4, rule 11 under the program layer, and a real device behind a bridge.
