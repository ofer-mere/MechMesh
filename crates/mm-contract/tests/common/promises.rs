// Copies of this file exist in the tests of other crates, because tests cannot share a file across crates here. They are equal and
// must change together. This one, in mm-contract, is the first.
//
// Does a link keep the two times that it states for a port? See `Link::times`.
//
// `check` plays the engine for one link. It lets one port do one thing, waits until the link is quiet, and looks at what
// the link gave to whom and when. Then comes the next thing. Because nothing else happens, whatever comes was caused by that
// one thing. It works for every kind of link, so the tests of a crate with real links can take a copy.
//
// What it cannot see: a promise that breaks only when several things overlap. That needs a test of its own.

use mm_contract::{Link, LinkChange, LinkError, Offer, PortName, PortTimes, Report};
use mm_types::time::Time;
use std::collections::BTreeMap;

/// One thing that happens, alone.
#[derive(Clone, Debug)]
pub enum Step {
    /// A port offers an item.
    Offer(PortName, Offer),
    /// A port changes a setting of its own. The promises count from here too.
    Own(PortName, LinkChange),
    /// Something from outside: a cut, a plug, the power, a value of the whole link. No port did it, so nothing is judged until
    /// the link is quiet again. The promises for all later steps stay the same.
    Outside(LinkChange),
}

/// What makes the check fail, with the number of the step, from 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Broken {
    /// Something came back to the port that acted, sooner than its `echo_ns`.
    EchoTooEarly { step: usize, port: PortName, after_ns: u64, stated_ns: u64 },
    /// Something reached another port sooner than the `ahead_ns` of the port that acted.
    OtherTooEarly { step: usize, port: PortName, other: PortName, after_ns: u64, stated_ns: u64 },
    /// The link gave another answer for this port than before the first step. A promise holds for the whole run.
    AnswerChanged { step: usize, port: PortName },
    /// The link still had something to do after the time that the test gave it. Then nobody can say what caused what.
    NeverQuiet { step: usize },
    /// The link refused this step, or broke the contract of `Link`. So the steps or the link are wrong.
    Failed { step: usize, why: String },
}

/// The shortest times that were seen for one port that acted. `None`: nothing came.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Earliest {
    pub echo_ns: Option<u64>,
    pub ahead_ns: Option<u64>,
}

/// Before the first step and after each one, so that a link that counts its pause without saying so has finished with it. Not a
/// round number, so that a step does not lie on the grid of a link's bits.
const PAUSE_NS: u64 = 1_000_003;

/// Drives `link`, which nobody has used yet, with `steps`, and gives back the first broken promise. For a port without an answer
/// nothing is judged. If all is well: the shortest times that were seen, for each port that did something. **Look at them:** a list
/// of steps after which nothing ever comes breaks no promise either.
///
/// `quiet_ns`: how long one step may keep the link busy.
pub fn check(link: &mut dyn Link, steps: &[Step], quiet_ns: u64) -> Result<BTreeMap<PortName, Earliest>, Broken> {
    let mut stated: BTreeMap<PortName, Option<PortTimes>> = BTreeMap::new();
    for step in steps {
        if let Step::Offer(port, _) | Step::Own(port, _) = step {
            stated.insert(port.clone(), link.times(port));
        }
    }
    let mut seen: BTreeMap<PortName, Earliest> = BTreeMap::new();
    let mut now = 0;
    // What a link wants to do by itself at the beginning comes before everything else.
    drain(link, 0, &mut now, quiet_ns, &mut |_, _| Ok(()))?;
    for (number, step) in steps.iter().enumerate() {
        now += PAUSE_NS;
        let start = now;
        let actor = match step {
            Step::Offer(port, _) | Step::Own(port, _) => Some(port),
            Step::Outside(_) => None,
        };
        if let Some(port) = actor {
            seen.entry(port.clone()).or_default();
        }
        let mut judge = |to: &PortName, t: u64| {
            let Some(port) = actor else { return Ok(()) };
            let after_ns = t - start;
            let shortest = seen.entry(port.clone()).or_default();
            let promise = stated[port];
            if to == port {
                shortest.echo_ns = Some(shortest.echo_ns.map_or(after_ns, |old| old.min(after_ns)));
                match promise.map(|times| times.echo_ns.get()) {
                    Some(stated_ns) if after_ns < stated_ns => Err(Broken::EchoTooEarly { step: number, port: port.clone(), after_ns, stated_ns }),
                    _ => Ok(()),
                }
            } else {
                shortest.ahead_ns = Some(shortest.ahead_ns.map_or(after_ns, |old| old.min(after_ns)));
                match promise.map(|times| times.ahead_ns.get()) {
                    Some(stated_ns) if after_ns < stated_ns => Err(Broken::OtherTooEarly { step: number, port: port.clone(), other: to.clone(), after_ns, stated_ns }),
                    _ => Ok(()),
                }
            }
        };
        instant(link, number, now, Some(step), &mut judge)?;
        drain(link, number, &mut now, quiet_ns, &mut judge)?;
        for (port, before) in &stated {
            if link.times(port) != *before {
                return Err(Broken::AnswerChanged { step: number, port: port.clone() });
            }
        }
    }
    Ok(seen)
}

type Judge<'a> = dyn FnMut(&PortName, u64) -> Result<(), Broken> + 'a;

/// Every instant that the link asks for, until it asks for none.
fn drain(link: &mut dyn Link, step: usize, now: &mut u64, quiet_ns: u64, judge: &mut Judge<'_>) -> Result<(), Broken> {
    let end = *now + quiet_ns;
    while let Some(next) = link.next() {
        if next.ns() > end {
            return Err(Broken::NeverQuiet { step });
        }
        *now = next.ns();
        instant(link, step, *now, None, judge)?;
    }
    Ok(())
}

/// One instant, with the calls in the order that the documentation of `Link` gives.
fn instant(link: &mut dyn Link, step: usize, t: u64, act: Option<&Step>, judge: &mut Judge<'_>) -> Result<(), Broken> {
    let failed = |why: String| Broken::Failed { step, why };
    let at = Time::new(t).map_err(|e| failed(format!("{e:?}")))?;
    let mut dropped = Vec::new(); // the recording's business: no port notices it
    let mut due = link.next() == Some(at);
    if let Some(Step::Own(_, change) | Step::Outside(change)) = act {
        link.can_change(change).and_then(|()| link.change(at, change)).map_err(|e| failed(format!("{e:?}")))?;
        link.drops(at, &mut dropped);
        due = true;
    }
    if due {
        let (mut arrivals, mut reports) = (Vec::new(), Vec::<Report>::new());
        link.deliver(at, &mut arrivals);
        link.report(at, &mut reports);
        link.drops(at, &mut dropped);
        // A delivery without items says that it was lost. Its port notices nothing.
        for to in arrivals.iter().filter(|d| !d.items.is_empty()).map(|d| &d.to).chain(reports.iter().map(|r| &r.to)) {
            judge(to, t)?;
        }
    }
    if let Some(Step::Offer(port, item)) = act {
        link.offer(at, port, item).map_err(|e: LinkError| failed(format!("{e:?}")))?;
        due = true;
    }
    if due {
        link.decide(at, &mut Vec::new());
        link.drops(at, &mut dropped);
    }
    match link.next() {
        Some(next) if next <= at => Err(failed(format!("the link asked for {} ns at {t} ns", next.ns()))),
        _ => Ok(()),
    }
}
