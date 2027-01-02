use crate::{Nanometres, NotYet, PositionSource, distance_squared};
use mm_contract::{PathPoint, Pose, Whole};
use mm_types::Time;
use mm_types::time::is_number_text;
use std::fmt;

/// The most lines of a path. A choice of MechMesh.
pub const LONGEST_PATH: usize = 100_000;

/// The most bytes of one line of a path file. A choice of MechMesh.
pub const LONGEST_LINE: usize = 1024;

/// A path that somebody wrote down: between two points a straight line at constant speed.
///
/// Before the first point the body stands at the first one, after the last one at the last one. Each value is
/// `p0 + (p1 - p0) * (t - t0) / (t1 - t0)` in 128-bit whole numbers, rounded down, from the two points and never from the last answer. Angles go
/// straight in numbers: from 350 to 370 degrees turns by 20, and from 350 to 10 turns back by 340.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrittenPath {
    /// At least one.
    points: Vec<PathPoint>,
    /// The moments of the points.
    corners: Vec<Time>,
    /// The length of the way up to each point, in nanometres. Each piece is rounded to the nearest one.
    ways: Vec<u128>,
}

/// What is wrong with a path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadPath {
    /// The line in the text, from 1. None: it concerns the whole text.
    pub line: Option<usize>,
    /// One sentence without the number of the line.
    pub why: String,
}

impl fmt::Display for BadPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.why),
            None => f.write_str(&self.why),
        }
    }
}
impl std::error::Error for BadPath {}

impl WrittenPath {
    /// Refuses no point at all, more than [`LONGEST_PATH`], and times that do not rise. Here `line` is the position of the point, from 1.
    pub fn new(points: Vec<PathPoint>) -> Result<WrittenPath, BadPath> {
        if points.is_empty() {
            return Err(BadPath { line: None, why: NO_POINT.into() });
        }
        if points.len() > LONGEST_PATH {
            return Err(BadPath { line: Some(LONGEST_PATH + 1), why: too_many() });
        }
        if let Some(i) = points.windows(2).position(|pair| pair[1].at <= pair[0].at) {
            return Err(BadPath { line: Some(i + 2), why: not_rising(points[i + 1].at, points[i].at) });
        }
        let mut ways = vec![0];
        let mut way = 0;
        for pair in points.windows(2) {
            way += nearest_root(distance_squared(&pair[0].pose, &pair[1].pose));
            ways.push(way);
        }
        Ok(WrittenPath { corners: points.iter().map(|point| point.at).collect(), points, ways })
    }

    /// The number of the last point at `t` or before it. None: `t` lies before the first point.
    fn piece(&self, t: Time) -> Option<usize> {
        self.corners.partition_point(|corner| *corner <= t).checked_sub(1)
    }

    /// How much of the piece after point `k` is over at `t`, and how long it is. None: the path ends at `k`.
    fn since(&self, k: usize, t: Time) -> Option<(u64, u64)> {
        let begin = self.corners[k].ns();
        Some((t.ns() - begin, self.corners.get(k + 1)?.ns() - begin))
    }
}

impl PositionSource for WrittenPath {
    fn pose(&self, t: Time) -> Result<Pose, NotYet> {
        let Some(k) = self.piece(t) else { return Ok(self.points[0].pose) };
        let from = self.points[k].pose;
        let Some((since, long)) = self.since(k, t) else { return Ok(from) };
        let to = self.points[k + 1].pose;
        let between = |p0: Whole, p1: Whole| {
            let step = (i128::from(p1.get()) - i128::from(p0.get())) * i128::from(since);
            let moved = i128::from(p0.get()) + step.div_euclid(long.into());
            // It lies between the two, so it is a number that the contract allows
            Whole::try_from(moved as i64).unwrap_or(p0)
        };
        let place = [between(from.east, to.east), between(from.north, to.north), between(from.up, to.up)];
        Ok(Pose::new(place, [between(from.yaw, to.yaw), between(from.pitch, to.pitch), between(from.roll, to.roll)]))
    }

    /// None if the way is longer than 2^53 nanometres, about 9000 km.
    fn way(&self, t: Time) -> Option<Nanometres> {
        let Some(k) = self.piece(t) else { return Some(Nanometres::ZERO) };
        let more = self.since(k, t).map_or(0, |(since, long)| (self.ways[k + 1] - self.ways[k]) * u128::from(since) / u128::from(long));
        u64::try_from(self.ways[k] + more).ok().and_then(|way| Nanometres::new(way).ok())
    }

    fn corners(&self) -> Vec<Time> {
        self.corners.clone()
    }
}

/// The square root, to the nearest whole number.
fn nearest_root(n: u128) -> u128 {
    let root = n.isqrt();
    // (root + 1/2)^2 is root^2 + root + 1/4
    root + u128::from(n - root * root > root)
}

const NO_POINT: &str = "a path needs at least one point";
/// What stands in one line, in its order.
const COLUMNS: [&str; 7] = ["the time", "east", "north", "up", "yaw", "pitch", "roll"];

fn too_many() -> String {
    format!("a path has at most {LONGEST_PATH} points")
}

fn not_rising(at: Time, before: Time) -> String {
    let seconds = |t: Time| format!("{}.{:09}", t.ns() / 1_000_000_000, t.ns() % 1_000_000_000);
    format!("the time {} s does not come after {} s, the time of the point before", seconds(at), seconds(before))
}

/// A few signs of a text, for a sentence. Everything that cannot be printed is written out.
fn quoted(text: &str) -> String {
    const LONGEST: usize = 24;
    let start: String = text.chars().take(LONGEST).collect();
    if start.len() < text.len() { format!("{start:?}...") } else { format!("{start:?}") }
}

/// Reads the text of a path file, in the form that the setting `path` of `scripted-motion` describes. The checker uses this too, so there is one
/// reader. It refuses with the number of the line: a line longer than [`LONGEST_LINE`], a number that does not fit, times that do not rise,
/// too many lines.
///
/// One point for each line: the time in seconds, then east, north and up in metres, then yaw, pitch and roll in degrees. Seven plain decimal numbers
/// with at most nine digits after the point and commas between them. Spaces and tabs around a number, a line end of Windows and empty lines are
/// allowed. An empty line counts for the number of the line and not for the limit. What would be rounded or skipped without a word is refused: an
/// exponent, a tenth digit, a comment, a header line.
pub fn read_path(text: &str) -> Result<Vec<PathPoint>, BadPath> {
    let mut points: Vec<PathPoint> = vec![];
    for (i, line) in text.split('\n').enumerate() {
        let bad = |why| BadPath { line: Some(i + 1), why };
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.len() > LONGEST_LINE {
            return Err(bad(format!("it has {} bytes, and a line has at most {LONGEST_LINE}", line.len())));
        }
        if line.trim_matches(BLANKS).is_empty() {
            continue;
        }
        let point = read_line(line).map_err(|why| if points.is_empty() && is_header(line) { bad(NO_HEADER.into()) } else { bad(why) })?;
        if let Some(before) = points.last().filter(|before| before.at >= point.at) {
            return Err(bad(not_rising(point.at, before.at)));
        }
        if points.len() == LONGEST_PATH {
            return Err(bad(too_many()));
        }
        points.push(point);
    }
    if points.is_empty() { Err(BadPath { line: None, why: NO_POINT.into() }) } else { Ok(points) }
}

const BLANKS: [char; 2] = [' ', '\t'];
const NO_HEADER: &str = "the file has no header line; begin with the first point";

/// No column begins like a number.
fn is_header(line: &str) -> bool {
    line.split(',').all(|word| !word.trim_matches(BLANKS).starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '.')))
}

fn read_line(line: &str) -> Result<PathPoint, String> {
    let words: Vec<&str> = line.split(',').map(|word| word.trim_matches(BLANKS)).collect();
    let Ok(words) = <[&str; 7]>::try_from(words.as_slice()) else {
        return Err(format!("a point has seven numbers with commas between them ({}), and here are {}", COLUMNS.join(", "), words.len()));
    };
    let mut numbers = [0; 7];
    for ((number, word), column) in numbers.iter_mut().zip(words).zip(COLUMNS) {
        *number = billionths(word).map_err(|why| format!("{column} {why}"))?;
    }
    let [at, place @ .., _, _, _] = numbers;
    let [.., yaw, pitch, roll] = numbers;
    let at = u64::try_from(at).map_err(|_| "the time lies before 0".to_string())?;
    let fit = |numbers: [i64; 3], what: &str| match numbers.map(|n| Whole::try_from(n).ok()) {
        [Some(a), Some(b), Some(c)] => Ok([a, b, c]),
        _ => Err(format!("{what} is too large: at most 9007199.254740992 is possible, above and below 0")),
    };
    let at = Time::new(at).map_err(|e| e.to_string())?;
    Ok(PathPoint::new(at, Pose::new(fit(place, "a place")?, fit([yaw, pitch, roll], "an angle")?)))
}

/// A plain decimal number, times 10^9, exactly.
fn billionths(word: &str) -> Result<i64, String> {
    let not_a_number = || format!("must be a plain number like -2.5, not {}", quoted(word));
    if !is_number_text(word) {
        return Err(not_a_number());
    }
    if word.contains(['e', 'E']) {
        return Err(format!("must be written without an exponent, not {}", quoted(word)));
    }
    let (whole, part) = word.split_once('.').unwrap_or((word, ""));
    if part.len() > 9 {
        return Err(format!("has more than nine digits after the point: {}", quoted(word)));
    }
    format!("{whole}{part:0<9}").parse().map_err(|_| format!("is too large: {}", quoted(word)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text without sense gives a sentence with a line of the text, or points. It never panics.
    #[test]
    fn random_text() {
        const PIECES: [&str; 20] =
            ["0", "1", "9", "-", ".", ",", ",", "\n", "\r\n", " ", "\t", "e", "+", "#", "é", "\u{feff}", "\0", "0,0,0,0,0,0,0\n", "7,1,2,3,4,5,6", "99999999999999999999"];
        let mut state = 1u64;
        let mut good = 0;
        for _ in 0..20_000 {
            let mut text = String::new();
            for _ in 0..state % 40 {
                state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                text += PIECES[(state >> 33) as usize % PIECES.len()];
            }
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407) >> 1;
            match read_path(&text) {
                Ok(points) => {
                    good += 1;
                    assert!(WrittenPath::new(points).is_ok(), "{text:?}");
                }
                Err(bad) => assert!(bad.line.is_none_or(|line| (1..=text.split('\n').count()).contains(&line)) && !bad.why.is_empty(), "{text:?}"),
            }
        }
        assert!(good > 100, "some of them must be good, or this says little: {good}");
    }

    /// What a person reads. A cut in the middle of a letter would panic.
    #[test]
    fn the_sentences() {
        let said = |line: &str| read_path(&format!("0,0,0,0,0,0,0\n{line}")).unwrap_err().to_string();
        assert_eq!(said("1,0,x,0,0,0,0"), r#"line 2: north must be a plain number like -2.5, not "x""#);
        assert_eq!(said("0.5,0,0"), "line 2: a point has seven numbers with commas between them (the time, east, north, up, yaw, pitch, roll), and here are 3");
        assert_eq!(said("0,0,0,0,0,0,0"), "line 2: the time 0.000000000 s does not come after 0.000000000 s, the time of the point before");
        assert_eq!(said("1,0,0,1e3,0,0,0"), r#"line 2: up must be written without an exponent, not "1e3""#);
        assert!(said(&format!("1,{},0,0,0,0,0", "é".repeat(100))).ends_with("..."));
        assert_eq!(said(&"0".repeat(1025)), "line 2: it has 1025 bytes, and a line has at most 1024");
    }

    #[test]
    fn roots() {
        assert_eq!([0, 1, 2, 3, 6, 7, 12, 13].map(nearest_root), [0, 1, 1, 2, 2, 3, 3, 4]);
        // More digits than a floating number has
        let large = (1u128 << 54) + 1;
        assert_eq!([large * large, large * large + large, large * large + large + 1].map(nearest_root), [large, large, large + 1]);
    }

    /// Longer than 2^53 nanometres in all: the way is not known, and the place still is.
    #[test]
    fn a_way_that_is_too_long() {
        let text: String = (0..4).map(|k| format!("{k},{},0,0,0,0,0\n", if k % 2 == 0 { 0 } else { 9_000_000 })).collect();
        let path = WrittenPath::new(read_path(&text).unwrap()).unwrap();
        let t = |s: u64| Time::new(s * 1_000_000_000).unwrap();
        assert_eq!((path.way(t(1)).map(Nanometres::get), path.way(t(2))), (Some(9_000_000_000_000_000), None));
        assert_eq!(path.pose(t(3)).unwrap().east.get(), 9_000_000_000_000_000);
    }
}
