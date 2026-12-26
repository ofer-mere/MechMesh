# What 24 rules of the checker mean

These are the rules that no fixed test triggers today. The text was written so that tests can be made from it without reading the code.

Every sentence ends with a mark that says where it comes from:

- **[document: file]**: that file of this repository says it. (Or it follows from an example there.)
- **[design notes]**: it stands in the working notes of the format, which are not published yet.
- **[code only]**: nobody wrote it down before. It is what the program does today, and that can be a mistake.

**[differs]** behind a mark means: a document and the program do not agree here, or what the program does looks wrong. Nobody has decided yet which side is right. Do not take such a sentence as the rule.

## What holds for all of them

- A finding is one line with its level, its rule, its place and a message. **[document: docs/checker/README.md]**
- All rules on this page report an `error`, only `stale-layout` reports a `warning`. **[code only]**
- A project can accept only two of these findings, `ip-networks-differ` and `power-voltage`. **[code only]**
- In a project, the place is the project file and then the thing, for example `project.yaml robot/gps`. **[code only]**
- A thing inside an assembly has the name of the assembly in front, and a port comes after a point: `robot/gps.uart`. **[document: docs/design/architecture.md]**
- A body and a link stand in the place with their plain name, without `bodies.` or `links.`. **[code only]**
- A project is checked as it is written, and then once more with each of its variants. **[code only]**
- A finding from a variant has the name of the variant in square brackets between the file and the thing, and a mistake that every variant shares is reported each time. **[code only]**
- A finding about a definition has the `id` of the definition as its place, without a file name, and a port follows after a point. **[code only]**
- Errors and warnings of a library are also reported for every project that names this library. **[code only]**
- "Needs a library of its own" below means: the mistake is in a definition or in `library.yaml`, so a project with the core library alone cannot show it. **[code only]**

## `after-the-end`

- An event of a scenario, or the time span of a test, reaches beyond the `duration` of the scenario. **[code only]**
- For an event, `at` is compared, and also `at` plus `for` (when the change is undone) and `at` plus `over` (when a slow change is complete). **[code only]**
- Each of these that is too late gives a finding of its own, so an event that starts too late and has a `for` gives two. **[code only]** **[differs]**
- The place is `scenarios.NAME.events[N]`, and N counts from 1. **[code only]**
- An event exactly at the end of the duration still happens, so it is no mistake. **[design notes]**
- For a test, the span in `during` must end inside the duration, and its start must be before its end; the place is `scenarios.NAME.tests.TEST`. **[code only]** **[differs]**
- Tests of the project itself must hold in every scenario, so their `during` is compared with each scenario. **[document: format/schema/project.schema.json]**
- Times below 0 are not reported. **[document: docs/checker/differences-from-the-reference.md]**
- Two events that touch the same thing at one time are `events-clash`, and a time that cannot be read is `bad-value`. **[code only]**
- Needs a scenario. **[code only]**

## `attached-to`

- A body says with `attached_to` that another body carries it, but that body does not exist, or the bodies carry each other in a circle. **[code only]**
- `attached_to` names another body, so a body that names itself is also wrong. **[document: format/schema/common.schema.json]**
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
- The checker then works with the definition of the later file, while of two parts with one name it keeps the first. **[code only]** **[differs]**
- An `id` must equal its file name, so the only way to have this mistake alone is the same file name in two folders. **[document: format/schema/definition.schema.json]**
- With two file names, one of the files also has the finding `id-is-file-name`. **[code only]**
- Two different libraries may use the same `id`, because a type is written with the short name of its library. **[document: format/schema/common.schema.json]**
- Needs a library of its own. **[code only]**

## `id-is-file-name`

- The `id` of a definition is not the name of its file without `.yaml`. **[document: format/schema/definition.schema.json]**
- It is reported when the library is checked, and when a project that uses the library is checked. **[code only]**
- It is not reported when the definition file is checked alone. **[code only]** **[differs]**
- The place is the file, not the `id`. **[code only]**
- An `id` with a capital letter or an underscore breaks the shape of the file and is `schema`. **[document: format/schema/definition.schema.json]**
- Needs a library of its own. **[code only]**

## `ip-networks-differ`

- Two ports that can send network frames to each other have IP addresses in different address ranges, such as `10.0.0.1/24` and `10.0.1.1/24`. **[code only]**
- Ports can reach each other over cables, buses and the air, and through every part that lists its ports under `one_network`, such as a switch. **[code only]**
- All ports of one such network are compared with the first one, and each port in another range has a finding with that port as its place. **[code only]**
- An address without a size counts as a range of its own, so `10.0.0.1` and `10.0.0.2` on one cable are reported. **[code only]** **[differs]**
- IPv6 addresses are never compared, and nothing says so. **[code only]** **[differs]**
- The same address twice is `ip-address-twice`. **[document: examples/broken/14-ip-through-switch.yaml]**
- Ports on two sides of a part without `one_network` between them, such as the two sides of a router, are not compared. **[code only]**
- Ports that only a service joins are not compared, and `gateway` is not looked at. **[code only]**
- An address that cannot be read is `bad-value`. **[code only]**
- Needs no second library, layout, lock or scenario. **[code only]**

## `library`

- A project or a `library.yaml` names a library that cannot be used, or a library claims something that only the core library may claim. **[code only]**
- A folder that does not exist or has no `library.yaml` is reported with that folder as the place. **[code only]**
- Libraries that use each other in a circle, or a library that uses itself, are reported with the folder as the place. **[code only]**
- The short name `this` is reserved; the place is the file that uses it. **[code only]**
- A published library with a version, such as `some/lib@1.0`, is allowed by the form of the file, but the checker refuses it. **[document: format/schema/project.schema.json]** **[differs]**
- After a reserved name or a published library in a project, nothing else of the project is checked. **[code only]**
- Only the core library may say `builtin: true` about its code; the place is the `library.yaml` of the other library. **[document: library/library.yaml]**
- A type with a short name that is not under `libraries` is `unknown-library`, and the same in `based_on` is `based-on`. **[code only]**
- A folder inside a library that cannot be read, or a file of a library that leads out of it, is `library-file`. **[document: docs/checker/differences-from-the-reference.md]**
- The missing folder needs only a project; the circle and `builtin` need a library of its own. **[code only]**

## `lock`

- The lock file beside the project does not list the same libraries as the project. **[code only]**
- The lock file has the name of the project file with `.lock.yaml` at the end, so `project.lock.yaml` for `project.yaml`, and it is the place of the finding. **[code only]**
- Only the short names are compared: one too many, one missing or another one gives one finding. **[code only]**
- The order of the names does not matter. **[code only]**
- A lock file records exact library versions, but another `version`, `from` or `hash` than that of the library in use is not reported. **[document: docs/design/architecture.md]** **[differs]**
- A project without a lock file is not reported. **[code only]**
- A lock file of another `kind` is `schema`. **[document: docs/checker/differences-from-the-reference.md]**
- Needs a lock file. **[code only]**

## `missing-setting`

- A part or link uses a type that has a setting without a value, and the project gives none. **[code only]**
- A setting needs no value from the project if its type gives a `default`. **[code only]**
- A setting that is `optional` may stay without a value, and nothing is reported. **[document: format/schema/definition.schema.json]**
- A setting that is `unknown` (somebody looked for the value and did not find it) gives `not-checked` with the rule `unknown-value`. **[code only]**
- The place is the part or the link, with one finding for each setting. **[code only]**
- It is also reported for a part that is left out of the run with `way: none`. **[code only]**
- A value that only a variant gives, or only the `set` of an assembly, comes too late, and the finding stays. **[code only]** **[differs]**
- A setting that the type does not have is `unknown-setting`. **[code only]**
- Needs a library of its own, unless a definition of the core library has such a setting. **[code only]**

## `name-clash`

- One name stands for two things, or for something that is reserved. **[code only]**
- Two parts with one full name are reported, also a counted `a` with `count: 1` beside a part `a1`; the place is that name. **[document: docs/checker/differences-from-the-reference.md]**
- A component and a link of one project may not have the same name, and neither may be called `world`, `bodies` or `time`. **[code only]**
- The name of a counted component may not end in a digit. **[code only]**
- One name may not be used twice among the ports, settings, faults and outputs of a component definition, nor be `run`, `way` or `powered`; the place is the `id`. **[design notes]**
- The names in a link type are not checked, and a component definition may use `world`, `bodies` and `time`, although the notes forbid both. **[code only]** **[differs]**
- A way of a definition may not be called `none`, and a port made with `has_ports` may not have the name of a port that the board already has. **[code only]**
- Two libraries of a project may not define one protocol name differently, and a library may not define a name that the vocabulary calls unclear or another spelling. **[document: docs/checker/differences-from-the-reference.md]**
- A body and a component may have the same name, and the same key twice in one map is `yaml`. **[code only]**
- The first two cases need only a project; clashes in definitions and protocols need a library of its own. **[code only]**

## `needs-body`

- A part measures or changes something in the world, but the project does not say on which body it is. **[code only]**
- What a part reads counts at the place of the part on its body, so without a body there is no value. **[document: format/vocabulary/port-types.yaml]**
- The definition says it with `reads` or `writes`, and so does the `writes` of the way that is used; the place is the part. **[code only]**
- If only the way has `reads`, nothing is reported. **[code only]** **[differs]**
- A part with `way: none` is not reported. **[code only]**
- A part that itself moves bodies, such as a physics simulator, is not reported. **[code only]**
- A `body` that does not exist is `unknown-body`. **[code only]**
- A `joint` or `frame` on a part without a body is not reported today. **[code only]** **[differs]**
- Needs no second library, layout, lock or scenario. **[code only]**

## `port-used-twice`

- One port is on two links, or twice on one link. **[design notes]**
- Antennas may be on several links. **[design notes]**
- The place is the port, and a third link gives one more finding. **[code only]**
- A counted name together with one of its copies, such as `wheel.can` and `wheel1.can`, puts that copy there twice. **[code only]**
- A port that an assembly hands on is the same port as the one inside. **[code only]**
- A port with `sockets: 2` is still one port here, although it comes out twice; a chain of such devices is written as one bus. **[code only]**
- Two ports that share pins are `shared-pins`. **[document: examples/broken/55-shared-pins.yaml]**
- Needs no second library, layout, lock or scenario. **[code only]**

## `power-voltage`

- On a power link, a source can give a voltage that a sink does not accept. **[document: format/schema/definition.schema.json]**
- The whole range of the source must be inside the range of the sink, and equal limits fit. **[code only]**
- Each pair of a source and a sink that does not fit gives one finding, and the place is the link. **[code only]**
- If the voltage or the current of a port is unknown, this port is left out and the link gets `not-checked` with the rule `power`. **[code only]**
- So an unknown current hides a voltage that clearly does not fit. **[code only]** **[differs]**
- Too much current is `power-current`. **[document: examples/broken/17-power-overload.yaml]**
- The voltage of a signal wire is `signal-level`, not this rule. **[code only]**
- A `nominal` voltage outside the range of its own port is `bad-value`. **[code only]**
- Needs no second library, layout, lock or scenario. **[code only]**

## `service-side`

- The ports of a service link are grouped by side, and the names of the sides are not those that the type of the link has. **[code only]**
- A side that the type does not have is reported, and so is a side of the type that the link leaves out. **[document: docs/checker/differences-from-the-reference.md]**
- Each such side gives one finding, so a misspelt side gives two: first the wrong name, then the missing one. **[document: docs/checker/differences-from-the-reference.md]**
- The place is the link. **[code only]**
- A type whose sides cannot be told apart is `service-sides`. **[document: examples/broken/100-both-sides-join-the-same.yaml]**
- A satellite service whose data ends in space is `ground-side`. **[document: examples/broken/39-service-without-ground.yaml]**
- A port of the wrong kind on a side that exists is `wrong-port-kind`. **[code only]**
- Needs no second library, layout, lock or scenario. **[code only]**

## `stale-layout`

- The layout file has a position for a part or a link that is not in the project any more. **[code only]**
- It is a warning, because positions on the canvas are kept apart from the description of the system. **[document: docs/design/architecture.md]**
- The layout file is called `project.layout.yaml` for `project.yaml`, and it is the place of the finding; each such name gives one. **[code only]**
- Good names are links, parts, assemblies, counted names (`wheel`), their copies (`wheel1`) and things inside an assembly (`robot/gps`). **[code only]**
- The project as written counts, so a variant changes nothing here. **[code only]**
- A part that is in the project, but whose type was not found, is also reported as if it were gone. **[code only]** **[differs]**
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
- If the component exists but its type was not found, the link is reported all the same, although only the type is wrong. **[code only]** **[differs]**
- If the component exists and the port does not, it is `unknown-port`. **[document: examples/broken/157-assembly-without-this-port.yaml]**
- A wrong name in an event, a test, a variant or a flow is `bad-path`. **[code only]**
- A wrong name in `motion` is `motion-source`. **[code only]**
- If the type of the link itself was not found, its ports are not looked at. **[code only]**
- Needs no second library, layout, lock or scenario; only the case of the assembly needs a library of its own. **[code only]**

## `unknown-copy`

- Under `copies`, a counted component changes a copy that it does not have, for example `wheel5` with `count: 4`. **[code only]**
- The copies of `wheel` are called `wheel1`, `wheel2` and so on, up to the count. **[code only]**
- Each wrong name gives one finding, in the order of the file. **[document: docs/checker/differences-from-the-reference.md]**
- The place is the counted name (`wheel`), not the wrong one. **[code only]**
- `copies` without `count` is `schema`. **[document: format/schema/common.schema.json]**
- A wrong copy in a link is `unknown-component`. **[code only]**
- Needs no second library, layout, lock or scenario. **[code only]**

## `unknown-library`

- A type is written as `library/part`, and the project has no library with this short name. **[document: format/schema/common.schema.json]**
- It is reported for the `type` of a component and for the type of a link; the place is the part (each copy of a counted one) or the link. **[code only]**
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
- In a component of a project `$(name)` is known, and `$(index)` only if it has a `count`. **[design notes]**
- In the links and bodies of a project no name is known. **[code only]**
- Inside an assembly its settings are known too, for example `$(number)`. **[document: library/assemblies/field-robot.yaml]**
- A setting of the assembly that is `optional` or `unknown` and has no value counts as not known. **[code only]** **[differs]**
- The place is the part, the link or the body that holds the text. **[code only]**
- The unknown name is replaced by nothing, so other findings about the value can follow. **[code only]**
- A command of the user such as `echo $(date)` is reported too, although it is a right command for a shell. **[code only]** **[differs]**
- In variants, scenarios, flows and the world nothing is replaced and nothing is reported. **[code only]** **[differs]**
- Needs no second library, layout, lock or scenario. **[code only]**

## `unknown-type`

- A component or a link has a type that its library does not have. **[code only]**
- The place is the part (each copy of a counted one) or the link. **[code only]**
- It is also reported if the file of the definition exists but could not be read. **[code only]**
- The type exists but is of the wrong kind, such as a link type for a component: `wrong-kind`. **[code only]**
- A definition that is only a base for others is `base-only`. **[document: examples/broken/31-base-only.yaml]**
- A short name that is not under `libraries` is `unknown-library`. **[code only]**
- The word `unknown` as the type of a component is allowed and stands for a part that nobody has described yet. **[document: format/schema/common.schema.json]**
- Needs no second library, layout, lock or scenario. **[code only]**

## `unknown-value-type`

- A setting of a definition has a `type` that is none of `whole`, `number`, `text`, `switch`, `choice`, `file`, `position` or a quantity of `format/vocabulary/units.yaml`. **[document: format/schema/definition.schema.json]**
- A setting without a `type` is reported too. **[code only]**
- Faults and outputs may only be `whole`, `number`, `switch`, `text` or a quantity, and without a `type` they count as a switch. **[code only]**
- The place is the `id` of the definition. **[code only]**
- It is reported for components, for link types and for the settings of assemblies. **[code only]**
- A right type with a wrong `default`, `min` or `max` is `bad-value`. **[document: docs/checker/differences-from-the-reference.md]**
- An unknown type of a port is `unknown-port-type`. **[code only]**
- Needs a library of its own. **[code only]**

## `unknown-way`

- A part or a link asks with `way` for a way to run that its type does not have; the place is the part or the link. **[code only]**
- A variant that sets such a `way` is reported in the same manner. **[code only]**
- In a definition, a `default_way` that is not among its `ways` is reported with the `id` as the place. **[code only]**
- So is a file slot of the payload whose `needed_by` names a way that is not there. **[code only]**
- `way: none` on a part is always allowed and leaves the part out of the run. **[design notes]**
- `way: none` on a link is reported. **[code only]** **[differs]**
- A part whose type has no ways at all gets only a warning with the rule `silent`. **[document: docs/checker/differences-from-the-reference.md]**
- A link whose type has no ways, such as power wiring, accepts every word without a finding. **[code only]** **[differs]**
- A missing file for a way that exists is `payload`. **[document: examples/broken/13-missing-payload.yaml]**
- The first case needs only a project, and the cases in definitions need a library of its own. **[code only]**

## `unknown-world-item`

- A component definition says with `reads` or `writes` that it uses something of the world that the world does not have. **[document: format/vocabulary/port-types.yaml]**
- The world has two lists, `world.reads` and `world.writes`, and a name that is only in the other list is also wrong. **[document: format/vocabulary/port-types.yaml]**
- The lists of the definition itself and of each of its ways are looked at. **[code only]**
- The place is the `id` of the definition. **[code only]**
- The `reads` of a link type are not looked at, so a wrong name there is silent. **[code only]** **[differs]**
- A right name on a part without a body is `needs-body`. **[code only]**
- A right name for which the project gives no value, such as the pressure of the air, is `world-value`. **[document: examples/broken/91-pressure-of-the-air.yaml]**
- Needs a library of its own. **[code only]**
