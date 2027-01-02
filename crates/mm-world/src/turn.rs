//! Turning in whole numbers only: sine and cosine by their series, the way back by shifts and additions (CORDIC). No library and no floating
//! number, so every PC gives the same nanometre.
//!
//! All numbers have 60 bits after the point. An angle comes and goes in billionths of a degree, which need 36 of them.

use mm_contract::{Pose, Whole};

const BITS: u32 = 60;
const ONE: i128 = 1 << BITS;
/// The first 60 bits after the point of pi, 3.243F6A8885A308D in base 16.
const PI: i128 = 0x3243_F6A8_885A_308D;
/// Half a turn and a quarter of one, in billionths of a degree.
const HALF: i64 = 180_000_000_000;
const QUARTER: i64 = HALF / 2;

/// The arc tangents of 1, 1/2, 1/4 and so on.
const STEPS: [i128; BITS as usize] = steps();

const fn steps() -> [i128; BITS as usize] {
    let mut all = [PI / 4; BITS as usize];
    let mut i = 1;
    while i < BITS {
        // x - x^3/3 + x^5/5 and so on. A power of 1/2^i is a shift
        let (mut sum, mut power, mut sign) = (0, 1, 1);
        while i * power <= BITS {
            sum += sign * ((ONE >> (i * power)) / power as i128);
            sign = -sign;
            power += 2;
        }
        all[i as usize] = sum;
        i += 1;
    }
    all
}

/// The product, rounded down.
fn times(a: i128, b: i128) -> i128 {
    (a * b) >> BITS
}

/// `n / 2^bits`, to the nearest whole number, half away from zero.
fn nearest(n: i128, bits: u32) -> i128 {
    let half = 1 << (bits - 1);
    if n < 0 { -((half - n) >> bits) } else { (n + half) >> bits }
}

/// Sine and cosine of an angle in billionths of a degree.
fn sine_and_cosine(angle: i64) -> (i128, i128) {
    let angle = angle.rem_euclid(2 * HALF);
    let (quarters, rest) = (angle / QUARTER, angle % QUARTER);
    let (sine, cosine) = if rest > QUARTER / 2 {
        let (sine, cosine) = up_to_45(QUARTER - rest);
        (cosine, sine)
    } else {
        up_to_45(rest)
    };
    match quarters {
        0 => (sine, cosine),
        1 => (cosine, -sine),
        2 => (-sine, -cosine),
        _ => (-cosine, sine),
    }
}

/// From 0 to 45 degrees: the series up to the 21st power for the sine and the 20th for the cosine.
fn up_to_45(angle: i64) -> (i128, i128) {
    let x = i128::from(angle) * PI / i128::from(HALF);
    let square = times(x, x);
    let series = |first: i128, from: i128| {
        let (mut sum, mut term) = (first, first);
        for step in 0..10 {
            let power = from + 2 * step;
            term = -times(term, square) / ((power + 1) * (power + 2));
            sum += term;
        }
        sum
    };
    (series(x, 1), series(ONE, 0))
}

/// The angle of the point (x, y), counted from the x axis: above -180 and up to 180 degrees, in billionths of a degree. (0, 0) gives 0.
fn angle_of(y: i128, x: i128) -> i64 {
    if x < 0 {
        // The point on the other side, and half a turn more
        let other = angle_of(-y, -x);
        return if other > 0 { other - HALF } else { other + HALF };
    }
    if y == 0 {
        return 0;
    }
    // A short vector loses digits in the shifts, so it is made long first. 2 bits stay free, because the steps make it longer
    let free = (x | y.abs()).leading_zeros() - 3;
    let (mut x, mut y) = (x << free, y << free);
    let mut angle = 0;
    for (i, step) in STEPS.iter().enumerate() {
        if y > 0 {
            (x, y, angle) = (x + (y >> i), y - (x >> i), angle + step);
        } else {
            (x, y, angle) = (x - (y >> i), y + (x >> i), angle - step);
        }
    }
    let twice = 2 * angle * i128::from(HALF);
    ((twice.abs() + PI) / (2 * PI) * twice.signum()) as i64
}

type Matrix = [[i128; 3]; 3];

/// First the roll, then the pitch, then the yaw, each around the fixed axes: the same as yaw, pitch and roll around the axes of the body.
fn matrix(pose: &Pose) -> Matrix {
    let ((sy, cy), (sp, cp), (sr, cr)) = (sine_and_cosine(pose.yaw.get()), sine_and_cosine(pose.pitch.get()), sine_and_cosine(pose.roll.get()));
    let (sysp, cysp) = (times(sy, sp), times(cy, sp));
    [
        [times(cy, cp), times(cysp, sr) - times(sy, cr), times(cysp, cr) + times(sy, sr)],
        [times(sy, cp), times(sysp, sr) + times(cy, cr), times(sysp, cr) - times(cy, sr)],
        [-sp, times(cp, sr), times(cp, cr)],
    ]
}

/// Yaw, pitch and roll of a direction, in billionths of a degree.
fn angles(d: &Matrix) -> [i64; 3] {
    let level = (d[0][0] * d[0][0] + d[1][0] * d[1][0]).unsigned_abs().isqrt() as i128;
    let pitch = angle_of(-d[2][0], level);
    if pitch.abs() == QUARTER { [angle_of(-d[0][1], d[1][1]), pitch, 0] } else { [angle_of(d[1][0], d[0][0]), pitch, angle_of(d[2][1], d[2][2])] }
}

/// The pose in the world of a body that is attached at `place` to a carrier with the pose `carrier`. None: it is further away than a [`Pose`] can say.
///
/// The place is turned by the carrier's yaw, then pitch (positive: the nose goes down), then roll, and added to the carrier's place. It is
/// rounded once, to the nearest nanometre, half away from zero. The directions are joined in the same way; where the pitch is 90 degrees up or
/// down, the roll is 0 by agreement. The yaw and the roll are above -180 and up to 180 degrees.
pub(crate) fn carried(carrier: &Pose, place: &Pose) -> Option<Pose> {
    let turn = matrix(carrier);
    let own = [place.east, place.north, place.up].map(|n| i128::from(n.get()));
    let at = |row: usize, from: Whole| {
        let sum = (i128::from(from.get()) << BITS) + (0..3).map(|k| turn[row][k] * own[k]).sum::<i128>();
        Whole::try_from(i64::try_from(nearest(sum, BITS)).ok()?).ok()
    };
    let there = [at(0, carrier.east)?, at(1, carrier.north)?, at(2, carrier.up)?];
    let second = matrix(place);
    let both = [0, 1, 2].map(|i| [0, 1, 2].map(|j| (0..3).map(|k| times(turn[i][k], second[k][j])).sum()));
    let [yaw, pitch, roll] = angles(&both).map(|n| Whole::try_from(n).ok());
    Some(Pose::new(there, [yaw?, pitch?, roll?]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEGREE: i64 = 1_000_000_000;

    /// Machin: pi/4 = 4 atan(1/5) - atan(1/239), with 100 bits.
    #[test]
    fn the_digits_of_pi() {
        let part = |n: i128| {
            let (mut sum, mut term, mut k) = (0, (1i128 << 100) / n, 1);
            while term != 0 {
                sum += term / k;
                (term, k) = (-term / (n * n), k + 2);
            }
            sum
        };
        assert_eq!((4 * (4 * part(5) - part(239))) >> 40, PI);
    }

    /// The other way round, in the whole circle, and with a very short vector.
    #[test]
    fn there_and_back() {
        for degrees in -179..=180 {
            for more in [0, 1, 123_456_789, 499_999_999] {
                let angle = degrees * DEGREE - more;
                let (sine, cosine) = sine_and_cosine(angle);
                assert!((times(sine, sine) + times(cosine, cosine) - ONE).abs() < 64, "{angle}");
                assert_eq!(angle_of(sine, cosine), angle);
                let far = angle_of(sine >> 20, cosine >> 20);
                assert!((far - angle).abs() <= 1, "{angle} and {far}");
            }
        }
        assert_eq!([angle_of(0, ONE), angle_of(0, -ONE), angle_of(ONE, 0), angle_of(-ONE, 0), angle_of(0, 0)], [0, HALF, QUARTER, -QUARTER, 0]);
        // A hair below half a turn is half a turn, and never minus half a turn
        assert_eq!(angle_of(-1, -ONE), HALF);
    }

    /// Against the PC's own floating numbers, which are good to about 15 digits.
    #[test]
    fn sine_and_cosine_against_floating_numbers() {
        for k in 0..20_000i64 {
            let angle = k * 37_123_456_789 - 370 * 1000 * DEGREE;
            let right = (angle as f64 / 1e9 % 360.0).to_radians().sin_cos();
            let (sine, cosine) = sine_and_cosine(angle);
            let real = |n: i128| n as f64 / ONE as f64;
            assert!((real(sine) - right.0).abs() < 1e-11 && (real(cosine) - right.1).abs() < 1e-11, "{angle}");
        }
    }

    #[test]
    fn quarters_are_exact() {
        assert_eq!([0, 90, 180, 270, 360, -90].map(|d| sine_and_cosine(d * DEGREE)), [(0, ONE), (ONE, 0), (0, -ONE), (-ONE, 0), (0, ONE), (-ONE, 0)]);
    }
}
