//! From the list of a policy to the small program with which Linux looks at every call ("classic BPF").
//!
//! Linux allows only jumps forward, and a jump with a condition reaches 255 steps. So a condition here jumps over one step at most, and
//! the way out is a jump without a condition, which reaches everywhere. A list can be too long only for the 4,096 steps in all.

use super::kernel::Step;
use super::policy::{Answer, Calls, Condition, Is};
use std::str::FromStr;
use syscalls::Sysno;

// Where things stand in `struct seccomp_data`: the number of the call, the table it belongs to, an address, six arguments of 8 bytes with the low half first.
const NUMBER: u32 = 0;
const TABLE: u32 = 4;
const fn argument(at: u8) -> u32 {
    16 + 8 * at as u32
}
/// `AUDIT_ARCH_X86_64`: the machine 62, 64 bits, low byte first.
const X86_64: u32 = 0xC000_003E;
/// Calls of the table x32 have this bit in their number.
const X32: u32 = 0x4000_0000;

/// A place in the filter, further on.
type Place = usize;

/// What the filter is written in, before the lengths of the jumps are known.
enum Do {
    Load(u32),
    And(u32),
    Give(Answer),
    /// Go there if what was loaded is this number.
    IfEqual(u32, Place),
    IfOther(u32, Place),
    IfAtLeast(u32, Place),
    /// The place is here.
    Here(Place),
}

/// The name of a call.
pub(super) fn name_of(call: i32) -> String {
    usize::try_from(call).ok().and_then(Sysno::new).map_or_else(|| format!("call {call}"), |c| c.name().to_string())
}

fn number_of(name: &str) -> Result<u32, String> {
    Sysno::from_str(name).map(|c| c.id() as u32).map_err(|()| format!("the list of calls names `{name}`, and Linux has no such call on this processor"))
}

struct Writer {
    lines: Vec<Do>,
    places: usize,
    /// The number of the process that the filter will stand around.
    own: u32,
}

impl Writer {
    fn place(&mut self) -> Place {
        self.places += 1;
        self.places - 1
    }

    fn write(&mut self, lines: impl IntoIterator<Item = Do>) {
        self.lines.extend(lines);
    }

    /// Run on if the condition holds, else go there.
    fn demand(&mut self, condition: &Condition, out: Place) {
        let low = argument(condition.argument);
        match &condition.is {
            Is::OneOf(values) => {
                let holds = self.place();
                self.write([Do::Load(low)]);
                self.write(values.iter().map(|v| Do::IfEqual(*v, holds)));
                // Every number is at least 0: this always goes out
                self.write([Do::IfAtLeast(0, out), Do::Here(holds)]);
            }
            Is::OwnProcess => self.write([Do::Load(low), Do::IfOther(self.own, out)]),
            Is::Bits { mask, are } => self.write([Do::Load(low), Do::And(*mask), Do::IfOther(*are, out)]),
            Is::Nothing => self.write([Do::Load(low), Do::IfOther(0, out), Do::Load(low + 4), Do::IfOther(0, out)]),
        }
    }

    /// What stands before every row of a policy. Whoever sets the core limit from 1 to 0 has crash files switched on again. And whoever takes off the signal
    /// that comes at the parent's end outlives the run if the keeper is killed.
    fn keep_what_is_set(&mut self, call: u32) {
        let (set, on) = (self.place(), self.place());
        if call == Sysno::setrlimit.id() as u32 {
            self.write([Do::Load(argument(0)), Do::IfOther(libc::RLIMIT_CORE, on)]);
        } else if call == Sysno::prlimit64.id() as u32 {
            // Without a new limit it only reads
            self.write([Do::Load(argument(1)), Do::IfOther(libc::RLIMIT_CORE, on)]);
            self.write([Do::Load(argument(2)), Do::IfOther(0, set), Do::Load(argument(2) + 4), Do::IfEqual(0, on)]);
        } else if call == Sysno::prctl.id() as u32 {
            self.write([Do::Load(argument(0)), Do::IfOther(libc::PR_SET_PDEATHSIG as u32, on), Do::Load(argument(1)), Do::IfEqual(libc::SIGKILL as u32, on)]);
        } else {
            return;
        }
        self.write([Do::Here(set), Do::Give(Answer::NotPermitted), Do::Here(on)]);
    }

    fn finish(self) -> Result<Vec<Step>, String> {
        // First where everything stands, then how far each jump goes
        let mut at = 0;
        let mut stands = vec![0; self.places];
        for line in &self.lines {
            match line {
                Do::Load(_) | Do::And(_) | Do::Give(_) => at += 1,
                Do::IfEqual(..) | Do::IfOther(..) | Do::IfAtLeast(..) => at += 2,
                Do::Here(place) => stands[*place] = at,
            }
        }
        if at > libc::BPF_MAXINSNS as usize {
            return Err(format!("the list of calls needs {at} steps, and Linux takes at most {}", libc::BPF_MAXINSNS));
        }
        let mut steps = Vec::with_capacity(at);
        let step = |code: u32, jt, jf, k| Step { code: code as u16, jt, jf, k };
        for line in &self.lines {
            let jump = |to: &Place| step(libc::BPF_JMP | libc::BPF_JA, 0, 0, (stands[*to] - steps.len() - 2) as u32);
            let when = |test: u32, jt, jf, k: &u32| step(libc::BPF_JMP | test | libc::BPF_K, jt, jf, *k);
            let new = match line {
                Do::Load(from) => vec![step(libc::BPF_LD | libc::BPF_W | libc::BPF_ABS, 0, 0, *from)],
                Do::And(mask) => vec![step(libc::BPF_ALU | libc::BPF_AND | libc::BPF_K, 0, 0, *mask)],
                Do::Give(answer) => vec![step(libc::BPF_RET | libc::BPF_K, 0, 0, code(*answer))],
                Do::IfEqual(k, to) => vec![when(libc::BPF_JEQ, 0, 1, k), jump(to)],
                Do::IfOther(k, to) => vec![when(libc::BPF_JEQ, 1, 0, k), jump(to)],
                Do::IfAtLeast(k, to) => vec![when(libc::BPF_JGE, 0, 1, k), jump(to)],
                Do::Here(_) => vec![],
            };
            steps.extend(new);
        }
        Ok(steps)
    }
}

fn code(answer: Answer) -> u32 {
    match answer {
        Answer::Allowed => libc::SECCOMP_RET_ALLOW,
        Answer::NotPermitted => libc::SECCOMP_RET_ERRNO | libc::EPERM as u32,
        Answer::DoesNotExist => libc::SECCOMP_RET_ERRNO | libc::ENOSYS as u32,
        Answer::AskKeeper => libc::SECCOMP_RET_USER_NOTIF,
    }
}

/// The whole filter for the process with the number `own`.
pub(super) fn filter(calls: &Calls, own: u32) -> Result<Vec<Step>, String> {
    let mut w = Writer { lines: vec![], places: 0, own };
    let (refuse, go) = (w.place(), w.place());
    w.write([Do::Load(TABLE), Do::IfOther(X86_64, refuse), Do::Load(NUMBER), Do::IfAtLeast(X32, refuse), Do::IfAtLeast(0, go)]);
    w.write([Do::Here(refuse), Do::Give(Answer::NotPermitted), Do::Here(go)]);

    // Each call once, in the order in which the policy names them first
    let mut numbers = vec![Sysno::setrlimit.id() as u32, Sysno::prlimit64.id() as u32, Sysno::prctl.id() as u32];
    let mut rows = vec![];
    for row in &calls.rows {
        for name in &row.calls {
            let call = number_of(name)?;
            rows.push((call, row));
            if !numbers.contains(&call) {
                numbers.push(call);
            }
        }
    }
    for call in numbers {
        let another = w.place();
        w.write([Do::IfOther(call, another)]);
        w.keep_what_is_set(call);
        for (_, row) in rows.iter().filter(|(c, _)| *c == call) {
            let out = w.place();
            for condition in &row.when {
                w.demand(condition, out);
            }
            w.write([Do::Give(row.answer), Do::Here(out)]);
        }
        w.write([Do::Give(calls.unlisted), Do::Here(another)]);
    }
    w.write([Do::Give(calls.unlisted)]);
    w.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fence::Row;
    use Answer::*;

    const OWN: u32 = 4321;

    /// What Linux does with the filter, for the few kinds of step that we use.
    fn run(steps: &[Step], table: u32, call: u32, arguments: [u64; 6]) -> u32 {
        let load = |at: u32| match at {
            NUMBER => call,
            TABLE => table,
            16..64 if at % 4 == 0 => (arguments[(at as usize - 16) / 8] >> (8 * (at % 8))) as u32,
            _ => panic!("loads from {at}"),
        };
        let (mut at, mut a) = (0, 0);
        loop {
            let s = steps[at];
            at += 1;
            let jump = |yes| usize::from(if yes { s.jt } else { s.jf });
            match u32::from(s.code) {
                0x20 => a = load(s.k),
                0x54 => a &= s.k,
                0x15 => at += jump(a == s.k),
                0x35 => at += jump(a >= s.k),
                0x05 => at += s.k as usize,
                0x06 => return s.k,
                other => panic!("step {other:#x}"),
            }
        }
    }

    fn answer(calls: &Calls, name: &str, arguments: &[u64]) -> u32 {
        let mut six = [0; 6];
        six[..arguments.len()].copy_from_slice(arguments);
        run(&filter(calls, OWN).unwrap(), X86_64, number_of(name).unwrap(), six)
    }

    fn some_calls() -> Calls {
        let group = Is::Bits { mask: 1 << 31, are: 1 << 31 };
        Calls {
            rows: vec![
                Row::new(Allowed, &["read", "prlimit64", "setrlimit"]),
                Row::new(Allowed, &["kill"]).when(0, Is::OwnProcess),
                Row::new(Allowed, &["kill"]).when(0, Is::OneOf(vec![0])),
                Row::new(NotPermitted, &["kill"]).when(0, group),
                Row::new(AskKeeper, &["kill"]),
                Row::new(Allowed, &["fcntl"]).when(1, Is::OneOf(vec![1, 2, 3])),
                Row::new(Allowed, &["fcntl"]).when(1, Is::OneOf(vec![8])).when(2, Is::OwnProcess),
                Row::new(Allowed, &["statx"]).when(3, Is::Nothing),
            ],
            unlisted: DoesNotExist,
        }
    }

    #[test]
    fn the_first_row_that_fits_answers() {
        let calls = some_calls();
        let high = 1 << 40;
        for (name, arguments, expected) in [
            ("read", &[][..], Allowed),
            ("write", &[], DoesNotExist),
            ("kill", &[OWN.into(), 9], Allowed),
            ("kill", &[u64::from(OWN) | high, 9], Allowed),
            ("kill", &[0, 9], Allowed),
            ("kill", &[77, 9], AskKeeper),
            ("kill", &[77 | high, 9], AskKeeper),
            ("kill", &[(-1i64) as u64, 9], NotPermitted),
            ("kill", &[0xFFFF_FF00, 9], NotPermitted),
            ("fcntl", &[5, 2], Allowed),
            ("fcntl", &[5, 4], DoesNotExist),
            ("fcntl", &[5, 8, OWN.into()], Allowed),
            ("fcntl", &[5, 8, 77], DoesNotExist),
            ("statx", &[1, 1, 1, 0], Allowed),
            ("statx", &[1, 1, 1, 1], DoesNotExist),
            ("statx", &[1, 1, 1, high], DoesNotExist),
        ] {
            assert_eq!(answer(&calls, name, arguments), code(expected), "{name} {arguments:?}");
        }
    }

    /// Also for a policy that allows the call without a condition, as this one does.
    #[test]
    fn nobody_sets_the_core_limit() {
        let calls = some_calls();
        for (name, arguments, expected) in [
            ("prlimit64", &[0, 4, 0x7FFF_0000_0010][..], NotPermitted),
            ("prlimit64", &[0, 4, 1 << 40], NotPermitted),
            ("prlimit64", &[0, 4 | 1 << 40, 16], NotPermitted),
            ("prlimit64", &[0, 4, 0, 16], Allowed),
            ("prlimit64", &[0, 3, 16], Allowed),
            ("setrlimit", &[4, 16], NotPermitted),
            ("setrlimit", &[3, 16], Allowed),
        ] {
            assert_eq!(answer(&calls, name, arguments), code(expected), "{name} {arguments:?}");
        }
    }

    /// Only to the value that it has.
    #[test]
    fn nobody_takes_off_the_signal_at_the_parents_end() {
        let calls = Calls { rows: vec![Row::new(Allowed, &["prctl"])], unlisted: DoesNotExist };
        for (arguments, expected) in [
            (&[1, 9][..], Allowed),
            (&[1, 0], NotPermitted),
            (&[1, 17], NotPermitted),
            (&[1 | 1 << 40, 0], NotPermitted),
            // To read it, and something else
            (&[2, 0x7FFF_0000_0010], Allowed),
            (&[15, 0], Allowed),
        ] {
            assert_eq!(answer(&calls, "prctl", arguments), code(expected), "{arguments:?}");
        }
    }

    #[test]
    fn the_other_tables_of_calls_are_refused_whole() {
        let steps = filter(&Calls { unlisted: Allowed, ..some_calls() }, OWN).unwrap();
        assert_eq!(run(&steps, X86_64, 0, [0; 6]), code(Allowed));
        // 0x4000_0003 is the 32-bit table
        assert_eq!(run(&steps, 0x4000_0003, 0, [0; 6]), code(NotPermitted));
        assert_eq!(run(&steps, X86_64, X32, [0; 6]), code(NotPermitted));
    }

    #[test]
    fn a_long_list_reaches_its_end_and_a_too_long_one_is_refused() {
        let rows = |n: u32| Calls { rows: vec![Row::new(Allowed, &["ioctl"]).when(1, Is::OneOf((0..n).collect()))], unlisted: DoesNotExist };
        assert_eq!(answer(&rows(1_500), "ioctl", &[0, 1_499]), code(Allowed));
        assert_eq!(answer(&rows(1_500), "ioctl", &[0, 1_500]), code(DoesNotExist));
        assert_eq!(answer(&rows(1_500), "read", &[]), code(DoesNotExist));
        assert!(filter(&rows(2_100), OWN).unwrap_err().contains("at most 4096"));
    }

    #[test]
    fn an_unknown_name_is_said() {
        let calls = Calls { rows: vec![Row::new(Allowed, &["kil"])], unlisted: Allowed };
        assert!(filter(&calls, OWN).unwrap_err().contains("`kil`"));
        assert_eq!((name_of(62).as_str(), name_of(9_999).as_str(), name_of(-1).as_str()), ("kill", "call 9999", "call -1"));
    }
}
