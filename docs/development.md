# Building and testing MechMesh

MechMesh is developed on Linux. The engine is written in Rust.

## What you need

- Rust, stable, version 1.85 or newer ([rustup.rs](https://rustup.rs)).
- Nothing else for the checker. It has no system dependencies.

## Commands

```sh
cargo build                                   # build everything
cargo test                                    # run all tests
cargo fmt --all                               # format the code
cargo clippy --all-targets -- -D warnings     # lint; must be clean
cargo run -p mechmesh -- check path/to/project.yaml
```

The continuous integration runs the format check, the lint and the tests on every pull request.

## Working in a container

If you do not work on Linux, or do not want to install Rust, use the official Rust image. Keep the build output outside the folder of the repository, because a build folder on a mounted Windows or macOS disk is slow:

```sh
docker run -d --name mechmesh-dev -v "$PWD":/repo -w /repo -e CARGO_TARGET_DIR=/build/target rust:slim-bookworm sleep infinity
docker exec mechmesh-dev rustup component add clippy rustfmt
docker exec mechmesh-dev cargo test
```

## The crates

| Crate | Owns | Must not know about |
|---|---|---|
| `mm-types` | Values, exact decimal numbers, units | Files, processes, any part |
| `mm-format` | The strict text reader with line numbers; the shape check (JSON Schema files in `format/schema`) | The clock, the rules of the checker |
| `mm-check` | The rules of the checker and its findings. It never starts code | How a part runs |
| `mechmesh` | The command line | Anything that the crates above cannot do |

More crates follow as the engine grows. Few crates at the start; one is split only when it hurts.

## Rules for code

- Plain English in comments and messages. Many readers are not native speakers.
- A message to the user says what is wrong, where, and what to write instead.
- Quantities are exact decimal numbers. Binary floating point is used only where a result is fuzzy by nature.
- Maps keep the order of the file, so that findings come in the same order on every run.
- No `unsafe`.
- Every new dependency needs a reason and a licence that is MIT, Apache-2.0 or BSD. GPL and AGPL code is never copied into this repository.
