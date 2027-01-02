# Building and testing MechMesh

MechMesh is developed on Linux. The engine is written in Rust.

## What you need

- Rust, stable, version 1.85 or newer ([rustup.rs](https://rustup.rs)). The program has no system dependencies.
- Python 3.10 or newer on Linux, for the tests that run parts written in Python.
- Node 22 or newer for the app: see [the app](app/README.md).

## Commands

```sh
cargo build                                   # build everything
cargo test                                    # run all tests
cargo fmt --all                               # format the code
cargo clippy --all-targets -- -D warnings     # lint; must be clean
cargo run -p mechmesh -- check path/to/project.yaml
cargo run -p mechmesh -- run examples/first-run --core library
(cd python && python3 -m unittest discover -s tests -t .)   # the helper for parts in Python
sudo python3 -B -m unittest discover -s tests/programs/ros-control -p 'test_*.py'   # the comparison of a board with plain Linux; no ROS needed
```

The continuous integration (`.github/workflows/ci.yml`) runs on every pull request: format, lint and tests of the Rust code, whole runs twelve times on a busy machine, the Python helper, the comparison of a board with plain Linux, all tests of the app with the real program, and the archive for Linux.

## The archive for Linux

One `.tar.gz` with the program, the app, `library/`, `python/` and `examples/`. After `cargo build --release --locked -p mechmesh`, and `npm ci`, `npm run setup` and `npm run build` in `app/`:

```sh
bash scripts/program-licences.sh > licences.txt                                    # licences of the Rust packages
bash scripts/make-archive.sh target/release/mechmesh licences.txt out              # prints the path of the archive
xvfb-run -a bash scripts/test-archive.sh out/*.tar.gz                              # unpacks it and runs the examples in the window
```

It is built for Ubuntu 22.04 (version 2.35 of the C library) and newer. The script looks at what the program and Electron really need, and stops if it is more. Measured on 27 December 2026: the program, built on Debian 12, needs 2.34, and Electron 2.25. The page for the people who unpack it is [docs/release/README.md](release/README.md).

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
| `mm-types` | Values, exact decimal numbers, units; time in whole nanoseconds, rhythms, seeded luck, the arithmetic of bytes on a serial line | Files, processes, any part |
| `mm-format` | The strict text reader with line numbers; the shape check (JSON Schema files in `format/schema`) | The clock, the rules of the checker |
| `mm-check` | The rules of the checker and its findings. It never starts code | How a part runs |
| `mm-contract` | The messages between the engine and a part, what travels on a link, the lines of a recording, and the interfaces `Part`, `Link`, `Host`, `Sink` | The project file, the engine's loop, any real transport |
| `mm-engine` | The loop that moves simulated time | Files, processes, the real clock, any concrete link or part |
| `mm-links`, `mm-parts`, `mm-host`, `mm-record`, `mm-session` | Link types (so far the serial cable), built-in parts, running a part in a process and asking for trust, recordings, one run from project to verdict and the control interface | See the lists in the test below |
| `mechmesh` | The command line | Anything that the crates above cannot do |

A test (`crates/mm-contract/tests/architecture.rs`) reads the dependency lists and the source, and fails when a crate knows something from its "must not" column, reads the real clock, or uses a map without a fixed order. The timing rules that the code cites as "rule 5.3" are in [the exact rules](design/exact-rules.md).

Beside the crates, `python/` holds the helper that runs a part written in Python (`run_part.py`) and the small package that such a part uses (`mechmesh`). It uses only Python's own library. The program looks for the folder beside its own file. See [python/README.md](../python/README.md).

Few crates; one is split only when it hurts.

## Rules for code

- Plain English in comments and messages. Many readers are not native speakers.
- A message to the user says what is wrong, where, and what to write instead.
- Quantities are exact decimal numbers. Binary floating point is used only where a result is fuzzy by nature.
- Maps keep the order of the file, so that findings come in the same order on every run.
- No `unsafe`.
- Every new dependency needs a reason and a licence that is MIT, Apache-2.0 or BSD. GPL and AGPL code is never copied into this repository.
