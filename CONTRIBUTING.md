# Contributing to MechMesh

Thank you for your interest. MechMesh is at an early stage: the design is written, and the first product code is a checker for project files (see [docs/development.md](docs/development.md) for how to build and test it). The engine is not started. That makes this a good time to influence the design.

## What helps most right now

- **Feedback on the architecture.** Read [docs/design/architecture.md](docs/design/architecture.md) and open an issue if something would not work for your robot.
- **Real integration problems.** If a serial, CAN, network or radio problem cost you days, describe it. These become rules for the checker and tests for the models.
- **Facts about components, with sources.** Ports, speeds, voltages and protocols of real parts, each with a link to the datasheet or manual.
- **Running an experiment on your machine** and reporting whether you get the same result.

## The evidence rule

MechMesh is only useful if people can trust it. So:

- Every number in a model and every accuracy claim needs a source that you opened yourself: a datasheet, a standard, source code or a measurement.
- Say what you measured, what you read, and what you are guessing.
- A result that says "this does not work, because X" is as welcome as a success.

## How to propose a change

1. For anything larger than a small fix, open an issue first and describe the problem.
2. Keep pull requests small and about one thing.
3. Write in plain English. Many readers are not native speakers.
4. Keep it general. MechMesh is for every kind of robot, so a change must not assume one autopilot, one framework or one vendor.

## Licence of contributions

MechMesh is licensed under the [Apache License 2.0](LICENSE). By submitting a contribution you agree that it is licensed under the same terms, as described in section 5 of the licence.

Do not copy code from GPL or AGPL projects into this repository. Such tools can run next to MechMesh as separate programs, but their code cannot be included here. If you are unsure about a licence, ask in the issue.

## Using AI tools

Contributions written with AI tools are welcome. You are responsible for them: check every claim and every source yourself before you submit. Commits are authored by you: do not list an AI tool as author or co-author.

## Conduct

This project follows a [Code of Conduct](CODE_OF_CONDUCT.md).
