//! Milestone 7: how long CAN frames with 29-bit identifiers and remote frames are on the wire, and which of two frames wins the bus.
//! Written before the code, from the table of the frame's bits alone.
//!
//! Every rule is a function that looks at a `Can`. The first tests give it the real functions. `every_fault_is_caught` gives it small
//! models with one fault each, and `the_model_without_a_fault_passes` shows that the rules do not ask for more than they say.
//!
//! The bits of a frame, in this order (0 wins over 1):
//!
//! | | 11-bit identifier | 29-bit identifier |
//! |---|---|---|
//! | before the data | start 0, identifier 11, remote, kind 0, one 0, length 4 | start 0, first 11 of the identifier, 1, kind 1, other 18, remote, two 0, length 4 |
//! | data | 0 to 64; none in a remote frame, whatever length it asks for | the same |
//! | check sum | 15, polynomial 0x4599, over all before it | the same |
//!
//! After five equal bits one of the other kind is stuffed in, which counts for the next five. What follows the check sum is never stuffed.

use mm_types::can::{CanHead, rank, stuffed_bits, stuffed_bits_of};
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Head {
    id: u32,
    long: bool,
    remote: bool,
    asks: u8,
}

const fn data(long: bool, id: u32) -> Head {
    Head { id, long, remote: false, asks: 0 }
}

const fn remote(long: bool, id: u32, asks: u8) -> Head {
    Head { id, long, remote: true, asks }
}

/// What is tested. An error is the sentence that a person would read.
trait Can {
    fn bits(&self, head: Head, data: &[u8]) -> Result<u32, String>;
    fn rank(&self, head: Head) -> Result<u32, String>;
}

struct Real;

impl Real {
    fn head(h: Head) -> CanHead {
        CanHead { id: h.id, long: h.long, remote: h.remote, asks: h.asks }
    }
}

impl Can for Real {
    fn bits(&self, head: Head, data: &[u8]) -> Result<u32, String> {
        stuffed_bits_of(&Real::head(head), data).map_err(|e| e.to_string())
    }
    fn rank(&self, head: Head) -> Result<u32, String> {
        rank(&Real::head(head)).map_err(|e| e.to_string())
    }
}

/// What a rule found wrong. Empty: nothing.
type Found = Vec<String>;

fn expect_bits(can: &dyn Can, head: Head, bytes: &[u8], bits: u32, found: &mut Found) {
    let got = can.bits(head, bytes);
    if got != Ok(bits) {
        found.push(format!("{head:x?} with {bytes:02x?}: {got:?}, not {bits}"));
    }
}

// ---------------------------------------------------------------------------------------------------------------------------
// The length

/// 200 frames whose lengths another program worked out.
fn data_frames_are_as_long_as_can_utils_says(can: &dyn Can) -> Found {
    let mut found = Found::new();
    let mut seen = [0, 0];
    for line in include_str!("m7/can_frames.txt").lines().filter(|l| !l.starts_with('#')) {
        let [kind, id, bytes, bits] = line.split(' ').collect::<Vec<_>>().try_into().unwrap();
        let bytes: Vec<u8> = if bytes == "-" { Vec::new() } else { (0..bytes.len()).step_by(2).map(|i| u8::from_str_radix(&bytes[i..i + 2], 16).unwrap()).collect() };
        let long = kind == "29";
        seen[usize::from(long)] += 1;
        expect_bits(can, data(long, u32::from_str_radix(id, 16).unwrap()), &bytes, bits.parse().unwrap(), &mut found);
    }
    assert_eq!(seen, [100, 100], "the file of frames is complete");
    found
}

/// Frames written out bit by bit. `I` and `O` are the stuffed 1 and 0. can-utils counts data in a remote frame that asks for a length,
/// and there is none on the wire, so remote frames can only be worked out by hand.
///
/// The first one, 11-bit 0x123 that asks for 8: `0` start, `00100100011` identifier, `1` remote, `0` `0`, `1000` length 8: 19 bits. The
/// check sum of these 19 is 0x6f9a = `110111110011010`. In it stand five 1 in a row, so one bit is stuffed: 19 + 15 + 1 = 35.
const BY_HAND: [(Head, &[u8], &str); 12] = [
    (remote(false, 0x123, 8), &[], "000100100011100100011011111O0011010"),
    (remote(false, 0, 0), &[], "00000I00000I00100000I0111001111000101"),
    (remote(false, 0, 8), &[], "00000I00000I00100100000I0011111O0000I10"),
    (remote(false, 0x7ff, 0), &[], "011111O11111O1100000I0101010011101010"),
    (remote(false, 0x7ff, 8), &[], "011111O11111O110010000100000I11101101"),
    (remote(true, 0x18ff_50e5, 1), &[], "01100011111O11111O0101000011100101100000I1011110010010001"),
    (remote(true, 0, 0), &[], "00000I00000I001100000I00000I00000I000100000I0011010111010101"),
    (remote(true, 0x1fff_ffff, 8), &[], "011111O11111O11111O11111O11111O11111O1100100000I1101101001010"),
    (data(true, 0x18ff_50e5), &[0; 8], "01100011111O11111O0101000011100101000100000I00000I00000I00000I00000I00000I00000I00000I00000I00000I00000I00000I00000I0011111O1101001001"),
    (data(true, 0), &[], "00000I00000I001100000I00000I00000I00000I00000I100011000010000"),
    (
        data(true, 0x1fff_ffff),
        &[0xff; 8],
        "011111O11111O11111O11111O11111O11111O1000100011111O11111O11111O11111O11111O11111O11111O11111O11111O11111O11111O11111O1111001101101101001",
    ),
    (data(false, 0x123), &[0; 8], "000100100011000100000I00000I00000I00000I00000I00000I00000I00000I00000I00000I00000I00000I00000I00000I010001001110"),
];

fn frames_are_as_long_as_worked_out_by_hand(can: &dyn Can) -> Found {
    let mut found = Found::new();
    for (head, bytes, wire) in BY_HAND {
        expect_bits(can, head, bytes, wire.len() as u32, &mut found);
    }
    found
}

/// The frames above are checked against themselves, without any code for lengths: after each five equal bits stands a stuffed one of the
/// other kind, and nowhere else; and without those, the whole divided by the polynomial leaves nothing.
#[test]
fn the_frames_by_hand_are_valid() {
    for (head, _, wire) in BY_HAND {
        let (mut last, mut equal) = ('?', 0);
        let mut plain = Vec::new();
        for c in wire.chars() {
            let bit = if matches!(c, '1' | 'I') { '1' } else { '0' };
            let stuffed = matches!(c, 'I' | 'O');
            assert_eq!(stuffed, equal == 5, "{head:x?}: {wire}");
            assert!(!stuffed || bit != last, "{head:x?}: {wire}");
            equal = if bit == last { equal + 1 } else { 1 };
            last = bit;
            if !stuffed {
                plain.push(bit == '1');
            }
        }
        assert_ne!(equal, 5, "{head:x?}: a stuffed bit is missing at the end");
        // x^15 + x^14 + x^10 + x^8 + x^7 + x^4 + x^3 + 1, which is 0x4599 with its first 1 written out.
        let divisor = [1, 1, 0, 0, 0, 1, 0, 1, 1, 0, 0, 1, 1, 0, 0, 1].map(|b| b == 1);
        for i in 0..plain.len() - 15 {
            if plain[i] {
                (0..16).for_each(|k| plain[i + k] ^= divisor[k]);
            }
        }
        assert!(plain.iter().all(|bit| !bit), "{head:x?}: the check sum does not fit");
    }
}

/// The values of whole frames, with 10 bits of tail and 3 of pause.
#[test]
fn whole_frames_with_tail_and_pause() {
    let whole = |head, bytes: &[u8]| Real.bits(head, bytes).unwrap() + mm_types::can::TAIL_BITS + mm_types::can::PAUSE_BITS;
    assert_eq!(whole(data(true, 0x18ff_50e5), &[0; 8]), 147);
    assert_eq!(whole(data(true, 0), &[]), 74);
    assert_eq!(whole(data(true, 0x1fff_ffff), &[0xff; 8]), 149);
    assert_eq!(whole(remote(true, 0x18ff_50e5, 1), &[]), 70);
    assert_eq!(whole(remote(false, 0x123, 8), &[]), 48);
    assert_eq!(whole(data(false, 0x123), &[0; 8]), 125);
}

/// Many frames of all four kinds, against the model below. The model gave the same as can-utils for 20,000 other data frames.
#[test]
fn many_random_frames() {
    let (mut luck, mut found) = (Luck(7), Found::new());
    for _ in 0..20_000 {
        let (head, bytes) = luck.frame();
        expect_bits(&Real, head, &bytes, RIGHT.bits(head, &bytes).unwrap(), &mut found);
    }
    assert!(found.is_empty(), "{} wrong, the first: {}", found.len(), found[0]);
}

/// The older function gives the same numbers for the frames that it knows.
#[test]
fn the_older_function_agrees() {
    let mut luck = Luck(11);
    for _ in 0..5_000 {
        let (mut head, bytes) = luck.frame();
        (head.remote, head.asks, head.long, head.id) = (false, 0, false, head.id & 0x7ff);
        assert_eq!(stuffed_bits(head.id, &bytes).unwrap(), Real.bits(head, &bytes).unwrap(), "{head:x?} with {bytes:02x?}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------------
// Who wins

/// Who wins, from the bits as they stand on the wire: the first one that differs decides, and 0 wins. Nothing after the remote bit takes
/// part: two frames that are equal up to there have the same claim.
fn claim(h: Head) -> Vec<u8> {
    let bits = |v: u32, n: u32| (0..n).rev().map(move |i| (v >> i & 1) as u8);
    if h.long {
        bits(h.id >> 18, 11).chain([1, 1]).chain(bits(h.id & 0x3_ffff, 18)).chain([u8::from(h.remote)]).collect()
    } else {
        bits(h.id, 11).chain([u8::from(h.remote), 0]).collect()
    }
}

fn expect_order(can: &dyn Can, a: Head, b: Head, order: Ordering, found: &mut Found) {
    match (can.rank(a), can.rank(b)) {
        (Ok(x), Ok(y)) if x.cmp(&y) == order => {}
        other => found.push(format!("{a:x?} against {b:x?}: {other:?}, not {order:?}")),
    }
}

/// The five kinds of frame that can share their first 11 bits, the winner first. Of two 29-bit frames the other 18 bits decide before
/// the remote bit does, so a remote frame can beat a data frame.
fn kinds_with_the_same_first_bits_have_an_order(can: &dyn Can) -> Found {
    let mut found = Found::new();
    for first in [0, 0x123, 0x7ff] {
        let long = first << 18;
        let kinds = [data(false, first), remote(false, first, 0), data(true, long), remote(true, long, 0), data(true, long | 1)];
        for (i, a) in kinds.iter().enumerate() {
            for (j, b) in kinds.iter().enumerate() {
                expect_order(can, *a, *b, i.cmp(&j), &mut found);
            }
        }
    }
    found
}

/// Different first 11 bits decide before everything else, whatever the whole identifiers are as numbers.
fn the_first_bits_decide_first(can: &dyn Can) -> Found {
    let mut found = Found::new();
    expect_order(can, data(true, 0x122 << 18 | 0x3_ffff), data(false, 0x123), Ordering::Less, &mut found);
    expect_order(can, remote(true, 0x122 << 18 | 0x3_ffff, 8), data(false, 0x123), Ordering::Less, &mut found);
    expect_order(can, data(false, 0x123), data(true, 0x124 << 18), Ordering::Less, &mut found);
    // As numbers 0x5 is smaller than 0x700. On the wire the long one begins with eleven 0.
    expect_order(can, data(true, 0x700), data(false, 0x5), Ordering::Less, &mut found);
    found
}

/// The length that a remote frame asks for stands behind the bits that decide.
fn what_a_remote_frame_asks_for_does_not_count(can: &dyn Can) -> Found {
    let mut found = Found::new();
    for long in [false, true] {
        expect_order(can, remote(long, 0x123, 0), remote(long, 0x123, 8), Ordering::Equal, &mut found);
    }
    found
}

fn random_pairs_are_ordered_as_on_the_wire(can: &dyn Can) -> Found {
    let (mut luck, mut found) = (Luck(3), Found::new());
    for _ in 0..20_000 {
        let (a, mut b) = (luck.frame().0, luck.frame().0);
        if luck.below(2) == 0 {
            // Two unrelated frames nearly always differ in the first bits. So half of the pairs share them.
            let first = if a.long { a.id >> 18 } else { a.id };
            b.id = if b.long { first << 18 | (b.id & 0x3_ffff & luck.next()) } else { first };
        }
        let order = claim(a).cmp(&claim(b));
        expect_order(can, a, b, order, &mut found);
    }
    found
}

// ---------------------------------------------------------------------------------------------------------------------------
// What is refused

/// Each wrong frame is refused with a sentence, and the nearest right one is taken.
fn what_cannot_be_a_frame_is_refused(can: &dyn Can) -> Found {
    let mut found = Found::new();
    let mut sentences = Vec::new();
    let mut refused = |what: &str, answer: Result<u32, String>| match answer {
        Ok(n) => found.push(format!("{what} gives {n}")),
        Err(text) if text.trim().len() < 10 || text.contains('\n') => found.push(format!("{what}: {text:?} is no sentence")),
        Err(text) => sentences.push(text),
    };
    refused("a short identifier of 12 bits", can.bits(data(false, 0x800), &[]));
    refused("a long identifier of 30 bits", can.bits(data(true, 0x2000_0000), &[]));
    refused("nine bytes", can.bits(data(true, 1), &[0; 9]));
    refused("a remote frame with data", can.bits(remote(true, 1, 1), &[0]));
    refused("a remote frame that asks for 9", can.bits(remote(false, 1, 9), &[]));
    // Two lengths in one frame: a data frame says how long it is with its data. Also when both are the same.
    refused("a data frame that asks for 2", can.bits(Head { asks: 2, ..data(false, 1) }, &[0; 2]));
    // Different mistakes, different sentences.
    sentences.sort();
    sentences.dedup();
    if found.is_empty() && sentences.len() < 6 {
        found.push(format!("several mistakes have one sentence: {sentences:?}"));
    }
    let mut refused = |what: &str, answer: Result<u32, String>| {
        if let Ok(n) = answer {
            found.push(format!("{what} gives {n}"));
        }
    };
    refused("nine bytes in a short frame", can.bits(data(false, 1), &[0; 9]));
    refused("a short remote frame with data", can.bits(remote(false, 1, 1), &[0]));
    refused("a long remote frame that asks for 9", can.bits(remote(true, 1, 9), &[]));
    refused("a remote frame that asks for 255", can.bits(remote(true, 1, 255), &[]));
    refused("a short remote frame with a long identifier", can.bits(remote(false, 0x800, 0), &[]));
    refused("a long data frame that asks for 1", can.bits(Head { asks: 1, ..data(true, 1) }, &[]));
    refused("the rank of a data frame that asks for 1", can.rank(Head { asks: 1, ..data(false, 1) }));
    refused("the largest number as an identifier", can.bits(data(true, u32::MAX), &[]));
    refused("the rank of a short identifier of 12 bits", can.rank(data(false, 0x800)));
    refused("the rank of a long identifier of 30 bits", can.rank(data(true, 0x2000_0000)));
    refused("the rank of a remote frame that asks for 9", can.rank(remote(true, 1, 9)));
    for right in [data(false, 0x7ff), data(true, 0x1fff_ffff), data(true, 0x800), remote(false, 0x7ff, 8), remote(true, 0x1fff_ffff, 8)] {
        let bytes: &[u8] = if right.remote { &[] } else { &[0; 8] };
        for answer in [can.bits(right, bytes), can.rank(right)] {
            if let Err(text) = answer {
                found.push(format!("{right:x?} is refused: {text}"));
            }
        }
    }
    found
}

// ---------------------------------------------------------------------------------------------------------------------------
// The real functions, and the controls

/// A rule, with its name.
type Rule = (&'static str, fn(&dyn Can) -> Found);

const CAN_UTILS: Rule = ("can-utils", data_frames_are_as_long_as_can_utils_says);
const HAND: Rule = ("by hand", frames_are_as_long_as_worked_out_by_hand);
const KINDS: Rule = ("the five kinds", kinds_with_the_same_first_bits_have_an_order);
const FIRST: Rule = ("the first bits", the_first_bits_decide_first);
const ASKS: Rule = ("what it asks for", what_a_remote_frame_asks_for_does_not_count);
const PAIRS: Rule = ("random pairs", random_pairs_are_ordered_as_on_the_wire);
const REFUSED: Rule = ("refused", what_cannot_be_a_frame_is_refused);

fn passes(can: &dyn Can, (name, rule): Rule) {
    let found = rule(can);
    assert!(found.is_empty(), "{name}: {} wrong, the first: {}", found.len(), found[0]);
}

#[test]
fn t1_data_frames_against_can_utils() {
    passes(&Real, CAN_UTILS);
}

#[test]
fn t1_frames_by_hand() {
    passes(&Real, HAND);
}

#[test]
fn t2_all_pairs_of_the_five_kinds() {
    passes(&Real, KINDS);
}

#[test]
fn t2_the_first_bits_decide_first() {
    passes(&Real, FIRST);
}

#[test]
fn t2_what_is_asked_for_does_not_count() {
    passes(&Real, ASKS);
}

#[test]
fn t2_random_pairs() {
    passes(&Real, PAIRS);
}

#[test]
fn wrong_frames_are_refused() {
    passes(&Real, REFUSED);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    None,
    LongHeadOneBitShort,
    DataInRemote,
    RemoteLengthZero,
    RemoteBitZero,
    LongIdTurned,
    LongFirstOneMissing,
    CheckSumNotStuffed,
    StuffedBitNotCounted,
    SixInARow,
    OtherPolynomial,
    LastStuffedBitMissing,
    LongBeforeShort,
    RemoteBeforeData,
    RemoteBeforeTheOther18,
    NumberDecides,
    RemoteIgnored,
    AsksDecides,
    ShortIdCut,
    LongIdCut,
    NineBytes,
    RemoteWithData,
    AsksForNine,
    DataThatAsks,
    RankOfAnything,
    OneSentence,
}

/// For each fault the rules that must find it.
const CAUGHT_BY: [(Fault, &[Rule]); 25] = [
    (Fault::LongHeadOneBitShort, &[CAN_UTILS, HAND]),
    (Fault::DataInRemote, &[HAND]),
    (Fault::RemoteLengthZero, &[HAND]),
    (Fault::RemoteBitZero, &[HAND]),
    (Fault::LongIdTurned, &[CAN_UTILS, HAND]),
    (Fault::LongFirstOneMissing, &[CAN_UTILS, HAND]),
    (Fault::CheckSumNotStuffed, &[CAN_UTILS, HAND]),
    (Fault::StuffedBitNotCounted, &[CAN_UTILS, HAND]),
    (Fault::SixInARow, &[CAN_UTILS, HAND]),
    (Fault::OtherPolynomial, &[CAN_UTILS, HAND]),
    (Fault::LastStuffedBitMissing, &[CAN_UTILS]),
    (Fault::LongBeforeShort, &[KINDS, PAIRS]),
    (Fault::RemoteBeforeData, &[KINDS, PAIRS]),
    (Fault::RemoteBeforeTheOther18, &[KINDS, PAIRS]),
    (Fault::NumberDecides, &[FIRST, PAIRS]),
    (Fault::RemoteIgnored, &[KINDS, PAIRS]),
    (Fault::AsksDecides, &[ASKS]),
    (Fault::ShortIdCut, &[REFUSED]),
    (Fault::LongIdCut, &[REFUSED]),
    (Fault::NineBytes, &[REFUSED]),
    (Fault::RemoteWithData, &[REFUSED]),
    (Fault::AsksForNine, &[REFUSED]),
    (Fault::DataThatAsks, &[REFUSED]),
    (Fault::RankOfAnything, &[REFUSED]),
    (Fault::OneSentence, &[REFUSED]),
];

#[test]
fn the_model_without_a_fault_passes() {
    for rule in [CAN_UTILS, HAND, KINDS, FIRST, ASKS, PAIRS, REFUSED] {
        passes(&RIGHT, rule);
    }
}

#[test]
fn every_fault_is_caught() {
    for (fault, rules) in CAUGHT_BY {
        for (name, rule) in rules {
            assert!(!rule(&Model(fault)).is_empty(), "{fault:?} is not caught by: {name}");
        }
    }
}

/// A plain model of the table at the top, for the controls.
struct Model(Fault);

const RIGHT: Model = Model(Fault::None);

impl Model {
    fn is(&self, fault: Fault) -> bool {
        self.0 == fault
    }

    fn judge(&self, h: Head, bytes: usize, ranked: bool) -> Result<(), String> {
        if ranked && self.is(Fault::RankOfAnything) {
            return Ok(());
        }
        let text = |s: &str| Err(if self.is(Fault::OneSentence) { "This is no CAN frame.".to_string() } else { s.to_string() });
        if !h.long && h.id > 0x7ff && !self.is(Fault::ShortIdCut) {
            return text("The identifier has more than 11 bits.");
        }
        if h.long && h.id > 0x1fff_ffff && !self.is(Fault::LongIdCut) {
            return text("The identifier has more than 29 bits.");
        }
        if bytes > 8 && !self.is(Fault::NineBytes) {
            return text("A classic CAN frame has at most 8 bytes.");
        }
        if h.remote && bytes > 0 && !self.is(Fault::RemoteWithData) {
            return text("A remote frame carries no data.");
        }
        if h.remote && h.asks > 8 && !self.is(Fault::AsksForNine) {
            return text("A remote frame asks for at most 8 bytes.");
        }
        if !h.remote && h.asks != 0 && !self.is(Fault::DataThatAsks) {
            return text("Only a remote frame asks for a length.");
        }
        Ok(())
    }
}

impl Can for Model {
    fn bits(&self, h: Head, bytes: &[u8]) -> Result<u32, String> {
        self.judge(h, bytes.len(), false)?;
        let mut wire: Vec<bool> = vec![false];
        let put = |wire: &mut Vec<bool>, v: u32, n: u32| wire.extend((0..n).rev().map(|i| v >> i & 1 == 1));
        let remote = u32::from(h.remote && !self.is(Fault::RemoteBitZero));
        if h.long {
            let (first, rest) = if self.is(Fault::LongIdTurned) { (h.id & 0x7ff, h.id >> 11) } else { (h.id >> 18, h.id & 0x3_ffff) };
            put(&mut wire, first, 11);
            put(&mut wire, if self.is(Fault::LongFirstOneMissing) { 0b01 } else { 0b11 }, 2);
            put(&mut wire, rest, 18);
            put(&mut wire, remote, 1);
            put(&mut wire, 0, if self.is(Fault::LongHeadOneBitShort) { 1 } else { 2 });
        } else {
            put(&mut wire, h.id, 11);
            put(&mut wire, remote, 1);
            put(&mut wire, 0, 2);
        }
        let asks = if self.is(Fault::RemoteLengthZero) { 0 } else { u32::from(h.asks) };
        put(&mut wire, if h.remote { asks } else { bytes.len() as u32 }, 4);
        bytes.iter().for_each(|b| put(&mut wire, u32::from(*b), 8));
        if h.remote && self.is(Fault::DataInRemote) {
            (0..h.asks).for_each(|_| put(&mut wire, 0, 8));
        }
        let mut sum = 0u32;
        for bit in &wire {
            let turn = (sum >> 14 & 1 == 1) != *bit;
            sum = sum << 1 & 0x7fff;
            if turn {
                sum ^= if self.is(Fault::OtherPolynomial) { 0x4589 } else { 0x4599 };
            }
        }
        let before = wire.len();
        put(&mut wire, sum, 15);
        let most = if self.is(Fault::SixInARow) { 6 } else { 5 };
        let (mut stuffed, mut equal, mut last) = (0, 0, None);
        for (i, bit) in wire.iter().enumerate() {
            equal = if last == Some(*bit) { equal + 1 } else { 1 };
            last = Some(*bit);
            let skip = (self.is(Fault::CheckSumNotStuffed) && i >= before) || (self.is(Fault::LastStuffedBitMissing) && i + 1 == wire.len());
            if equal == most && !skip {
                stuffed += 1;
                (equal, last) = if self.is(Fault::StuffedBitNotCounted) { (0, None) } else { (1, Some(!*bit)) };
            }
        }
        Ok(wire.len() as u32 + stuffed)
    }

    fn rank(&self, h: Head) -> Result<u32, String> {
        self.judge(h, 0, true)?;
        let remote = u32::from(h.remote && !self.is(Fault::RemoteIgnored));
        let remote = if self.is(Fault::RemoteBeforeData) { 1 - remote } else { remote };
        let (first, rest) = (h.id >> 18 << 21, (h.id & 0x3_ffff) << 1);
        Ok(match (h.long, self.0) {
            (_, Fault::NumberDecides) => h.id << 2 | u32::from(h.long) << 1 | remote,
            (true, Fault::LongBeforeShort) => first | rest | remote,
            (false, Fault::LongBeforeShort) => h.id << 21 | 3 << 19 | remote,
            (true, Fault::RemoteBeforeTheOther18) => first | 3 << 19 | remote << 18 | rest >> 1,
            (true, _) => first | 3 << 19 | rest | remote,
            (false, Fault::AsksDecides) => h.id << 21 | remote << 20 | u32::from(h.asks),
            (false, _) => h.id << 21 | remote << 20,
        })
    }
}

/// The same numbers in every run.
struct Luck(u64);

impl Luck {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        (self.0 >> 32) as u32
    }
    fn below(&mut self, n: u32) -> u32 {
        self.next() % n
    }
    /// A frame of any kind. Half of them have long rows of equal bits, because there the stuffed bits are.
    fn frame(&mut self) -> (Head, Vec<u8>) {
        let (long, is_remote, rows) = (self.below(2) == 1, self.below(4) == 0, self.below(2) == 1);
        let id = self.next() & if rows { self.next() & self.next() } else { u32::MAX } & if long { 0x1fff_ffff } else { 0x7ff };
        let length = self.below(9);
        if is_remote {
            return (remote(long, id, length as u8), Vec::new());
        }
        (data(long, id), (0..length).map(|_| if rows { [0, 0xff, 0x1f, 0x83][self.below(4) as usize] } else { self.next() as u8 }).collect())
    }
}
