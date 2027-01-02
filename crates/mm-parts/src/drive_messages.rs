//! The layout of the drive's two messages on CAN. **All numbers here are invented by MechMesh;** no product speaks like this. The
//! behaviour of the drive does not know them, so another layout can stand beside this one.
//!
//! | Message | Identifier | Bytes |
//! |---|---|---|
//! | `Command` | 512 + node | 0: bit 0 = enable. 1 to 2: speed, signed, 0.1 deg/s |
//! | `State` | 384 + node | 0 to 3: position, signed, 0.01 deg. 4 to 5: speed, signed, 0.1 deg/s. 6: bit 0 enabled, bit 1 stopped by the input, bit 2 no command in time |
//!
//! The low byte comes first. The position in the message wraps round at 32 bits.

use crate::common::rounded;
use mm_contract::{Can, OfferedCan};

/// So the identifiers of `State` end before those of `Command` begin.
pub(crate) const LARGEST_NODE: u32 = 127;
const COMMAND: u32 = 512;
const STATE: u32 = 384;
/// One unit of speed, in millionths of a degree per second.
const SPEED_UNIT: i64 = 100_000;
/// One unit of position, in billionths of a degree.
const POSITION_UNIT: i128 = 10_000_000;

/// What a drive is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Command {
    pub enable: bool,
    /// In millionths of a degree per second.
    pub speed: i64,
}

/// What a drive says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct State {
    /// In billionths of a degree.
    pub position: i128,
    /// In millionths of a degree per second.
    pub speed: i64,
    pub enabled: bool,
    pub stopped: bool,
    pub late: bool,
}

/// None: this frame is not for this node. Err: it is, and it has another length.
pub(crate) fn command(frame: &Can, node: u32) -> Option<Result<Command, usize>> {
    if frame.id != COMMAND + node || frame.extended || frame.remote {
        return None;
    }
    let [flags, low, high] = frame.data.data[..] else { return Some(Err(frame.data.data.len())) };
    Some(Ok(Command { enable: flags & 1 == 1, speed: i64::from(i16::from_le_bytes([low, high])) * SPEED_UNIT }))
}

pub(crate) fn state(state: &State, node: u32) -> OfferedCan {
    // Cutting off the higher bits is the wrap
    let position = rounded(state.position, POSITION_UNIT) as i32;
    // No command is faster than 16 bits can say
    let speed = rounded(state.speed.into(), SPEED_UNIT.into()) as i16;
    let flags = u8::from(state.enabled) | u8::from(state.stopped) << 1 | u8::from(state.late) << 2;
    let [a, b, c, d] = position.to_le_bytes();
    let [e, f] = speed.to_le_bytes();
    OfferedCan::new(STATE + node, [a, b, c, d, e, f, flags])
}
