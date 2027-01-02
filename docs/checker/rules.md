# What 24 rules of the checker mean, parts of nine more, and the rules that came with milestone 3

The first 24 are the rules that no fixed test triggered when this text was written. It was written so that tests can be made from it without reading the code. After them come the parts of nine other rules that the open points of the checker needed. Those parts do not tell everything about their rule: they tell what the repair changed or added. At the end stand the rules that came with buses, wires, scenarios and written paths.

Every sentence ends with a mark that says where it comes from:

- **[document: file]**: that file of this repository says it. (Or it follows from an example there.)
- **[design notes]**: it stands in the working notes of the format, which are not published yet.
- **[code only]**: nobody wrote it down before. It is what the program does today, and that can be a mistake.
- **[decided 27 December 2026]**: the lead of the project decided it, and the program was repaired to follow it.
- **[chosen for the repair of 27 December 2026]**: the decision left the name of the rule, the level or the place open, and the author of the repair chose it. The program follows it.

The lead of the project decided some points where a document and the program did not agree. Such a sentence states the decided rule. The tests in `crates/mm-check/tests/data/own` were written from this text before the program was repaired, and the program passes all of them.

## What holds for all of them

- A finding is one line with its level, its rule, its place and a message. **[document: docs/checker/README.md]**
- A finding on this page is an `error`, if no sentence about its rule says another level. **[code only]**
- A project can accept only two of these findings, `ip-networks-differ` and `power-voltage`. **[code only]**
- In a project, the place is the project file and then the thing, for example `project.yaml robot/gps`. **[code only]**
- A thing inside an assembly has the name of the assembly in front, and a port comes after a point: `robot/gps.uart`. **[document: docs/design/architecture.md]**
- A body and a link stand in the place with their plain name, without `bodies.` or `links.`. **[code only]**
- A project is checked as it is written, and then once more with each of its variants. **[code only]**
- A finding from a variant has the name of the variant in square brackets between the file and the thing, and a mistake that every variant shares is reported each time. **[code only]**
- A finding about a definition has the `id` of the definition as its place, without a file name, and a port follows after a point. **[code only]**
- Errors and warnings of a library are also reported for every project that names this library. **[code only]**
- A finding about a whole other file (a layout, a lock, a local file, a `library.yaml`, a definition file) has that file as its place, and a mistake in the shape of a file has the line behind a colon: `project.layout.yaml`, `lib/components/gps.yaml:12`. **[chosen for the repair of 27 December 2026]**
- A finding about a library folder has the folder as its place, as it really is: without `..`, and with symbolic links followed. **[chosen for the repair of 27 December 2026]**
- Such a path is shown from the folder in which the checker runs, always with `/`, and in full if the file is not below that folder. **[chosen for the repair of 27 December 2026]**
- The folder in which the checker runs is `.`, so no place of a finding about a folder is empty. **[chosen for the repair of 27 December 2026]**
- Signs of a file that would change what a person sees are written out in the line of a finding, such as `\n` and `\u{202e}`: control characters, signs that turn the direction of the text, signs without a width, and the two that break a line (U+2028, U+2029). **[decided 27 December 2026]**
- One mistake gives one finding: what only points at a part, a link or a library that could not be read gives none of its own, also not in variants, scenarios, tests, flows, `motion` and the local file. **[chosen for the repair of 27 December 2026]**
- One thing that is missing gives one finding for each part that needs it, and the finding names all reasons: a part that receives satellites and reads its place has one `needs-origin`. **[decided 27 December 2026]**
- Such a part gets no `world-value` that asks for the origin again. **[chosen for the repair of 27 December 2026]**
- A number that people or programs read in different ways, such as `007`, `0o17`, `+5` or `1_000`, is `yaml` in every place; `0x10` is allowed, because addresses and registers are written so, but `world.seed` must be a plain whole number. **[chosen for the repair of 27 December 2026]**
- A missing way (`no-route`) and a part that moves no body are still told, if nothing that could not be read can be the reason. **[chosen for the repair of 27 December 2026]**
- "Needs a library of its own" below means: the mistake is in a definition or in `library.yaml`, so a project with the core library alone cannot show it. **[code only]**

## `after-the-end`

- An event of a scenario, or the time span of a test, reaches beyond the `duration` of the scenario. **[code only]**
- For an event, `at` is compared, and also `at` plus `for` (when the change is undone) and `at` plus `over` (when a slow change is complete). **[code only]**
- One event gives one finding, also when more than one of these times is too late. **[decided 27 December 2026]**
- The place is `scenarios.NAME.events[N]`, and N counts from 1. **[code only]**
- An event exactly at the end of the duration still happens, so it is no mistake. **[design notes]**
- For a test, the end of `during` is compared with the duration; the place is `scenarios.NAME.tests.TEST`, and a test of the project itself is compared with each scenario. **[code only]**
- A `during` whose first time is later than its second is `bad-value` and not this rule, and two equal times are a moment and no mistake. **[decided 27 December 2026]**
- A time below 0 is `bad-value`, and not this rule. **[chosen for the repair of 27 December 2026]**
- Two events that touch the same thing at one time are `events-clash`, and a time that cannot be read is `bad-value`. **[code only]**
- Needs a scenario. **[code only]**

## `attached-to`

- A body says with `attached_to` that another body carries it, but that body does not exist, or the bodies carry each other in a circle. **[code only]**
- `attached_to` names another body, so a body that names itself is also wrong. **[code only]**
- The place is the body, and every body whose chain leads into the gap or the circle has a finding of its own. **[code only]**
- Inside an assembly, the name counts among the bodies of the same assembly. **[code only]**
- A part whose `body` does not exist is `unknown-body`. **[code only]**
- A body with a wrong name in `motion` is `motion-source`. **[code only]**
- Two joined bodies that different parts move are `joined-bodies`. **[document: examples/broken/19-joined-bodies.yaml]**
- Needs no second library, layout, lock or scenario. **[code only]**

## `duplicate-id`

- Two definition files of one library have the same `id`. **[code only]**
- It does not matter in which of the folders `components`, `links` and `assemblies` they are. **[code only]**
- The place is the file that is read later; the folders are read in the order assemblies, components, links, and the files of a folder by name. **[code only]**
- The checker then works with the definition that was read first, as it does for two parts with one name. **[decided 27 December 2026]**
- An `id` must equal its file name. **[document: format/schema/definition.schema.json]**
- So the only way to have this mistake alone is the same file name in two folders. **[code only]**
- Otherwise one of the files also has the finding `id-is-file-name`. **[code only]**
- Two different libraries may use the same `id`, because a type is written with the short name of its library. **[code only]**
- Needs a library of its own. **[code only]**

## `id-is-file-name`

- The `id` of a definition is not the name of its file without `.yaml`. **[document: format/schema/definition.schema.json]**
- It is reported when the library is checked, and when a project that uses the library is checked. **[code only]**
- It is also reported when the definition file is checked alone. **[decided 27 December 2026]**
- The place is the file, not the `id`. **[code only]**
- An `id` with a capital letter or an underscore breaks the shape of the file and is `schema`. **[code only]**
- Needs a library of its own. **[code only]**

## `ip-networks-differ`

- Two ports that can send network frames to each other have IP addresses in different address ranges, such as `10.0.0.1/24` and `10.0.1.1/24`. **[code only]**
- Ports can reach each other over cables, buses and the air, and through every part that lists its ports under `one_network`, such as a switch. **[code only]**
- All ports of one such network are compared with the first one, and each port in another range has a finding with that port as its place. **[code only]**
- An address without the size of its network, such as `10.0.0.1`, cannot be compared: it gives `not-checked` with this rule, which says that the size is missing, and no error. **[decided 27 December 2026]**
- IPv6 addresses on one link are not compared, and the link gives one `not-checked` with this rule that says so. **[decided 27 December 2026]**
- The same address twice is `ip-address-twice`. **[document: examples/broken/14-ip-through-switch.yaml]**
- Ports on two sides of a part without `one_network` between them, such as the two sides of a router, are not compared. **[code only]**
- Ports that only a service joins are not compared, and `gateway` is not looked at. **[code only]**
- An address that cannot be read is `bad-value`. **[code only]**
- Needs no second library, layout, lock or scenario. **[code only]**

## `library`

- A project or a `library.yaml` names a library that cannot be used, or a library claims something that only the core library may claim. **[code only]**
- A folder that does not exist or has no `library.yaml` is reported with that folder as the place; the message says which of the two it is and names the folder as a path that can be opened, and for the core library it adds the three ways to say where it is (`--core`, `MECHMESH_CORE`, a folder `library` in the current folder), in the same words as `mechmesh edit`. **[decided 27 December 2026]**
- `libraries` may name any folder, also one outside the folder of the project such as `../my-library`. **[chosen for the repair of 27 December 2026]**
- Libraries that use each other in a circle, or a library that uses itself, are reported with the folder as the place; a wrong `builtin` has the `library.yaml` as its place. **[code only]**
- The short name `this` is reserved; the place is the file that uses it, and in a project nothing else is checked then. **[code only]**
- A published library with a version, such as `some/lib@1.0`, is an error, because MechMesh cannot fetch libraries yet; the place is the file that names it. **[code only]**
- The rest of a project with a published library is still checked, and the parts of that library give no finding about it. **[decided 27 December 2026]**
- A protocol or an importer that no library in reach knows gives `not-checked`, with `unknown-protocol` or `unknown-behaviour`, because the library that could not be read may define it. **[chosen for the repair of 27 December 2026]**
- The core library alone may say `builtin: true` about its code. **[document: library/library.yaml]**
- A type with a short name that is not under `libraries` is `unknown-library`, and the same in `based_on` is `based-on`. **[code only]**
- A folder inside a library that cannot be read, or a file of a library that leads out of it, is `library-file`. **[document: docs/checker/differences-from-the-reference.md]**
- The missing folder needs only a project; the circle and `builtin` need a library of its own. **[code only]**

## `lock`

- The lock file beside the project does not list the same libraries as the project. **[code only]**
- The lock file has the name of the project file with `.lock.yaml` at the end, so `project.lock.yaml` for `project.yaml`, and it is the place of the finding. **[code only]**
- A short name too many, a missing one or another one gives one finding. **[code only]**
- The order of the names and the value of `from` do not matter. **[code only]**
- A lock file records exact library versions. **[document: docs/design/architecture.md]**
- Another `version` than that of the library in use is an error. **[decided 27 December 2026]**
- The hashes in a lock file give one `not-checked` with this rule for the whole file, not one for each library, until a command exists that writes lock files. **[decided 27 December 2026]**
- A project without a lock file is not reported. **[code only]**
- A lock file of another `kind` is `schema`. **[document: docs/checker/differences-from-the-reference.md]**
- Needs a lock file. **[code only]**

## `missing-setting`

- A part or link uses a type that has a setting without a value, and the project gives none. **[code only]**
- A setting needs no value from the project if its type gives a `default`. **[code only]**
- A setting that is `optional` may stay without a value, and nothing is reported. **[code only]**
- A setting that is `unknown` (somebody looked for the value and did not find it) gives `not-checked` with the rule `unknown-value`. **[code only]**
- The place is the part or the link, with one finding for each setting. **[code only]**
- It is also reported for a part that is left out of the run with `way: none`. **[code only]**
- A value that the `set` of an assembly gives to a part inside it counts, so there is no finding. **[decided 27 December 2026]**
- A value that a variant gives counts in this variant, and the project without the variant still has the finding. **[decided 27 December 2026]**
- A setting that the type does not have is `unknown-setting`. **[code only]**
- Needs a library of its own, unless a definition of the core library has such a setting. **[code only]**

## `name-clash`

- One name stands for two things, or for something that is reserved. **[code only]**
- Two parts with one full name are reported, also a counted `a` with `count: 1` beside a part `a1`; the place is that name. **[code only]**
- A component and a link of one project may not have the same name, and neither may be called `world`, `bodies` or `time`. **[code only]**
- The name of a counted component may not end in a digit. **[code only]**
- One name may not be used twice among the ports, settings, faults and outputs of a component definition; the place is the `id`. **[code only]**
- A link type is checked in the same way, and in every definition the names `world`, `bodies`, `time`, `run`, `way` and `powered` are refused. **[decided 27 December 2026]**
- A way of a definition may not be called `none`, and a port made with `has_ports` may not have the name of a port that the board already has. **[code only]**
- Two libraries of a project may not define one protocol name differently, and a library may not define a name that the vocabulary calls unclear or another spelling. **[document: docs/checker/differences-from-the-reference.md]**
- What a name stands for counts: a name that is a protocol in one library and another name (`also_called`) of a different protocol in another library is a clash; an empty `also_called` is the same as none, and a name listed twice counts once. **[chosen for the repair of 27 December 2026]**
- If both libraries have the same name, the message adds the folder of each: `in t/a (./one) and in t/a (./two)`; the place is `project.yaml libraries`, or the `library.yaml` that uses both. **[chosen for the repair of 27 December 2026]**
- A body and a component may have the same name, and the same key twice in one map is `yaml`. **[code only]**
- The first two cases need only a project; clashes in definitions and protocols need a library of its own. **[code only]**

## `needs-body`

- A part measures or changes something in the world, but the project does not say on which body it is. **[code only]**
- What a part reads counts at the place of the part on its body, so without a body there is no value. **[code only]**
- The definition says it with `reads` or `writes`, and so does the `writes` of the way that is used; the place is the part. **[code only]**
- The `reads` of the way that is used count in the same way. **[decided 27 December 2026]**
- A part with `way: none` is not reported. **[code only]**
- A part that itself moves bodies, such as an outside simulator or a written path, is not reported. **[code only]**
- A `body` that does not exist is `unknown-body`. **[code only]**
- A `joint` or `frame` on a part without a body gives a `warning` with this rule, but `joint: none` and `frame: none` do not. **[decided 27 December 2026]**
- A part with both gives one warning that names both. **[chosen for the repair of 27 December 2026]**
- Needs no second library, layout, lock or scenario. **[code only]**

## `port-used-twice`

- One port is on two links; a port may be on one link only. **[design notes]**
- The same port twice on one link is reported too. **[code only]**
- Antennas may be on several links. **[design notes]**
- The place is the port, and a third link gives one more finding. **[code only]**
- A counted name together with one of its copies, such as `wheel.can` and `wheel1.can`, puts that copy there twice. **[code only]**
- A port that an assembly hands on is the same port as the one inside. **[code only]**
- A port with `sockets: 2` is still one port here, although it comes out twice; a chain of such devices is written as one bus. **[code only]**
- Two ports that share pins are `shared-pins`. **[document: examples/broken/55-shared-pins.yaml]**
- Needs no second library, layout, lock or scenario. **[code only]**

## `power-voltage`

- On a power link, a source can give a voltage that a sink does not accept. **[code only]**
- The whole range of the source must be inside the range of the sink, and equal limits fit. **[code only]**
- Each pair of a source and a sink that does not fit gives one finding, and the place is the link. **[code only]**
- If the voltage of a port is unknown, it cannot be compared, and the link gets `not-checked` with the rule `power`. **[code only]**
- If only a current is unknown, the voltages are compared all the same, and one that does not fit is an error. **[decided 27 December 2026]**
- Too much current is `power-current`. **[document: examples/broken/17-power-overload.yaml]**
- The voltage of a signal wire is `signal-level`, not this rule. **[code only]**
- A `nominal` voltage outside the range of its own port is `bad-value`. **[code only]**
- Needs no second library, layout, lock or scenario. **[code only]**

## `service-side`

- The ports of a service link are grouped by side, and the names of the sides are not those that the type of the link has. **[code only]**
- A side that the type does not have is reported, and so is a side of the type that the link leaves out. **[code only]**
- Each such side gives one finding, so a misspelt side gives two: first the wrong name, then the missing one. **[document: docs/checker/differences-from-the-reference.md]**
- The place is the link. **[code only]**
- A type whose sides cannot be told apart is `service-sides`. **[document: examples/broken/100-both-sides-join-the-same.yaml]**
- A satellite service whose data ends in space is `ground-side`. **[document: examples/broken/39-service-without-ground.yaml]**
- A port of the wrong kind on a side that exists is `wrong-port-kind`. **[code only]**
- Needs no second library, layout, lock or scenario. **[code only]**

## `stale-layout`

- The layout file has a position for a part or a link that is not in the project any more. **[code only]**
- Positions on the canvas are kept apart from the description of the system. **[document: docs/design/architecture.md]**
- The finding is a warning. **[code only]**
- The layout file is called `project.layout.yaml` for `project.yaml`, and it is the place of the finding; each such name gives one. **[code only]**
- Good names are links, parts, assemblies, counted names (`wheel`), their copies (`wheel1`) and things inside an assembly (`robot/gps`). **[code only]**
- The project as written counts, so a variant changes nothing here. **[code only]**
- A part or link that is in the project, but whose type or library was not found or whose definition is broken, gives no finding here. **[decided 27 December 2026]**
- Notes and the view in the layout file are not looked at. **[code only]**
- Needs a layout file. **[code only]**

## `unknown-body`

- The `body` of a part names a body that does not exist. **[code only]**
- The place is the part. **[code only]**
- Inside an assembly, the name counts among the bodies of the same assembly. **[code only]**
- It is also reported for a part with `way: none`. **[code only]**
- A part without any `body` is a matter of `needs-body`. **[code only]**
- A body carried by a body that does not exist is `attached-to`. **[code only]**
- A `body` on an assembly is `wrong-kind`, because an assembly has bodies of its own. **[code only]**
- Needs no second library, layout, lock or scenario. **[code only]**

## `unknown-component`

- A link names a port of a component that does not exist; the place is the link. **[code only]**
- An assembly hands on a port of a component that it does not have; the place is the `id` of the assembly, then `ports.` and the outside name. **[code only]**
- An assembly is checked for this also when no link uses the port. **[document: docs/checker/differences-from-the-reference.md]**
- If the component exists, but its type or library was not found or its definition is broken, a link to it gives no finding about that. **[decided 27 December 2026]**
- If the component exists and the port does not, it is `unknown-port`. **[document: examples/broken/157-assembly-without-this-port.yaml]**
- A wrong name in an event, a test, a variant or a flow is `bad-path`. **[code only]**
- A wrong name in `motion` is `motion-source`. **[code only]**
- If the type of the link itself was not found, its ports are not looked at. **[code only]**
- Needs no second library, layout, lock or scenario; only the case of the assembly needs a library of its own. **[code only]**

## `unknown-copy`

- Under `copies`, a counted component changes a copy that it does not have, for example `wheel5` with `count: 4`. **[code only]**
- The copies of `wheel` are called `wheel1`, `wheel2` and so on, up to the count. **[code only]**
- Each wrong name gives one finding, in the order of the file. **[code only]**
- The place is the counted name (`wheel`), not the wrong one. **[code only]**
- `copies` without `count` is `schema`. **[document: format/schema/common.schema.json]**
- A wrong copy in a link is `unknown-component`. **[code only]**
- Needs no second library, layout, lock or scenario. **[code only]**

## `unknown-library`

- A type is written as `library/part`. **[document: format/schema/common.schema.json]**
- The project has no library with this short name. **[code only]**
- It is reported for the `type` of a component and for the type of a link; the place is the part or the link. **[code only]**
- A counted part writes the name once, so it gives one finding, with the counted name (`wheel`) as the place. **[decided 27 December 2026]**
- In an assembly the short names are those of its own `library.yaml`, and `this` is its own library. **[code only]**
- In a project `this` has no meaning, so it is reported there. **[code only]**
- The library exists but has no such part: `unknown-type`. **[code only]**
- A wrong short name in `based_on` is `based-on`. **[document: examples/broken/96-base-in-an-unknown-library.yaml]**
- A library that is named but cannot be found is `library`. **[code only]**
- Needs no second library, layout, lock or scenario. **[code only]**

## `unknown-port-type`

- The `type` of a port is not in the list of port types. **[code only]**
- The list is `format/vocabulary/port-types.yaml`, and a library cannot add to it. **[code only]**
- In a definition the place is the `id` and the port, for example `my-sensor.uart`. **[code only]**
- For a part of `type: unknown`, whose ports stand in the project under `has_ports`, the place is the part and the port. **[code only]**
- Nothing else of this port is checked. **[code only]**
- A port made from a pin pool with a type that the pool does not offer is `pin-pool`. **[code only]**
- Two known types that do not fit on one link are `port-types-differ`. **[code only]**
- A part of `type: unknown` shows it without a library of its own. **[code only]**

## `unknown-substitution`

- A text holds `$(something)`, and this name has no value there. **[code only]**
- In a component of a project `$(name)` is known, and `$(index)` only if it has a `count`; in the links and bodies of a project no name is known. **[code only]**
- To write a plain `$(`, for example in a command for a shell, the user writes `$$(`; it becomes `$(`, nothing is replaced there, and it is no mistake. **[decided 27 December 2026]**
- Inside an assembly its settings are known too, for example `$(number)`. **[document: library/assemblies/field-robot.yaml]**
- A setting of the assembly that is `optional` and has no value is an error too, and the message says that it has no value, not that it is not known. **[decided 27 December 2026]**
- For a text in a component, a link or a body, the place is that part, link or body. **[code only]**
- The unknown name is replaced by nothing, so other findings about the value can follow. **[code only]**
- A command of the user such as `echo $(date)` is an error, and the message says how to write a plain `$(`. **[decided 27 December 2026]**
- In variants, scenarios, flows and the world nothing is replaced, and a `$(` there is an error that says so; its place is the value that holds the `$(`. **[decided 27 December 2026]**
- `$$(` is no mistake there either; a variant puts it in as a plain `$(`. A `$(` without a `)` behind it is plain text everywhere. **[chosen for the repair of 27 December 2026]**
- Needs no second library, layout, lock or scenario. **[code only]**

## `unknown-type`

- A component or a link has a type that its library does not have. **[code only]**
- The place is the part or the link. **[code only]**
- It is reported at each part or link that writes the type, but only once for a counted part, with the counted name (`wheel`) as the place. **[decided 27 December 2026]**
- An assembly has the type once, so all copies of the assembly have one finding, with the counted names as the place: `robot/gps` for `robot1/gps` and `robot2/gps`. **[chosen for the repair of 27 December 2026]**
- A definition file that exists but is broken is reported once, at the file, and the parts that use it give no finding with this rule. **[decided 27 December 2026]**
- The type exists but is of the wrong kind, such as a link type for a component: `wrong-kind`. **[code only]**
- A definition that is only a base for others is `base-only`. **[document: examples/broken/31-base-only.yaml]**
- A short name that is not under `libraries` is `unknown-library`. **[code only]**
- The word `unknown` as the type of a component is allowed and stands for a part that nobody has described yet. **[code only]**
- Needs no second library, layout, lock or scenario. **[code only]**

## `unknown-value-type`

- A setting of a definition has a `type` that is none of `whole`, `number`, `text`, `switch`, `choice`, `file`, `position` or a quantity of `format/vocabulary/units.yaml`. **[document: format/schema/definition.schema.json]**
- A setting without a `type` is reported too. **[code only]**
- Faults and outputs may only be `whole`, `number`, `switch`, `text` or a quantity, and without a `type` they count as a switch. **[code only]**
- The place is the `id` of the definition. **[code only]**
- It is reported for components, for link types and for the settings of assemblies. **[code only]**
- A right type with a wrong `default`, `min` or `max` is `bad-value`. **[code only]**
- An unknown type of a port is `unknown-port-type`. **[code only]**
- Needs a library of its own. **[code only]**

## `unknown-way`

- A part or a link asks with `way` for a way to run that its type does not have; the place is the part or the link. **[code only]**
- A variant that sets such a `way` is reported in the same manner. **[code only]**
- In a definition, a `default_way` that is not among its `ways` is reported with the `id` as the place. **[code only]**
- So is a file slot of the payload whose `needed_by` names a way that is not there. **[code only]**
- `way: none` on a part is always allowed and leaves the part out of the run. **[design notes]**
- `way: none` on a link is an error, because a way cannot leave a link out. **[code only]**
- A part whose type has no ways at all gets only a warning with the rule `silent`. **[document: docs/checker/differences-from-the-reference.md]**
- It is also an error on a link whose type has no ways at all, such as power wiring. **[decided 27 December 2026]**
- A missing file for a way that exists is `payload`. **[document: examples/broken/13-missing-payload.yaml]**
- The first case needs only a project, and the cases in definitions need a library of its own. **[code only]**

## `unknown-world-item`

- A component definition says with `reads` or `writes` that it uses something of the world that the world does not have. **[code only]**
- The world has two lists, `world.reads` and `world.writes`. **[document: format/vocabulary/port-types.yaml]**
- A name that is only in the other list is also wrong. **[code only]**
- The lists of the definition itself and of each of its ways are looked at. **[code only]**
- The place is the `id` of the definition. **[code only]**
- The `reads` of a link type are checked in the same way. **[decided 27 December 2026]**
- A right name on a part without a body is `needs-body`. **[code only]**
- A right name for which the project gives no value, such as the pressure of the air, is `world-value`. **[document: examples/broken/91-pressure-of-the-air.yaml]**
- Needs a library of its own. **[code only]**

## `bad-value`

- A quantity that physics or the format does not allow below a limit has a `least` in `format/vocabulary/units.yaml`: a mass, a frequency, a speed of data and an amount of data not below 0, a temperature not below -273.15degC. **[chosen for the repair of 27 December 2026]**
- Quantities that can be below 0 in one place and not in another have their limits in the list `other_values` of `format/vocabulary/port-types.yaml`: the size of a body, the radius of a joint, the current and the power of a port, the times of scenarios and tests. **[chosen for the repair of 27 December 2026]**
- A value below its limit is an error, and the place is what holds the value: the body, the port, the event (`scenarios.s.events[1]`), the test (`scenarios.s.tests.t`), the scenario (`scenarios.s`), `world.temperature`, or the `id` of the definition. **[chosen for the repair of 27 December 2026]**
- `baud` above 1Gbit/s is an error too, because the engine cannot simulate a faster serial line; the same holds for the `speeds` and the `speed_range` of a serial port, and exactly 1Gbit/s is allowed. **[chosen for the repair of 27 December 2026]**
- A test that can never be true, because it asks for a value outside the limits of what it checks (a delay below 0 s, a share above 100 %), gives a `warning` with this rule at the test. **[chosen for the repair of 27 December 2026]**
- If a value in `speeds` or `speed_range` cannot be read, only that is reported, and nothing is said about the `baud` that was compared with it. **[chosen for the repair of 27 December 2026]**
- A setting that needs two voltages and gets one says that it must be a list of two voltages: write `a.p.accepts_level: [0V, 3.6V]` in a variant, and not `a.p.accepts_level: 3V`. **[chosen for the repair of 27 December 2026]**
- A time is a whole number of nanoseconds, because simulated time has no smaller step: `0.5ns` is an error at a delay, a pause, a `start_offset` and every other time. **[chosen for the repair of 27 December 2026]**
- A serial port has 1, 1.5 or 2 `stop_bits`, and no other number between them. **[chosen for the repair of 27 December 2026]**
- No message says "a voltages": a test that compares `a.p.accepts_level` with `above: 3V`, or an event that changes it `over` a time, says "a list of voltages". **[chosen for the repair of 27 December 2026]**
- A `rate_limit` of 0 is an error, at a link and in an event: nothing could ever leave, and `cut` is the word for that. **[decided 27 December 2026]**
- `for` of an event is longer than its `over`, and `script_reaction` is at least 1 ns. **[decided 27 December 2026]**

## `cannot-run-yet`

- For code that is only planned it is one `notice` for the whole project, and it names that code. **[chosen for the repair of 27 December 2026]**
- The links of the project count like its parts: a link whose way names a planned behaviour, such as `serial-wire`, is counted. **[chosen for the repair of 27 December 2026]**
- A link type without a way to run, such as power wiring, is not counted. **[chosen for the repair of 27 December 2026]**
- What the format can say and no run can do yet is an `error` at its place, never left out without a word. **[decided 27 December 2026]**
- That is: a restart that is not cold, `corrupt` of a link, a CAN identifier of 29 bits in `stand_in`, a `data_bitrate` that the project asks for, and the signals `pwm`, `analog`, `rc-signal` and `encoder` on a wire to a part that runs. **[decided 27 December 2026]**
- A `data_bitrate` that only the definition of the part gives is a fact about the part and no error. **[decided 27 December 2026]**
- A register map with something that is not built yet is an `error` at a part of a project whose other code is there; the definition alone has no finding, and code that is only planned is told once, as above. **[decided 27 December 2026]**

## `no-file`

- A helper file of a project (`project.layout.yaml`, `project.lock.yaml`, `project.local.yaml`) can be a symbolic link, but it must lead to a file inside the folder of the project. **[chosen for the repair of 27 December 2026]**
- One that leads out of it is an error with the helper file as the place, and it is not read. **[chosen for the repair of 27 December 2026]**

## `port-role`

- A path can set the `role` of a port, in `set` and in `variants`, if the project may choose it: the port has a list of `roles`, or the project wrote the port itself. **[chosen for the repair of 27 December 2026]**
- A role that the port cannot have is an error, and the place is the path, for example `a.p.role`. **[chosen for the repair of 27 December 2026]**
- An event cannot change a role during a run: that is `fixed-in-run`. **[chosen for the repair of 27 December 2026]**

## `quote`

- All findings of this rule have the `id` of the definition as their place. **[chosen for the repair of 27 December 2026]**
- A quote that holds the number of a value with a unit that the checker cannot read, such as `5 Vdc` or `5 milliseconds`, gives `not-checked`, and the message says that a unit in the quote could not be read. **[chosen for the repair of 27 December 2026]**
- Projects that use the library hear of this too, although it is no error and no warning. **[chosen for the repair of 27 December 2026]**
- What looks like a unit is a list in `format/vocabulary/units.yaml`; the raised signs `·`, `⁻¹` and `²` are read, so `500 mN·m` is 0.5Nm. **[chosen for the repair of 27 December 2026]**
- A minus sign directly before a number counts, as `-` and as `−`: `-40 °C` is no evidence for 40degC. **[chosen for the repair of 27 December 2026]**
- The sign between two numbers (`3.0-3.6 V`) and after a letter (`Supply-3.3 V`) is a hyphen and no minus. **[chosen for the repair of 27 December 2026]**
- If nobody can tell which of the two it is, as in `- 40 °C` or `3.0 -3.6 V`, or with an en dash, the quote is evidence for both. **[chosen for the repair of 27 December 2026]**
- With `by: range`, `±` is read with its unit, also `%` and `ppm`, and also when it stands at the start of the next quoted line; the ends are the number less and more the tolerance, and the tolerance itself is no end. **[chosen for the repair of 27 December 2026]**
- One unit at the end of a list counts for each number of the list. **[chosen for the repair of 27 December 2026]**
- A number without a unit is a speed of data if the setting is one, also when only the base of the definition says its type. **[chosen for the repair of 27 December 2026]**
- A quote longer than 4096 bytes is `too-large`, and it is not read. **[chosen for the repair of 27 December 2026]**

## `too-large`

- The work of a check is counted in steps, never in seconds, so the same files give the same answer on every PC. **[chosen for the repair of 27 December 2026]**
- To compare two values, or to read one character of a quote, is about one step; to look at one thing, such as a port on a link, an event or a test in a scenario, is 50 steps, and more if a lot is asked about it. **[chosen for the repair of 27 December 2026]**
- A project may need 100,000,000 steps, and all its libraries together as many again. **[chosen for the repair of 27 December 2026]**
- Each variant counts, because the system is written out and checked again for it. **[chosen for the repair of 27 December 2026]**
- Above the limit the check of the project ends with one error, whose place is the project file, and the project is not drawn. **[chosen for the repair of 27 December 2026]**
- The message names what needed most of the work until then: a link, a part, a body, a flow, a scenario or a definition. **[chosen for the repair of 27 December 2026]**
- A library that was not checked to its end says so itself, with its `library.yaml` or the definition as the place. **[chosen for the repair of 27 December 2026]**

## `unknown-frame`

- A part names with `frame` a named place that its body does not have. **[chosen for the repair of 27 December 2026]**
- It is an error, and the place is the part. **[chosen for the repair of 27 December 2026]**
- If the body itself does not exist, only that is reported, with `unknown-body`. **[chosen for the repair of 27 December 2026]**

## `unknown-joint`

- A part names with `joint` a joint that its body does not have; the place is the part. **[chosen for the repair of 27 December 2026]**
- A frame of a body that sits on a joint (`joint: elbow`) which the body does not have is the same mistake; the place is then the body. **[chosen for the repair of 27 December 2026]**
- `joint: none` is always right: the part is on a bench without an arm. **[chosen for the repair of 27 December 2026]**

## `unknown-port`

- An assembly that hands on a port which its part does not have is reported once, at the assembly: the `id`, then `ports.` and the outside name. **[chosen for the repair of 27 December 2026]**
- A link that uses this port of the assembly gives no finding of its own. **[chosen for the repair of 27 December 2026]**

## `assembly-motion`

- Inside an assembly, `motion: { by: x }` is allowed if `x` is a part of the same assembly whose chosen way has `moves: one-body`, such as one that follows a written path. **[decided 27 December 2026]**
- A part that can move many bodies must stand in the project, because two robots that each bring one could never push each other. **[decided 27 December 2026]**
- The place is the body, and each copy of a counted assembly has its own finding. **[code only]**
- The same holds for an assembly in an assembly that names what moves it. **[code only]**
- If the project writes `motion` at an assembly that already brings the mover of its bodies, that is `motion-source` at the assembly: one body would have two movers. **[decided 27 December 2026]**
- A mover that is not a part of the assembly does not exist there, and that is `motion-source`. **[code only]**

## `break-test`

- A link type says with `break_test` how a test can break it, but its output, its condition, its fault or its port value does not exist or cannot have this value. **[decided 27 December 2026]**
- `shows` names an output of the type that is a whole number, because it must be a count that only rises. **[code only]**
- The place is the `id` of the link type. **[code only]**

## `bus-disturbed`

- An event sets `disturbed` of a bus with `who_sends: lowest-identifier` to more than 11%. **[decided 27 December 2026]**
- A real device counts 8 for a damaged frame and takes 1 away for a good one, so above one damaged frame in nine it would leave the bus, and MechMesh does not model that. **[decided 27 December 2026]**
- It is a `notice` at the event. **[decided 27 December 2026]**

## `identifier-twice`

- Lists of two different parts in `stand_in` send one CAN identifier on one bus. **[decided 27 December 2026]**
- One part may send one identifier from several entries. **[decided 27 December 2026]**
- The place is the link, and the message names the identifier and the parts. **[code only]**
- What a model sends by itself is not known before the run, so it is not compared. **[decided 27 December 2026]**

## `link-circle`

- Links make a circle over parts that pass frames on between their ports (`one_network`), so a frame to everybody would go round for ever. **[decided 27 December 2026]**
- A link from a part to itself and two links between the same two parts are circles too. **[decided 27 December 2026]**
- A part without `one_network` passes nothing on and ends the way. **[decided 27 December 2026]**
- The place is the link that closes the circle: the last one of it in the file. **[code only]**
- Only cables and buses count. **[code only]**

## `motion-goes-on`

- An event switches an assembly off or starts it again, and a part inside moves a body and is no device. **[decided 27 December 2026]**
- That part is left out and goes on, because the world would stand still without it. **[decided 27 December 2026]**
- It is a `notice` at the event. **[decided 27 December 2026]**
- An event that names such a part itself is `motion-source`, an error. **[decided 27 December 2026]**

## `moves-nothing`

- A part has a `joint`, but its definition neither reads nor writes anything of a joint. **[decided 27 December 2026]**
- It is a `notice` at the part. **[decided 27 December 2026]**

## `open-input`

- An input that can have a `pull` is on a wire, and nobody gives it one, so nobody knows what it reads when the wire is open or cut. **[decided 27 December 2026]**
- It is a `warning` at the port. **[decided 27 December 2026]**
- With `unknown: [pull]` the port has the finding `unknown-value` and not this one. **[code only]**

## `path-file`

- The file of a written path is not inside the project, is no normal file, is larger than 16 MiB, or has a line of more than 1,024 bytes, the line end not counted. **[decided 27 December 2026]**
- The file is no path: it is no text in UTF-8, has no point, or has a line that is not one point. A point is seven plain decimal numbers with commas between them: time in seconds; east, north and up in metres; yaw, pitch and roll in degrees. A header line, a comment, an exponent and more than nine digits after the point are refused. The times rise from line to line, and one file has at most 100,000 points. **[decided 27 December 2026]**
- `check` and a run read the file with the same code, so they say the same words about the same fault. Each part that names a file with a fault gets the finding; the file is read once. **[code only]**
- The place is the part that follows the path, and the message names the file and the line. **[decided 27 December 2026]**
- All written paths of a project have at most 200,000 points, a file counted once for each part that follows it; more is an error at the project that names the number and the largest file. **[decided 27 December 2026]**
- The files are looked at for the project without its variants. **[code only]**

## `power-source-off`

- An event switches off a part that gives power to others, and these others go on, because the flow of power is not simulated. **[decided 27 December 2026]**
- It is a `notice` at the event, and it names the source and what it feeds. **[decided 27 December 2026]**
- Parts that the same event switches off are not named, and if none is left there is no finding. **[code only]**

## `stand-in`

- An entry of `stand_in` is wrong: its port does not exist or cannot do that, it does two things or none, or nobody says when. **[decided 27 December 2026]**
- `every` and `at` exclude each other, `until` is later than `from`, and the moments of `at` rise. **[decided 27 December 2026]**
- Limits of MechMesh: 1,000 entries for one part, 4,096 bytes for `text`, `data`, `write` and `read`, and a period of at least 10 us. **[decided 27 December 2026]**
- A period is also not shorter than one item needs on that port, as far as its speed is known. **[decided 27 December 2026]**
- For a CAN frame this is the time without stuff bits, which depend on the content, so a period can pass that is a little too short. **[code only]**
- A CAN frame carries at most 8 bytes, its identifier has at most 29 bits, and an Ethernet frame carries at most 1,500 bytes after its type. **[decided 27 December 2026]**
- `to` of an Ethernet frame is the full name of a port of the project that has an Ethernet address. **[decided 27 December 2026]**
- The place is the part, and the message begins with the name of the entry. **[code only]**
- With a way whose behaviour is not `stand-in` the list does nothing: then there is one `notice` at the part, and its entries are not checked. **[decided 27 December 2026]**

## `stop-input`

- An input with `stops_at` is not connected: with a `pull` to that level the part will never run, and otherwise nothing can stop it. **[decided 27 December 2026]**
- An input with `stops_at` is connected, but its `pull` is the other level, so a cut wire does not stop the part. **[decided 27 December 2026]**
- Each is a `warning` at the port, and one port has only one of them. **[decided 27 December 2026]**
- An assembly alone does not say what will be connected, so its open inputs are looked at in a project. **[code only]**

## `test-needs`

- `needs` of a test names a test that does not exist, or the test itself, directly or over others. **[decided 27 December 2026]**
- A test of the project counts in every scenario, so it can only need tests of the project; a test of a scenario can need both. **[decided 27 December 2026]**
- The place is the test, and a circle is told once, at one of its tests. **[code only]**
