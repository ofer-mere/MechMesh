//! The block `serial-stream`, asked as the engine asks a part.

use mm_contract::{Advance, Arrival, Bytes, Done, Item, MessageSpec, Next, Offer, Part, PartId, PortSpec, Refuse, Start, Turn, Value};
use mm_types::{ExactDecimal, Seed, Time};

fn t(ns: u64) -> Time {
    Time::new(ns).unwrap()
}

/// A part with one port `uart` and these messages: (group, name, rate, text of the setting of the same name).
fn start(offset: u64, messages: &[(&str, &str, &str, &str)]) -> Start {
    let mut s = Start::new(PartId(3), "sensor", "serial-stream", Seed::from(1), t(offset + 1));
    s.start_offset = t(offset);
    s.ports.insert("uart".into(), PortSpec::new("uart", true, None));
    for (group, name, rate, text) in messages {
        let message = s.messages.entry((*group).into()).or_insert_with(|| MessageSpec::new("uart", "x-text-lines"));
        message.sends.insert((*name).into(), ExactDecimal::parse(rate).unwrap());
        s.settings.insert((*name).into(), Value::from(*text));
    }
    s
}

fn block() -> Box<dyn Part> {
    mm_parts::make("serial-stream").unwrap()
}

fn done(turn: Turn) -> Done {
    let Turn::Done(done) = turn;
    assert_eq!(done.part, PartId(3));
    assert!(done.error().is_none());
    done
}

fn advance(part: &mut dyn Part, at: Time, arrivals: Vec<Arrival>) -> Done {
    let d = done(part.advance(&Advance::new(PartId(3), at, arrivals, t(at.ns() + 1), Default::default())));
    assert!(d.sent.iter().all(|s| s.at == at) && d.outputs.iter().all(|o| o.at == at), "every entry has the time of the turn");
    d
}

fn piece(data: &[u8]) -> Arrival {
    Arrival::new("uart", Item::Bytes(Bytes::new(data.to_vec(), None, None)))
}

/// The times at which the block sends, turn by turn, following its own wake times.
fn send_times(start: &Start, turns: usize) -> Vec<u64> {
    let mut part = block();
    let mut done = done(part.start(start).unwrap());
    let mut now = Time::ZERO;
    let mut times = vec![];
    for _ in 0..turns {
        times.extend(done.sent.iter().map(|_| now.ns()));
        let Next::Wake(wake) = done.next else { break };
        assert!(wake > now);
        now = wake;
        done = advance(&mut *part, now, vec![]);
    }
    times
}

#[test]
fn beats_are_counted_from_the_start_and_never_added_up() {
    let message = [("lines", "line", "3", "hi")];
    for offset in [0, 7, 2_423_369] {
        let times = send_times(&start(offset, &message), 1001);
        assert_eq!(times.len(), if offset == 0 { 1001 } else { 1000 });
        // Beat 0 is at the offset itself: with offset 0 it is sent inside `start`
        let beat = |k: usize| times[k] - offset;
        assert_eq!([beat(0), beat(1), beat(2), beat(3)], [0, 333_333_333, 666_666_666, 1_000_000_000]);
        if offset == 0 {
            assert_eq!(beat(1000), 333_333_333_333);
        }
    }
    let times = send_times(&start(7, &message), 1002);
    assert_eq!(times[1000], 333_333_333_333 + 7);
}

#[test]
fn the_text_and_a_line_feed_are_sent_on_the_port_of_the_message() {
    let mut part = block();
    let first = done(part.start(&start(0, &[("lines", "line", "2", "hello")])).unwrap());
    assert_eq!(first.sent.len(), 1);
    assert_eq!((first.sent[0].port.as_str(), &first.sent[0].item), ("uart", &Offer::bytes("hello\n")));
    assert_eq!(first.next, Next::Wake(t(500_000_000)));
    // What the outputs show at the start stands in `m3_new_life.rs`
    assert!(first.text.is_empty() && first.notes.is_empty());
}

#[test]
fn with_an_offset_nothing_is_sent_at_time_0() {
    let mut part = block();
    let first = done(part.start(&start(7, &[("lines", "line", "2", "hello")])).unwrap());
    assert!(first.sent.is_empty());
    assert_eq!(first.next, Next::Wake(t(7)));
}

/// 101 bytes at 9600 bit/s need 105 ms; the beats are 10 ms apart. The block sends whole at every beat, and the link
/// makes the bytes wait.
#[test]
fn a_line_longer_than_the_time_between_beats_is_sent_whole_at_every_beat() {
    let line = "x".repeat(100);
    let message = [("lines", "line", "100", line.as_str())];
    assert_eq!(send_times(&start(0, &message), 4), [0, 10_000_000, 20_000_000, 30_000_000]);
    let mut part = block();
    let first = done(part.start(&start(0, &message)).unwrap());
    assert_eq!(first.sent[0].item.amount(), 101);
}

#[test]
fn messages_of_one_instant_go_in_the_order_of_their_names() {
    let mut part = block();
    let first = done(part.start(&start(0, &[("b_group", "second", "1", "2"), ("a_group", "first", "2", "1")])).unwrap());
    let sent: Vec<_> = first.sent.iter().map(|s| s.item.clone()).collect();
    assert_eq!(sent, [Offer::bytes("1\n"), Offer::bytes("2\n")]);
    assert_eq!(first.next, Next::Wake(t(500_000_000)));
}

#[test]
fn an_arrival_between_two_beats_keeps_the_next_beat() {
    let mut part = block();
    done(part.start(&start(0, &[("lines", "line", "2", "hello")])).unwrap());
    let between = advance(&mut *part, t(123), vec![piece(b"a")]);
    assert!(between.sent.is_empty());
    assert_eq!(between.next, Next::Wake(t(500_000_000)));
    // An arrival at the moment of a beat does both
    let both = advance(&mut *part, t(500_000_000), vec![piece(b"b")]);
    assert_eq!((both.sent.len(), both.outputs.len()), (1, 1));
}

fn outputs(d: &Done) -> Vec<(&str, Value)> {
    d.outputs.iter().map(|o| (o.name.as_str(), o.value.clone())).collect()
}

fn whole(n: u32) -> Value {
    Value::from(n)
}

#[test]
fn a_line_split_over_many_pieces_is_counted_once() {
    let mut part = block();
    done(part.start(&start(0, &[])).unwrap());
    let a = advance(&mut *part, t(10), vec![piece(b"he")]);
    assert_eq!(outputs(&a), [("bytes_received", whole(2))]);
    let b = advance(&mut *part, t(20), vec![piece(b"l"), piece(b"lo")]);
    assert_eq!(outputs(&b), [("bytes_received", whole(5))]);
    let c = advance(&mut *part, t(30), vec![piece(b"\n")]);
    assert_eq!(outputs(&c), [("bytes_received", whole(6)), ("lines_received", whole(1)), ("last_line", Value::from("hello"))]);
    // The same line again: the count changes and the text does not, so the text is not put out again
    let d = advance(&mut *part, t(40), vec![piece(b"hello\nhe")]);
    assert_eq!(outputs(&d), [("bytes_received", whole(14)), ("lines_received", whole(2))]);
    let e = advance(&mut *part, t(50), vec![]);
    assert_eq!(outputs(&e), []);
    // Two lines in one piece, and an empty one
    let f = advance(&mut *part, t(60), vec![piece(b"y\n\n")]);
    assert_eq!(outputs(&f), [("bytes_received", whole(17)), ("lines_received", whole(4)), ("last_line", Value::from(""))]);
}

#[test]
fn every_port_keeps_its_own_unfinished_line() {
    let mut part = block();
    done(part.start(&start(0, &[])).unwrap());
    let other = |data: &[u8]| Arrival::new("b", Item::Bytes(Bytes::new(data.to_vec(), None, None)));
    let d = advance(&mut *part, t(10), vec![piece(b"ab"), other(b"cd"), piece(b"\n")]);
    assert_eq!(outputs(&d)[2], ("last_line", Value::from("ab")));
}

#[test]
fn a_stream_without_line_feed_does_not_grow_and_every_byte_is_counted() {
    let mut part = block();
    done(part.start(&start(0, &[])).unwrap());
    let a = advance(&mut *part, t(10), vec![piece(&[b'z'; 5000])]);
    assert_eq!(outputs(&a), [("bytes_received", whole(5000))]);
    let b = advance(&mut *part, t(20), vec![piece(b"\n")]);
    assert_eq!(outputs(&b)[2], ("last_line", Value::from("z".repeat(1024))));
}

#[test]
fn a_part_without_messages_waits_for_arrivals_only() {
    let mut part = block();
    let first = done(part.start(&start(0, &[])).unwrap());
    assert_eq!((first.sent.len(), first.next), (0, Next::OnlyOnArrival));
}

/// Beat 1 of this rate lies after the longest run.
#[test]
fn a_rhythm_with_no_further_beat_asks_for_no_wake() {
    let mut part = block();
    let first = done(part.start(&start(0, &[("lines", "line", "0.00000001", "x")])).unwrap());
    assert_eq!((first.sent.len(), first.next), (1, Next::OnlyOnArrival));
}

fn refused(start: &Start, words: &str) {
    let mut part = block();
    let Err(Refuse { part: id, reason, .. }) = part.start(start) else { panic!("not refused: {words}") };
    assert_eq!(id, PartId(3));
    assert!(reason.contains(words), "{words}: {reason}");
}

#[test]
fn a_part_that_cannot_run_is_refused_with_a_sentence() {
    let good = start(0, &[("lines", "line", "2", "hello")]);
    let mut missing = good.clone();
    missing.settings.clear();
    refused(&missing, "text setting called line");
    let mut number = good.clone();
    number.settings.insert("line".into(), Value::from(5u32));
    refused(&number, "text setting called line");
    let mut no_port = good.clone();
    no_port.ports.clear();
    refused(&no_port, "port uart");
    refused(&start(0, &[("lines", "line", "0", "hello")]), "above 0");
    let mut other = good;
    other.contract = 7;
    refused(&other, "contract");
}
