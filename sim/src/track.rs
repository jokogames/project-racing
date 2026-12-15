//! Circuits: the description written in a file, and the geometry built from it.
//!
//! A description is a list of segments laid end to end, like a turtle drawing the centerline:
//! straights and turns, starting from the start line at the origin, heading `+x`. The built
//! [`Track`] samples that centerline into evenly spaced points, which is what the physics and the
//! renderer use.
//!
//! The road climbs and dives through the heights of its [`Elevation`] profile, and turns can be
//! banked. The simulation moves cars in two dimensions, and asks the [`Surface`] for the height and
//! slope under them; since v1.0.0-rc10 the road may pass over itself, high enough over the road
//! under it ([`MIN_CLEARANCE`]), each car keeping to the road it follows ([`Track::project_near`]).
//! It may also change width along the lap ([`Widening`]), and climb or dive at up to 40 degrees.

use std::error::Error;
use std::fmt;

use bitcode::{Decode, Encode};
use glam::{DVec2, Vec2};
use serde::{Deserialize, Serialize};

pub mod editing;
pub mod scenery;

use self::scenery::{Prop, Side};

/// Upper bound on the distance between two consecutive centerline points, in meters.
const MAX_POINT_SPACING: f64 = 1.0;

/// Integration steps between two centerline points. Clothoids have no closed form.
const SUBSTEPS: usize = 8;

/// How far the end of the centerline may land from its start. Smaller gaps come from integration
/// error or rounded numbers in the file, and are spread along the whole loop.
const CLOSURE_TOLERANCE: f64 = 0.5;

/// Turn angles must add up to one full turn within this many degrees.
const ANGLE_TOLERANCE: f32 = 0.01;

/// Starting grid, behind the start line: distance to the first slot, distance between slots, and
/// lateral offset of the slots as a share of the half width. Slots alternate left and right.
const GRID_FIRST_SLOT: f32 = 6.0;
const GRID_SLOT_SPACING: f32 = 4.0;
const GRID_LATERAL_SHARE: f32 = 0.45;

/// Steepest banking allowed, in degrees. Beyond it the outer edge rises faster than a car could
/// reasonably drive.
const MAX_BANKING: f32 = 60.0;

/// Steepest the centerline may climb or dive, in degrees: 25 until v1.0.0-rc10, 40 since, at the
/// user's word ("Pentes plus fortes"). Cars move on the plane under the road, and a car on a slope
/// covers less of the plane than its speed, the road being longer than the plane under it
/// (`Car::step`), so the car runs at its speed along the road however steep.
pub const MAX_GRADE: f32 = 40.0;

/// How far either side of a point the slope along the road is measured over, in meters: half the
/// widest spacing of the centerline points, between which heights are interpolated linearly.
const ALONG_STEP: f32 = 0.5;

/// How high one road must pass over another where they cross, in meters, between their centerlines
/// (since v1.0.0-rc10, docs/tracks.md#crossings): room for a car hovering on its thruster, which
/// holds it 10 m up, to fly under the deck without going through it.
pub const MIN_CLEARANCE: f32 = 14.0;

/// How far beyond the edge of the road a stretch of it is still one a car could be on, in meters
/// ([`Track::candidates`]): a car knocked or flown off its road is still found on it.
const CANDIDATE_REACH: f32 = 20.0;

/// How far under a road a car in the air may be and still come down on it, in meters: the road
/// rises under it in the tick it lands.
const LANDING_TOLERANCE: f32 = 0.5;

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Encode, Decode)]
#[serde(deny_unknown_fields)]
pub struct TrackDescription {
    pub name: String,
    /// Road width from wall to wall, in meters, where nothing narrows it.
    pub width: f32,
    /// The centerline, from the start line all the way back to it.
    pub segments: Vec<Segment>,
    /// Heights the centerline passes through, in order along the lap (see [`Elevation`]). Without
    /// any, the road lies flat at height zero.
    #[serde(default)]
    pub elevation: Vec<Elevation>,
    /// Where the road changes width, in order along the lap (see [`Widening`]): from each, the road
    /// is that wide until the next. Without any, it is [`TrackDescription::width`] all round.
    #[serde(default)]
    pub widths: Vec<Widening>,
    /// Stretches where the road pinches in (see [`Narrows`]).
    #[serde(default)]
    pub narrows: Vec<Narrows>,
    /// Decoration standing beside the road, which the simulation never sees (see [`scenery`]).
    #[serde(default)]
    pub scenery: Vec<Prop>,
    /// Patches of road that boost a car driving over them (see [`Pad`]).
    #[serde(default)]
    pub pads: Vec<Pad>,
    /// Stretches where the road is missing, to be jumped (see [`Gap`]).
    #[serde(default)]
    pub gaps: Vec<Gap>,
    /// Meters along the lap of the gates a car must pass, in order, between two crossings of the
    /// start line for a lap to count, and where a car that falls comes back (see
    /// docs/tracks.md#checkpoints). The start line is the first gate without being listed.
    #[serde(default)]
    pub checkpoints: Vec<f32>,
    /// Stretches where one of the two walls is missing (see [`Breach`]).
    #[serde(default)]
    pub breaches: Vec<Breach>,
    /// What the circuit is made of and where it stands (see [`Theme`]). The simulation ignores it.
    #[serde(default)]
    pub theme: Theme,
}

/// The look of a circuit (since v1.0.0-rc.59): the same road, drawn in another world. Only the
/// client reads it, so a circuit drives the same whatever its theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize, Encode, Decode)]
pub enum Theme {
    /// A road of neon through a city at night, under the stars.
    #[default]
    Night,
    /// A gridded road through a bright test hall, which dresses itself from the road alone: the
    /// scenery the file lists is not drawn there.
    Lab,
}

/// A gap: a stretch where the road is missing, from wall to wall. The walls carry on over it, as
/// the girders of a broken bridge, and still hold a car in; a car on the road when it reaches the
/// lip falls through, and comes back at the last checkpoint it passed. A hop clears a short one,
/// the thruster a long one.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize, Encode, Decode)]
#[serde(deny_unknown_fields)]
pub struct Gap {
    /// Meters along the lap from the start line where the road stops.
    pub at: f32,
    /// How long the stretch without road is, in meters.
    pub length: f32,
}

/// The longest gap allowed: the thruster's whole tank at top speed, with room to spare, carries
/// a car about 220 m (90 until v0.1.51, when it carried it 110).
pub const MAX_GAP: f32 = 200.0;

/// How far from the start line a gap must keep: behind it stands the starting grid, and ahead
/// of it the start.
const GAP_CLEAR_BEHIND_LINE: f32 = 60.0;
const GAP_CLEAR_AFTER_LINE: f32 = 40.0;

/// The closest two gates may be, and the most road a checkpoint must leave a car coming back to
/// it before the next gap begins.
const MIN_GATE_SPACING: f32 = 40.0;

/// How far behind the last gate it passed a car is still on its course, in meters: the grid
/// stands behind the line, and a car may be knocked back a little.
const BEHIND_GATE: f32 = 120.0;

const CHECKPOINT_RUN_UP: f32 = 40.0;

impl Gap {
    /// Whether `distance` meters along a lap `length` meters round falls in the gap.
    pub fn covers(&self, distance: f32, length: f32) -> bool {
        (distance - self.at).rem_euclid(length) < self.length
    }

    fn validate(&self, length: f32) -> Result<(), &'static str> {
        if !(self.at.is_finite() && (0.0..length).contains(&self.at)) {
            return Err("the distance along the track must be between zero and its length");
        }
        if !(self.length.is_finite() && (4.0..=MAX_GAP).contains(&self.length)) {
            return Err("the length must be from 4 to 200 meters");
        }
        let start = self.at;
        let end = self.at + self.length;
        if end > length - GAP_CLEAR_BEHIND_LINE || start < GAP_CLEAR_AFTER_LINE {
            return Err("a gap must keep 60 m clear behind the start line and 40 m after it");
        }
        Ok(())
    }
}

/// A breach: a stretch where the wall on one side of the road is missing. Nothing holds a car
/// in there: it drives off the edge of the road and falls, onto another part of the road if one
/// lies below and ahead, which is what a shortcut is, or into the dark.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize, Encode, Decode)]
#[serde(deny_unknown_fields)]
pub struct Breach {
    /// Meters along the lap from the start line where the wall stops.
    pub at: f32,
    /// How long the stretch without wall is, in meters.
    pub length: f32,
    /// Which wall is missing, looking along the driving direction.
    pub side: Side,
}

impl Breach {
    /// Whether the wall on the side of `lateral` (positive on the left) is missing `distance`
    /// meters along a lap `length` meters round.
    pub fn covers(&self, distance: f32, lateral: f32, length: f32) -> bool {
        (lateral > 0.0) == (self.side == Side::Left)
            && (distance - self.at).rem_euclid(length) < self.length
    }

    fn validate(&self, length: f32) -> Result<(), &'static str> {
        if !(self.at.is_finite() && (0.0..length).contains(&self.at)) {
            return Err("the distance along the track must be between zero and its length");
        }
        if !(self.length.is_finite() && self.length >= 4.0 && self.length < length) {
            return Err("the length must be at least 4 meters and shorter than the lap");
        }
        Ok(())
    }
}

/// A speed pad: a patch of road, glowing chevrons on it, that boosts any car driving over it as a
/// drift's release does, to the boost's top speed (see `pad_boost` in the car tuning).
///
/// Placed like a [`Narrows`], by its distance along the lap, and across the road by its offset
/// from the centerline, so it keeps its place when the road around it is redrawn.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize, Encode, Decode)]
#[serde(deny_unknown_fields)]
pub struct Pad {
    /// Meters along the lap from the start line where the pad begins.
    pub at: f32,
    /// How far from the centerline its middle is, in meters, positive to the left.
    #[serde(default)]
    pub lateral: f32,
    /// How long it is along the road, and how wide across it, in meters.
    #[serde(default = "pad_length")]
    pub length: f32,
    #[serde(default = "pad_width")]
    pub width: f32,
}

const fn pad_length() -> f32 {
    10.0
}

const fn pad_width() -> f32 {
    6.0
}

impl Pad {
    /// Whether a car `distance` meters along a lap `length` meters round and `lateral` meters
    /// from the centerline is on the pad.
    pub fn covers(&self, distance: f32, lateral: f32, length: f32) -> bool {
        (distance - self.at).rem_euclid(length) <= self.length
            && (lateral - self.lateral).abs() <= self.width / 2.0
    }

    /// Checks a pad against a lap `length` meters round: it must lie on the lap and on the road,
    /// whose half width there is `half_width`.
    fn validate(&self, length: f32, half_width: f32) -> Result<(), &'static str> {
        if !(self.at.is_finite() && (0.0..length).contains(&self.at)) {
            return Err("the distance along the track must be between zero and its length");
        }
        if !(self.length.is_finite() && self.length > 0.0 && self.length <= 60.0) {
            return Err("the length must be a number of meters above zero and at most 60");
        }
        if !(self.width.is_finite() && self.width > 0.0) {
            return Err("the width must be a positive number of meters");
        }
        if !(self.lateral.is_finite() && self.lateral.abs() + self.width / 2.0 <= half_width) {
            return Err("the pad must lie on the road, between its walls");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize, Encode, Decode)]
#[serde(deny_unknown_fields)]
pub enum Segment {
    Straight {
        length: f32,
    },
    /// Turns by `angle` degrees, positive to the left, along an arc of `radius` meters.
    ///
    /// With a `transition` (meters), the curvature ramps up linearly before the arc and back down
    /// after it, along clothoids. Steering into the turn is then progressive instead of sudden.
    /// The transitions take part of the angle, so the whole turn still turns by `angle`.
    ///
    /// With a `banking` (degrees), the road curves up toward the outside of the turn: flat at the
    /// inner edge, rising ever more steeply toward the outer edge, where its slope reaches
    /// `banking`. It rises along the entry transition and settles back along the exit one, so a
    /// banked turn needs a transition.
    Turn {
        angle: f32,
        radius: f32,
        #[serde(default)]
        transition: f32,
        #[serde(default)]
        banking: f32,
    },
}

impl Segment {
    /// How long the centerline of this segment is, in meters: a straight's length, a turn's arc and
    /// its two transitions together (which cover the angle `transition / radius` between them, so
    /// the arc is `transition` shorter than a plain turn of that angle and the whole `transition`
    /// longer).
    pub fn length(&self) -> f32 {
        match *self {
            Segment::Straight { length } => length,
            Segment::Turn {
                angle,
                radius,
                transition,
                ..
            } => angle.abs().to_radians() * radius + transition,
        }
    }
}

/// One height of the relief: the centerline passes `height` meters above the ground, `at` meters
/// along the lap.
///
/// Like a [`Narrows`], a height is placed by its distance along the lap rather than on a segment,
/// so it keeps its place when the road around it is redrawn. The road passes through every height
/// the file gives, and between two of them it follows a cubic whose slope at each height is the
/// slope of the parabola through that height and its two neighbors: the grade never jumps, and the
/// road crests near a height above both its neighbors and bottoms out near one below them. The
/// curve runs on from the last height round to the first, so the relief of a lap closes on itself.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize, Encode, Decode)]
#[serde(deny_unknown_fields)]
pub struct Elevation {
    /// Meters along the lap from the start line.
    pub at: f32,
    /// Height of the centerline there, in meters.
    pub height: f32,
}

impl Elevation {
    /// Checks a height against a lap `length` meters round.
    fn validate(&self, length: f32) -> Result<(), &'static str> {
        if !(self.at.is_finite() && (0.0..length).contains(&self.at)) {
            return Err("the distance along the track must be between zero and its length");
        }
        if !self.height.is_finite() {
            return Err("the height must be a number of meters");
        }
        Ok(())
    }
}

/// The height of the centerline along the lap: the smooth curve through the heights of an
/// [`Elevation`] profile.
struct HeightProfile {
    /// Every height in order along the lap, with the grade the road has there.
    keys: Vec<HeightKey>,
    length: f64,
}

#[derive(Clone, Copy)]
struct HeightKey {
    at: f64,
    height: f64,
    /// Meters of height per meter along the lap.
    slope: f64,
}

impl HeightProfile {
    fn new(elevation: &[Elevation], length: f64) -> Result<Self, TrackError> {
        for (index, key) in elevation.iter().enumerate() {
            key.validate(length as f32)
                .map_err(|reason| TrackError::InvalidElevation { index, reason })?;
            if index > 0 && key.at <= elevation[index - 1].at {
                return Err(TrackError::InvalidElevation {
                    index,
                    reason: "the heights must be in order along the lap, each further along \
                             than the one before",
                });
            }
        }

        // Distance and height of the key `index` places into the list, which runs on round the lap
        // past either end: before the first key comes the last one, a lap earlier.
        let count = elevation.len() as isize;
        let key = |index: isize| {
            let laps = index.div_euclid(count) as f64;
            let Elevation { at, height } = elevation[index.rem_euclid(count) as usize];
            (f64::from(at) + laps * length, f64::from(height))
        };
        let keys = (0..count)
            .map(|index| {
                let (before_at, before) = key(index - 1);
                let (at, height) = key(index);
                let (after_at, after) = key(index + 1);
                // The slope of the parabola through the three heights, at the middle one: the
                // grades on either side, each weighted by the length of the other stretch.
                let (behind, ahead) = (at - before_at, after_at - at);
                let slope = (ahead * (height - before) / behind
                    + behind * (after - height) / ahead)
                    / (behind + ahead);
                HeightKey { at, height, slope }
            })
            .collect();
        Ok(Self { keys, length })
    }

    /// Height of the centerline `distance` meters along the lap, in `[0, length)`.
    fn height_at(&self, distance: f64) -> f64 {
        let (Some(first), Some(last)) = (self.keys.first(), self.keys.last()) else {
            return 0.0;
        };
        // The stretch between the last height before `distance` and the next one, which may be
        // across the start line.
        let next = self.keys.partition_point(|key| key.at <= distance);
        let (from, to) = match next {
            0 => (
                HeightKey {
                    at: last.at - self.length,
                    ..*last
                },
                *first,
            ),
            next if next == self.keys.len() => (
                *last,
                HeightKey {
                    at: first.at + self.length,
                    ..*first
                },
            ),
            next => (self.keys[next - 1], self.keys[next]),
        };
        let span = to.at - from.at;
        let t = (distance - from.at) / span;
        // The cubic Hermite basis.
        let (t2, t3) = (t * t, t * t * t);
        from.height * (2.0 * t3 - 3.0 * t2 + 1.0)
            + from.slope * span * (t3 - 2.0 * t2 + t)
            + to.height * (3.0 * t2 - 2.0 * t3)
            + to.slope * span * (t3 - t2)
    }
}

/// A change of the road's width (since v1.0.0-rc10, the user's word: "Largeur par segment"): from
/// `at` meters along the lap the road is `width` meters wide, until the next change, the walls
/// moving out or in along a smoothstep over `blend` meters from `at`. The changes go round the lap:
/// the last holds past the line until the first. On a track with none, the road is
/// [`TrackDescription::width`] all round.
///
/// Placed by its distance along the lap, as a [`Narrows`] is, so it keeps its place when the road
/// around it is redrawn; the editor sets one at the start of a segment to give that segment its
/// width.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize, Encode, Decode)]
#[serde(deny_unknown_fields)]
pub struct Widening {
    /// Meters along the lap from the start line where the new width starts coming in.
    pub at: f32,
    /// Width from wall to wall from there, in meters.
    pub width: f32,
    /// How far the walls take to move to it, in meters.
    #[serde(default = "widening_blend")]
    pub blend: f32,
}

const fn widening_blend() -> f32 {
    30.0
}

/// The narrowest and the widest a road may be, in meters.
pub const MIN_WIDTH: f32 = 12.0;
pub const MAX_WIDTH: f32 = 120.0;

impl Widening {
    fn validate(&self, length: f32) -> Result<(), &'static str> {
        if !(self.at.is_finite() && (0.0..length).contains(&self.at)) {
            return Err("the distance along the track must be between zero and its length");
        }
        if !(self.width.is_finite() && (MIN_WIDTH..=MAX_WIDTH).contains(&self.width)) {
            return Err("the width must be between 12 and 120 meters");
        }
        if !(self.blend.is_finite() && self.blend >= 0.0 && self.blend < length / 2.0) {
            return Err("the blend must be zero or a positive number of meters, under half a lap");
        }
        Ok(())
    }
}

/// The road's width before any narrows, `distance` meters along a lap `length` meters round: the
/// track's width, or the last [`Widening`] reached, blending in from the one before it.
fn base_width_at(description: &TrackDescription, length: f32, distance: f32) -> f32 {
    let widths = &description.widths;
    if widths.is_empty() {
        return description.width;
    }
    let distance = distance.rem_euclid(length);
    // The last change at or before `distance`; before the first one, the last of the lap before,
    // which holds round past the line.
    let current = widths.partition_point(|change| change.at <= distance);
    let (index, along) = match current {
        0 => (
            widths.len() - 1,
            distance + length - widths[widths.len() - 1].at,
        ),
        current => (current - 1, distance - widths[current - 1].at),
    };
    let change = widths[index];
    let previous = widths[(index + widths.len() - 1) % widths.len()].width;
    if change.blend <= 0.0 || along >= change.blend {
        return change.width;
    }
    let share = along / change.blend;
    let smooth = share * share * (3.0 - 2.0 * share);
    previous + (change.width - previous) * smooth
}

/// A stretch where the road pinches in: the bottleneck of a circuit.
///
/// The centerline does not move. The road narrows evenly on both sides, from the full width of the
/// track down to [`Narrows::width`] and back, so the line through a bottleneck is the line the road
/// already took, with less room around it. That is what makes it a test: a drift that runs wide
/// finds a wall where a moment earlier there was tarmac.
///
/// A narrows is placed by its distance along the lap, the way a prop of the [`scenery`] is, rather
/// than on a segment: it keeps its place when the road around it is redrawn, and the editor to come
/// can drag one along the road.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize, Encode, Decode)]
#[serde(deny_unknown_fields)]
pub struct Narrows {
    /// Meters along the lap from the start line where the narrow stretch begins.
    pub at: f32,
    /// How far the road stays narrow, in meters.
    pub length: f32,
    /// Width from wall to wall along it, in meters.
    pub width: f32,
    /// How far the road takes to pinch in before the stretch, and to open out after it, in meters.
    #[serde(default = "narrows_blend")]
    pub blend: f32,
}

const fn narrows_blend() -> f32 {
    24.0
}

/// Narrower than this, in meters, and a bottleneck is a wall rather than a way through.
const MIN_NARROWS_WIDTH: f32 = 8.0;

impl Narrows {
    /// The width the road has `distance` meters along a lap `length` meters round, on a track
    /// `width` meters wide elsewhere.
    ///
    /// Within the stretch it is [`Narrows::width`]; on either side of it the walls move out over
    /// [`Narrows::blend`] meters, along the smoothstep the banking also uses, so the road has no
    /// crease where it starts pinching.
    fn width_at(&self, distance: f32, length: f32, width: f32) -> f32 {
        let along = (distance - self.at).rem_euclid(length);
        let share = if along <= self.length {
            0.0
        } else if along < self.length + self.blend {
            (along - self.length) / self.blend
        } else if along > length - self.blend {
            (length - along) / self.blend
        } else {
            1.0
        };
        let smooth = share * share * (3.0 - 2.0 * share);
        self.width + (width - self.width) * smooth
    }

    /// Checks a narrows against a track `length` meters round and `width` meters wide: it must lie
    /// on the lap, leave a way through, and have room for both its blends.
    fn validate(&self, length: f32, width: f32) -> Result<(), &'static str> {
        if !(self.at.is_finite() && (0.0..=length).contains(&self.at)) {
            return Err("the distance along the track must be between zero and its length");
        }
        if !(self.length.is_finite() && self.length > 0.0) {
            return Err("the length must be a positive number of meters");
        }
        if !(self.width.is_finite() && (MIN_NARROWS_WIDTH..=width).contains(&self.width)) {
            return Err(
                "the width must be at least 8 meters, and narrower than the track itself: \
                 a narrows pinches the road in, it never widens it",
            );
        }
        if !(self.blend.is_finite() && self.blend >= 0.0) {
            return Err("the blend must be zero or a positive number of meters");
        }
        if self.length + 2.0 * self.blend > length {
            return Err("the narrow stretch and its two blends are longer than the lap");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum TrackError {
    InvalidWidth,
    NoSegments,
    InvalidSegment {
        index: usize,
        reason: &'static str,
    },
    NotALoop {
        total_angle: f32,
    },
    NotClosed {
        gap: f32,
    },
    /// A height of the elevation profile cannot be placed as written.
    InvalidElevation {
        index: usize,
        reason: &'static str,
    },
    /// The relief climbs or dives at `grade` degrees `at` meters from the start line, steeper than
    /// a road may.
    TooSteep {
        at: f32,
        grade: f32,
    },
    /// A narrows cannot pinch the road as written.
    InvalidNarrows {
        index: usize,
        reason: &'static str,
    },
    /// A change of width cannot be placed as written.
    InvalidWidening {
        index: usize,
        reason: &'static str,
    },
    /// A speed pad cannot be placed as written.
    InvalidPad {
        index: usize,
        reason: &'static str,
    },
    /// A gap cannot be placed as written.
    InvalidGap {
        index: usize,
        reason: &'static str,
    },
    /// A breach cannot be placed as written.
    InvalidBreach {
        index: usize,
        reason: &'static str,
    },
    /// A checkpoint cannot be placed as written.
    InvalidCheckpoint {
        index: usize,
        reason: &'static str,
    },
    /// A prop of the scenery cannot be placed or built as written.
    InvalidProp {
        index: usize,
        reason: &'static str,
    },
    /// The road runs over itself without room between the two: at `at` meters from the start line,
    /// it crosses the road at `over` meters with only `clearance` meters between them, less than
    /// [`MIN_CLEARANCE`] (a crossing at the same height being a negative or nil clearance).
    Overlaps {
        at: f32,
        over: f32,
        clearance: f32,
    },
}

impl fmt::Display for TrackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidWidth => write!(f, "the width must be a positive number"),
            Self::NoSegments => write!(f, "the track has no segments"),
            Self::InvalidSegment { index, reason } => write!(f, "segment {index}: {reason}"),
            Self::InvalidElevation { index, reason } => write!(f, "elevation {index}: {reason}"),
            Self::TooSteep { at, grade } => write!(
                f,
                "the road at {at:.0} m from the start line climbs or dives at {grade:.1} degrees, \
                 steeper than the {MAX_GRADE} a road may"
            ),
            Self::InvalidNarrows { index, reason } => write!(f, "narrows {index}: {reason}"),
            Self::InvalidWidening { index, reason } => write!(f, "width {index}: {reason}"),
            Self::InvalidPad { index, reason } => write!(f, "pad {index}: {reason}"),
            Self::InvalidGap { index, reason } => write!(f, "gap {index}: {reason}"),
            Self::InvalidBreach { index, reason } => write!(f, "breach {index}: {reason}"),
            Self::InvalidCheckpoint { index, reason } => {
                write!(f, "checkpoint {index}: {reason}")
            }
            Self::InvalidProp { index, reason } => write!(f, "prop {index}: {reason}"),
            Self::NotALoop { total_angle } => write!(
                f,
                "the turn angles add up to {total_angle} degrees instead of 360 or -360"
            ),
            Self::NotClosed { gap } => write!(
                f,
                "the centerline ends {gap:.2} m away from where it starts \
                 (tolerance: {CLOSURE_TOLERANCE} m)"
            ),
            Self::Overlaps {
                at,
                over,
                clearance,
            } => write!(
                f,
                "the road at {at:.0} m from the start line crosses the road at {over:.0} m with \
                 {clearance:.1} m between them: one must pass at least {MIN_CLEARANCE} m over the \
                 other"
            ),
        }
    }
}

impl Error for TrackError {}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackPoint {
    pub position: Vec2,
    /// Unit tangent, in the driving direction.
    pub direction: Vec2,
    /// How sharply the centerline turns here, in radians per meter (one over the radius), positive
    /// to the left.
    pub curvature: f32,
    /// Height of the relief here, in meters above the ground (see [`Elevation`]): the height of
    /// the whole road across where it lies flat, and of its lower edge where it is banked, the
    /// banking raising the rest of the road from there.
    pub height: f32,
    /// Slope of the road at its raised edge, as a ratio (`tan` of the banking angle). Positive when
    /// the left edge is the raised one, negative for the right edge, zero on flat road.
    pub bank: f32,
    /// Half the width of the road here, in meters: the track's own half width, pinched in by any
    /// [`Narrows`] (see [`Track::half_width_at`]).
    pub half_width: f32,
}

/// The road surface under a position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surface {
    /// Height above the ground, in meters: the relief and the banking together.
    pub height: f32,
    /// How much the height grows per meter along `x` and along `y`: it points uphill.
    pub gradient: Vec2,
}

/// Where a position lies relative to the centerline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackProjection {
    /// Distance along the centerline from the start line, in `[0, length)`.
    pub distance: f32,
    /// Distance from the centerline, positive on the left.
    pub lateral: f32,
    /// Closest point of the centerline.
    pub closest: Vec2,
}

#[derive(Debug, Clone)]
pub struct Track {
    name: String,
    half_width: f32,
    narrowest_half_width: f32,
    length: f32,
    spacing: f32,
    /// A closed loop: the point after the last one is the first one.
    points: Vec<TrackPoint>,
    pads: Vec<Pad>,
    gaps: Vec<Gap>,
    /// Meters along the lap of every gate, the start line first.
    gates: Vec<f32>,
    breaches: Vec<Breach>,
    /// The lowest the road ever lies, in meters.
    lowest: f32,
    /// Where every piece of the centerline lies on the plane, to find the road near a position
    /// without looking at every piece.
    grid: Grid,
}

impl Track {
    pub fn build(description: &TrackDescription) -> Result<Self, TrackError> {
        let profile = CurvatureProfile::new(description)?;
        let length = profile.length();
        for (index, widening) in description.widths.iter().enumerate() {
            let invalid = |reason| TrackError::InvalidWidening { index, reason };
            widening.validate(length as f32).map_err(invalid)?;
            if index > 0 && widening.at <= description.widths[index - 1].at {
                return Err(invalid(
                    "the widths must be in order along the lap, each further along than the one \n                     before",
                ));
            }
        }
        let widest = description
            .widths
            .iter()
            .map(|widening| widening.width)
            .fold(description.width, f32::max);
        for (index, narrows) in description.narrows.iter().enumerate() {
            narrows
                .validate(length as f32, widest)
                .map_err(|reason| TrackError::InvalidNarrows { index, reason })?;
        }
        let heights = HeightProfile::new(&description.elevation, length)?;
        let count = (length / MAX_POINT_SPACING).ceil() as usize;
        let spacing = length / count as f64;
        let step = spacing / SUBSTEPS as f64;

        let mut positions = Vec::with_capacity(count);
        let mut headings = Vec::with_capacity(count);
        let mut position = DVec2::ZERO;
        let mut heading = 0.0;
        for index in 0..count {
            positions.push(position);
            headings.push(heading);
            for substep in 0..SUBSTEPS {
                let start = (index * SUBSTEPS + substep) as f64 * step;
                profile.advance(&mut position, &mut heading, start, start + step);
            }
        }

        let gap = position;
        if gap.length() > CLOSURE_TOLERANCE {
            return Err(TrackError::NotClosed {
                gap: gap.length() as f32,
            });
        }
        let points: Vec<TrackPoint> = positions
            .iter()
            .zip(&headings)
            .enumerate()
            .map(|(index, (position, heading))| {
                let correction = gap * (index as f64 / count as f64);
                let distance = index as f64 * spacing;
                TrackPoint {
                    position: (*position - correction).as_vec2(),
                    direction: Vec2::from_angle(*heading as f32),
                    curvature: profile.curvature_at(distance) as f32,
                    height: heights.height_at(distance) as f32,
                    bank: profile.bank_at(distance) as f32,
                    half_width: width_at(description, length as f32, distance as f32) / 2.0,
                }
            })
            .collect();
        let (at, grade) = steepest_grade(&points, spacing as f32);
        if grade > MAX_GRADE {
            return Err(TrackError::TooSteep { at, grade });
        }
        if let Some((at, over, clearance)) = find_overlap(&points, spacing as f32) {
            return Err(TrackError::Overlaps {
                at,
                over,
                clearance,
            });
        }
        for (index, pad) in description.pads.iter().enumerate() {
            let half_width = width_at(description, length as f32, pad.at) / 2.0;
            pad.validate(length as f32, half_width)
                .map_err(|reason| TrackError::InvalidPad { index, reason })?;
        }
        let lap = length as f32;
        for (index, gap) in description.gaps.iter().enumerate() {
            gap.validate(lap)
                .map_err(|reason| TrackError::InvalidGap { index, reason })?;
        }
        for (index, pad) in description.pads.iter().enumerate() {
            if description
                .gaps
                .iter()
                .any(|gap| gap.covers(pad.at, lap) || gap.covers(pad.at + pad.length, lap))
            {
                return Err(TrackError::InvalidPad {
                    index,
                    reason: "a pad cannot lie over a gap",
                });
            }
        }
        let mut previous = 0.0;
        for (index, &at) in description.checkpoints.iter().enumerate() {
            let invalid = |reason| TrackError::InvalidCheckpoint { index, reason };
            if !(at.is_finite() && (0.0..lap).contains(&at)) {
                return Err(invalid(
                    "the distance along the track must be between zero and its length",
                ));
            }
            if at - previous < MIN_GATE_SPACING || lap - at < MIN_GATE_SPACING {
                return Err(invalid(
                    "checkpoints must be in order along the lap, 40 m from each other and the line",
                ));
            }
            if description
                .gaps
                .iter()
                .any(|gap| (gap.at - at).rem_euclid(lap) < CHECKPOINT_RUN_UP || gap.covers(at, lap))
            {
                return Err(invalid(
                    "a checkpoint cannot lie in a gap, nor less than 40 m before one",
                ));
            }
            previous = at;
        }
        for (index, breach) in description.breaches.iter().enumerate() {
            breach
                .validate(lap)
                .map_err(|reason| TrackError::InvalidBreach { index, reason })?;
        }
        for (index, prop) in description.scenery.iter().enumerate() {
            prop.validate(length as f32)
                .map_err(|reason| TrackError::InvalidProp { index, reason })?;
        }

        let lowest = points
            .iter()
            .map(|point| point.height)
            .fold(f32::INFINITY, f32::min);
        let narrowest_half_width = points
            .iter()
            .map(|point| point.half_width)
            .fold(f32::INFINITY, f32::min);

        Ok(Self {
            name: description.name.clone(),
            half_width: points
                .iter()
                .map(|point| point.half_width)
                .fold(0.0, f32::max),
            narrowest_half_width,
            length: length as f32,
            spacing: spacing as f32,
            grid: Grid::new(&points),
            points,
            pads: description.pads.clone(),
            gaps: description.gaps.clone(),
            breaches: description.breaches.clone(),
            lowest,
            gates: std::iter::once(0.0)
                .chain(description.checkpoints.iter().copied())
                .collect(),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The speed pads, in the order the file gives them.
    pub fn pads(&self) -> &[Pad] {
        &self.pads
    }

    /// The gaps in the road, in the order the file gives them.
    pub fn gaps(&self) -> &[Gap] {
        &self.gaps
    }

    /// Whether the road is missing `distance` meters along the lap.
    pub fn in_gap(&self, distance: f32) -> bool {
        self.gaps
            .iter()
            .any(|gap| gap.covers(distance, self.length))
    }

    /// The stretches where a wall is missing, in the order the file gives them.
    pub fn breaches(&self) -> &[Breach] {
        &self.breaches
    }

    /// Whether the wall on the side of `lateral` (positive on the left) is missing `distance`
    /// meters along the lap.
    pub fn breached(&self, distance: f32, lateral: f32) -> bool {
        self.breaches
            .iter()
            .any(|breach| breach.covers(distance, lateral, self.length))
    }

    /// The lowest the road ever lies, in meters: under it there is nothing to land on.
    pub fn lowest(&self) -> f32 {
        self.lowest
    }

    /// Whether `projection` lies between the walls, over the road or over a gap in it.
    pub fn within_walls(&self, projection: &TrackProjection) -> bool {
        projection.lateral.abs() <= self.half_width_at(projection.distance)
    }

    /// Whether there is road under `projection`: between the walls, and not over a gap.
    pub fn over_road(&self, projection: &TrackProjection) -> bool {
        self.within_walls(projection) && !self.in_gap(projection.distance)
    }

    /// The height that heights are measured from at `projection`: the road's, and beside the
    /// road the height of its nearest edge.
    pub fn height_at(&self, projection: &TrackProjection) -> f32 {
        self.height_beside(&self.point_at(projection.distance), projection.lateral)
    }

    /// Whether a car whose last gate is `checkpoint` is where its lap has it, `distance` meters
    /// along the lap: between that gate and the next, or a little way behind it. Further on, it
    /// has missed a gate; further back, it has gone the wrong way.
    pub fn on_course(&self, checkpoint: u8, distance: f32) -> bool {
        let last = usize::from(checkpoint).min(self.gates.len() - 1);
        let next = (last + 1) % self.gates.len();
        let span = match (self.gates[next] - self.gates[last]).rem_euclid(self.length) {
            span if span > 0.0 => span,
            _ => self.length,
        };
        let ahead = (distance - self.gates[last]).rem_euclid(self.length);
        ahead <= span || ahead >= self.length - BEHIND_GATE.min(self.length / 4.0)
    }

    /// Meters along the lap of every gate a lap passes, in order: the start line, at 0, then each
    /// checkpoint.
    pub fn gates(&self) -> &[f32] {
        &self.gates
    }

    /// Whether a car at `projection` is on a speed pad.
    pub fn on_pad(&self, projection: &TrackProjection) -> bool {
        self.pads
            .iter()
            .any(|pad| pad.covers(projection.distance, projection.lateral, self.length))
    }

    /// Half the width of the road where nothing narrows it: the widest it ever is.
    pub fn half_width(&self) -> f32 {
        self.half_width
    }

    /// Half the width of the road at its tightest bottleneck, which is what a car has to fit
    /// through to get round.
    pub fn narrowest_half_width(&self) -> f32 {
        self.narrowest_half_width
    }

    /// Half the width of the road `distance` meters from the start line. Any distance works, the
    /// loop wraps.
    pub fn half_width_at(&self, distance: f32) -> f32 {
        self.point_at(distance).half_width
    }

    /// Length of the centerline, in meters.
    pub fn length(&self) -> f32 {
        self.length
    }

    /// Evenly spaced centerline points; the first one is on the start line.
    pub fn points(&self) -> &[TrackPoint] {
        &self.points
    }

    /// Distance along the centerline between two consecutive [`Track::points`].
    pub fn spacing(&self) -> f32 {
        self.spacing
    }

    /// Centerline point at `distance` from the start line. Any distance works, the loop wraps.
    pub fn point_at(&self, distance: f32) -> TrackPoint {
        let position = distance.rem_euclid(self.length) / self.spacing;
        let index = (position as usize).min(self.points.len() - 1);
        let t = position - index as f32;
        let a = self.points[index];
        let b = self.points[(index + 1) % self.points.len()];
        TrackPoint {
            position: a.position.lerp(b.position, t),
            direction: a.direction.lerp(b.direction, t).normalize_or_zero(),
            curvature: a.curvature + (b.curvature - a.curvature) * t,
            height: a.height + (b.height - a.height) * t,
            bank: a.bank + (b.bank - a.bank) * t,
            half_width: a.half_width + (b.half_width - a.half_width) * t,
        }
    }

    /// Height of the road `lateral` meters beside a centerline point, positive on the left.
    ///
    /// It is the height of the relief, raised by the banking. The cross-section is a parabola: flat
    /// at the lower edge, and steepest at the raised edge, where the slope is `point.bank`. Beyond
    /// the edges it continues flat and at the edge height.
    pub fn height_beside(&self, point: &TrackPoint, lateral: f32) -> f32 {
        let (rise, share) = self.cross_section(point, lateral);
        point.height + rise * share * share
    }

    /// The surface under a position: its height and uphill direction.
    pub fn surface(&self, position: Vec2) -> Surface {
        self.surface_at(&self.project(position))
    }

    /// The surface under a car at `position` following the road `road` meters along the lap (see
    /// [`Track::project_near`]): where the road crosses itself, the one it is on.
    pub fn surface_near(&self, position: Vec2, road: Option<f32>) -> Surface {
        self.surface_at(&self.project_near(position, road))
    }

    /// The surface at an already computed projection, to avoid projecting twice.
    pub fn surface_at(&self, projection: &TrackProjection) -> Surface {
        let (distance, lateral) = (projection.distance, projection.lateral);
        let point = self.point_at(distance);
        let (rise, share) = self.cross_section(&point, lateral);
        // Across the road: d(rise × share²) / d(lateral), where share grows by 1 / (2 half widths)
        // per meter toward the raised edge.
        let across = if (0.0..1.0).contains(&share) {
            rise * share * point.bank.signum() / point.half_width
        } else {
            0.0
        };
        // Along the road: how much higher the road stands a step ahead than a step behind, as far
        // from the centerline as the position, which takes in the relief and the banking rising
        // along the transitions together. A step along the centerline is shorter than that on the
        // inside of a turn and longer on the outside, by the ratio of the two radii, so the inside
        // of a turn climbs more steeply. The ratio is kept from reaching zero past the inner edge
        // of a turn as tight as the road allows.
        let rise_along = self.height_beside(&self.point_at(distance + ALONG_STEP), lateral)
            - self.height_beside(&self.point_at(distance - ALONG_STEP), lateral);
        let stretch = (1.0 - point.curvature * lateral).max(0.1);
        let along = rise_along / (2.0 * ALONG_STEP * stretch);
        Surface {
            height: point.height + rise * share * share,
            gradient: point.direction * along + point.direction.perp() * across,
        }
    }

    /// Height of the raised edge above the lower one, and how far `lateral` is from the lower edge
    /// toward the raised one, from 0 to 1.
    ///
    /// The cross-section is measured from the road as it is here: where a bottleneck pinches the
    /// walls in, the banking keeps its slope, so the raised edge stands lower than it would on the
    /// full width.
    fn cross_section(&self, point: &TrackPoint, lateral: f32) -> (f32, f32) {
        // With the parabola `rise × share²`, the slope at the raised edge is `2 rise / width`.
        let rise = point.half_width * point.bank.abs();
        let toward_raised = lateral * point.bank.signum() / point.half_width;
        (rise, ((toward_raised + 1.0) / 2.0).clamp(0.0, 1.0))
    }

    pub fn project(&self, position: Vec2) -> TrackProjection {
        // The pieces listed where the position lies are the only ones that can be nearest, as
        // long as one of them is nearer than any piece's reach (see `Grid`).
        if let Some((index, (squared, t))) = self.nearest_listed(position)
            && squared <= self.grid.shortest_reach * self.grid.shortest_reach
        {
            return self.projection_on(index, t, position);
        }
        let (index, t) = (0..self.points.len())
            .map(|index| (index, self.piece_nearest(index, position)))
            .min_by(|x, y| x.1.0.total_cmp(&y.1.0))
            .map(|(index, (_, t))| (index, t))
            .expect("a track always has points");
        self.projection_on(index, t, position)
    }

    /// How near `position` comes to the piece of centerline from point `index` to the next,
    /// squared, and how far along the piece the nearest point is, from 0 to 1.
    fn piece_nearest(&self, index: usize, position: Vec2) -> (f32, f32) {
        let (a, b) = (
            self.points[index].position,
            self.points[(index + 1) % self.points.len()].position,
        );
        let t = segment_parameter(position, a, b);
        (position.distance_squared(a.lerp(b, t)), t)
    }

    /// The nearest of the pieces the grid lists where `position` lies, if any.
    fn nearest_listed(&self, position: Vec2) -> Option<(usize, (f32, f32))> {
        self.grid
            .cell(position)?
            .iter()
            .map(|&index| (index as usize, self.piece_nearest(index as usize, position)))
            .min_by(|x, y| x.1.0.total_cmp(&y.1.0))
    }

    /// Where `position` lies relative to the part of the road a car there follows: the one near
    /// `road` meters along the lap, when the car knows where it is, else the nearest (since
    /// v1.0.0-rc10, when the road may pass over itself; docs/tracks.md#crossings).
    ///
    /// Every stretch of road near enough to `position` to be the one under a car is a candidate
    /// ([`Track::candidates`]); the one nearest `road` along the lap is taken, so a car driving
    /// under a bridge stays on its road, whatever runs over it.
    pub fn project_near(&self, position: Vec2, road: Option<f32>) -> TrackProjection {
        let Some(road) = road else {
            return self.project(position);
        };
        self.candidates(position)
            .into_iter()
            .min_by(|a, b| {
                let along = |projection: &TrackProjection| {
                    wrapped_gap(projection.distance - road, self.length)
                };
                along(a).total_cmp(&along(b))
            })
            .unwrap_or_else(|| self.project(position))
    }

    /// The road a car in the air at `position`, `height` meters above the ground, comes down on:
    /// the highest stretch under it that it is over, between its walls, as long as the car was
    /// above it a moment before (`before`, its height then), so a car rising under a bridge does
    /// not go through the deck. Over none, the road it was following (`road`).
    pub fn project_landing(
        &self,
        position: Vec2,
        height: f32,
        before: f32,
        road: Option<f32>,
    ) -> TrackProjection {
        let ceiling = height.min(before) + LANDING_TOLERANCE;
        self.candidates(position)
            .into_iter()
            .filter(|projection| self.within_walls(projection))
            .map(|projection| (self.height_at(&projection), projection))
            .filter(|(surface, _)| *surface <= ceiling)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, projection)| projection)
            .unwrap_or_else(|| self.project_near(position, road))
    }

    /// Every stretch of road a car at `position` could be on: the nearest point of each part of the
    /// centerline that comes within [`CANDIDATE_REACH`] of the road's edge, and the nearest point
    /// of all. One on a road that never passes near itself; two or more where it crosses itself or
    /// doubles back close by.
    pub fn candidates(&self, position: Vec2) -> Vec<TrackProjection> {
        let count = self.points.len();
        let shortest = self.grid.shortest_reach;
        // A piece within its reach of the position is listed in its cell, and so is the nearest
        // of all when one listed is nearer than any piece's reach (see `Grid`): the pieces listed
        // are then the only ones to look at, with their neighbours along the lap.
        let listed = match self.nearest_listed(position) {
            Some((nearest, (squared, _))) if squared <= shortest * shortest => {
                self.grid.cell(position).map(|listed| (nearest, listed))
            }
            _ => None,
        };
        let mut out = Vec::with_capacity(2);
        let mut consider = |index: usize, nearest: usize, here: (f32, f32)| {
            let reach = self.points[index].half_width + CANDIDATE_REACH;
            if index != nearest && here.0 > reach * reach {
                return;
            }
            let before = self.piece_nearest((index + count - 1) % count, position).0;
            let after = self.piece_nearest((index + 1) % count, position).0;
            let local = here.0 <= before && here.0 < after;
            if index == nearest || local {
                out.push(self.projection_on(index, here.1, position));
            }
        };
        match listed {
            Some((nearest, listed)) => {
                for &index in listed {
                    let index = index as usize;
                    consider(index, nearest, self.piece_nearest(index, position));
                }
            }
            None => {
                let all: Vec<(f32, f32)> = (0..count)
                    .map(|index| self.piece_nearest(index, position))
                    .collect();
                let nearest = (0..count)
                    .min_by(|&a, &b| all[a].0.total_cmp(&all[b].0))
                    .expect("a track always has points");
                for (index, here) in all.into_iter().enumerate() {
                    consider(index, nearest, here);
                }
            }
        }
        out
    }

    /// The projection of `position` on the centerline piece from point `index` to the next, `t`
    /// of the way along it.
    fn projection_on(&self, index: usize, t: f32, position: Vec2) -> TrackProjection {
        let count = self.points.len();
        let (a, b) = (
            self.points[index].position,
            self.points[(index + 1) % count].position,
        );
        let closest = a.lerp(b, t);
        let offset = position - closest;
        let side = if offset.dot((b - a).perp()) < 0.0 {
            -1.0
        } else {
            1.0
        };
        TrackProjection {
            distance: ((index as f32 + t) * self.spacing).rem_euclid(self.length),
            lateral: side * offset.length(),
            closest,
        }
    }

    /// Position and heading of a starting grid slot. Any slot index works, further ones are further
    /// back.
    /// Meters along the lap of a starting grid slot: behind the line, so most of a lap round.
    pub fn grid_distance(&self, slot: usize) -> f32 {
        (-(GRID_FIRST_SLOT + slot as f32 * GRID_SLOT_SPACING)).rem_euclid(self.length)
    }

    pub fn grid_slot(&self, slot: usize) -> (Vec2, f32) {
        let point = self.point_at(self.grid_distance(slot));
        let side = if slot % 2 == 0 { 1.0 } else { -1.0 };
        let lateral = side * GRID_LATERAL_SHARE * point.half_width;
        (
            point.position + point.direction.perp() * lateral,
            point.direction.to_angle(),
        )
    }
}

/// The side of a cell of [`Grid`], in meters.
const GRID_CELL: f32 = 32.0;

/// The pieces of a track's centerline sorted by where they lie on the plane (since v1.0.0-rc13), so
/// finding the road near a car looks at the pieces around it rather than at the whole lap: a race
/// of sixteen cars on a lap of 5 km spent 11 ms a tick projecting them before it.
///
/// The plane is cut into square cells, and every cell lists, in order along the lap, the pieces
/// that come within their reach (half the road's width there and [`CANDIDATE_REACH`]) of some
/// point of it. So a piece within its reach of a position is listed in the position's cell; and a
/// piece listed nearer than the shortest reach of all is nearer than any piece not listed, which is
/// further than its own reach.
#[derive(Debug, Clone)]
struct Grid {
    origin: Vec2,
    columns: usize,
    rows: usize,
    cells: Vec<Vec<u32>>,
    shortest_reach: f32,
}

impl Grid {
    fn new(points: &[TrackPoint]) -> Self {
        let count = points.len();
        let reach = |index: usize| points[index].half_width + CANDIDATE_REACH;
        let bounds = |index: usize| {
            let (a, b) = (points[index].position, points[(index + 1) % count].position);
            let reach = Vec2::splat(reach(index));
            (a.min(b) - reach, a.max(b) + reach)
        };
        let (low, high) = (0..count).map(bounds).fold(
            (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
            |(low, high), (from, to)| (low.min(from), high.max(to)),
        );
        let size = ((high - low) / GRID_CELL).ceil().max(Vec2::ONE);
        let (columns, rows) = (size.x as usize, size.y as usize);
        let mut grid = Self {
            origin: low,
            columns,
            rows,
            cells: vec![Vec::new(); columns * rows],
            shortest_reach: (0..count).map(reach).fold(f32::INFINITY, f32::min),
        };
        for index in 0..count {
            let (from, to) = bounds(index);
            let (first, last) = (grid.coordinates(from), grid.coordinates(to));
            for row in first.1..=last.1 {
                for column in first.0..=last.0 {
                    grid.cells[row * columns + column].push(index as u32);
                }
            }
        }
        grid
    }

    /// The column and row of the cell holding `position`, kept within the grid.
    fn coordinates(&self, position: Vec2) -> (usize, usize) {
        let cell = ((position - self.origin) / GRID_CELL).max(Vec2::ZERO);
        (
            (cell.x as usize).min(self.columns - 1),
            (cell.y as usize).min(self.rows - 1),
        )
    }

    /// The pieces listed where `position` lies; none outside the grid, so far from the road that
    /// every piece must be looked at.
    fn cell(&self, position: Vec2) -> Option<&[u32]> {
        let cell = (position - self.origin) / GRID_CELL;
        if !(cell.x >= 0.0 && cell.y >= 0.0) {
            return None;
        }
        let (column, row) = (cell.x as usize, cell.y as usize);
        (column < self.columns && row < self.rows)
            .then(|| self.cells[row * self.columns + column].as_slice())
    }
}

/// The width of the road `distance` meters along a track `length` meters round: its width there
/// ([`base_width_at`]), pinched in by whichever narrows reaches furthest in here.
fn width_at(description: &TrackDescription, length: f32, distance: f32) -> f32 {
    let base = base_width_at(description, length, distance);
    description.narrows.iter().fold(base, |width, narrows| {
        width.min(narrows.width_at(distance, length, base))
    })
}

/// Where a closed centerline of evenly spaced `points` climbs or dives most steeply: the distance
/// along the loop where the steepest stretch between two points begins, and its grade in degrees.
fn steepest_grade(points: &[TrackPoint], spacing: f32) -> (f32, f32) {
    let rises = points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(point, next)| (next.height - point.height).abs());
    let (index, rise) = rises
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .expect("a track always has points");
    (index as f32 * spacing, (rise / spacing).atan().to_degrees())
}

/// Where a closed centerline of evenly spaced `points` brings its road over itself without room
/// between the two: two points nearer than their half widths together, although far enough apart
/// along the loop that no allowed turn brings them that close, and with less than
/// [`MIN_CLEARANCE`] between the top of the lower road (its raised edge, where it is banked) and
/// the higher one. Returns their distances along the loop and the clearance there.
///
/// The tightest turn allowed has a radius of half the width, and half a turn of it, `π × width / 2`
/// long, brings the centerline back exactly a width apart. Tighter spots cannot be turns.
fn find_overlap(points: &[TrackPoint], spacing: f32) -> Option<(f32, f32, f32)> {
    let length = points.len() as f32 * spacing;
    let widest = points
        .iter()
        .map(|point| point.half_width)
        .fold(0.0, f32::max);
    let far_along = std::f32::consts::PI * widest;
    for (i, a) in points.iter().enumerate() {
        for (j, b) in points.iter().enumerate().skip(i + 1) {
            let along = (j - i) as f32 * spacing;
            let reach = a.half_width + b.half_width;
            if along.min(length - along) <= far_along
                || a.position.distance_squared(b.position) >= reach * reach
            {
                continue;
            }
            let (low, high) = if a.height <= b.height { (a, b) } else { (b, a) };
            let clearance = high.height - (low.height + low.half_width * low.bank.abs());
            if clearance < MIN_CLEARANCE {
                return Some((i as f32 * spacing, j as f32 * spacing, clearance));
            }
        }
    }
    None
}

/// How far apart two places `delta` meters apart along a loop `length` meters round are, whichever
/// way round is shorter.
fn wrapped_gap(delta: f32, length: f32) -> f32 {
    let delta = delta.rem_euclid(length);
    delta.min(length - delta)
}

/// Parameter in `[0, 1]` of the point of segment `ab` closest to `position`.
fn segment_parameter(position: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let length_squared = ab.length_squared();
    if length_squared == 0.0 {
        return 0.0;
    }
    ((position - a).dot(ab) / length_squared).clamp(0.0, 1.0)
}

/// The centerline as pieces of linearly varying curvature (1 / radius, positive to the left), each
/// with the banking it starts and ends with.
struct CurvatureProfile {
    pieces: Vec<Piece>,
    /// Distance at which each piece starts.
    starts: Vec<f64>,
}

#[derive(Clone, Copy)]
struct Piece {
    length: f64,
    start_curvature: f64,
    end_curvature: f64,
    /// Signed slope at the raised edge, as in [`TrackPoint::bank`].
    start_bank: f64,
    end_bank: f64,
}

impl CurvatureProfile {
    fn new(description: &TrackDescription) -> Result<Self, TrackError> {
        let (profile, total_angle) = Self::open(description)?;
        if (total_angle.abs() - 360.0).abs() > ANGLE_TOLERANCE {
            return Err(TrackError::NotALoop { total_angle });
        }
        Ok(profile)
    }

    /// The profile of the segments whether or not they close a loop, and the angle they turn
    /// through in all, in degrees: what an editor draws while a circuit is still open.
    fn open(description: &TrackDescription) -> Result<(Self, f32), TrackError> {
        if !(description.width.is_finite() && description.width > 0.0) {
            return Err(TrackError::InvalidWidth);
        }
        if description.segments.is_empty() {
            return Err(TrackError::NoSegments);
        }

        let half_width = description.width / 2.0;
        let mut pieces = Vec::new();
        let mut total_angle = 0.0;
        for (index, segment) in description.segments.iter().enumerate() {
            let invalid = |reason| TrackError::InvalidSegment { index, reason };
            match *segment {
                Segment::Straight { length } => {
                    if !(length.is_finite() && length > 0.0) {
                        return Err(invalid("the length must be a positive number"));
                    }
                    pieces.push(Piece::flat(length.into(), 0.0, 0.0));
                }
                Segment::Turn {
                    angle,
                    radius,
                    transition,
                    banking,
                } => {
                    if !(angle.is_finite() && angle != 0.0) {
                        return Err(invalid("the angle must be a non-zero number"));
                    }
                    if !(radius.is_finite() && radius > half_width) {
                        return Err(invalid(
                            "the radius must be larger than half the track width, \
                             or the inner edge folds over itself",
                        ));
                    }
                    if !(transition.is_finite() && transition >= 0.0) {
                        return Err(invalid("the transition must be zero or a positive number"));
                    }
                    if !(banking.is_finite() && (0.0..=MAX_BANKING).contains(&banking)) {
                        return Err(invalid("the banking must be between 0 and 60 degrees"));
                    }
                    if banking > 0.0 && transition == 0.0 {
                        return Err(invalid(
                            "a banked turn needs a transition to rise into its banking, \
                             or the road would have a step",
                        ));
                    }
                    // Both transitions together cover the angle `transition / radius`, which leaves
                    // the arc exactly `transition` shorter than a plain turn.
                    let turn_length = f64::from(angle.abs()).to_radians() * f64::from(radius);
                    let arc_length = turn_length - f64::from(transition);
                    if arc_length < 0.0 {
                        return Err(invalid(
                            "the transitions are too long for this angle and radius",
                        ));
                    }

                    let curvature = f64::from(angle.signum()) / f64::from(radius);
                    // The outside of the turn is raised: the right edge in a left turn.
                    let bank = -f64::from(angle.signum()) * f64::from(banking).to_radians().tan();
                    if transition > 0.0 {
                        pieces.push(Piece {
                            length: transition.into(),
                            start_curvature: 0.0,
                            end_curvature: curvature,
                            start_bank: 0.0,
                            end_bank: bank,
                        });
                    }
                    if arc_length > 0.0 {
                        pieces.push(Piece::flat(arc_length, curvature, bank));
                    }
                    if transition > 0.0 {
                        pieces.push(Piece {
                            length: transition.into(),
                            start_curvature: curvature,
                            end_curvature: 0.0,
                            start_bank: bank,
                            end_bank: 0.0,
                        });
                    }
                    total_angle += angle;
                }
            }
        }

        let starts = pieces
            .iter()
            .scan(0.0, |distance, piece| {
                let start = *distance;
                *distance += piece.length;
                Some(start)
            })
            .collect();
        Ok((Self { pieces, starts }, total_angle))
    }

    fn length(&self) -> f64 {
        self.starts.last().unwrap() + self.pieces.last().unwrap().length
    }

    /// Moves `position` and `heading` along the centerline from distance `from` to `to`.
    ///
    /// The interval is split where pieces join, because the curvature jumps or bends there. Within
    /// a piece the curvature is linear, so the heading is exact and only the position is
    /// approximated, by the heading half way.
    fn advance(&self, position: &mut DVec2, heading: &mut f64, from: f64, to: f64) {
        let mut start = from;
        while start < to {
            let index = self
                .starts
                .partition_point(|piece_start| *piece_start <= start)
                .saturating_sub(1);
            let piece_end = self.starts.get(index + 1).copied().unwrap_or(f64::INFINITY);
            let end = to.min(piece_end);
            if end <= start {
                break;
            }

            let length = end - start;
            let start_curvature = self.curvature_on(index, start);
            let end_curvature = self.curvature_on(index, end);
            let middle_heading = *heading + length / 8.0 * (3.0 * start_curvature + end_curvature);
            *position += DVec2::from_angle(middle_heading) * length;
            *heading += length / 2.0 * (start_curvature + end_curvature);
            start = end;
        }
    }

    fn curvature_on(&self, index: usize, distance: f64) -> f64 {
        let piece = self.pieces[index];
        let t = self.progress_on(index, distance);
        piece.start_curvature + (piece.end_curvature - piece.start_curvature) * t
    }

    /// Curvature at `distance`.
    fn curvature_at(&self, distance: f64) -> f64 {
        self.curvature_on(self.piece_at(distance), distance)
    }

    /// Banking at `distance`. Within a piece it follows a smoothstep rather than a straight line,
    /// the cubic a Catmull-Rom or Hermite spline gives between two flat keys: the road starts and
    /// finishes rising gently, with no crease where the transitions meet the straight and the arc.
    fn bank_at(&self, distance: f64) -> f64 {
        let index = self.piece_at(distance);
        let piece = self.pieces[index];
        let t = self.progress_on(index, distance);
        let smooth = t * t * (3.0 - 2.0 * t);
        piece.start_bank + (piece.end_bank - piece.start_bank) * smooth
    }

    /// The piece `distance` falls on.
    fn piece_at(&self, distance: f64) -> usize {
        self.starts
            .partition_point(|start| *start <= distance)
            .saturating_sub(1)
    }

    /// How far `distance` is into piece `index`, from 0 to 1.
    fn progress_on(&self, index: usize, distance: f64) -> f64 {
        ((distance - self.starts[index]) / self.pieces[index].length).clamp(0.0, 1.0)
    }
}

impl Piece {
    /// A piece of constant curvature and banking.
    fn flat(length: f64, curvature: f64, bank: f64) -> Self {
        Self {
            length,
            start_curvature: curvature,
            end_curvature: curvature,
            start_bank: bank,
            end_bank: bank,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;
    use crate::test_support::{banked_oval, crossing, oval};

    /// A gap must keep clear of the start line, and a checkpoint clear of the gaps and in order.
    #[test]
    fn gaps_and_checkpoints_are_placed_with_room() {
        let lap = Track::build(&oval(100.0, 40.0, 20.0)).unwrap().length();
        let build = |gaps: Vec<Gap>, checkpoints: Vec<f32>| {
            let mut description = oval(100.0, 40.0, 20.0);
            description.gaps = gaps;
            description.checkpoints = checkpoints;
            Track::build(&description)
        };
        let gap = |at: f32, length: f32| Gap { at, length };
        assert!(build(vec![gap(100.0, 20.0)], vec![50.0]).is_ok());
        assert!(matches!(
            build(vec![gap(10.0, 20.0)], vec![]),
            Err(TrackError::InvalidGap { .. })
        ));
        assert!(matches!(
            build(vec![gap(lap - 70.0, 20.0)], vec![]),
            Err(TrackError::InvalidGap { .. })
        ));
        assert!(matches!(
            build(vec![gap(100.0, 20.0)], vec![110.0]),
            Err(TrackError::InvalidCheckpoint { .. })
        ));
        assert!(matches!(
            build(vec![gap(100.0, 20.0)], vec![80.0]),
            Err(TrackError::InvalidCheckpoint { .. })
        ));
        assert!(matches!(
            build(vec![], vec![200.0, 150.0]),
            Err(TrackError::InvalidCheckpoint { .. })
        ));
        let track = build(vec![gap(100.0, 20.0)], vec![50.0, 250.0]).unwrap();
        assert_eq!(track.gates(), &[0.0, 50.0, 250.0]);
        assert!(track.in_gap(110.0) && !track.in_gap(99.0) && !track.in_gap(121.0));
    }

    /// A pad must lie on the lap and on the road, between its walls.
    #[test]
    fn a_pad_off_the_road_is_refused() {
        let mut description = oval(120.0, 45.0, 25.0);
        description.pads = vec![Pad {
            at: 10.0,
            lateral: 6.0,
            length: 10.0,
            width: 6.0,
        }];
        assert!(matches!(
            Track::build(&description),
            Err(TrackError::InvalidPad { index: 0, .. })
        ));
        description.pads[0].lateral = 2.0;
        let track = Track::build(&description).unwrap();
        assert_eq!(track.pads().len(), 1);
    }

    /// Distance to the middle of the first turn's arc, on [`banked_oval`] with a 100 m straight,
    /// radius 40 and 20 m transitions: half straight, entry transition, half arc.
    fn first_arc_middle() -> f32 {
        50.0 + 20.0 + (PI * 40.0 - 20.0) / 2.0
    }

    #[test]
    fn banked_turn_curves_up_toward_the_outside() {
        let track = Track::build(&banked_oval(100.0, 40.0, 20.0, 30.0)).unwrap();
        let point = track.point_at(first_arc_middle());
        let half_width = track.half_width();

        // A left turn raises its right edge.
        assert!(
            (point.bank + 30f32.to_radians().tan()).abs() < 1e-3,
            "{point:?}"
        );
        let inner = track.height_beside(&point, half_width);
        let middle = track.height_beside(&point, 0.0);
        let outer = track.height_beside(&point, -half_width);
        assert!(inner.abs() < 1e-4, "{inner}");
        // A parabola: a quarter of the rise half way, the rest over the outer half.
        let rise = half_width * 30f32.to_radians().tan();
        assert!((middle - rise / 4.0).abs() < 1e-3, "{middle}");
        assert!((outer - rise).abs() < 1e-3, "{outer}");

        // Uphill is toward the outside of the turn, and steepest near the outer edge.
        let right = -point.direction.perp();
        let near_outer = track.surface(point.position + right * (half_width - 0.5));
        let near_middle = track.surface(point.position);
        assert!(near_outer.gradient.dot(right) > near_middle.gradient.dot(right));
        assert!(near_middle.gradient.dot(right) > 0.0);
    }

    #[test]
    fn slope_matches_the_height_change() {
        let track = Track::build(&banked_oval(100.0, 40.0, 20.0, 30.0)).unwrap();
        let point = track.point_at(first_arc_middle());
        let right = -point.direction.perp();
        for lateral in [-6.0, -2.0, 0.0, 3.0, 7.0] {
            let position = point.position + point.direction.perp() * lateral;
            let step = 0.01;
            let numeric = (track.surface(position + right * step).height
                - track.surface(position - right * step).height)
                / (2.0 * step);
            let analytic = track.surface(position).gradient.dot(right);
            assert!(
                (numeric - analytic).abs() < 1e-2,
                "{lateral}: {numeric} {analytic}"
            );
        }
    }

    #[test]
    fn banking_rises_smoothly_along_the_transition_and_straights_stay_flat() {
        let track = Track::build(&banked_oval(100.0, 40.0, 20.0, 30.0)).unwrap();
        let full = 30f32.to_radians().tan();
        let bank = |distance: f32| track.point_at(distance).bank.abs();

        assert_eq!(bank(0.0), 0.0);
        assert!(bank(49.0) < 1e-6, "still on the straight");
        // Half way through the entry transition, the smoothstep is half way too.
        assert!((bank(60.0) - full / 2.0).abs() < 1e-2, "{}", bank(60.0));
        // It starts rising gently: after a tenth of the transition, far less than a tenth.
        assert!(bank(52.0) < 0.05 * full, "{}", bank(52.0));
        assert!((bank(first_arc_middle()) - full).abs() < 1e-4);
    }

    /// [`banked_oval`] climbing and diving through four heights, the last one before the start line
    /// so the relief closes across it.
    fn hilly_oval() -> TrackDescription {
        let mut description = banked_oval(100.0, 40.0, 20.0, 30.0);
        description.elevation = [(10.0, 0.0), (120.0, 12.0), (250.0, 3.0), (390.0, 15.0)]
            .map(|(at, height)| Elevation { at, height })
            .to_vec();
        description
    }

    #[test]
    fn the_road_passes_through_every_height_and_its_grade_never_jumps() {
        let description = hilly_oval();
        let track = Track::build(&description).unwrap();
        let height = |distance: f32| track.point_at(distance).height;
        for key in &description.elevation {
            assert!((height(key.at) - key.height).abs() < 1e-3, "{key:?}");
            // The grade just before a height is the grade just after it.
            let before = height(key.at) - height(key.at - 1.0);
            let after = height(key.at + 1.0) - height(key.at);
            assert!((before - after).abs() < 0.01, "{key:?}: {before} {after}");
        }
        // The relief runs on from the last height round to the first, across the start line.
        let length = track.length();
        let across = height(length - 0.5) - height(length - 1.5);
        let past = height(0.5) - height(-0.5);
        assert!((across - past).abs() < 0.01, "{across} {past}");
        // The top of the lap is the highest height, give or take the little a smooth curve through
        // it overshoots.
        let highest = (0..length as usize)
            .map(|distance| height(distance as f32))
            .fold(f32::MIN, f32::max);
        assert!((15.0..16.5).contains(&highest), "{highest}");
    }

    /// The slope along the road is the one a car feels climbing it, as far from the centerline as it
    /// is: on the inside of a turn the road is shorter, so the same climb is steeper.
    #[test]
    fn slope_along_the_road_matches_the_height_change() {
        let track = Track::build(&hilly_oval()).unwrap();
        // In the middle of the first turn, a left one, still climbing to the second height; and in
        // its entry transition, where the banking rises along the road as well.
        for distance in [first_arc_middle(), 60.0] {
            let point = track.point_at(distance);
            for lateral in [-6.0, -2.0, 0.0, 3.0, 7.0] {
                let position = point.position + point.direction.perp() * lateral;
                // Over a few meters: a position is projected onto a centerline of one-meter
                // pieces, and off to the side of a turn that projection moves by small jumps
                // from one piece to the next, which a shorter step could straddle.
                let step = 1.5;
                let numeric = (track.surface(position + point.direction * step).height
                    - track.surface(position - point.direction * step).height)
                    / (2.0 * step);
                let analytic = track.surface(position).gradient.dot(point.direction);
                assert!(
                    (numeric - analytic).abs() < 0.005 + 0.05 * analytic.abs(),
                    "{distance} m, {lateral}: {numeric} {analytic}"
                );
            }
        }
        // Climbing, the inside of the turn is steeper than the outside.
        let point = track.point_at(first_arc_middle());
        let along = |lateral: f32| {
            let position = point.position + point.direction.perp() * lateral;
            track.surface(position).gradient.dot(point.direction)
        };
        assert!(along(6.0) > along(-6.0), "{} {}", along(6.0), along(-6.0));
    }

    #[test]
    fn heights_out_of_order_off_the_lap_or_too_steep_are_refused() {
        let with = |keys: &[(f32, f32)]| {
            let mut description = oval(100.0, 40.0, 20.0);
            description.elevation = keys
                .iter()
                .map(|&(at, height)| Elevation { at, height })
                .collect();
            Track::build(&description)
        };
        assert!(with(&[(0.0, 0.0), (150.0, 20.0)]).is_ok());
        assert!(matches!(
            with(&[(150.0, 0.0), (20.0, 5.0)]),
            Err(TrackError::InvalidElevation { index: 1, .. })
        ));
        assert!(matches!(
            with(&[(0.0, 0.0), (2000.0, 5.0)]),
            Err(TrackError::InvalidElevation { index: 1, .. })
        ));
        assert!(matches!(
            with(&[(0.0, f32::NAN)]),
            Err(TrackError::InvalidElevation { index: 0, .. })
        ));
        // Thirty meters up over twenty: a wall, not a road.
        assert!(matches!(
            with(&[(0.0, 0.0), (20.0, 30.0)]),
            Err(TrackError::TooSteep { .. })
        ));
    }

    #[test]
    fn a_single_height_lifts_the_whole_road_and_none_leaves_it_on_the_ground() {
        let mut description = oval(100.0, 40.0, 20.0);
        let flat = Track::build(&description).unwrap();
        description.elevation = vec![Elevation {
            at: 80.0,
            height: 7.0,
        }];
        let lifted = Track::build(&description).unwrap();
        for distance in [0.0, 70.0, 150.0, 300.0] {
            assert_eq!(flat.point_at(distance).height, 0.0);
            assert!((lifted.point_at(distance).height - 7.0).abs() < 1e-4);
            let point = lifted.point_at(distance);
            let surface = lifted.surface(point.position + point.direction.perp() * 3.0);
            assert!((surface.height - 7.0).abs() < 1e-4, "{surface:?}");
            assert!(surface.gradient.length() < 1e-4, "{surface:?}");
        }
    }

    #[test]
    fn flat_tracks_have_a_flat_surface() {
        let track = Track::build(&oval(100.0, 40.0, 20.0)).unwrap();
        for distance in [0.0, 70.0, 150.0] {
            let point = track.point_at(distance);
            let surface = track.surface(point.position + point.direction.perp() * 5.0);
            assert_eq!(surface.height, 0.0);
            assert_eq!(surface.gradient, Vec2::ZERO);
        }
    }

    #[test]
    fn oval_closes_and_has_the_expected_length() {
        let track = Track::build(&oval(100.0, 40.0, 20.0)).unwrap();
        // Two 100 m straights and two half turns of radius 40. Each pair of 20 m transitions
        // shortens the arc by 20 m but adds 40 m of clothoids.
        let expected = 2.0 * 100.0 + 2.0 * (PI * 40.0 + 20.0);
        assert!(
            (track.length() - expected).abs() < 0.01,
            "{}",
            track.length()
        );

        let points = track.points();
        let closing_step = points[0]
            .position
            .distance(points[points.len() - 1].position);
        assert!(
            (closing_step - track.spacing()).abs() < 0.01,
            "{closing_step}"
        );
    }

    /// An oval with one bottleneck: 10 m wide from 40 to 70 m, pinching in over 20 m either side.
    fn pinched_oval() -> TrackDescription {
        let mut description = oval(100.0, 40.0, 20.0);
        description.narrows = vec![Narrows {
            at: 40.0,
            length: 30.0,
            width: 10.0,
            blend: 20.0,
        }];
        description
    }

    #[test]
    fn a_bottleneck_pinches_the_road_in_and_opens_it_out_again() {
        let track = Track::build(&pinched_oval()).unwrap();
        let width = |distance| 2.0 * track.half_width_at(distance);

        assert_eq!(track.half_width(), 8.0, "the road is 16 m wide elsewhere");
        assert!((width(10.0) - 16.0).abs() < 1e-3, "{}", width(10.0));
        for distance in [40.0, 55.0, 70.0] {
            assert!((width(distance) - 10.0).abs() < 0.1, "{}", width(distance));
        }
        // Half way through a blend, the walls are half way in, and they start moving gently.
        assert!((width(30.0) - 13.0).abs() < 0.3, "{}", width(30.0));
        assert!((width(80.0) - 13.0).abs() < 0.3, "{}", width(80.0));
        assert!(width(22.0) > 15.5, "{}", width(22.0));
        assert!((track.narrowest_half_width() - 5.0).abs() < 0.05);
    }

    /// The banking keeps its slope through a bottleneck, so the narrower road rises less.
    #[test]
    fn a_bottleneck_carries_its_banking_across_a_narrower_road() {
        let mut description = banked_oval(100.0, 40.0, 20.0, 30.0);
        description.narrows = vec![Narrows {
            at: first_arc_middle() - 15.0,
            length: 30.0,
            width: 10.0,
            blend: 15.0,
        }];
        let track = Track::build(&description).unwrap();
        let point = track.point_at(first_arc_middle());
        let full = 30f32.to_radians().tan();

        assert!((point.bank.abs() - full).abs() < 1e-3, "{point:?}");
        // The outer edge stands the slope times the half width above the inner one, and the half
        // width here is 5 m rather than 8.
        let outer = track.height_beside(&point, -point.half_width);
        assert!((outer - 5.0 * full).abs() < 1e-2, "{outer}");
    }

    #[test]
    fn a_bottleneck_must_leave_a_way_through_and_fit_on_the_lap() {
        let narrows = |at, length, width, blend| {
            let mut description = oval(100.0, 40.0, 20.0);
            description.narrows = vec![Narrows {
                at,
                length,
                width,
                blend,
            }];
            Track::build(&description)
        };
        assert!(narrows(40.0, 30.0, 10.0, 20.0).is_ok());
        // Wider than the road: a narrows pinches in, it never widens.
        assert!(narrows(40.0, 30.0, 20.0, 20.0).is_err());
        // Narrower than a road can be.
        assert!(narrows(40.0, 30.0, 2.0, 20.0).is_err());
        assert!(narrows(40.0, 0.0, 10.0, 20.0).is_err());
        assert!(narrows(-5.0, 30.0, 10.0, 20.0).is_err());
        assert!(narrows(40.0, 30.0, 10.0, -1.0).is_err());
        // Longer, with its blends, than the whole lap.
        assert!(matches!(
            narrows(40.0, 30.0, 10.0, 400.0),
            Err(TrackError::InvalidNarrows { index: 0, .. })
        ));
    }

    #[test]
    fn projection_finds_distance_and_side() {
        let track = Track::build(&oval(100.0, 40.0, 20.0)).unwrap();
        for distance in [0.0, 30.0, 75.0, 160.0, 300.0, 400.5] {
            let point = track.point_at(distance);
            let left = point.position + point.direction.perp() * 3.0;
            let projection = track.project(left);
            assert!((projection.distance - distance).abs() < 0.05, "{distance}");
            assert!((projection.lateral - 3.0).abs() < 0.05, "{distance}");

            let right = point.position - point.direction.perp() * 3.0;
            assert!(
                (track.project(right).lateral + 3.0).abs() < 0.05,
                "{distance}"
            );
        }
    }

    #[test]
    fn start_line_is_at_the_origin_heading_x() {
        let track = Track::build(&oval(100.0, 40.0, 20.0)).unwrap();
        let start = track.point_at(0.0);
        assert!(start.position.length() < 1e-4);
        assert!(start.direction.distance(Vec2::X) < 1e-4);
    }

    #[test]
    fn turn_really_turns_by_its_angle() {
        for transition in [0.0, 20.0] {
            let track = Track::build(&oval(100.0, 40.0, transition)).unwrap();
            // Half way through the lap, past the first turn, the centerline heads back along `-x`.
            let middle = track.point_at(track.length() / 2.0);
            assert!(middle.direction.distance(-Vec2::X) < 1e-5, "{middle:?}");
            assert!(middle.position.x.abs() < 1e-3, "{middle:?}");
        }

        // Without transitions the turn is a half circle: the far straight is two radii away, on
        // the left.
        let track = Track::build(&oval(100.0, 40.0, 0.0)).unwrap();
        let middle = track.point_at(track.length() / 2.0);
        assert!((middle.position.y - 80.0).abs() < 1e-3, "{middle:?}");
    }

    #[test]
    fn grid_slots_are_behind_the_start_line_on_both_sides() {
        let track = Track::build(&oval(100.0, 40.0, 20.0)).unwrap();
        let (first, heading) = track.grid_slot(0);
        let (second, _) = track.grid_slot(1);
        assert!(first.x < 0.0 && second.x < first.x);
        assert!(first.y > 0.0 && second.y < 0.0);
        assert!(heading.abs() < 1e-4);
    }

    #[test]
    fn angles_must_make_a_loop() {
        let mut description = oval(100.0, 40.0, 20.0);
        description.segments[1] = Segment::Turn {
            angle: 170.0,
            radius: 40.0,
            transition: 20.0,
            banking: 0.0,
        };
        assert!(matches!(
            Track::build(&description),
            Err(TrackError::NotALoop { .. })
        ));
    }

    #[test]
    fn mismatched_straights_leave_a_gap() {
        let mut description = oval(100.0, 40.0, 20.0);
        description.segments[2] = Segment::Straight { length: 90.0 };
        assert!(matches!(
            Track::build(&description),
            Err(TrackError::NotClosed { .. })
        ));
    }

    /// A road may cross itself on a bridge, high enough over the road under it, and not at the same
    /// level (since v1.0.0-rc10).
    #[test]
    fn the_grid_finds_what_looking_at_every_piece_finds() {
        for description in [oval(120.0, 45.0, 25.0), crossing(20.0)] {
            let track = Track::build(&description).unwrap();
            let every = |position: Vec2| {
                (0..track.points.len())
                    .map(|index| (index, track.piece_nearest(index, position)))
                    .min_by(|x, y| x.1.0.total_cmp(&y.1.0))
                    .map(|(index, (_, t))| track.projection_on(index, t, position))
                    .unwrap()
            };
            // The candidates as they were found before the grid, looking at every piece.
            let every_candidate = |position: Vec2| {
                let count = track.points.len();
                let all: Vec<(f32, f32)> = (0..count)
                    .map(|index| track.piece_nearest(index, position))
                    .collect();
                let nearest = (0..count)
                    .min_by(|&a, &b| all[a].0.total_cmp(&all[b].0))
                    .unwrap();
                (0..count)
                    .filter(|&index| {
                        let here = all[index].0;
                        let local = here <= all[(index + count - 1) % count].0
                            && here < all[(index + 1) % count].0;
                        let reach = track.points[index].half_width + CANDIDATE_REACH;
                        index == nearest || (local && here <= reach * reach)
                    })
                    .map(|index| track.projection_on(index, all[index].1, position).distance)
                    .collect::<Vec<f32>>()
            };
            // Every two meters and a half over the road and well beyond it, at an odd offset so no
            // position falls on a cell's edge.
            let (low, high) = track.points.iter().fold(
                (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
                |(low, high), point| (low.min(point.position), high.max(point.position)),
            );
            let mut crossings = 0;
            let mut y = low.y - 90.3;
            while y < high.y + 90.0 {
                let mut x = low.x - 90.7;
                while x < high.x + 90.0 {
                    let position = Vec2::new(x, y);
                    let (fast, slow) = (track.project(position), every(position));
                    assert!((fast.distance - slow.distance).abs() < 1e-3, "{position}");
                    assert!(
                        (fast.lateral.abs() - slow.lateral.abs()).abs() < 1e-3,
                        "{position}"
                    );
                    let found: Vec<f32> = track
                        .candidates(position)
                        .iter()
                        .map(|c| c.distance)
                        .collect();
                    assert_eq!(found, every_candidate(position), "{position}");
                    crossings += usize::from(found.len() > 1);
                    x += 2.5;
                }
                y += 2.5;
            }
            // Where the road crosses itself or doubles back, more than one road is found.
            assert!(crossings > 0, "{}", description.name);
        }
    }

    #[test]
    fn a_road_crosses_itself_on_a_bridge() {
        assert!(matches!(
            Track::build(&crossing(0.0)),
            Err(TrackError::Overlaps { .. })
        ));
        assert!(matches!(
            Track::build(&crossing(MIN_CLEARANCE - 4.0)),
            Err(TrackError::Overlaps { .. })
        ));
        let track = Track::build(&crossing(22.0)).expect("a bridge 22 m over the road");
        // Where the two cross, each road is found from a car following it, and a car in the air
        // comes down on the one it is over and above.
        let under = track.point_at(155.0).position;
        let low = track.project_near(under, Some(150.0));
        let high = track.project_near(under, Some(670.0));
        assert!((low.distance - 155.0).abs() < 5.0, "{low:?}");
        assert!((high.distance - 680.0).abs() < 15.0, "{high:?}");
        assert!(track.height_at(&high) - track.height_at(&low) > MIN_CLEARANCE);
        let landing =
            |height: f32, road: f32| track.project_landing(under, height, height, Some(road));
        assert!((landing(30.0, 150.0).distance - high.distance).abs() < 1.0);
        assert!((landing(10.0, 670.0).distance - low.distance).abs() < 1.0);
    }

    /// A width per stretch: the road widens and narrows where the changes say, smoothly, and the
    /// changes go round the lap.
    #[test]
    fn the_road_takes_the_widths_it_is_given() {
        let mut description = oval(200.0, 60.0, 20.0);
        description.widths = vec![
            Widening {
                at: 50.0,
                width: 40.0,
                blend: 20.0,
            },
            Widening {
                at: 300.0,
                width: 14.0,
                blend: 30.0,
            },
        ];
        let track = Track::build(&description).unwrap();
        let width = |at: f32| 2.0 * track.half_width_at(at);
        assert!((width(100.0) - 40.0).abs() < 0.1, "{}", width(100.0));
        assert!((width(400.0) - 14.0).abs() < 0.1, "{}", width(400.0));
        // Past the line, the last width holds round to the first change.
        assert!((width(10.0) - 14.0).abs() < 0.1, "{}", width(10.0));
        let halfway = width(60.0);
        assert!(halfway > 14.5 && halfway < 39.5, "{halfway}");
        assert!((track.half_width() - 20.0).abs() < 0.1);
        description.widths[1].at = 40.0;
        assert!(matches!(
            Track::build(&description),
            Err(TrackError::InvalidWidening { index: 1, .. })
        ));
    }

    #[test]
    fn a_road_running_over_itself_is_found() {
        // Two straight roads 16 m wide crossing square, far apart along the loop: the second at
        // `height` over the first.
        let point = |position: Vec2, height: f32| TrackPoint {
            position,
            direction: Vec2::X,
            curvature: 0.0,
            height,
            bank: 0.0,
            half_width: 8.0,
        };
        let crossing = |height: f32| -> Vec<TrackPoint> {
            let first = (0..100).map(|x| point(Vec2::new(x as f32, 0.0), 0.0));
            let second = (0..100).map(move |y| point(Vec2::new(50.0, y as f32 - 50.0), height));
            first.chain(second).collect()
        };

        let (at, over, clearance) = find_overlap(&crossing(0.0), 1.0).expect("a level crossing");
        assert!(at < over, "{at} {over}");
        assert!(clearance < MIN_CLEARANCE, "{clearance}");
        // The second raised over the first, high enough: a bridge, not an overlap.
        assert_eq!(find_overlap(&crossing(MIN_CLEARANCE + 1.0), 1.0), None);
        assert!(find_overlap(&crossing(MIN_CLEARANCE - 1.0), 1.0).is_some());
    }

    #[test]
    fn invalid_segments_are_refused() {
        let invalid = [
            Segment::Straight { length: 0.0 },
            Segment::Turn {
                angle: 180.0,
                radius: 5.0,
                transition: 0.0,
                banking: 0.0,
            },
            Segment::Turn {
                angle: 180.0,
                radius: 40.0,
                transition: 200.0,
                banking: 0.0,
            },
            Segment::Turn {
                angle: 180.0,
                radius: 40.0,
                transition: 20.0,
                banking: 75.0,
            },
            // Banked without a transition: the road would have a step.
            Segment::Turn {
                angle: 180.0,
                radius: 40.0,
                transition: 0.0,
                banking: 20.0,
            },
        ];
        for segment in invalid {
            let mut description = oval(100.0, 40.0, 20.0);
            description.segments[1] = segment;
            assert!(
                matches!(
                    Track::build(&description),
                    Err(TrackError::InvalidSegment { index: 1, .. })
                ),
                "{segment:?}"
            );
        }
    }
}
