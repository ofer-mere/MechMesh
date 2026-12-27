//! How long a CAN frame is, against numbers that do not come from MechMesh: `mm-links/tests/data/m3/can-frame-lengths.txt`, whose head says
//! how it was made, and the table below.
//!
//! `Reading` is a second way to count, written from the Bosch text (parts 3.1.1 and 5), with the ways to get it wrong. It shows today that
//! the checks here can be passed and that they fail for each wrong reading.

use mm_types::can::{BadFrame, LARGEST_ID, PAUSE_BITS, TAIL_BITS, stuffed_bits};
use mm_types::{BitRate, Time, TooLate, span};

const FRAMES: &str = include_str!("../../mm-links/tests/data/m3/can-frame-lengths.txt");

/// Identifier, data, bits with the pause.
fn frames() -> Vec<(u32, Vec<u8>, u32)> {
    let lines = FRAMES.lines().filter(|line| !line.starts_with('#'));
    let frames: Vec<_> = lines
        .map(|line| {
            let [id, data, bits] = line.split(' ').collect::<Vec<_>>()[..] else { panic!("three words in {line:?}") };
            let data = data.trim_matches('-');
            let data = (0..data.len()).step_by(2).map(|i| u8::from_str_radix(&data[i..i + 2], 16).unwrap()).collect();
            (u32::from_str_radix(id, 16).unwrap(), data, bits.parse().unwrap())
        })
        .collect();
    assert_eq!(frames.len(), 10_005);
    frames
}

/// The table: identifier, data, bits before stuffing, inserted, stuffed, with the pause.
fn table() -> [(u32, Vec<u8>, [u32; 4]); 5] {
    [
        (0x201, vec![0x01, 0x10, 0x0e], [58, 5, 63, 76]),
        (0x201, vec![0x01, 0x00, 0x00], [58, 7, 65, 78]),
        (0x100, vec![1, 2, 3, 4, 5, 6, 7, 8], [98, 11, 109, 122]),
        (0x000, vec![0; 8], [98, 16, 114, 127]),
        (0x555, vec![0x55; 8], [98, 1, 99, 112]),
    ]
}

/// The frames for which `length` is not what can-utils says.
fn wrong(length: impl Fn(u32, &[u8]) -> u32) -> usize {
    frames().iter().filter(|(id, data, bits)| length(*id, data) + 13 != *bits).count()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Reading {
    Right,
    NoStuffing,
    /// The check sum over the bits as they are on the wire, stuff bits included. Bosch: over "the destuffed bit stream".
    CheckSumOfTheStuffedBits,
    /// No stuff bits inside the check sum.
    CheckSumNotStuffed,
    /// The inserted bit does not count as the first of the next row.
    InsertedBitNotCounted,
}

fn check_sum(bits: &[bool]) -> impl Iterator<Item = bool> {
    let sum = bits.iter().fold(0u16, |sum, &bit| {
        let next = bit != (sum & 0x4000 != 0);
        (sum << 1 & 0x7fff) ^ if next { 0x4599 } else { 0 }
    });
    (0..15).rev().map(move |i| sum >> i & 1 == 1)
}

fn stuff(bits: &[bool], inserted_counts: bool) -> Vec<bool> {
    let (mut out, mut last, mut row) = (vec![], None, 0);
    for &bit in bits {
        row = if last == Some(bit) { row + 1 } else { 1 };
        last = Some(bit);
        out.push(bit);
        if row == 5 {
            out.push(!bit);
            (last, row) = if inserted_counts { (Some(!bit), 1) } else { (None, 0) };
        }
    }
    out
}

impl Reading {
    fn length(self, id: u32, data: &[u8]) -> u32 {
        let field = |value: u32, bits: u32| (0..bits).rev().map(move |i| value >> i & 1 == 1);
        // Start bit, identifier, remote request, two reserved bits, length, data
        let mut bits: Vec<bool> = field(0, 1).chain(field(id, 11)).chain(field(0, 3)).chain(field(data.len() as u32, 4)).collect();
        bits.extend(data.iter().flat_map(|&byte| field(byte.into(), 8)));
        let summed = if self == Reading::CheckSumOfTheStuffedBits { stuff(&bits, true) } else { bits.clone() };
        let sum: Vec<bool> = check_sum(&summed).collect();
        let long = match self {
            Reading::NoStuffing => bits.len() + 15,
            Reading::CheckSumNotStuffed => stuff(&bits, true).len() + 15,
            _ => stuff(&[bits, sum].concat(), self != Reading::InsertedBitNotCounted).len(),
        };
        long as u32
    }
}

/// The table and the file agree, and the file has what the head of it says.
#[test]
fn the_table_of_the_design_is_what_can_utils_says() {
    assert_eq!(TAIL_BITS + PAUSE_BITS, 13);
    for ((id, data, [raw, inserted, stuffed, with_pause]), from_can_utils) in table().into_iter().zip(frames()) {
        assert_eq!((id, data.clone(), with_pause), from_can_utils);
        assert_eq!((raw, raw + inserted, stuffed + 13), (34 + 8 * data.len() as u32, stuffed, with_pause));
    }
}

/// The control: each wrong reading fails, and the right one passes, so the test below can be passed.
#[test]
fn the_file_finds_every_wrong_reading() {
    assert_eq!(wrong(|id, data| Reading::Right.length(id, data)), 0);
    for reading in [Reading::NoStuffing, Reading::CheckSumOfTheStuffedBits, Reading::CheckSumNotStuffed, Reading::InsertedBitNotCounted] {
        assert!(wrong(|id, data| reading.length(id, data)) > 1000, "{reading:?} is not found");
    }
}

#[test]
#[ignore = "waits for W4"]
fn ten_thousand_frames_are_as_long_as_can_utils_says() {
    assert_eq!(wrong(|id, data| stuffed_bits(id, data).unwrap()), 0);
}

#[test]
#[ignore = "waits for W4"]
fn the_five_frames_of_the_table() {
    for (id, data, [_, _, stuffed, _]) in table() {
        assert_eq!(stuffed_bits(id, &data), Ok(stuffed), "{id:#x} {data:02x?}");
    }
}

/// `BadFrame`: "above LARGEST_ID", "more than 8 bytes". The limits themselves are right: 11 bits and 8 bytes.
#[test]
#[ignore = "waits for W4"]
fn what_is_no_frame() {
    assert_eq!(LARGEST_ID, 0x7ff);
    assert!(stuffed_bits(0x7ff, &[0; 8]).is_ok());
    assert!(stuffed_bits(0, &[]).is_ok());
    assert_eq!(stuffed_bits(0x800, &[]), Err(BadFrame::Id(0x800)));
    assert_eq!(stuffed_bits(0, &[0; 9]), Err(BadFrame::Length(9)));
}

/// Rule 5.1: one division at the end. The bits of the frames in `mm-links/tests/m3_can.rs` and `m3_ethernet.rs`, and speeds that do not divide a second:
///
/// | bits | bit/s | by hand | adding rounded bits |
/// |---|---|---|---|
/// | 76 | 500,000 | 76 * 2,000 = 152,000 | the same |
/// | 8 * 1,026 | 10^9 | 8,208 | the same |
/// | 76 | 83,333 | 76 * 10^9 / 83,333 = 912,003.6 | 76 * 12,000 = 912,000 |
/// | 72 | 300,000 | 240,000 | 72 * 3,333 = 239,976 |
/// | 8 * 1,026 | 2.5 * 10^9 | 3,283.2 | 0 |
#[test]
fn time_on_the_wire_is_rounded_once() {
    let rows = [
        (76, 500_000, 152_000, 152_000),
        (8 * 1026, 1_000_000_000, 8208, 8208),
        (76, 83_333, 912_003, 912_000),
        (72, 300_000, 240_000, 239_976),
        (8 * 1026, 2_500_000_000, 3283, 0),
    ];
    for (bits, rate, ns, added_up) in rows {
        let rate = BitRate::new(rate).unwrap();
        assert_eq!(span(bits, rate), Ok(ns));
        assert_eq!(bits * span(1, rate).unwrap(), added_up);
    }
    // One bit a second: the longest time that can be written, and one second more
    let one = BitRate::new(1).unwrap();
    let seconds = Time::MAX.ns() / 1_000_000_000;
    assert_eq!((span(seconds, one), span(seconds + 1, one)), (Ok(seconds * 1_000_000_000), Err(TooLate)));
}
