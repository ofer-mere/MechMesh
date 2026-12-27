//! Files from strangers: what a library or a project must not be able to do to this PC.
//!
//! Each test writes a small library that tries to read other files, to fill the memory,
//! or to make the checker look elsewhere, and says what the checker answers.

use mm_check::{Checker, Places, Report, resolve};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;

/// A folder for the files of one test. It is removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let folder = std::env::temp_dir().join(format!("mm-strangers-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        Folder(resolve(&folder))
    }

    fn write(&self, name: &str, text: impl AsRef<[u8]>) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// The findings for one file or folder, one line for each.
    fn check(&self, name: &str) -> Vec<String> {
        self.check_with(name, None)
    }

    fn check_with(&self, name: &str, sources: Option<PathBuf>) -> Vec<String> {
        let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../library");
        let mut checker = Checker::new(Places { root: self.0.clone(), core, sources });
        let mut report = Report::new();
        checker.check_file(&self.0.join(name), &mut report);
        report.items().iter().map(ToString::to_string).collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn library(rest: &str) -> String {
    format!("format: 1\nkind: library\nname: test/one\nversion: 0.1.0\nlicense: Apache-2.0\n{rest}\n")
}

fn definition(kind: &str, id: &str, rest: &str) -> String {
    format!("format: 1\nkind: {kind}\nid: {id}\nname: A\nsummary: B\nplaceholder_values: true\n{rest}\n")
}

/// A component must have something, for example a port.
const PORT: &str = "ports: { a: { type: can } }";

fn project(rest: &str) -> String {
    format!("format: 1\nkind: project\nname: p\nlibraries: {{ lib: ./lib }}\nworld: {{ start: \"2026-06-01T10:00:00Z\", seed: 1 }}\n{rest}\n")
}

const OUTSIDE: &str = "is outside the folder of the library. A shared library would not work on another PC";

#[test]
fn a_definition_names_files_outside_the_library() {
    let f = Folder::new("names");
    f.write("lib/library.yaml", library(""));
    // The folder must be there, because the system follows `..` only from a real folder.
    f.write("lib/x/a.txt", "");
    f.write("secret.txt", "a line with password in it\n");
    let messages = |id: &str, file: &str| {
        definition(
            "component",
            id,
            &format!("ports: {{ c: {{ type: can }} }}\nmessages: {{ m: {{ protocol: x-any, over: [c], form: text, file: {file}, sends: {{ password: 1Hz, other_word: 1Hz }} }} }}"),
        )
    };
    // The answer must be the same for a word that is in the file and one that is not, and for a file that does not exist.
    for (id, file) in [("a", "x/../../secret.txt"), ("b", "x/../x/../../secret.txt"), ("c", "x/../../no-such-file.txt"), ("d", "x/../../../../../../../../dev/zero")] {
        f.write(&format!("lib/components/{id}.yaml"), messages(id, file));
        let found = f.check(&format!("lib/components/{id}.yaml"));
        let own: Vec<&String> = found.iter().filter(|l| l.contains("messages.m")).collect();
        assert_eq!(own, [&format!("error[library-file] {id}: messages.m.file: '{file}' {OUTSIDE}")], "{found:?}");
        assert!(!found.iter().any(|l| l.contains("password") || l.contains("other_word")), "{found:?}");
    }
    f.write("lib/components/s.yaml", definition("component", "s", "ports: { c: { type: can } }\nsettings: { file: { type: file, default: ../secret.txt } }"));
    assert!(f.check("lib/components/s.yaml").contains(&format!("error[library-file] s: settings.file: '../secret.txt' {OUTSIDE}")));
}

#[test]
fn a_source_outside_its_folder_is_never_read() {
    let f = Folder::new("sources");
    f.write("lib/library.yaml", library(""));
    f.write("secret.txt", "secret 42\n");
    f.write("stored/ok.txt", "nothing\n");
    let part = |file: &str| {
        definition(
            "component",
            "s",
            &format!("ports: {{ a: {{ type: can }} }}\nsources: {{ a: {{ url: \"https://example.org\", file: {file}, sha256: \"{}\", opened: \"2026-01-01\" }} }}", "0".repeat(64)),
        )
    };
    for file in ["../../secret.txt", "../secret.txt", "../../no-such-file"] {
        f.write("lib/components/s.yaml", part(file));
        for sources in [None, Some(f.0.join("stored"))] {
            let found = f.check_with("lib/components/s.yaml", sources);
            assert!(found.contains(&format!("error[source-copy] s: source 'a': '{file}' leads out of the folder with the stored copies")), "{found:?}");
        }
    }
    // The normal cases stay: a copy that is another file, and no copy at all.
    f.write("lib/components/s.yaml", part("ok.txt"));
    assert!(f.check_with("lib/components/s.yaml", Some(f.0.join("stored"))).iter().any(|l| l.contains("ok.txt is not the file that was read")));
    assert!(f.check("lib/components/s.yaml").iter().any(|l| l.starts_with("not-checked[source-copy] s: source 'a': no copy of ok.txt on this PC")));
}

#[cfg(unix)]
#[test]
fn symbolic_links_out_of_a_library_are_errors() {
    use std::os::unix::fs::symlink;
    let f = Folder::new("symlinks");
    f.write("lib/library.yaml", library(""));
    f.write("lib/components/a.yaml", definition("component", "a", PORT));
    f.write("secret.yaml", "00112233445566\n");
    f.write("other/x.yaml", definition("component", "x", PORT));
    symlink(f.0.join("secret.yaml"), f.0.join("lib/components/b.yaml")).unwrap();
    symlink(f.0.join("other"), f.0.join("lib/links")).unwrap();
    let found = f.check("lib");
    assert!(found.contains(&format!("error[library-file] lib/components/b.yaml: 'components/b.yaml' {OUTSIDE}")), "{found:?}");
    assert!(found.contains(&format!("error[library-file] lib/links: 'links' {OUTSIDE}")), "{found:?}");
    assert!(!found.iter().any(|l| l.contains("0011223344")), "{found:?}");
    // `library.yaml` itself, here a device that never ends.
    fs::create_dir_all(f.0.join("zero")).unwrap();
    symlink("/dev/zero", f.0.join("zero/library.yaml")).unwrap();
    f.write("project.yaml", project("components: { a: { type: lib/a } }").replace("./lib", "./zero"));
    assert!(f.check("project.yaml").contains(&format!("error[library-file] zero/library.yaml: 'library.yaml' {OUTSIDE}")));
    // The folder with stored copies.
    f.write("src/library.yaml", library(""));
    f.write(
        "src/components/s.yaml",
        definition(
            "component",
            "s",
            &format!("ports: {{ a: {{ type: can }} }}\nsources: {{ a: {{ url: \"https://example.org\", file: x.yaml, sha256: \"{}\", opened: \"2026-01-01\" }} }}", "0".repeat(64)),
        ),
    );
    symlink(f.0.join("other"), f.0.join("src/sources")).unwrap();
    assert!(f.check("src").iter().any(|l| l == "error[source-copy] s: source 'a': 'x.yaml' leads out of the folder with the stored copies"));
}

#[test]
fn files_have_a_largest_size() {
    let f = Folder::new("size");
    let mib = 1024 * 1024;
    f.write("big.yaml", vec![b'\n'; 8 * mib + 1]);
    assert_eq!(f.check("big.yaml"), ["error[too-large] big.yaml:0: the file is larger than 8 MiB, and that is the limit for a file of this kind"]);
    f.write("lib/library.yaml", library(""));
    f.write("lib/m.txt", "");
    fs::File::options().write(true).open(f.0.join("lib/m.txt")).unwrap().set_len(64 * mib as u64 + 1).unwrap();
    f.write(
        "lib/components/a.yaml",
        definition("component", "a", "ports: { c: { type: can } }\nmessages: { m: { protocol: x-any, over: [c], form: text, file: m.txt, sends: { a: 1Hz } } }"),
    );
    let expected = "error[too-large] a: messages.m.file: m.txt: the file is larger than 64 MiB, and that is the limit for a file of this kind";
    let found = f.check("lib/components/a.yaml");
    assert!(found.iter().any(|l| l == expected), "{found:?}");
}

#[test]
fn nothing_is_passed_over_in_silence() {
    let f = Folder::new("silence");
    // A library.yaml that holds something else.
    f.write("wrong/library.yaml", definition("component", "x", PORT));
    let expected = "error[schema] wrong/library.yaml:1: 'kind' must be library in a file with this name";
    assert_eq!(f.check("wrong"), [expected]);
    f.write("p/project.yaml", project("components: { a: { type: lib/a } }").replace("./lib", "../wrong"));
    assert_eq!(f.check("p"), [expected, "error[unknown-type] p/project.yaml a: library 'lib' has no 'a'"]);
    // A project.yaml that holds something else.
    f.write("q/project.yaml", library(""));
    assert_eq!(f.check("q"), ["error[schema] q/project.yaml:1: 'kind' must be project in a file with this name"]);
    // A part may have these names.
    f.write("lib/library.yaml", library(""));
    f.write("lib/components/library.yaml", definition("component", "library", PORT));
    assert!(!f.check("lib/components/library.yaml").iter().any(|l| l.starts_with("error")));
    // A folder of a library that cannot be read.
    f.write("lib/links", "this is a file");
    assert!(f.check("lib").iter().any(|l| l.starts_with("error[library-file] lib/links: the folder cannot be read: ")));
    // A file that cannot be read.
    fs::create_dir_all(f.0.join("lib/assemblies/a.yaml")).unwrap();
    assert!(f.check("lib").contains(&"error[yaml] lib/assemblies/a.yaml:0: the file cannot be read as UTF-8 text: it is not a normal file".to_string()));
}

#[test]
fn libraries_in_a_long_row() {
    let f = Folder::new("chain");
    let chain = |name: &str, length: usize| {
        for n in 0..length {
            // Two ways to the next one, so a plain walk would take 2^n steps.
            let next = if n + 1 < length { format!("libraries: {{ a: ../{name}{m}, b: ../{name}{m} }}", m = n + 1) } else { String::new() };
            f.write(&format!("{name}{n}/library.yaml"), library(&next));
        }
        f.write(
            &format!("{name}0/components/p.yaml"),
            definition(
                "component",
                "p",
                "ports: { a: { type: can } }\nways: { model: { kind: model, behaviour: nothing, modelled: placeholder, checked: not-checked } }\ndefault_way: model",
            ),
        );
        f.check(&format!("{name}0"))
    };
    let found = chain("s", 16);
    // The rule that looks for the behaviour in all these libraries did run.
    assert!(found.iter().any(|l| l.starts_with("error[unknown-behaviour] p:")), "{found:?}");
    assert!(!found.iter().any(|l| l.contains("too-large")), "{found:?}");
    let found = chain("l", 40);
    assert!(found.contains(&"error[too-large] l16: more than 16 libraries that use each other in a row".to_string()), "{found:?}");
}

#[test]
fn assemblies_inside_assemblies() {
    let f = Folder::new("depth");
    f.write("lib/library.yaml", library(""));
    for n in 0..30 {
        f.write(&format!("lib/assemblies/a{n}.yaml"), definition("assembly", &format!("a{n}"), &format!("components: {{ c: {{ type: this/a{} }} }}", n + 1)));
    }
    f.write("lib/assemblies/a30.yaml", definition("assembly", "a30", "components: { c: { type: unknown, has_ports: { p: { type: can } } } }"));
    let from = |n: usize| {
        f.write("project.yaml", project(&format!("components: {{ a: {{ type: lib/a{n} }} }}")));
        f.check("project.yaml")
    };
    let found = from(15);
    assert!(!found.iter().any(|l| l.starts_with("error")), "{found:?}");
    let last = format!("error[too-large] project.yaml a{}: more than 16 assemblies inside each other", "/c".repeat(16));
    assert_eq!(from(14), [last.as_str()]);
    assert_eq!(from(0), [last.as_str()]);
}

#[test]
fn a_small_file_cannot_ask_for_a_huge_system() {
    let f = Folder::new("large");
    f.write("lib/library.yaml", library("libraries: { core: core }"));
    f.write("lib/components/ports.yaml", definition("component", "ports", "ports: { a: { type: can, count: 4294967295 } }"));
    assert_eq!(f.check("lib/components/ports.yaml"), ["error[too-large] ports: ports.a: a part can have at most 10000 ports, all counts together"]);
    let long = format!("ports: {{ {}: {{ type: can, count: 10000 }} }}", "a".repeat(10_000));
    f.write("lib/components/ports.yaml", definition("component", "ports", &long));
    let found = f.check("lib/components/ports.yaml");
    assert!(found.len() == 1 && found[0].ends_with("with all counts written out, the ports need more than 64 MiB"), "{} findings", found.len());
    f.write("lib/components/ports.yaml", definition("component", "ports", PORT));

    // Each version is a whole definition again.
    let versions: String = (0..3000).map(|n| format!("  v{n}: {{ help: x }}\n")).collect();
    let settings: String = (0..3000).map(|n| format!("  s{n}: {{ type: whole, default: 1 }}\n")).collect();
    f.write("lib/components/ports.yaml", definition("component", "ports", &format!("{PORT}\nversions:\n{versions}settings:\n{settings}")));
    let found = f.check("lib/components/ports.yaml");
    assert_eq!(found, ["error[too-large] ports: versions: 3000 versions of a definition of this size need more than 512 MiB when all are written out"]);
    f.write("lib/components/ports.yaml", definition("component", "ports", PORT));

    // 1000 times 1000 parts.
    let part = "has_ports: { p: { type: can } }";
    f.write("lib/assemblies/many.yaml", definition("assembly", "many", &format!("components: {{ c: {{ type: unknown, count: 1000, {part} }} }}")));
    f.write("project.yaml", project("components: { a: { type: lib/many, count: 1000 } }"));
    assert_eq!(f.check("project.yaml"), ["error[too-large] project.yaml a100: the system has more than 100000 parts and links when every assembly and every count is written out"]);

    // The ports of a part of type unknown.
    f.write("project.yaml", project("components: { a: { type: unknown, has_ports: { p: { type: can, count: 1000000000000 } } } }"));
    assert_eq!(f.check("project.yaml"), ["error[too-large] project.yaml a: ports.p: a part can have at most 10000 ports, all counts together"]);

    // One bus with a thousand parts that have eleven ports each.
    let ports: String = (0..11).map(|n| format!("a.p{n}, ")).collect();
    let own: String = (0..11).map(|n| format!("p{n}: {{ type: can }}, ")).collect();
    f.write(
        "project.yaml",
        project(&format!("components: {{ a: {{ type: unknown, count: 1000, has_ports: {{ {own} }} }} }}\nlinks: {{ l: {{ bus: core/can-bus, ports: [{ports}] }} }}"))
            .replace("{ lib: ./lib }", "{ lib: ./lib, core: core }"),
    );
    assert_eq!(f.check("project.yaml"), ["error[too-large] project.yaml l: a link can join at most 10000 ports, with all counts written out"]);

    // Each variant is a whole system.
    let variants: String = (0..11).map(|n| format!("v{n}: {{ world.wind: [{n}m/s, 0m/s, 0m/s] }}, ")).collect();
    f.write("lib/library.yaml", library("behaviours: { b: { launch: x } }"));
    f.write(
        "lib/components/ports.yaml",
        definition("component", "ports", &format!("{PORT}\ndefault_way: model\nways: {{ model: {{ kind: model, behaviour: b, modelled: placeholder, checked: not-checked }} }}")),
    );
    f.write("lib/assemblies/many.yaml", definition("assembly", "many", "components: { c: { type: this/ports, count: 990 } }"));
    f.write("project.yaml", project(&format!("components: {{ a: {{ type: lib/many, count: 100 }} }}\nvariants: {{ {variants} }}")));
    let found = f.check("project.yaml");
    assert!(
        found.contains(
            &"error[too-large] project.yaml: this project needs more work than MechMesh allows; the largest part of it is the variant v0. The rest was not checked".to_string()
        ),
        "{:?}",
        found.iter().filter(|l| l.starts_with("error") || l.contains("c99:")).take(5).collect::<Vec<_>>()
    );
}

#[test]
fn a_text_that_grows_at_each_step() {
    let f = Folder::new("growth");
    f.write("lib/library.yaml", library(""));
    // Each assembly gives ten times the text to the next one. After ten steps this would be 10 GB.
    for n in 0..10 {
        let next = format!("settings: {{ t: {{ type: text }} }}\ncomponents: {{ c: {{ type: this/a{}, settings: {{ t: \"{}\" }} }} }}", n + 1, "$(t)".repeat(10));
        f.write(&format!("lib/assemblies/a{n}.yaml"), definition("assembly", &format!("a{n}"), &next));
    }
    f.write(
        "lib/assemblies/a10.yaml",
        definition("assembly", "a10", "settings: { t: { type: text } }\ncomponents: { c: { type: unknown, label: $(t), has_ports: { p: { type: can } } } }"),
    );
    f.write("project.yaml", project("components: { a: { type: lib/a0, settings: { t: xxxxxxxxxx } } }"));
    let found = f.check("project.yaml");
    assert!(found.len() == 1 && found[0].starts_with("error[too-large] project.yaml a/c") && found[0].contains("more than 512 MiB of memory"), "{} findings", found.len());
    // The same in one step: a long value that a long text asks for many times.
    f.write(
        "lib/assemblies/a0.yaml",
        definition(
            "assembly",
            "a0",
            &format!("settings: {{ t: {{ type: text }} }}\ncomponents: {{ c: {{ type: unknown, label: \"{}\", has_ports: {{ p: {{ type: can }} }} }} }}", "$(t)".repeat(100_000)),
        ),
    );
    f.write("project.yaml", project(&format!("components: {{ a: {{ type: lib/a0, settings: {{ t: {} }} }} }}", "x".repeat(1_000_000))));
    let found = f.check("project.yaml");
    assert!(found.len() == 1 && found[0].contains("more than 512 MiB of memory"), "{} findings", found.len());
}

#[test]
fn two_parts_with_one_name() {
    let f = Folder::new("clash");
    f.write("lib/library.yaml", library("libraries: { core: core }"));
    for (id, port) in [("with", "p"), ("without", "q")] {
        f.write(&format!("lib/components/{id}.yaml"), definition("component", id, &format!("ports: {{ {port}: {{ type: can }} }}")));
    }
    let one = "components: { x: { type: this/with }, z: { type: this/with } }\nlinks: { l: { bus: core/can-bus, ports: [x.p, z.p] } }";
    f.write("lib/assemblies/one.yaml", definition("assembly", "one", one));
    f.write("lib/assemblies/two.yaml", definition("assembly", "two", "components: { x: { type: this/without } }"));
    let errors = |components: &str| {
        f.write("project.yaml", project(&format!("components: {{ {components} }}")));
        f.check("project.yaml").into_iter().filter(|l| l.starts_with("error")).collect::<Vec<_>>()
    };
    let clash = |first: &str, second: &str| format!("error[name-clash] project.yaml a1: two components have this name: {first} and {second}. Only the first one is checked");
    let (copy, own) = ("a copy of 'a'", "the component 'a1'");
    assert_eq!(errors("a: { type: lib/one, count: 1 }, a1: { type: lib/two }"), [clash(copy, own)]);
    assert_eq!(errors("a1: { type: lib/two }, a: { type: lib/one, count: 1 }"), [clash(own, copy)]);
    // Copies of two components: a11 is the 11th copy of `a` and the first one of `a1`.
    let found = errors("a: { type: lib/one, count: 11 }, a1: { type: lib/two, count: 1 }");
    assert!(
        found.contains(&"error[name-clash] project.yaml a11: two components have this name: a copy of 'a' and a copy of 'a1'. Only the first one is checked".to_string()),
        "{found:?}"
    );
}

#[test]
fn many_libraries_each_add_one_name_to_a_long_list() {
    let f = Folder::new("protocols");
    let names: String = (0..40_000).map(|n| format!("  p{n}: {{ help: x }}\n")).collect();
    f.write("big/library.yaml", library(&format!("protocols:\n{names}")));
    let small: String = (0..230)
        .map(|n| {
            f.write(
                &format!("s{n}/library.yaml"),
                library(&format!("libraries: {{ big: ../big }}\nprotocols: {{ own{n}: {{ help: x }} }}")).replace("test/one", &format!("test/s{n}")),
            );
            format!("s{n}: ../s{n}, ")
        })
        .collect();
    f.write("p/project.yaml", project("components: { a: { type: lib/a } }").replace("lib: ./lib", small.trim_end_matches(", ")));
    let found = f.check("p");
    assert!(found.iter().any(|l| l.starts_with("error[too-large]") && l.contains("all definitions together need more than 1024 MiB of memory")), "{found:?}");
}

/// The findings for one file, if they come in half a minute. All these files need about a second.
fn check_soon(f: &Arc<Folder>, name: &str) -> Vec<String> {
    let (send, answer) = mpsc::channel();
    let (folder, file) = (Arc::clone(f), name.to_string());
    std::thread::spawn(move || send.send(folder.check(&file)));
    answer.recv_timeout(Duration::from_secs(30)).unwrap_or_else(|_| panic!("{name}: no answer after half a minute"))
}

#[test]
fn a_link_joins_what_stands_behind_a_port_of_an_assembly() {
    let f = Arc::new(Folder::new("behind"));
    f.write("lib/library.yaml", library(""));
    f.write("lib/components/one.yaml", definition("component", "one", "ports: { p: { type: can, bitrate: 500000 } }"));
    f.write("lib/assemblies/in.yaml", definition("assembly", "in", "components: { u: { type: this/one, count: 1000 } }\nports: { q: u.p }"));
    f.write("lib/assemblies/mid.yaml", definition("assembly", "mid", "components: { m: { type: this/in, count: 9 } }\nports: { q: m.q }"));
    let check = |name: &str, components: &str, ports: &str| {
        let text = format!("components: {{ {components} }}\nlinks: {{ w: {{ bus: core/can-bus, ports: [{ports}] }} }}");
        f.write(name, project(&text).replace("{ lib: ./lib }", "{ lib: ./lib, core: core }"));
        check_soon(&f, name).into_iter().filter(|line| line.starts_with("error")).collect::<Vec<_>>()
    };
    let refused = |name: &str| [format!("error[too-large] {name} w: a link can join at most 10000 ports, with all counts written out")];
    // Two names, and 18,000 ports behind each of them.
    assert_eq!(check("two.yaml", "a: { type: lib/mid, count: 2 }, b: { type: lib/mid, count: 2 }", "a.q, b.q"), refused("two.yaml"));
    // Neither of them alone is too much.
    assert_eq!(check("sum.yaml", "a: { type: lib/mid }, b: { type: lib/in }, c: { type: lib/one }", "a.q, b.q, c.p"), refused("sum.yaml"));
}

#[test]
fn many_changes_of_a_port_with_long_lists() {
    let f = Arc::new(Folder::new("changes"));
    let list = |word: &str, n: usize| (0..n).map(|i| format!("{word}{}", i + 1000)).collect::<Vec<_>>().join(", ");
    f.write("lib/library.yaml", library(&format!("protocols: {{ big: {{ help: x, also_called: [{}] }} }}", list("other", 40_000))));
    let ports = format!("ports: {{ p: {{ type: rs485, speeds: [{}] }}, q: {{ type: rs485 }} }}", list("", 40_000));
    f.write("lib/components/sp.yaml", definition("component", "sp", &ports));
    let events = |n: usize, event: &str| (0..n).map(|i| format!("{{ at: #s, set: {event} }}").replace('#', &i.to_string())).collect::<Vec<_>>().join(", ");
    let check = |name: &str, rest: &str| {
        f.write(name, project(&format!("components: {{ u: {{ type: lib/sp }} }}\n{rest}")));
        check_soon(&f, name).into_iter().filter(|line| line.starts_with("error")).collect::<Vec<_>>()
    };
    let scenario = |events: &str| format!("scenarios: {{ s: {{ duration: 90000s, events: [{events}] }} }}");
    assert_eq!(check("speeds.yaml", &scenario(&events(20_000, "u.p.baud, to: 1000"))), [""; 0]);
    let variants: String = (0..1000).map(|n| format!("  v{n}: {{ u.p.baud: 1000 }}\n")).collect();
    assert_eq!(check("variants.yaml", &format!("variants:\n{variants}")), [""; 0]);
    let unknown = check("names.yaml", &scenario(&events(20_000, "u.q.protocol, to: nobody#")));
    assert_eq!(unknown.len(), 20_000);
    assert!(unknown[7].contains("'nobody7' is not a known protocol name"), "{}", unknown[7]);
    let one = check("other.yaml", &scenario("{ at: 1s, set: u.q.protocol, to: other1007 }, { at: 2s, set: u.p.baud, to: 999 }"));
    assert!(one[0].contains("Write 'big'") && one[1].contains("999 is not one of the speeds of this port (1000, 1001, "), "{} {}", one[0], &one[1][..200]);
}

/// Sixteen assemblies inside each other hand on the same thirty thousand ports, and none of them exists.
#[test]
fn many_ports_of_an_assembly_that_lead_nowhere() {
    let f = Arc::new(Folder::new("handed"));
    let ports = |of: &dyn Fn(usize) -> String| (1..=30_000).map(|n| format!("q{n}_: {}", of(n))).collect::<Vec<_>>().join(", ");
    let many = (1..10_000).map(|n| format!("p{n}_: {{ type: can }}")).collect::<Vec<_>>().join(", ");
    f.write("lib/library.yaml", library(""));
    f.write("lib/components/big.yaml", definition("component", "big", &format!("ports: {{ {many} }}")));
    let level = |n: usize, inside: &str, ports: String| {
        f.write(&format!("lib/assemblies/a{n}.yaml"), definition("assembly", &format!("a{n}"), &format!("components: {{ s: {{ type: this/{inside} }} }}\nports: {{ {ports} }}")));
    };
    level(1, "big", ports(&|n| format!("s.no{n}_")));
    for n in 2..=16 {
        level(n, &format!("a{}", n - 1), ports(&|n| format!("s.q{n}_")));
    }
    let lines = check_soon(&f, "lib");
    assert!(lines[0].starts_with("error[unknown-port] a1 ports.q1_: s has no port 'no1_'. It has: p1_, p2_, p3_, "), "{}", &lines[0][..200]);
    assert!(lines.last().unwrap().starts_with("error[too-large] findings: "));
}

/// A quote is a line or a table row. A longer one is refused, before anything looks for numbers in it.
#[test]
fn a_quote_with_a_million_numbers() {
    let f = Arc::new(Folder::new("numbers"));
    f.write("lib/library.yaml", library(""));
    let quotes = [format!("{}V", "7 ".repeat(1_000_000)), format!("7 {}8 V", "(a ".repeat(500_000)), format!("7 {}8 V", "to ".repeat(500_000))];
    for (n, quote) in quotes.iter().enumerate() {
        let rest = "ports: { p: { type: rs485 } }\nsettings: { x: { type: voltage, default: 5mV } }\nsources: { s: { url: \"https://example.org/x\", opened: \"2026-01-01\" } }";
        let entry = format!("evidence:\n  - {{ for: settings.x, source: s, line: 1, quote: \"{quote}\" }}");
        f.write(&format!("lib/components/c{n}.yaml"), definition("component", &format!("c{n}"), &format!("{rest}\n{entry}")));
    }
    let wrong = |n: usize| format!("error[too-large] c{n}: settings.x: the quote of line 1 has {} bytes, and at most 4096 are allowed. It was not read", quotes[n].len());
    let lines: Vec<String> = check_soon(&f, "lib").into_iter().filter(|line| line.starts_with("error")).collect();
    assert_eq!(lines, [wrong(0), wrong(1), wrong(2)]);
}

/// Two parts with too many ports in turn. No message is made for them here, so nothing else would end the search.
#[test]
fn many_ports_of_parts_with_too_many_ports() {
    let f = Arc::new(Folder::new("turns"));
    let list = |many: usize, one: &dyn Fn(usize) -> String| (1..=many).map(one).collect::<Vec<_>>().join(", ");
    f.write("lib/library.yaml", library(""));
    for id in ["a", "b"] {
        let ports = list(9_000, &|n| format!("p{n}_: {{ type: can, count: 2 }}"));
        f.write(&format!("lib/components/{id}.yaml"), definition("component", id, &format!("ports: {{ {ports} }}")));
    }
    let ports = list(60_000, &|n| format!("q{n}_: {}.no", if n % 2 == 0 { "s" } else { "t" }));
    f.write("lib/assemblies/c.yaml", definition("assembly", "c", &format!("components: {{ s: {{ type: this/a }}, t: {{ type: this/b }} }}\nports: {{ {ports} }}")));
    let lines: Vec<String> = check_soon(&f, "lib").into_iter().filter(|line| line.starts_with("error")).collect();
    let refused = |id: &str| format!("error[too-large] {id}: ports.p5001_: a part can have at most 10000 ports, all counts together");
    assert_eq!(lines, [refused("a"), refused("b")]);
}
