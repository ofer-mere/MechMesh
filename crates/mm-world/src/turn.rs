//! Turning in whole numbers only: sine and cosine by their series, the way back by shifts and additions. No library and no floating number, so every
//! PC gives the same nanometre.

use mm_contract::Pose;

/// The pose in the world of a body that is attached at `place` to a carrier with the pose `carrier`.
///
/// The place is turned by the carrier's yaw, then pitch (positive: the nose goes down), then roll, and added to the carrier's place. It is
/// rounded once, to the nearest nanometre, half away from zero. The directions are joined in the same way; where the pitch is 90 degrees up or
/// down, the roll is 0 by agreement.
pub(crate) fn carried(carrier: &Pose, place: &Pose) -> Pose {
    todo!("milestone 3, the package of the positions")
}
