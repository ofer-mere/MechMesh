//! Floating numbers: one recording in the engine's process and in a child. This program starts itself as the child, so it has a main of its
//! own. The part is given to the session in the list of parts, as a stranger's program would do it.

use mm_check::{Checker, Places};
use mm_contract::{Advance, Done, Next, Output, Part, Refuse, Start, Turn, Value};
use mm_session::{How, Lists, Processes, Wishes, prepare, run};
use mm_types::Time;
use std::path::{Path, PathBuf};

struct Numbers;

impl Part for Numbers {
    fn start(&mut self, start: &Start) -> Result<Turn, Refuse> {
        let mut done = Done::new(start.part, Next::OnlyOnArrival);
        // Computed when the part runs, not by the compiler
        let tenth = std::hint::black_box(0.1);
        for (name, number) in [("sum", tenth + 0.2), ("small", 1e-7), ("large", 1e22), ("minus_zero", -0.0)] {
            done.outputs.push(Output::new(Time::ZERO, name, Value::try_from(number).unwrap()));
        }
        Ok(Turn::Done(done))
    }

    fn advance(&mut self, advance: &Advance) -> Turn {
        Turn::Done(Done::new(advance.part, Next::OnlyOnArrival))
    }
}

/// Two parts that list these outputs, on no cable. Their behaviour has a name of the core library, and [`make`] stands for its code.
const FILES: [(&str, &str); 3] = [
    (
        "project.yaml",
        "format: 1\nkind: project\nname: floats\nlibraries: { mine: ./parts }\nworld: { start: \"2026-06-01T10:00:00Z\", seed: 1 }\ncomponents: { reader: { type: mine/numbers }, sensor: { type: mine/numbers } }\nscenarios: { s: { duration: 1s } }\n",
    ),
    ("parts/library.yaml", "format: 1\nkind: library\nname: test/parts\nversion: 0.1.0\nlicense: Apache-2.0\nlibraries: { core: core }\n"),
    (
        "parts/components/numbers.yaml",
        "format: 1\nkind: component\nid: numbers\nname: Numbers\nsummary: For a test\nplaceholder_values: true\nports: { uart: { type: uart, level: 3.3V, baud: 9600, protocol: x-text-lines } }\noutputs: { sum: { type: number }, small: { type: number }, large: { type: number }, minus_zero: { type: number } }\ndefault_way: model\nways: { model: { kind: model, behaviour: serial-stream, modelled: traffic, checked: not-checked } }\n",
    ),
];

/// Every built-in part of the project is this one.
fn make(_: &str) -> Result<Box<dyn Part>, String> {
    Ok(Box::new(Numbers))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let ["part-host", behaviour] = args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        mm_host::serve(behaviour, make).unwrap();
        return;
    }
    let place = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("floats-{}", std::process::id()));
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    for (file, text) in FILES {
        let file = place.join("project").join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    let recording = |processes: Processes, name: &str| {
        let mut checker = Checker::new(Places { core: root.join("library"), root: root.clone(), sources: None });
        let lists = Lists { part: make, ..Lists::default() };
        let prepared = prepare(&place.join("project"), &mut checker, &Wishes::default(), &lists).unwrap();
        let mut how = How::new();
        (how.processes, how.out) = (processes, Some(place.join(name)));
        let report = run(prepared, &how, &lists).unwrap();
        let file = serde_json::to_value(&report.file).unwrap();
        assert_eq!(file["verdict"], "passed", "{file}");
        assert_eq!(file["hosting"]["parts"]["reader"], if processes == Processes::One { "in the engine's process" } else { "in a process of its own" });
        std::fs::read_to_string(place.join(name).join("recording.jsonl")).unwrap()
    };
    let (here, child) = (recording(Processes::One, "here"), recording(Processes::Each, "child"));
    let _ = std::fs::remove_dir_all(&place);
    assert_eq!(here, child);
    let outputs = r#""outputs":{"large":{"number":"1e22"},"minus_zero":{"number":"-0.0"},"small":{"number":"1e-7"},"sum":{"number":"0.30000000000000004"}}"#;
    assert_eq!(here.matches(outputs).count(), 2, "{here}");
    println!("test floats ... ok");
}
