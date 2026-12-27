# Drawing a project

You can build a project in the window, from an empty folder to a small robot, without opening the text file. The window writes the same `project.yaml` that you can edit by hand, and it changes only the lines that must change (see [Changing a project from the command line](../edit/README.md)).

![A cable whose two ends have different speeds, found by the checker](pictures/drawing-wrong-speed.png)

## A first robot

1. **New project…** on the first page, or File, New project (Ctrl+N). Choose an empty folder. Its name becomes the name of the project.
2. **Parts.** Drag a computer, a GPS receiver and a battery from the list on the left to the map. Click a box and press **Rename** if you want a shorter name.
3. **A body.** A part sits on a body, for example the frame of the robot. Choose a part, and at **body** take **New body…**. The other parts can then use the same one.
4. **Where on Earth.** The checker says that the GPS receiver needs `world.origin`. The button beside that sentence leads to the place. Type latitude and longitude with their unit, for example `52deg` and `5deg`, and press Enter.
5. **Lines.** Drag from a port of one box to a port of another one. While you drag, each port shows whether it fits, and why not. Ports that are not used are folded away: **Show … unused ports** opens them, and they also open while a line is held over the box. Join `uart` of the GPS receiver with `uart0` of the computer. The line is drawn, and the checker says at once that the two ends have different speeds, because the two parts have different usual values.
6. **A mistake.** Both ends of the cable must have the same speed. Click the finding: it leads to the cable, and **Joins** leads on to each port. Click the port of the GPS receiver and set `baud` to `9600`: the finding stays, now with your number. Type the speed of the other end, and the finding goes away.

Five findings stay. Two say that the values of generic parts and links are invented. Three cannot be solved in the window yet: the computer has no program, the satellites are not named, and the code of some parts does not exist, so the project can be checked but not run.

## Changing values

Click a part, a port, a link, a body, or the name of the project in the bar. The card on the right shows its values.

- **An empty input shows the usual value in pale letters.** Below each input stands where its value comes from.
- **What you type is written when you leave the input or press Enter.** To take a value out of the project, empty the input or press **Back to …**.
- **A wrong value is written too**, for example a voltage where a speed is needed. The checker then says what is wrong, and the sentence stands at the input. A half-finished project is normal. Only what the file format cannot hold at that place is refused, for example a word.
- **Some values are sent together:** those that stand below one name such as `world.origin`. They are written when you leave the group or press Enter.
- **If a change is refused**, your text stays in the input, marked **Not saved**, with the reason. Press Enter to try it again. Escape or **Back to what the file says** gives it up. It also stays when you close the card, until you open another project.
- **Closing the window** waits until everything is written, also the value that you were still typing. If something was refused, the window stays open and says what.
- **A counted part** (`joint` with a count of 6) can be changed for one copy or for all of them.

## Removing, renaming, undo

- **Delete** removes the chosen thing. If something else uses it, the window first lists every line that would go too, with file and line.
- **Rename** changes the name in every place that uses it.
- **Undo** and **Redo** take back the last 200 changes of this session, also places on the map. The window says it when the oldest one is dropped. They work until you close the project or the files are changed outside the window. Then the window says so and starts a new history. When there is no step left, they do nothing.

## With the keyboard

| Key | What it does |
|---|---|
| Tab, Shift+Tab | Go to the parts list, the findings, the boxes on the map, the card |
| Enter | Chooses the box or finding, adds the marked part, writes a value |
| C on a box | Opens **Connect to…**: at **Port** the arrow keys choose where the link begins, in the list below where it ends |
| **Plug elsewhere…** on the card of a cable | Opens the same list for one end of the cable. The cable keeps its values, events and tests |
| F2 | Renames |
| Delete | Removes |
| Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y | Undo, redo. In a text input they belong to the text |
| Escape | Gives up what was typed, or a line that waits for the checker, or closes the card |

**Not possible with the keyboard yet:** moving a box. The app finds a place for each new box by itself.

## What the window cannot change yet

Programs that a computer runs, variants, scenarios, tests, data flows, joints and frames of a body, and the libraries of a project. Write them in the text file, then press **Check again**. On the map, the end of a bus, a radio channel or a service cannot be dragged to another port; only a cable can be plugged elsewhere. The examples that come with the app can only be looked at. To change one, copy its folder and open the copy.

## What is proven

`app/tests/window/draw-walk.spec.ts` does what is written in "A first robot", on Windows:

- **With the mouse and the real `mechmesh` program.** After each step the project file is compared, byte for byte, with a file that was written by hand (`crates/mechmesh/tests/data/walk/`). It ends with exactly the five findings. Then the cable is plugged into another port, a part is renamed and deleted, and everything is undone, done again and undone: the file is the empty project again, 192 bytes, and the file with the places is gone.
- **With the keyboard alone and a stand-in for the program.** The test never sets the focus by itself; Tab must lead everywhere. The cable is plugged into another port and keeps its values. The stand-in knows only a few rules, so this proves the window and not the checker.

`draw-panel.spec.ts` and `draw-map.spec.ts` test the parts one by one, and `tests/unit/panel.test.ts` that every kind of refusal is shown as text.

Not proven: Linux, the folder dialog of the system (the tests answer for it), screen readers, and whether a person who has not read this page finds the way.
