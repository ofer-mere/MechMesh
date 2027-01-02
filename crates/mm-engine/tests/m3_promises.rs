//! Tests of the engine's builder for milestone 3: what the rule tests in `m3_events.rs` leave open. The lines are explained there.

mod m3_kit;
use m3_kit as kit;

use kit::*;
use mm_contract::*;
use mm_engine::*;
use mm_types::Time;

/// Runs a net until it fails, and gives the error beside what was said.
fn failing(net: &Net, make: Make) -> (Said, RunError) {
    let (said, error) = net.finish(make, |going| format!("{:?}", going.until_it_fails()), Finish::AtEnd, &[]);
    let last = said.end.as_ref().map(|summary| summary.verdict).map_err(Clone::clone);
    let error_at_the_end = last.err().unwrap_or(RunError::WrongState);
    (said, RunError::BadHost(format!("{error} / {error_at_the_end:?}")))
}

/// A host whose parts refuse every start but the first.
struct RefusesLater(Box<dyn Host>);
impl Host for RefusesLater {
    fn exchange(&mut self, batch: Vec<ToPart>) -> Vec<Reply> {
        let again: Vec<PartId> = batch.iter().filter(|m| matches!(m, ToPart::Start(s) if s.life.get() > 0)).map(ToPart::part).collect();
        let mut replies = self.0.exchange(batch);
        for reply in replies.iter_mut().filter(|r| again.contains(&r.part)) {
            reply.what = ReplyKind::Refuse(Refuse::new(reply.part, "not again"));
        }
        replies
    }
}

/// "Refuse: only as the answer to `start`", and a later start is a start too. It ends the run as at 0, and is no broken contract.
#[test]
fn a_part_may_refuse_its_second_start() {
    let make = |mut given: Given| {
        given.host = Box::new(RefusesLater(given.host));
        the_engine(given)
    };
    let (said, error) = failing(&Net::new(50).part("a", &[], quiet()).events(vec![(20, restart("a"))]), &make);
    assert!(error.to_string().contains("Refused { part: \"a\", reason: \"not again\" }"), "{error}");
    assert_eq!(said.lines[3..], ["20 life a Refused", "20 end Failed(Refused)"]);
}

/// The payload is in every start.
#[test]
fn every_start_has_the_payload() {
    struct Looks(Box<dyn Host>);
    impl Host for Looks {
        fn exchange(&mut self, batch: Vec<ToPart>) -> Vec<Reply> {
            assert!(batch.iter().all(|m| !matches!(m, ToPart::Start(s) if s.payload.is_none())), "a start without the payload");
            self.0.exchange(batch)
        }
    }
    let make = |mut given: Given| {
        given.host = Box::new(Looks(given.host));
        the_engine(given)
    };
    let mut net = Net::new(50).part("a", &[], quiet()).events(vec![(20, restart("a"))]);
    net.system.parts[0].payload = Some(Payload::StandIn { entries: Default::default() });
    assert_eq!(net.run(&make).told("a").len(), 3);
}

/// The source of the events is held to its promises: an event for a thing that is not there, and a moment that is over. Without the second check
/// the run would stand still for ever.
#[test]
fn a_source_that_breaks_its_promises() {
    let nobody = Net::new(50).part("a", &[], quiet()).events(vec![(20, off("nobody"))]);
    let (said, error) = failing(&nobody, &the_engine);
    assert!(error.to_string().contains("there is no part nobody"), "{error}");
    assert_eq!(said.end(), "20 asked #0 nobody off", "such a run has no last line");
    let again = Net::new(50).part("a", &[], quiet()).events(vec![(20, setting("a", "gain", 2))]).lasting(&[(20, 0)]);
    let (_, error) = failing(&again, &the_engine);
    assert!(error.to_string().contains("asks for 20 ns, and 20 ns is over"), "{error}");
}

/// "At the first start the events of time 0", also one that gives a thing the value that it has. A later life is told only what differs.
#[test]
fn an_event_at_0_that_changes_nothing() {
    let events = vec![(0, setting("a", "gain", 1)), (0, setting("a", "limit", 2)), (5, restart("a"))];
    let said = Net::new(10).part("a", &[], quiet()).events(events).run(&the_engine);
    assert_eq!(said.told("a"), ["0 a start life=0 [gain=1 limit=2]", "5 a start life=1 [limit=2]", "stop a Finished"]);
}

/// A part whose two ports are on two links hears their reports in the order of its ports. The records stand in the order of the links.
#[test]
fn reports_of_two_links_come_in_the_order_of_the_ports() {
    let net = Net::new(100).part("a", &["x", "y"], quiet()).part("b", &["p", "q"], quiet());
    let net = net.wire("v", wire(&["a.x", "b.q"], 40)).wire("w", wire(&["a.y", "b.p"], 40)).events(vec![(10, cut("w")), (10, cut("v"))]);
    let said = net.run(&the_engine);
    assert_eq!(said.at(50), ["50 report v a.x down", "50 report v b.q down", "50 report w a.y down", "50 report w b.p down"]);
    assert_eq!(said.told("b")[1], "50 b p:says-down q:says-down");
}

/// "Before" and "later" at a part that sends a wrong item: in the order of the offers, which is by port and then as it was sent, on all of its
/// links. Everything that is thrown away is counted: `y`, `z` and the output of 30. The wrong item was never sent.
#[test]
fn what_a_part_at_fault_leaves_behind() {
    let plan = || at(vec![(10, vec![send("q", "!"), send("q", "y"), send("p", "x"), send("r", "z"), Act::PutAt(30, "n", 1), Act::Wake(20)])]);
    let net = || Net::new(100).part("a", &["p", "q", "r"], plan()).part("b", &["in", "in2"], quiet()).ahead(50);
    let net = || net().wire("v", wire(&["a.p", "b.in"], 40)).wire("w", wire(&["a.q", "b.in2"], 40));
    let said = net().run(&the_engine);
    assert_eq!(said.at(10), ["10 life a broke-contract", "10 tx v #0 a.p x"]);
    assert_eq!(said.end(), "100 end Failed(Crashed) v=1/0/0 w=0/0/0");
    assert_eq!(said.end.as_ref().unwrap().dropped.get(), 3);
    assert_eq!(said.steps[1].lives[0].text, "a.q sent what this wire cannot carry");
    // A restart helps such a part too
    let again = net().events(vec![(60, restart("a"))]).run(&the_engine);
    assert_eq!(again.told("a"), ["0 a start life=0", "10 a", "60 a start life=1", "stop a Finished"]);
}

/// A link that takes nothing.
struct TakesNothing;
impl Link for TakesNothing {
    fn facts(&self) -> LinkFacts {
        LinkFacts::new(1)
    }
    fn offer(&mut self, _: Time, _: &PortName, _: &Offer) -> Result<(), LinkError> {
        Err(LinkError::TooLate)
    }
    fn decide(&mut self, _: Time, _: &mut Vec<Sent>) {
        unreachable!("nothing is called after an error")
    }
    fn next(&self) -> Option<Time> {
        None
    }
    fn deliver(&mut self, _: Time, _: &mut Vec<Delivery>) {}
    fn counters(&self) -> Counters {
        Counters::default()
    }
}

/// A part ends in the very instant in which another link cannot go on: the part is not forgotten, and nothing else of step 4 is written.
#[test]
fn a_part_at_fault_beside_a_link_that_fails() {
    let net = Net::new(100).part("a", &["p"], at(vec![(10, vec![send("p", "x"), send("p", "!")])])).part("b", &["p"], quiet());
    let net = net.part("c", &["p"], at(vec![(10, vec![send("p", "x")])])).part("d", &["p"], quiet()).wire("v", wire(&["a.p", "b.p"], 40));
    let net = net.link("w", vec![port("c.p"), port("d.p")], 1, Shared::default(), Box::new(|| Box::new(TakesNothing)));
    let (said, error) = failing(&net, &the_engine);
    assert!(error.to_string().contains("TooLate"), "{error}");
    assert_eq!(said.lines, ["run", "10 life a broke-contract", "10 end Failed(LinkFailed) v=0/0/1 w=0/0/0"]);
}
