//! One car: its state, what the player presses, the tuning, and one simulation step.
//!
//! An arcade model, built for feel rather than realism. There is no brake: the game is full speed
//! all the time, and letting go of the accelerator only coasts. The velocity is kept apart from the
//! heading, so the car can slide: when it grips, sideways speed dies out at a rate set by the grip.
//!
//! The car is **heavy**: its rotation gathers and dies away steadily rather than at once, its nose
//! unscrews into a hard turn while its travel stays close to where it points, it keeps its
//! momentum above top speed, and a wall takes speed along it as well as into it.
//!
//! **Drift** is the heart of the gameplay, in the spirit of Rocket Racing, and a driving mode of its
//! own: the car skates. A tap of the drift button with the stick turned throws the car into a drift
//! toward that side, and so does turning hard enough to break away. While it lasts, the stick sets
//! the curve the car travels on, and the body swings far across it: that angle is drawn, and it is
//! what ends the drift, but it never carries the car off its line. Nothing has to be held and the
//! drift costs no speed; holding the button tightens the curve, at a cost that grows the longer it
//! is held. Bringing the body back into line ends the drift and pays out what it built up as a
//! boost, unless the button is held. Hitting a wall loses it; grazing one does not.
//!
//! Drifting also fills the **turbo** meter, which holds up to [`TURBO_CHARGES`] charges. A press of
//! the turbo button spends one on a boost stronger and longer than a drift's.

use std::f32::consts::{PI, TAU};

use bitcode::{Decode, Encode};
use glam::Vec2;
use serde::Deserialize;

use super::TICK_SECONDS;
use super::track::Track;

#[derive(Debug, Clone, Copy, Default, PartialEq, Encode, Decode)]
pub struct Car {
    pub position: Vec2,
    /// Meters along the lap of the road the car follows (since v1.0.0-rc10, docs/tracks.md#crossings):
    /// where the road passes over itself, which of the two it is on. `None` until it is known, the
    /// nearest road being taken then.
    pub road: Option<f32>,
    /// Meters per second. Not necessarily along the heading: the car can slide.
    pub velocity: Vec2,
    /// Radians counter-clockwise from `+x`, in `[-π, π)`. What the car steers: while it grips,
    /// the nose, which the travel follows at the rate of the grip; while it drifts, the direction
    /// of travel itself, which the stick turns, the body being swung off it by [`Car::body`].
    pub heading: f32,
    /// The angle between where the car travels and its heading, in radians, positive when the
    /// heading is to the left of the travel: the slide of a car that grips, which the rotation puts
    /// ahead of the velocity and the grip pulls back. It is what carries a gripping car wide of
    /// where it points, and the grip keeps it small. Nothing while the car drifts, its heading
    /// being its travel.
    pub slip: f32,
    /// How far the body is swung off the heading, in radians, positive to the left: the nose
    /// unscrewing into a turn while the car grips, and the drift angle once it has broken away. It
    /// is what is drawn, what starts a drift when it goes far enough and what ends one, but it
    /// moves the car nowhere. It settles back to nothing on a straight.
    pub body: f32,
    /// How fast the body swings, in radians per second, positive to the left. The swing has a
    /// speed of its own so that it starts and stops gently instead of all at once.
    pub body_rate: f32,
    /// Where the steering stands, from -1 at full lock left to 1 at full lock right. It follows the
    /// stick at `steering_rate`: it moves on the very tick the stick does, and eases in as it gets
    /// there, so a key pressed or a stick flicked turns the car at once but gently.
    pub steering: f32,
    /// Radians per second, positive to the left.
    pub yaw_rate: f32,
    /// The side the car drifts toward: -1 left, 1 right, 0 when not drifting.
    pub drift: i8,
    /// What the current drift has built up: seconds of drift, counted faster in tight drifts.
    pub drift_charge: f32,
    /// Seconds the drift button has been held without a break during this drift: holding it costs
    /// more the longer it lasts.
    pub drift_held: f32,
    /// Whether the drift button was down on the last tick, so a press is told apart from a hold.
    pub drift_button: bool,
    /// Seconds of boost left.
    pub boost: f32,
    /// Seconds a press of the drift button is still remembered for: a press made a moment before
    /// the stick is turned, or before the car is fast enough, still starts its drift.
    pub drift_press: f32,
    /// Seconds since the drift button was pressed in a drift with the stick against it, while that
    /// press is not yet told apart (since v1.0.0-rc.24): let go of within [`DRIFT_TAP`] it was a tap,
    /// which straightens the car; held past it, the player means to stay in the drift. 0 when no
    /// such press is waiting.
    pub drift_against: f32,
    /// The turbo meter, in charges, from 0 to [`TURBO_CHARGES`]. Drifting fills it.
    pub turbo: f32,
    /// Seconds left of the turbo being fired.
    pub turbo_boost: f32,
    /// Whether the turbo button was down on the last tick, so a press is told apart from a hold.
    pub turbo_button: bool,
    /// How high the car flies over the road, in meters: 0 on it. A jump lifts it, the thruster
    /// holds it up, and it comes down onto the road under it, wherever that has got to.
    pub altitude: f32,
    /// How fast it climbs, in m/s, negative as it falls.
    pub climb: f32,
    /// Whether the jump button was down on the last tick, so a press is told apart from a hold.
    pub jump_button: bool,
    /// Whether the thrust (Fly) was down on the last tick: a press of it alone on the road
    /// lifts the car on the thruster (since v0.1.78).
    pub thrust_button: bool,
    /// Seconds since the car left the road; 0 on it. The thruster lights only once the hop has
    /// had `thrust_delay` of it.
    pub airtime: f32,
    /// Whether the thruster has lit since the car left the road: the kick of its ignition comes
    /// once a flight.
    pub ignited: bool,
    /// Seconds of thrust left in the tank, from 0 to `thrust_seconds`. It fills on the road.
    pub thrust: f32,
    /// Whether the thruster pushed the car up this tick, for its flames and its sound.
    pub thrusting: bool,
    /// The last gate of the track the car passed in order (see [`Track::gates`]): 0 for the start
    /// line, then each checkpoint. A car that falls through a gap comes back there.
    pub checkpoint: u8,
    /// How many times the car has come back to a checkpoint after a fall, so whoever counts its
    /// progress knows it was moved rather than driven.
    pub respawns: u16,
    /// Seconds left of the turn-in a drift started on a press of the button gets: while it lasts
    /// the rotation is held back by [`DRIFT_KICK_WEIGHT`] times less weight (see
    /// `drift_kick_time`). Nothing outside that first moment.
    pub kick: f32,
    /// Seconds the car has been off its course without a break: off the road, or on a part of it
    /// its lap does not have it on yet. Past [`ASTRAY_SECONDS`] it is brought back to its last
    /// checkpoint; back on its course, the count is forgotten.
    pub astray: f32,
    /// Seconds left of a Dash throwing the car sideways, and the side: -1 left, 1 right.
    pub dash: f32,
    pub dash_side: i8,
    /// How long the Dash under way takes in all, in seconds, the time it needs to reach the
    /// wall: what is left of it says how far over the car is drawn rolling onto it.
    pub dash_length: f32,
    /// Seconds left of the car pressed flat against the wall on `dash_side`, its wheels on it,
    /// after a Dash reached it (since v1.0.0-rc1).
    pub pressed: f32,
    /// Seconds before another Dash or barrel roll can be made.
    pub dash_wait: f32,
    /// Whether the dash button was down on the last tick, so a press is told apart from a hold.
    pub dash_button: bool,
    /// Seconds left of a barrel roll, made by a Dash with the stick at rest: drawn, never
    /// steering the car. Its side, as the dash's.
    pub roll: f32,
    pub roll_side: i8,
    /// Whether the car has used its dodge since it left the road: one a flight.
    pub dodged: bool,
    /// How far the car is tilted about its length, in radians, its right side down positive, and
    /// its nose about its width, down positive: turned by the Air Roll, kept once it is let go
    /// of, and what it lands on (since v1.0.0-rc.64). Back level on the road.
    pub tilt: f32,
    pub nose: f32,
    /// Seconds left of the car standing on the one wheel it landed on: until they run out the road
    /// takes nothing from its speed.
    pub wheel: f32,
    /// How the car was as it passed its last gate, for a reset that puts it back as it was then.
    /// `None` until it has passed one.
    pub passed: Option<Passed>,
    /// Whether a reset was asked on the last tick, so a press is told apart from a hold.
    pub reset_button: bool,
}

/// A car as it crossed a gate: what a reset "as passed" puts back.
#[derive(Debug, Clone, Copy, Default, PartialEq, Encode, Decode)]
pub struct Passed {
    pub position: Vec2,
    pub velocity: Vec2,
    pub heading: f32,
}

/// How far under the lowest road of the track a car falls before it comes back at its last
/// checkpoint without waiting for the count: there is nothing left under it to land on.
pub const FALL_BELOW: f32 = 15.0;

/// Seconds a car may spend off its course before it is brought back to its last checkpoint: the
/// count the player is shown. Long enough to fly a shortcut from one part of the road to
/// another, short enough that a car gone for good is not waited for.
pub const ASTRAY_SECONDS: f32 = 2.4;
/// How far to a side the stick must be for a Dash to throw the car that way rather than roll it.
const DASH_STICK: f32 = 0.3;
/// A car comes down on one wheel when it is tilted between these two, in degrees: less, and it is
/// flat on the four; more, and it falls on its side.
const WHEEL_TILT: (f32, f32) = (9.0, 70.0);
/// A car that was in the air for less than this, in seconds, went over a bump: it does not land.
const LANDING_AIRTIME: f32 = 0.15;
/// How fast the Air Roll tilts the car toward where the stick asks, and how fast it comes back
/// level on one wheel and on the four, per second.
const TILT_RATE: f32 = 14.0;
const LEVEL_ON_WHEEL: f32 = 5.0;
const LEVEL_ON_ROAD: f32 = 16.0;
/// The climb a dodge gives a car that is coming down, in m/s, and the share of the pull of
/// gravity it feels while it rolls: the roll has the time to go right round before the road.
const DODGE_LIFT: f32 = 4.0;
const DODGE_FLOAT: f32 = 0.5;
/// How far the nose of a car falling freely dips, in radians per m/s of its fall, and at most: a
/// car comes down nose first, so on a front wheel.
const NOSE_PER_FALL: f32 = 0.009;
const NOSE_MOST: f32 = 0.16;
/// Seconds over which a car pressed against a wall rolls back onto its wheels.
const PRESS_RELEASE: f32 = 0.2;

/// How high the walls stand over the road, in meters. They hold a car only as high as they
/// are: nothing invisible stands on top of them, and a car that flies over one has left the road.
pub const WALL_HEIGHT: f32 = 1.4;

/// The altitude from which a car clears a wall: its hull rides a little over the road.
const WALL_CLEARANCE: f32 = WALL_HEIGHT - 0.2;

/// How far under the lip of the road a car may have sunk and still land on it, in meters: a
/// jump that barely makes it lands; one under the slab has missed.
pub const LIP: f32 = 0.6;

/// A car brought back to a checkpoint sets off at this share of top speed.
pub const RESPAWN_SPEED_SHARE: f32 = 0.6;

/// The most a car can move along the track in one tick and still be driving rather than being
/// moved: 600 m/s.
pub const MAX_STEP: f32 = 10.0;

/// How many charges the turbo meter holds.
pub const TURBO_CHARGES: f32 = 3.0;

/// A press of the drift button starts nothing unless the stick points at least this far to one
/// side: a drift needs a side.
const DRIFT_PRESS_STICK: f32 = 0.2;

/// With the drift button held, the stick pointing this far against the drift carries it over to
/// the other side, charge and all: how a drift is chained through an S.
const DRIFT_SWITCH_STICK: f32 = 0.5;

/// The share of its rotation a car keeps when a press against the turn straightens it.
const STRAIGHTEN_YAW_KEPT: f32 = 0.3;

/// A press of the drift button against the drift let go of within this many seconds is a tap,
/// which straightens the car (since v1.0.0-rc6); held longer, it keeps the drift (since
/// v1.0.0-rc.24, the user's word: "quand je braque pour revenir dans l'axe en maintenant tout de
/// suite après le drift, ça me sort du drift alors que ça devrait pas").
pub const DRIFT_TAP: f32 = 0.2;

/// Slowest speed a drift starts at or keeps going at, in m/s.
const DRIFT_MIN_SPEED: f32 = 12.0;

/// A drift's charge climbs through tiers, as a kart's mini-turbo does (since v1.0.0-rc.48, the
/// user's word "améliorer le drift encore et toujours", on the proposal of tiers in blue, orange
/// and violet): each is reached when the boost the drift would pay passes the first share of
/// `drift_max_boost`, and from then on letting go pays at least the second share. So a drift pays
/// as before between the tiers and jumps a notch at each, which the car shows in its sparks and
/// the gauge in its color. The third tier is the most a drift pays.
pub const DRIFT_TIERS: [(f32, f32); 3] = [(0.3, 0.42), (0.6, 0.72), (0.999, 1.0)];

/// The tier a drift that would pay `share` of `drift_max_boost` stands at, from 0 (none yet) to
/// 3.
pub fn drift_tier(share: f32) -> u8 {
    DRIFT_TIERS
        .iter()
        .take_while(|(reached, _)| share >= *reached)
        .count() as u8
}

/// How far back into line the body must come, in degrees, with the stick keeping it there, for
/// a drift to end. Holding the drift button keeps a drift alive however straight the car runs.
const DRIFT_EXIT_ANGLE: f32 = 8.0;

/// Seconds the drift button must stay held for its tightening to take full effect. It comes in
/// steadily from the press, so the tap that starts a drift barely tightens it.
const DRIFT_BUTTON_TIGHTEN_TIME: f32 = 0.4;

/// How fast a drift's charge still grows at the very end of its range, as a share of its rate:
/// over the last third of the charge that pays a boost, the rate falls from whole to this, so a
/// long drift earns less and less (since v0.1.19, the user's word on 2026-11-23: "Le dernier tier
/// de la jauge de drift devient dégressif"; asked, they confirmed it is a request). The turbo
/// meter still fills at its usual rate.
const DRIFT_LAST_THIRD_RATE: f32 = 0.4;

/// The share of its usual rate a drift charge of `charge` grows at: whole up to two thirds of the
/// way from where it starts to pay to where it pays the longest boost, then falling to
/// [`DRIFT_LAST_THIRD_RATE`] at the end.
fn last_third_rate(charge: f32, tuning: &CarTuning) -> f32 {
    let start = tuning.drift_min_charge;
    let full = start + tuning.drift_max_boost / tuning.drift_boost_rate.max(f32::EPSILON);
    let knee = start + (full - start) * 2.0 / 3.0;
    if charge <= knee || full <= knee {
        return 1.0;
    }
    let into = ((charge - knee) / (full - knee)).min(1.0);
    1.0 + (DRIFT_LAST_THIRD_RATE - 1.0) * into
}

/// The hardest a drifting car can meet a wall and keep its drift, in m/s into the wall: a graze
/// is forgiven, though it charges nothing while it lasts; a hit loses the drift.
const DRIFT_WALL_TOLERANCE: f32 = 3.0;

/// How many times lighter the car's rotation is during a thrown drift's turn-in
/// (`drift_kick_time`): its weight, `yaw_acceleration`, is multiplied by this, so the car turns
/// in at once instead of gathering its rotation.
const DRIFT_KICK_WEIGHT: f32 = 9.0;

/// A car going into a wall slower than this, in m/s, is running along it rather than into it.
const WALL_BRUSH: f32 = 0.01;

/// What a player presses, quantized: compact on the wire, and the same number on every machine.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Encode, Decode)]
pub struct CarInput {
    pub accelerate: bool,
    /// Held to drift, with the stick turned toward the side to drift to.
    pub drift: bool,
    /// From -127 (full left) to 127 (full right).
    pub steer: i8,
    /// Pressed to fire a charge of the turbo.
    pub turbo: bool,
    /// Pressed on the road to hop.
    pub jump: bool,
    /// Held in the air to fire the thruster, which carries the car higher and longer. By default
    /// the jump's own button: pressed, the car hops; held, the thruster lights at the top of the
    /// hop. Two inputs so each can be bound on its own (since v0.1.52).
    pub thrust: bool,
    /// Pressed for the Dash (since v0.1.70): with the stick to a side, the car is thrown at the
    /// wall on that side; with the stick at rest, it does a barrel roll.
    pub dash: bool,
    /// Held in the air for the Air Roll (since v0.1.70): the stick turns the car finely, its
    /// travel following, and [`CarInput::pitch`] dives or holds it up.
    pub air_roll: bool,
    /// The stick up and down, from -127 (pulled back) to 127 (pushed forward): in an Air Roll,
    /// pushed forward dives and pulled back holds the car up, as on a plane.
    pub pitch: i8,
    /// Held to come back to the last checkpoint (since v0.1.70); its press does it.
    pub reset: Reset,
}

/// How a car asks to come back to its last checkpoint.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Encode, Decode)]
pub enum Reset {
    #[default]
    None,
    /// As it passed it: where, how fast and which way, as Trackmania does.
    AsPassed,
    /// Standing still on it, pointing down the road.
    Standing,
}

impl CarInput {
    /// `steer` in `[-1, 1]`, right positive. The drift button is not pressed.
    pub fn new(accelerate: bool, steer: f32) -> Self {
        Self {
            accelerate,
            drift: false,
            steer: (steer.clamp(-1.0, 1.0) * 127.0).round() as i8,
            turbo: false,
            jump: false,
            thrust: false,
            dash: false,
            air_roll: false,
            pitch: 0,
            reset: Reset::None,
        }
    }

    pub fn with_dash(self, dash: bool) -> Self {
        Self { dash, ..self }
    }

    /// The Air Roll held or not, and the stick's `pitch` in `[-1, 1]`, forward positive.
    pub fn with_air_roll(self, air_roll: bool, pitch: f32) -> Self {
        Self {
            air_roll,
            pitch: (pitch.clamp(-1.0, 1.0) * 127.0).round() as i8,
            ..self
        }
    }

    pub fn with_reset(self, reset: Reset) -> Self {
        Self { reset, ..self }
    }

    /// In `[-1, 1]`, forward positive. A peer may send -128, which counts as full back.
    pub fn pitch(self) -> f32 {
        (f32::from(self.pitch) / 127.0).max(-1.0)
    }

    pub fn with_drift(self, drift: bool) -> Self {
        Self { drift, ..self }
    }

    pub fn with_turbo(self, turbo: bool) -> Self {
        Self { turbo, ..self }
    }

    pub fn with_jump(self, jump: bool) -> Self {
        Self { jump, ..self }
    }

    pub fn with_thrust(self, thrust: bool) -> Self {
        Self { thrust, ..self }
    }

    /// In `[-1, 1]`, right positive. A peer may send -128, which counts as full left.
    pub fn steer(self) -> f32 {
        (f32::from(self.steer) / 127.0).max(-1.0)
    }
}

/// How a car drives. Loaded from a file by the server, so the feel can be tuned without
/// recompiling.
#[derive(Debug, Clone, PartialEq, Deserialize, Encode, Decode)]
#[serde(deny_unknown_fields)]
pub struct CarTuning {
    /// Speed reached while accelerating, in m/s.
    pub top_speed: f32,
    /// Acceleration from standstill, in m/s². It fades linearly to zero at top speed.
    pub acceleration: f32,
    /// Deceleration when not accelerating, in m/s².
    pub coasting: f32,
    /// How quickly speed above `top_speed` bleeds away, per second: what a boost or a dive gave
    /// beyond it fades by this share of itself every second, a lot of it quickly and the last of
    /// it slowly. Low keeps the momentum, so a dive carries the car past top speed and a boost
    /// lingers; zero keeps it for good.
    pub overspeed_drag: f32,
    /// Turning radius at full lock when slow, in meters.
    pub turn_radius_slow: f32,
    /// Turning radius at full lock at top speed. In between, the radius follows the speed
    /// linearly. Wider at speed keeps the car controllable.
    pub turn_radius_fast: f32,
    /// The car steers at least as if it were going this fast, in m/s. Without a brake there is no
    /// reverse, so this is what lets a car stopped against a wall turn away from it.
    pub min_steering_speed: f32,
    /// How quickly the steering follows the stick, per second. It closes that share of the gap per
    /// second, most of it at first: it moves on the very tick the stick does, so there is no delay
    /// before the car turns, and eases in as it gets there, so it turns gently at first and a
    /// little more as the steering comes round. Most of the way in `2 / steering_rate` seconds.
    pub steering_rate: f32,
    /// The fastest the car's rotation can change, in degrees per second per second: its weight.
    /// The rotation starts on the very tick the steering does and gathers speed steadily, and
    /// once the stick lets go it dies away the same way, the car carrying on round a little. A
    /// small correction never meets it; a full turn of the wheel, a drift carried over to the
    /// other side or a slalom does. While drifting, it is the rotation of the travel.
    pub yaw_acceleration: f32,
    /// How quickly sliding sideways dies out, per second, when not drifting. Higher feels like
    /// rails.
    pub grip: f32,
    /// Pull down the slopes of the road, in m/s² (9.81 is Earth's). It slows a car climbing, speeds
    /// one diving and draws one toward the inside of a banked turn; zero makes the relief and the
    /// banking purely visual.
    pub gravity: f32,
    /// The road's hold on the car, which grows with the square of its speed up to top speed, as
    /// an aerodynamic downforce: at top speed the car is pressed into the road `1 + downforce`
    /// times as hard as at rest (see `Car::load`). The tighter hold makes the grip that much
    /// stronger, the nose unscrew that much less into a gripping turn and the body swing that
    /// much less across a drift's travel, the car going more where it points; and over the road
    /// it pulls a car coming down from a hop that much harder. Zero is no hold beyond the grip.
    pub downforce: f32,

    /// How far a gripping car's nose must unscrew into a turn, in degrees, for it to break into a
    /// drift: turning hard enough does it without the button (see `grip_swing_angle`). A tap of
    /// the button does it at once.
    pub drift_entry_angle: f32,
    /// How far the nose unscrews into a turn while the car grips, in degrees, at full lock at top
    /// speed: the body swings off the travel in proportion to how hard the car turns, tail out,
    /// without carrying the car anywhere. Past `drift_entry_angle`, it has broken into a drift.
    pub grip_swing_angle: f32,
    /// How far the body swings off the travel in a drift, in degrees, with the steering fully into
    /// the drift. Most of it comes with the first half of the steering's travel, easing in from
    /// the center: with the steering a share `s` of the way into the drift, the angle is
    /// `1 - (1 - s)²` of this. There is none with the steering centered or against the drift.
    pub drift_angle: f32,
    /// How quickly the body's swing gathers speed, in degrees per second per second. The body comes
    /// off the travel on the very tick a drift starts, slowly, and swings faster and faster, rather
    /// than lunging round at once; it slows down the same way as it reaches its angle, and swings
    /// back into line the same way. A drift thrown with the button starts its swing at
    /// `drift_kick_swing` instead, and only brakes at this rate.
    pub drift_swing_acceleration: f32,
    /// The fastest the body swings, in degrees per second.
    pub drift_swing_rate: f32,
    /// Radius of the curve the car travels on while drifting with the stick fully into the drift
    /// and the body swung fully out, in meters. The stick sets the curve directly: the car does not
    /// run wide. The curve tightens from the gripping car's to this one as the body swings out.
    pub drift_radius_tight: f32,
    /// What holding the drift button multiplies the drift radius by, from 0 to 1: the button
    /// tightens the turn beyond what the stick alone gives.
    pub drift_button_tighten: f32,
    /// Deceleration while the drift button is held on the road, in a drift or not, in m/s², from
    /// the moment it is pressed. A drift that holds nothing costs none.
    pub drift_button_drag: f32,
    /// How much more holding the button drags for every second it is held, in m/s² per second: a
    /// drift tightened for long brakes harder and harder, so the button has to be let go of.
    pub drift_button_drag_ramp: f32,
    /// How much faster a drift charges while the button is held, from 1 (no faster): holding the
    /// button is how a drift is made to pay (since v0.1.78).
    pub drift_button_charge: f32,
    /// The share of `drift_angle` the body swings out to while the button is held, from 0 to 1: a
    /// held drift stays under control, less thrown across its travel (since v0.1.78).
    pub drift_button_angle: f32,
    /// Seconds a press of the drift button is remembered for. A thumb often lands on the button a
    /// moment before the stick has left the center; without this, that press started nothing.
    pub drift_press_buffer: f32,
    /// Charge a drift needs before it gives any boost, in seconds.
    pub drift_min_charge: f32,
    /// Seconds of boost per second of charge beyond the minimum.
    pub drift_boost_rate: f32,
    /// Longest boost a single drift can give, in seconds.
    pub drift_max_boost: f32,
    /// Seconds of boost a speed pad gives, counted from when the car leaves it (see
    /// [`crate::track::Pad`]).
    pub pad_boost: f32,
    /// Top speed while boosting, in m/s. Above `top_speed`.
    pub boost_top_speed: f32,
    /// Acceleration while boosting, in m/s². It pushes in full up to `top_speed`, then fades to zero
    /// at `boost_top_speed`, so a boost is felt even at top speed. A boost pushes whether the
    /// accelerator is pressed or not.
    pub boost_acceleration: f32,
    /// Seconds of boost for a perfect start: pressing the accelerator right at the start. Lesser
    /// starts get a share of it (see [`StartGrade`](super::race::StartGrade)).
    pub start_boost: f32,
    /// Charges of turbo a second of drift charge fills: at 0.2, a charge of turbo for every five
    /// seconds of charge, which the tightest drifts build in a little over three.
    pub turbo_fill: f32,
    /// Seconds a charge of turbo boosts for.
    pub turbo_seconds: f32,
    /// Top speed while the turbo fires, in m/s. Above `top_speed`.
    pub turbo_top_speed: f32,
    /// Acceleration while the turbo fires, in m/s², fading out toward `turbo_top_speed` the way a
    /// boost's does.
    pub turbo_acceleration: f32,

    /// The jump, as in Rocket Racing: a press lifts the car off the road at `jump_speed` (m/s),
    /// and what pulls it back down is `air_gravity` (m/s², stronger than the road's `gravity`, so
    /// a hop is short and snappy). The thrust held in the air, once the hop has had `thrust_delay`
    /// (s), lights the thruster under the car, which pushes up at `thrust_acceleration` (m/s²),
    /// less and less as it nears `thrust_ceiling` (m), so it climbs and then hovers where the push
    /// and the pull meet, for as long as the tank holds: `thrust_seconds` of thrust, filled again on
    /// the road at `thrust_recharge` seconds per second. In the air the car neither feels the
    /// slope nor touches a pad.
    pub jump_speed: f32,
    pub air_gravity: f32,
    pub thrust_delay: f32,
    pub thrust_acceleration: f32,
    pub thrust_ceiling: f32,
    pub thrust_seconds: f32,
    pub thrust_recharge: f32,
    /// The thruster's ignition, once a flight: the car's climb is brought up to at least
    /// `thrust_kick` (m/s) on the tick it lights, so the thrust is felt as a second push after
    /// the hop rather than as the hop going on. While it burns, `thrust_damping` (per second)
    /// holds back the climb, and the fall, so the car settles at its hover instead of bobbing
    /// round it, and a thruster lit while falling catches the car.
    pub thrust_kick: f32,
    pub thrust_damping: f32,
    /// In the air nothing grips: the travel keeps its direction and follows the nose only at
    /// `air_grip` per second, where the road's `grip` holds it at once, and the nose itself turns
    /// at `air_steering` of what the stick asks on the road. A drifting car's travel follows the
    /// same way. Since v0.1.53; before it the car steered in the air as on the road.
    pub air_grip: f32,
    pub air_steering: f32,
    /// The Dash (since v0.1.70): how fast it throws the car sideways at the wall, in m/s, for
    /// how long, in seconds, and how long before another dash or roll, in seconds.
    pub dash_speed: f32,
    /// Since v1.0.0-rc1 the dash goes only to a wall no farther than `dash_reach` (m), taking the
    /// time it needs at `dash_speed`, at most `dash_time`, and lands the car on it softly, pressed
    /// flat against it for `dash_press` (s). A wall farther off, or none, makes it a barrel roll
    /// that moves the car over by `dash_speed` for `dash_nudge` (s).
    pub dash_time: f32,
    pub dash_wait: f32,
    pub dash_reach: f32,
    pub dash_press: f32,
    pub dash_nudge: f32,
    /// How long a barrel roll takes, in seconds: a Dash with the stick at rest.
    pub roll_time: f32,
    /// The Air Roll (since v0.1.70): how much of what the stick asks on the road the nose turns, how
    /// fast the travel follows it, per second, how hard the stick pushed forward dives, and how
    /// hard pulled back it holds the car up, in m/s² (less than `air_gravity`, so it glides but
    /// never climbs without the thruster).
    pub air_roll_steering: f32,
    pub air_roll_grip: f32,
    pub air_roll_dive: f32,
    pub air_roll_lift: f32,
    /// How far over the Air Roll tilts the car with the stick fully to a side, and its nose with
    /// the stick fully forward, in degrees: what it needs to land on one wheel.
    pub air_roll_tilt: f32,
    pub air_roll_nose: f32,
    /// The dodge, a press of the dash in the air (since v1.0.0-rc.64): a barrel roll that throws
    /// the car the way its body points by `dodge_speed` (m/s), less the nearer it is to
    /// `dodge_top_speed` (m/s), and nothing past it. Once a flight.
    pub dodge_speed: f32,
    pub dodge_top_speed: f32,
    /// Coming down flat, the road takes this share, from 0 to 1, of what the car has beyond its
    /// top speed, unless a boost is pushing it. Landing on one wheel it takes nothing, and nothing
    /// for `wheel_time` (s) after: long enough to jump again.
    pub landing_loss: f32,
    pub wheel_time: f32,
    /// As a drift's body swings back into line, the travel turns to meet it by this share of the
    /// way the body closes, and when the drift ends this share of what is left becomes a slide
    /// the grip takes up: the car comes out of its slide on a curve, as a real one does, instead
    /// of running on straight while the body alone swings back. Since v0.1.53.
    pub drift_exit_share: f32,
    /// A drift started by a press of the button with the stick turned turns in at once (since
    /// v0.1.54, one number since v0.1.57): for `drift_kick_time` seconds at full lock and top
    /// speed, less as the stick is turned less, the rotation's weight is [`DRIFT_KICK_WEIGHT`]
    /// times lighter, so it reaches what the stick asks almost at once; after it the drift goes
    /// on as slowly as ever and the stick tightens or opens it. A drift the car breaks into by
    /// turning hard has none.
    pub drift_kick_time: f32,
    /// The same press throws the body round on its own axis (since v0.1.55): it starts swinging
    /// out at `drift_kick_swing` (degrees per second, at full lock and top speed) and brakes
    /// onto its angle at `drift_swing_acceleration`, so the car is seen to pivot at once, the
    /// path itself turning no faster for it.
    pub drift_kick_swing: f32,
    /// A new press of the drift button during a drift, the stick into it, is a jolt (since
    /// v1.0.0-rc6): the rotation thrown further into the turn by `drift_tap_yaw` and the body by
    /// `drift_tap_swing`, both in degrees per second, which the car's weight then takes back.
    pub drift_tap_yaw: f32,
    pub drift_tap_swing: f32,

    /// Radius of the circle the car collides as, in meters.
    pub collision_radius: f32,
    /// Share of the speed into a wall that bounces back, from 0 to 1.
    pub wall_bounce: f32,
    /// Speed along the wall that a hit takes away, per m/s of the hit: the friction of the
    /// impact. A graze costs little and a blow at an angle a lot, and the car, slow to get back up
    /// to speed, pays for it a while.
    pub wall_impact_friction: f32,
    /// How quickly scraping along a wall slows the car, per second.
    pub wall_friction: f32,
    /// How quickly a wall turns a car that runs into it along itself, per second: the wall
    /// deflects the car, which comes away from it instead of grinding on with its nose in. High,
    /// so it is done in a few ticks, each of which is another hit; the body swings round after
    /// it in its own time. Zero leaves the car pointing where it did.
    pub wall_alignment: f32,
}

impl CarTuning {
    /// Rejects values that would break the simulation, such as a zero radius dividing by zero.
    /// The handling's main numbers, which a custom lobby may scale (since v1.0.0-rc.54, the user's
    /// word "Pour les core mechanics, je vais essayer d'affiner de mon côté, donc ajoute un menu pour
    /// changer les constantes principales en mode custom/lobby"): each by its name in `car.ron` and
    /// the name a menu shows.
    pub const TWEAKABLE: [(&'static str, &'static str); 13] = [
        ("top_speed", "TOP SPEED"),
        ("acceleration", "ACCELERATION"),
        ("grip", "GRIP"),
        ("steering_rate", "STEERING"),
        ("yaw_acceleration", "TURN-IN"),
        ("downforce", "DOWNFORCE"),
        ("drift_button_drag", "DRIFT BRAKING"),
        ("drift_angle", "DRIFT ANGLE"),
        ("drift_kick_swing", "DRIFT KICK"),
        ("drift_tap_yaw", "DRIFT TAP"),
        ("boost_top_speed", "BOOST SPEED"),
        ("turbo_top_speed", "TURBO SPEED"),
        ("jump_speed", "JUMP"),
    ];

    fn tweakable_mut(&mut self, name: &str) -> Option<&mut f32> {
        Some(match name {
            "top_speed" => &mut self.top_speed,
            "acceleration" => &mut self.acceleration,
            "grip" => &mut self.grip,
            "steering_rate" => &mut self.steering_rate,
            "yaw_acceleration" => &mut self.yaw_acceleration,
            "downforce" => &mut self.downforce,
            "drift_button_drag" => &mut self.drift_button_drag,
            "drift_angle" => &mut self.drift_angle,
            "drift_kick_swing" => &mut self.drift_kick_swing,
            "drift_tap_yaw" => &mut self.drift_tap_yaw,
            "boost_top_speed" => &mut self.boost_top_speed,
            "turbo_top_speed" => &mut self.turbo_top_speed,
            "jump_speed" => &mut self.jump_speed,
            _ => return None,
        })
    }

    /// The value of the tweakable number `name`.
    pub fn tweakable(&self, name: &str) -> Option<f32> {
        self.clone().tweakable_mut(name).map(|value| *value)
    }

    /// This tuning with each named number of [`Self::TWEAKABLE`] multiplied by its factor; an error
    /// for a name that is not one, or a result that does not hold together.
    pub fn tweaked<'a>(
        &self,
        tweaks: impl IntoIterator<Item = (&'a str, f32)>,
    ) -> Result<CarTuning, String> {
        let mut tuning = self.clone();
        for (name, factor) in tweaks {
            let value = tuning
                .tweakable_mut(name)
                .ok_or_else(|| format!("{name} cannot be changed in a lobby"))?;
            *value *= factor;
        }
        tuning.validate()?;
        Ok(tuning)
    }

    pub fn validate(&self) -> Result<(), String> {
        let positive = [
            ("top_speed", self.top_speed),
            ("acceleration", self.acceleration),
            ("turn_radius_slow", self.turn_radius_slow),
            ("turn_radius_fast", self.turn_radius_fast),
            ("steering_rate", self.steering_rate),
            ("yaw_acceleration", self.yaw_acceleration),
            ("drift_entry_angle", self.drift_entry_angle),
            ("grip_swing_angle", self.grip_swing_angle),
            ("drift_angle", self.drift_angle),
            ("drift_swing_acceleration", self.drift_swing_acceleration),
            ("drift_swing_rate", self.drift_swing_rate),
            ("drift_button_tighten", self.drift_button_tighten),
            ("drift_button_charge", self.drift_button_charge),
            ("drift_button_angle", self.drift_button_angle),
            ("drift_radius_tight", self.drift_radius_tight),
            ("boost_top_speed", self.boost_top_speed),
            ("boost_acceleration", self.boost_acceleration),
            ("turbo_seconds", self.turbo_seconds),
            ("turbo_top_speed", self.turbo_top_speed),
            ("turbo_acceleration", self.turbo_acceleration),
            ("jump_speed", self.jump_speed),
            ("air_gravity", self.air_gravity),
            ("thrust_ceiling", self.thrust_ceiling),
            ("collision_radius", self.collision_radius),
        ];
        let non_negative = [
            ("coasting", self.coasting),
            ("overspeed_drag", self.overspeed_drag),
            ("min_steering_speed", self.min_steering_speed),
            ("grip", self.grip),
            ("gravity", self.gravity),
            ("downforce", self.downforce),
            ("drift_button_drag", self.drift_button_drag),
            ("drift_button_drag_ramp", self.drift_button_drag_ramp),
            ("drift_min_charge", self.drift_min_charge),
            ("drift_boost_rate", self.drift_boost_rate),
            ("drift_max_boost", self.drift_max_boost),
            ("pad_boost", self.pad_boost),
            ("start_boost", self.start_boost),
            ("wall_impact_friction", self.wall_impact_friction),
            ("wall_friction", self.wall_friction),
            ("wall_alignment", self.wall_alignment),
            ("drift_press_buffer", self.drift_press_buffer),
            ("turbo_fill", self.turbo_fill),
            ("thrust_kick", self.thrust_kick),
            ("thrust_damping", self.thrust_damping),
            ("air_grip", self.air_grip),
            ("air_steering", self.air_steering),
            ("dash_speed", self.dash_speed),
            ("dash_time", self.dash_time),
            ("dash_wait", self.dash_wait),
            ("dash_reach", self.dash_reach),
            ("dash_press", self.dash_press),
            ("dash_nudge", self.dash_nudge),
            ("roll_time", self.roll_time),
            ("air_roll_steering", self.air_roll_steering),
            ("air_roll_grip", self.air_roll_grip),
            ("air_roll_dive", self.air_roll_dive),
            ("air_roll_lift", self.air_roll_lift),
            ("air_roll_tilt", self.air_roll_tilt),
            ("air_roll_nose", self.air_roll_nose),
            ("dodge_speed", self.dodge_speed),
            ("landing_loss", self.landing_loss),
            ("wheel_time", self.wheel_time),
            ("drift_exit_share", self.drift_exit_share),
            ("drift_kick_time", self.drift_kick_time),
            ("drift_kick_swing", self.drift_kick_swing),
            ("drift_tap_yaw", self.drift_tap_yaw),
            ("drift_tap_swing", self.drift_tap_swing),
        ];
        for (name, value) in positive {
            if !(value.is_finite() && value > 0.0) {
                return Err(format!("{name} must be a positive number, not {value}"));
            }
        }
        for (name, value) in non_negative {
            if !(value.is_finite() && value >= 0.0) {
                return Err(format!(
                    "{name} must be zero or a positive number, not {value}"
                ));
            }
        }
        for (name, value) in [
            ("air_steering", self.air_steering),
            ("drift_exit_share", self.drift_exit_share),
            ("landing_loss", self.landing_loss),
        ] {
            if value > 1.0 {
                return Err(format!("{name} must be at most 1, not {value}"));
            }
        }
        if !(self.dodge_top_speed.is_finite() && self.dodge_top_speed > 0.0) {
            return Err(format!(
                "dodge_top_speed must be a positive number, not {}",
                self.dodge_top_speed
            ));
        }
        if self.drift_button_charge < 1.0 {
            return Err(format!(
                "drift_button_charge must be at least 1, not {}",
                self.drift_button_charge
            ));
        }
        if self.drift_button_angle > 1.0 {
            return Err(format!(
                "drift_button_angle must be at most 1, not {}",
                self.drift_button_angle
            ));
        }
        if self.drift_button_tighten > 1.0 {
            return Err(format!(
                "drift_button_tighten must be at most 1, not {}",
                self.drift_button_tighten
            ));
        }
        // A body that never swung past the exit angle would end every drift as it began, held into
        // the road at top speed included.
        if DRIFT_EXIT_ANGLE >= self.drift_angle / (1.0 + self.downforce) {
            return Err(format!(
                "drift_angle / (1 + downforce) must be above {DRIFT_EXIT_ANGLE} degrees, where a drift ends, not {}",
                self.drift_angle / (1.0 + self.downforce)
            ));
        }
        for (name, value) in [
            ("drift_entry_angle", self.drift_entry_angle),
            ("drift_angle", self.drift_angle),
        ] {
            if value >= 90.0 {
                return Err(format!("{name} must be below 90 degrees, not {value}"));
            }
        }
        if self.boost_top_speed <= self.top_speed {
            return Err(format!(
                "boost_top_speed must be above top_speed, not {}",
                self.boost_top_speed
            ));
        }
        if self.turbo_top_speed <= self.top_speed {
            return Err(format!(
                "turbo_top_speed must be above top_speed, not {}",
                self.turbo_top_speed
            ));
        }
        if !(0.0..=1.0).contains(&self.wall_bounce) {
            return Err(format!(
                "wall_bounce must be between 0 and 1, not {}",
                self.wall_bounce
            ));
        }
        Ok(())
    }
}

impl Car {
    /// A car standing still.
    pub fn new(position: Vec2, heading: f32) -> Self {
        Self {
            position,
            heading,
            ..Self::default()
        }
    }

    /// A car standing still on a starting grid slot.
    pub fn on_grid(track: &Track, slot: usize) -> Self {
        let (position, heading) = track.grid_slot(slot);
        Self {
            road: Some(track.grid_distance(slot)),
            ..Self::new(position, heading)
        }
    }

    pub fn forward(&self) -> Vec2 {
        Vec2::from_angle(self.heading)
    }

    /// Speed along the heading. Negative only briefly, after bouncing off a wall.
    pub fn forward_speed(&self) -> f32 {
        self.velocity.dot(self.forward())
    }

    pub fn is_drifting(&self) -> bool {
        self.drift != 0
    }

    /// Where the body points: the heading, swung across by the drift angle (see [`Car::body`]).
    pub fn body_heading(&self) -> f32 {
        wrap_angle(self.heading + self.body)
    }

    /// Seconds of boost that letting go of the drift would give now: what its charge is worth,
    /// raised to what its tier pays (see [`DRIFT_TIERS`]).
    pub fn pending_boost(&self, tuning: &CarTuning) -> f32 {
        if !self.is_drifting() || tuning.drift_max_boost <= 0.0 {
            return 0.0;
        }
        let earned = ((self.drift_charge - tuning.drift_min_charge) * tuning.drift_boost_rate)
            .clamp(0.0, tuning.drift_max_boost);
        let tier = drift_tier(earned / tuning.drift_max_boost);
        let floor = match tier {
            0 => 0.0,
            tier => DRIFT_TIERS[usize::from(tier) - 1].1 * tuning.drift_max_boost,
        };
        earned.max(floor).min(tuning.drift_max_boost)
    }

    /// The tier this drift's charge stands at, from 0 to 3 (see [`DRIFT_TIERS`]); 0 out of a drift.
    pub fn drift_tier(&self, tuning: &CarTuning) -> u8 {
        if !self.is_drifting() || tuning.drift_max_boost <= 0.0 {
            return 0;
        }
        let earned = ((self.drift_charge - tuning.drift_min_charge) * tuning.drift_boost_rate)
            .clamp(0.0, tuning.drift_max_boost);
        drift_tier(earned / tuning.drift_max_boost)
    }

    /// Whether the car is off the road: in a jump, or falling through a gap.
    /// How hard the road holds the car: 1 at rest, growing with the square of its speed to
    /// `1 + downforce` at top speed, and no more beyond it (since v1.0.0-rc.26, the user's word "Il
    /// faut qu'il y ait une force d'adhérence avec la route"; docs/simulation.md#held-by-the-road).
    pub fn load(&self, tuning: &CarTuning) -> f32 {
        let share = (self.velocity.length() / tuning.top_speed).min(1.0);
        1.0 + tuning.downforce * share * share
    }

    pub fn is_airborne(&self) -> bool {
        self.altitude != 0.0
    }

    /// Whether the car has sunk under the level of the road, too low to land on it again.
    pub fn is_falling(&self) -> bool {
        self.altitude <= -LIP
    }

    /// Whether the car is off its course, and being counted out (see [`Car::astray`]).
    pub fn is_astray(&self) -> bool {
        self.astray > 0.0
    }

    /// Brings a car that fell back onto the road at the last gate it passed, on the centerline,
    /// heading down the road at [`RESPAWN_SPEED_SHARE`] of top speed. It keeps its turbo meter;
    /// everything it was doing in the air is gone.
    fn respawn(&mut self, tuning: &CarTuning, track: &Track) {
        let gate = track.gates()[usize::from(self.checkpoint).min(track.gates().len() - 1)];
        let point = track.point_at(gate);
        let heading = point.direction.to_angle();
        *self = Self {
            position: point.position,
            velocity: point.direction * tuning.top_speed * RESPAWN_SPEED_SHARE,
            road: Some(gate),
            heading,
            turbo: self.turbo,
            thrust: tuning.thrust_seconds,
            checkpoint: self.checkpoint,
            respawns: self.respawns.wrapping_add(1),
            passed: self.passed,
            // Held through the fall, the buttons must be let go before they count again.
            drift_button: self.drift_button,
            turbo_button: self.turbo_button,
            jump_button: self.jump_button,
            thrust_button: self.thrust_button,
            dash_button: self.dash_button,
            reset_button: self.reset_button,
            ..Self::default()
        };
    }

    /// Brings the car back to its last gate because its driver asked: as it was when it passed it
    /// (`Reset::AsPassed`), or standing still on it pointing down the road (`Reset::Standing`, and
    /// "as passed" before it has passed any). It keeps its turbo meter, and its tank is full.
    fn reset_to(&mut self, kind: Reset, tuning: &CarTuning, track: &Track) {
        let gate = track.gates()[usize::from(self.checkpoint).min(track.gates().len() - 1)];
        let point = track.point_at(gate);
        let (position, velocity, heading) = match (kind, self.passed) {
            (Reset::AsPassed, Some(passed)) => (passed.position, passed.velocity, passed.heading),
            _ => (point.position, Vec2::ZERO, point.direction.to_angle()),
        };
        *self = Self {
            position,
            velocity,
            heading,
            road: Some(gate),
            turbo: self.turbo,
            thrust: tuning.thrust_seconds,
            checkpoint: self.checkpoint,
            respawns: self.respawns.wrapping_add(1),
            passed: self.passed,
            drift_button: self.drift_button,
            turbo_button: self.turbo_button,
            jump_button: self.jump_button,
            thrust_button: self.thrust_button,
            dash_button: self.dash_button,
            reset_button: true,
            ..Self::default()
        };
    }

    /// The dodge: once a flight, a press of the dash in the air rolls the car right round, quickly,
    /// to the side of the stick, and throws it the way its body points. What Rocket Racing chains
    /// its hops with (since v1.0.0-rc.64, the user's word "Après le jump, on doit pouvoir air
    /// dodge et ca nous fait faire un tonneau rapide dans la direction de la voiture").
    fn dodge(&mut self, input: CarInput, tuning: &CarTuning) {
        self.dodged = true;
        let steer = input.steer();
        self.roll = tuning.roll_time;
        self.roll_side = if steer.abs() >= DASH_STICK {
            if steer > 0.0 { 1 } else { -1 }
        } else if self.is_drifting() {
            self.drift
        } else {
            1
        };
        self.climb = self.climb.max(DODGE_LIFT);
        let share = (1.0 - self.velocity.length() / tuning.dodge_top_speed).max(0.0);
        let body = Vec2::from_angle(self.body_heading());
        let before = self.velocity;
        self.velocity += body * tuning.dodge_speed * share;
        if self.is_drifting() && before.length_squared() > 1e-6 {
            // The travel bent toward the nose, which stays where it was pointing.
            let bent = before.angle_to(self.velocity);
            self.heading = wrap_angle(self.heading + bent);
            self.body -= bent;
        }
    }

    /// Whether the car holds its line: with the drift button held in the air, its orientation, its
    /// travel and its drift stay as they were when it left the road, whatever the stick does,
    /// which is then free to tilt it; and so on the one wheel it lands on, until it is down on the
    /// four (since v1.0.0-rc.64, the user's word "Si maintient la touche de drift en thrustant
    /// et/ou jumpant, cela doit conserver notre orientation et notre niveau de drift").
    fn holds_its_line(&self, input: CarInput) -> bool {
        input.drift && (self.is_airborne() || self.wheel > 0.0)
    }

    /// How far round a barrel roll the car is, in radians, its right side going down positive:
    /// eased in and out, as it is drawn.
    pub fn rolled(&self, tuning: &CarTuning) -> f32 {
        let (share, side) = self.roll_share(tuning);
        side * std::f32::consts::TAU * share * share * (3.0 - 2.0 * share)
    }

    /// Tilts the car in the air with the Air Roll, and brings it back level on the road. In the
    /// air, let go of, it keeps its tilt; its nose dips as it falls.
    fn lean(&mut self, input: CarInput, tuning: &CarTuning, dt: f32) {
        if !self.is_airborne() {
            let rate = if self.wheel > 0.0 {
                LEVEL_ON_WHEEL
            } else {
                LEVEL_ON_ROAD
            };
            self.tilt *= decay(rate, dt);
            self.nose *= decay(rate, dt);
            if self.tilt.abs() < 1e-3 {
                self.tilt = 0.0;
            }
            if self.nose.abs() < 1e-3 {
                self.nose = 0.0;
            }
            return;
        }
        let eased = 1.0 - decay(TILT_RATE, dt);
        let mut nose = (-self.climb * NOSE_PER_FALL).clamp(-NOSE_MOST, NOSE_MOST);
        if input.air_roll {
            let tilt = tuning.air_roll_tilt.to_radians() * input.steer();
            self.tilt += (tilt - self.tilt) * eased;
            nose += tuning.air_roll_nose.to_radians() * input.pitch();
        }
        self.nose += (nose - self.nose) * eased;
    }

    /// The car comes down on the road. Tilted, it lands on one wheel and keeps all its speed;
    /// flat, the road takes back a share of what it has beyond its top speed. A barrel roll that
    /// is far enough round counts: the car lands on whatever it has turned to.
    fn land(&mut self, tuning: &CarTuning) {
        self.dodged = false;
        if self.airtime < LANDING_AIRTIME {
            return;
        }
        let tilt = wrap_angle(self.tilt + self.rolled(tuning));
        let degrees = tilt.abs().to_degrees();
        if (WHEEL_TILT.0..=WHEEL_TILT.1).contains(&degrees) {
            self.tilt = tilt;
            self.roll = 0.0;
            self.wheel = tuning.wheel_time;
        } else if !self.is_boosting() {
            let speed = self.velocity.length();
            let excess = speed - tuning.top_speed;
            if excess > 0.0 {
                self.velocity *= (speed - excess * tuning.landing_loss) / speed;
            }
        }
    }

    /// A press of the dash button, once the last dash or roll has had `dash_wait`. With the stick
    /// to a side and the wall on that side within `dash_reach`, the car is thrown at it for the
    /// time it takes to get there, and lands on it pressed flat; with the wall farther off, or
    /// none, a barrel roll to that side that moves the car over a little; with the stick at rest, a
    /// barrel roll.
    fn start_dash(&mut self, input: CarInput, tuning: &CarTuning, track: &Track, dt: f32) {
        self.dash = (self.dash - dt).max(0.0);
        self.roll = (self.roll - dt).max(0.0);
        self.pressed = (self.pressed - dt).max(0.0);
        self.dash_wait = (self.dash_wait - dt).max(0.0);
        let pressed = input.dash && !self.dash_button;
        self.dash_button = input.dash;
        if pressed && self.is_airborne() {
            if !self.dodged {
                self.dodge(input, tuning);
            }
            return;
        }
        if !pressed || self.dash_wait > 0.0 {
            return;
        }
        self.dash_wait = tuning.dash_wait;
        self.pressed = 0.0;
        let steer = input.steer();
        if steer.abs() < DASH_STICK {
            self.roll = tuning.roll_time;
            self.roll_side = if self.yaw_rate > 0.0 { -1 } else { 1 };
            return;
        }
        let side: i8 = if steer > 0.0 { 1 } else { -1 };
        self.dash_side = side;
        let reach = self
            .wall_distance(side, tuning, track)
            .filter(|distance| *distance <= tuning.dash_reach);
        let time = match reach {
            Some(distance) if tuning.dash_speed > 0.0 => {
                (distance / tuning.dash_speed + 2.0 * dt).min(tuning.dash_time)
            }
            _ => {
                // Too far: a roll toward that side, and a nudge.
                self.roll = tuning.roll_time;
                self.roll_side = side;
                tuning.dash_nudge
            }
        };
        self.dash = time;
        self.dash_length = time;
    }

    /// How far the car is from the wall on its `side` (1 right, -1 left), straight across from
    /// it, to where it would touch it; `None` where no wall stands, beyond a breach, in a gap or
    /// in the air.
    fn wall_distance(&self, side: i8, tuning: &CarTuning, track: &Track) -> Option<f32> {
        if self.is_airborne() {
            return None;
        }
        let here = track.project_near(self.position, self.road);
        if !track.within_walls(&here) || track.in_gap(here.distance) {
            return None;
        }
        let across = -self.forward().perp() * f32::from(side);
        let left = track.point_at(here.distance).direction.perp();
        let toward_left = across.dot(left);
        if toward_left.abs() < 0.2 {
            return None;
        }
        let limit = track.half_width_at(here.distance) - tuning.collision_radius;
        let wall = limit * toward_left.signum();
        if track.breached(
            here.distance,
            wall + toward_left.signum() * tuning.collision_radius,
        ) {
            return None;
        }
        Some(((wall - here.lateral) / toward_left).max(0.0))
    }

    /// While a dash lasts, the car's sideways speed toward its side is kept up to `dash_speed`:
    /// it is thrown across the road until the wall stops it.
    fn dash_across(&mut self, tuning: &CarTuning) {
        if self.dash <= 0.0 {
            return;
        }
        let right = -self.forward().perp();
        let side = f32::from(self.dash_side);
        let toward = self.velocity.dot(right) * side;
        if toward < tuning.dash_speed {
            self.velocity += right * side * (tuning.dash_speed - toward);
        }
    }

    /// How far over a car is rolled onto the wall a Dash took it to, from 0 to 1, and to
    /// which side: rolling as it goes across, flat against it while pressed, and back off it over
    /// the last fifth of a second.
    pub fn press_share(&self) -> (f32, f32) {
        let side = f32::from(self.dash_side);
        if self.pressed > 0.0 {
            return ((self.pressed / PRESS_RELEASE).min(1.0), side);
        }
        if self.dash > 0.0 && self.roll <= 0.0 && self.dash_length > 0.0 {
            return ((1.0 - self.dash / self.dash_length).clamp(0.0, 1.0), side);
        }
        (0.0, 0.0)
    }

    /// How far round a barrel roll is, from 0 to 1, and its side, for drawing it.
    pub fn roll_share(&self, tuning: &CarTuning) -> (f32, f32) {
        if self.roll <= 0.0 || tuning.roll_time <= 0.0 {
            return (0.0, 0.0);
        }
        (
            1.0 - self.roll / tuning.roll_time,
            f32::from(self.roll_side),
        )
    }

    /// Moves the car's last gate on when it drives across the next one, from `before` to `after`
    /// meters along the lap. Only the next gate counts, crossed forward by a step a car can
    /// drive: gates are passed in order or not at all.
    fn pass_gates(&mut self, track: &Track, before: f32, after: f32, over: bool) {
        let gates = track.gates();
        let next = (usize::from(self.checkpoint) + 1) % gates.len();
        let step = crate::race::wrapped_delta(after - before, track.length());
        // A gate is a line across the road: flying past it beside the road passes nothing.
        if over
            && step > 0.0
            && step < MAX_STEP
            && (gates[next] - before).rem_euclid(track.length()) < step
        {
            self.checkpoint = next as u8;
            self.passed = Some(Passed {
                position: self.position,
                velocity: self.velocity,
                heading: self.heading,
            });
        }
    }

    /// The jump and the thruster: a press of the jump on the road hops the car; the thrust held in
    /// the air, once the hop has had `thrust_delay`, lights the thruster with a kick and keeps it
    /// pushing while the tank lasts, as often as it is pressed again; and the pull of
    /// `air_gravity` brings the car back down onto the road under it.
    ///
    /// Where there is no road (`road`), over a gap or beyond the walls, there is nothing to come
    /// down onto: a car that gets there on the road falls, and lands again only if it gets back
    /// over road before it has sunk under its lip. Between the walls (`inside`) a car that has
    /// sunk that low is under the road, or in a gap, where the thruster can do nothing for it;
    /// beyond them it can still push the car up toward a road that stands higher.
    ///
    /// Heights in the air are the car's own: `climb` is how fast it rises in the world, not above
    /// the road. On the road it is the road's own rise (`road_rate`), so a car that leaves a
    /// climbing road, by a jump or off a lip, carries that climb into the air, and one that leaves
    /// a diving road falls with it.
    fn fly(
        &mut self,
        input: CarInput,
        tuning: &CarTuning,
        road: bool,
        inside: bool,
        road_rate: f32,
        dt: f32,
    ) {
        let pressed = input.jump && !self.jump_button;
        self.jump_button = input.jump;
        let thrust_pressed = input.thrust && !self.thrust_button;
        self.thrust_button = input.thrust;
        self.thrusting = false;
        let on_road = self.altitude == 0.0;
        // The height this tick is measured from: a car that was on the road moved with it.
        let reference = if on_road { road_rate } else { 0.0 };
        if on_road {
            self.thrust = (self.thrust + tuning.thrust_recharge * dt).min(tuning.thrust_seconds);
            self.airtime = 0.0;
            self.ignited = false;
            self.climb = road_rate;
            if pressed {
                // A press on the very tick the road runs out still jumps.
                self.climb += tuning.jump_speed;
            } else if thrust_pressed && self.thrust > 0.0 {
                // Fly alone, pressed on the road: the thruster lights at once, its kick
                // included, and lifts the car off on the very tick (since v0.1.80; in v0.1.78 it
                // lit without the kick, and the car crept off the road).
                self.airtime = tuning.thrust_delay;
            } else if road {
                return;
            }
            self.wheel = 0.0;
        }
        self.airtime += dt;
        let dodging = self.dodged && self.roll > 0.0;
        let mut lift = -tuning.air_gravity * if dodging { DODGE_FLOAT } else { 1.0 };
        if input.air_roll && self.is_airborne() {
            // The Air Roll: the stick pushed forward dives, pulled back holds the car up.
            let pitch = input.pitch();
            lift += if pitch > 0.0 {
                -tuning.air_roll_dive * pitch
            } else {
                -tuning.air_roll_lift * pitch
            };
        }
        // Under the slab of the road the thruster can do nothing; in a gap, or beyond the walls,
        // nothing stands over the car, and it can climb back out of a fall (since v0.1.80; before,
        // a car that had sunk under the lip of a gap could no longer fly).
        let sunk = inside && road && self.is_falling();
        // Held with the jump, from its press, the thrust waits for the top of the hop, so a tap
        // only hops; pressed on its own, it lights at once.
        let ready = self.airtime >= tuning.thrust_delay || !input.jump;
        if input.thrust && ready && self.thrust > 0.0 && !sunk {
            if !self.ignited {
                // The ignition: a second push, after the hop.
                self.ignited = true;
                self.climb = self.climb.max(tuning.thrust_kick);
            }
            // Weaker the nearer the ceiling, so the car settles under it instead of hitting it;
            // nothing at all above it.
            let room = (1.0 - self.altitude / tuning.thrust_ceiling).clamp(0.0, 1.0);
            lift += tuning.thrust_acceleration * room - tuning.thrust_damping * self.climb;
            self.thrust = (self.thrust - dt).max(0.0);
            self.thrusting = true;
        }
        if road && !self.thrusting && !dodging && self.climb < 0.0 {
            // Over the road, its hold pulls a car coming down back onto it harder the faster it
            // goes, so a hop lands firmly instead of floating down; over a gap nothing holds it.
            lift -= tuning.air_gravity * (self.load(tuning) - 1.0);
        }
        self.climb += lift * dt;
        // Whatever its speed down, a car that was above the road and no longer is has landed:
        // only one already under the lip has missed it.
        let was_falling = self.is_falling();
        self.altitude += (self.climb - reference) * dt;
        if self.altitude <= 0.0 && road && !was_falling {
            // Down on the road, the hull's cushion takes whatever the car fell with: it goes on
            // with the road.
            self.altitude = 0.0;
            self.climb = road_rate;
            self.land(tuning);
        } else if self.altitude == 0.0 {
            // Rolled off the lip with no climb at all: the fall starts on the next tick.
            self.altitude = -f32::EPSILON;
        }
    }

    /// Whether a boost is pushing the car, a drift's, a start's or the turbo's.
    pub fn is_boosting(&self) -> bool {
        self.boost > 0.0 || self.turbo_boost > 0.0
    }

    /// Advances the car by one tick.
    pub fn step(&mut self, input: CarInput, tuning: &CarTuning, track: &Track) {
        let dt = TICK_SECONDS;
        // A reset, on its press, puts the car back at its last gate before anything else.
        let resetting = input.reset != Reset::None;
        if resetting && !self.reset_button {
            self.reset_to(input.reset, tuning, track);
            return;
        }
        self.reset_button = resetting;
        self.wheel = (self.wheel - dt).max(0.0);
        self.start_dash(input, tuning, track, dt);
        self.lean(input, tuning, dt);
        let before = track.project_near(self.position, self.road);
        let was_inside = track.within_walls(&before);
        let height_before = track.height_at(&before);
        let (charge, turbo) = (self.drift_charge, self.turbo);
        self.fire_turbo(input, tuning, dt);
        // The steering moves on the very tick the stick does, and eases in as it gets there.
        self.steering += (input.steer() - self.steering) * (1.0 - decay(tuning.steering_rate, dt));
        self.update_drift(input, tuning, dt);
        self.steer(input, tuning, dt);

        // On a slope, gravity pulls downhill. For a body resting on a height field, the horizontal
        // part of that pull is `g × gradient / (1 + |gradient|²)`. It comes before the grip, which
        // then holds against it the way tires would.
        let surface = track.surface_at(&before);
        if !self.is_airborne() {
            let pull = tuning.gravity / (1.0 + surface.gradient.length_squared());
            self.velocity -= surface.gradient * pull * dt;
        }

        if self.is_drifting() {
            self.skate(input, tuning, dt);
        } else {
            self.grip(input, tuning, dt);
        }
        self.dash_across(tuning);
        // On a slope the road is longer than the plane under it: a car on it covers its speed along
        // the road, which is less of the plane, by the slope along its travel (since v1.0.0-rc10,
        // when the slopes went up to 40 degrees; until then the plane, 10% too far at 25 degrees).
        let travel = if self.is_airborne() {
            1.0
        } else {
            let along = surface.gradient.dot(self.velocity.normalize_or_zero());
            1.0 / (1.0 + along * along).sqrt()
        };
        self.position += self.velocity * dt * travel;
        // The road under the car: the one it follows, on the road; in the air, the highest it is
        // over and above, where the road crosses itself (docs/tracks.md#crossings), so a car comes
        // down on a bridge it flies over and under one it flies beneath.
        let mut here = track.project_near(self.position, Some(before.distance));
        if self.is_airborne() {
            let world = height_before + self.altitude;
            here = track.project_landing(self.position, world, world, Some(before.distance));
        }
        self.road = Some(here.distance);
        let inside = track.within_walls(&here);
        let height = track.height_at(&here);
        // How fast the road under the car rose or fell as it moved: a car on it goes up and down
        // with it, and leaves it with that much climb.
        let road_rate = (height - height_before) / dt;
        if self.is_airborne() {
            // In the air the car keeps its own height, whatever the road under it does: it flies
            // on over a dip, and meets a rise (since v0.1.53; until then it rode the relief over
            // the road, and kept its height only beside it).
            self.altitude += height_before - height;
            if self.altitude == 0.0 {
                self.altitude = -f32::EPSILON;
            }
        }
        let road = inside && !track.in_gap(here.distance);
        self.fly(input, tuning, road, inside, road_rate, dt);
        self.pass_gates(track, before.distance, here.distance, inside);
        // On its course: between the walls, not under the road, and where its lap has it. Off
        // it the seconds are counted, and the car brought back when they run out, or at once
        // when it has fallen under everything it could land on.
        if inside && !self.is_falling() && track.on_course(self.checkpoint, here.distance) {
            self.astray = 0.0;
        } else {
            self.astray += dt;
        }
        if self.astray > ASTRAY_SECONDS || height + self.altitude < track.lowest() - FALL_BELOW {
            self.respawn(tuning, track);
            return;
        }
        // A speed pad under the car boosts it, as long as it is on it, and for `pad_boost` after;
        // a car flying over it is not on it.
        if !self.is_airborne() && track.on_pad(&here) {
            self.boost = self.boost.max(tuning.pad_boost);
        }

        // The walls hold a car that is no higher than they are, and that they stand around.
        let low = !self.is_falling() && self.altitude < WALL_CLEARANCE;
        let hit = if low && (inside || was_inside) {
            self.collide_with_walls(tuning, track, dt)
        } else {
            None
        };
        let moving = self.velocity.length_squared() > 1e-6;
        if let Some(impact) = hit
            && self.is_drifting()
        {
            if impact > DRIFT_WALL_TOLERANCE {
                // A drift into a wall is lost, and pays nothing. The body settles back into line
                // on its own, as after any drift.
                self.drift = 0;
                self.drift_charge = 0.0;
                self.drift_held = 0.0;
            } else {
                // A graze is forgiven, but a drift along a wall builds nothing up.
                self.drift_charge = self.drift_charge.min(charge);
                self.turbo = self.turbo.min(turbo);
            }
        }
        if self.is_drifting() && moving {
            // A drift steers the travel itself, walls included.
            self.heading = self.velocity.to_angle();
        }
        // The slide is read back from the velocity this tick leaves behind, so a drift always
        // starts from what the car actually did.
        self.slip = if moving {
            self.velocity.angle_to(self.forward())
        } else {
            0.0
        };
        if self.holds_its_line(input) {
            self.body_rate = 0.0;
        } else {
            self.swing(tuning, dt);
        }
        self.drift_button = input.drift;
        self.turbo_button = input.turbo;
    }

    /// A press of the turbo button spends a charge of the meter, if there is a whole one, on
    /// `turbo_seconds` of the strongest boost there is. A press while one is firing does nothing.
    fn fire_turbo(&mut self, input: CarInput, tuning: &CarTuning, dt: f32) {
        self.turbo_boost = (self.turbo_boost - dt).max(0.0);
        let pressed = input.turbo && !self.turbo_button;
        if pressed && self.turbo >= 1.0 && self.turbo_boost <= 0.0 {
            self.turbo -= 1.0;
            self.turbo_boost = tuning.turbo_seconds;
        }
    }

    /// Swings the body toward its angle. Its speed changes by no more than
    /// `drift_swing_acceleration`, so a swing starts on the very tick it is asked for, slowly, and
    /// gathers speed steadily, up to `drift_swing_rate`; it slows down the same way to stop on its
    /// angle. A spring, tried first, pulled hardest at the start: the body barely moved for a few
    /// ticks, then lunged round.
    fn swing(&mut self, tuning: &CarTuning, dt: f32) {
        let gap = self.body_target(tuning) - self.body;
        let acceleration = tuning.drift_swing_acceleration.to_radians();
        // As fast as it can go and still stop on the angle, slowing down by a tick's worth of
        // acceleration every tick, and no faster than reaches it this tick, so it settles there
        // instead of hunting around it.
        let braking = acceleration * dt / 2.0;
        let wanted = ((braking * braking + 2.0 * acceleration * gap.abs()).sqrt() - braking)
            .min(tuning.drift_swing_rate.to_radians())
            .min(gap.abs() / dt);
        self.body_rate = move_towards(self.body_rate, wanted * gap.signum(), acceleration * dt);
        let swung = self.body_rate * dt;
        if self.is_drifting() && !self.is_airborne() && swung * self.body < 0.0 {
            // Coming back into line, a sliding car's travel comes round toward its nose as much
            // as its nose comes round toward the travel: `drift_exit_share` of the way the body
            // closes is the travel turning to meet it, so the car comes out of its slide on a
            // curve instead of running on straight while its body alone swings back (since
            // v0.1.53). The nose is drawn where it would have been.
            let met = -swung * tuning.drift_exit_share;
            self.heading = wrap_angle(self.heading + met);
            self.velocity = Vec2::from_angle(met).rotate(self.velocity);
            self.body += swung - met;
        } else {
            self.body += swung;
        }
    }

    /// Starts, holds, carries over or ends the drift.
    ///
    /// A **press** of the drift button with the stick turned starts one toward the stick, and so
    /// does turning hard enough to unscrew the nose past `drift_entry_angle` without it. Nothing has
    /// to be held afterward. The drift ends when the body is back in line with the stick keeping
    /// it there, centered or against the drift, unless the button is held at that moment: held,
    /// it carries the drift down a straight, and with the stick well against the drift it carries
    /// it over to the other side, charge and all.
    fn update_drift(&mut self, input: CarInput, tuning: &CarTuning, dt: f32) {
        self.boost = (self.boost - dt).max(0.0);
        // A press is remembered for a moment, so one made just before the stick is turned still
        // starts its drift.
        let pressed = input.drift && !self.drift_button;
        self.drift_press = if pressed {
            tuning.drift_press_buffer
        } else {
            (self.drift_press - dt).max(0.0)
        };

        let speed = self.velocity.length();
        if self.is_drifting() {
            self.drift_press = 0.0;
            if self.is_airborne() {
                // Held through the air, as in Rocket Racing: nothing ends it, nothing charges
                // it, and it carries on when the car lands, to be let go of then.
                return;
            }
            // A new press in the drift (since v1.0.0-rc6, the user's word: "Quand on spam le
            // drift en virage, ça doit faire des à-coups supplémentaires. Quand on appuie sur le
            // drift dans le sens opposé du virage, ça doit nous remettre droit").
            if pressed {
                let stick = input.steer() * f32::from(self.drift);
                let side = f32::from(self.drift);
                if stick <= -DRIFT_SWITCH_STICK {
                    // Pressed against the turn: a tap or a hold, told apart on letting go.
                    self.drift_against = f32::EPSILON;
                } else if stick >= DRIFT_PRESS_STICK {
                    // Pressed again into the turn: a jolt, the rotation and the body thrown
                    // further in, which the car's weight then takes back.
                    self.yaw_rate -= side * tuning.drift_tap_yaw.to_radians();
                    self.body_rate -= side * tuning.drift_tap_swing.to_radians();
                }
            }
            if self.drift_against > 0.0 {
                if !input.drift {
                    // A tap against the turn: the drift ends, paying what it built, and the car
                    // comes straight at once, its rotation dropped and its body thrown back into
                    // line.
                    let back = self.body;
                    self.end_drift(tuning);
                    self.drift_press = 0.0;
                    self.yaw_rate *= STRAIGHTEN_YAW_KEPT;
                    self.body_rate = -back.signum() * tuning.drift_kick_swing.to_radians();
                    return;
                }
                self.drift_against += dt;
                if self.drift_against >= DRIFT_TAP {
                    // Held: the player stays in the drift, carried over below if the stick is
                    // still against it.
                    self.drift_against = 0.0;
                }
            }
            // Decided on the stick itself, which says what the player means before the steering
            // has followed it.
            if input.drift
                && self.drift_against == 0.0
                && self.wheel <= 0.0
                && input.steer() * f32::from(self.drift) < -DRIFT_SWITCH_STICK
            {
                self.drift = -self.drift;
            }
            let exit = DRIFT_EXIT_ANGLE.to_radians();
            let in_line = self.body.abs() < exit && self.body_target(tuning).abs() < exit;
            if speed < DRIFT_MIN_SPEED || (in_line && !input.drift) {
                self.end_drift(tuning);
            } else {
                // Tighter drifts build up faster: from half to one and a half times real time.
                // Steering out of the drift charges at the slow end, never backwards.
                // Holding the button makes it pay: it charges `drift_button_charge` times faster.
                let held = if input.drift {
                    tuning.drift_button_charge
                } else {
                    1.0
                };
                let gained = dt * (0.5 + self.drift_stick().max(0.0)) * held;
                self.drift_charge += gained * last_third_rate(self.drift_charge, tuning);
                // Drifting is what fills the turbo.
                self.turbo = (self.turbo + gained * tuning.turbo_fill).min(TURBO_CHARGES);
                self.drift_held = if input.drift {
                    self.drift_held + dt
                } else {
                    0.0
                };
            }
        } else if speed >= DRIFT_MIN_SPEED && !self.is_airborne() {
            let pressed = pressed || self.drift_press > 0.0;
            let kicked = pressed && input.steer().abs() >= DRIFT_PRESS_STICK;
            let side = if kicked {
                // Steering right is a drift to the right, side 1.
                input.steer().signum() as i8
            } else if self.unscrewed_past(
                tuning.drift_entry_angle.to_radians() / self.load(tuning),
                tuning,
            ) {
                // A nose to the left of the travel is a car coming round to the left, side -1.
                if self.body > 0.0 { -1 } else { 1 }
            } else {
                0
            };
            if side != 0 {
                self.start_drift(side);
                if input.drift {
                    // Held from its first tick, so the body swings out to a held drift's angle
                    // rather than past it and back.
                    self.drift_held = f32::EPSILON;
                }
                if kicked {
                    // Thrown into the drift: it turns in at once, for as long as the stick is
                    // turned hard.
                    let speed_share = (speed / tuning.top_speed).min(1.0);
                    let thrown = input.steer().abs() * speed_share;
                    self.kick = tuning.drift_kick_time * thrown;
                    // And the body pivots round at once, a drift to the right swinging the nose
                    // to the right, a negative angle.
                    let swing = -f32::from(side) * tuning.drift_kick_swing.to_radians() * thrown;
                    if swing.abs() > self.body_rate.abs() || swing * self.body_rate < 0.0 {
                        self.body_rate = swing;
                    }
                }
            }
        }
    }

    /// Whether the gripping car's nose has unscrewed past `angle` into a turn hard enough to keep
    /// it there: the body is past it and still asked beyond it, on the same side. A body left
    /// across by a wall or by a drift just ended is neither.
    fn unscrewed_past(&self, angle: f32, tuning: &CarTuning) -> bool {
        let target = self.body_target(tuning);
        self.body.abs() >= angle && target.abs() >= angle && self.body * target > 0.0
    }

    /// Starts a drift toward `side`. The heading becomes the travel, and the body takes over
    /// whatever slide the car had, so nothing on screen jumps.
    fn start_drift(&mut self, side: i8) {
        self.drift = side;
        self.drift_against = 0.0;
        self.drift_charge = 0.0;
        self.drift_held = 0.0;
        self.drift_press = 0.0;
        if self.velocity.length_squared() > 1e-6 {
            self.body += self.slip;
            self.heading = self.velocity.to_angle();
            self.slip = 0.0;
        }
    }

    /// Ends the drift and pays out what it built up. A share of the body's angle across the
    /// travel becomes the gripping car's heading, the nose staying where it is drawn: the grip
    /// then brings the travel round toward it, as a car coming out of a slide comes round.
    fn end_drift(&mut self, tuning: &CarTuning) {
        self.boost = self.boost.max(self.pending_boost(tuning));
        self.kick = 0.0;
        let turned = self.body * tuning.drift_exit_share;
        self.heading = wrap_angle(self.heading + turned);
        self.body -= turned;
        // The body's swing back keeps its pace for what is left of it (since v1.0.0-rc.25): left
        // whole, it could no longer stop in line and swung 5 degrees past it, then back, the car
        // rocking at the end of every drift (the user's word "on dirait que la voiture se
        // balance").
        self.body_rate *= 1.0 - tuning.drift_exit_share;
        self.drift = 0;
        self.drift_charge = 0.0;
        self.drift_held = 0.0;
        self.drift_against = 0.0;
    }

    /// How far the steering points into the drift, from -1 fully against it to 1 fully into it,
    /// and 0 centered. The sign matters: centered means straight ahead, and against the drift
    /// means steering out of it, which is how a slide is caught.
    fn drift_stick(&self) -> f32 {
        self.steering * f32::from(self.drift)
    }

    /// The angle the body swings toward: across the travel, into the drift, as far as the
    /// steering points into it, most of it with the first half of its travel; back in line
    /// otherwise.
    fn body_target(&self, tuning: &CarTuning) -> f32 {
        if !self.is_drifting() {
            // Gripping, the nose unscrews into the turn as far as the car is turning hard: by
            // the share its sideways acceleration is of full lock's at top speed.
            let full = tuning.top_speed * tuning.top_speed / tuning.turn_radius_fast;
            let share = (self.yaw_rate * self.velocity.length() / full).clamp(-1.5, 1.5);
            // Held into the road, it unscrews less the faster it goes.
            return tuning.grip_swing_angle.to_radians() * share / self.load(tuning);
        }
        let into = self.drift_stick().clamp(0.0, 1.0);
        // Eases in from the center, where a square root would swing the body on every twitch.
        let share = 1.0 - (1.0 - into) * (1.0 - into);
        // A drift to the left, side -1, swings the nose to the left: a positive angle.
        -f32::from(self.drift) * self.drift_angle(tuning) * share
    }

    /// How far across its travel the body swings in this drift, in radians: `drift_angle`, or its
    /// share `drift_button_angle` once the button has been held for a moment.
    fn drift_angle(&self, tuning: &CarTuning) -> f32 {
        // While the button is down, the held angle; a tap lets go of it within a few ticks and
        // the body swings on to the full angle, so a tap still pivots fully. Since v1.0.0-rc.25:
        // it used to set in over `DRIFT_BUTTON_TIGHTEN_TIME`, so a held drift's body swung out
        // toward the full angle first, then had to come back 9 degrees, rocking.
        let share = if self.drift_held > 0.0 {
            tuning.drift_button_angle
        } else {
            1.0
        };
        // Held into the road, the tyres bite: the faster the car, the nearer its body stays to
        // where it goes.
        tuning.drift_angle.to_radians() * share / self.load(tuning)
    }

    /// How far the body is swung out into the drift, from 0 in line, or on the other side, to 1 at
    /// the full angle of this drift.
    fn swung(&self, tuning: &CarTuning) -> f32 {
        // A drift to the left, side -1, swings the body to the left: a positive angle.
        (-self.body * f32::from(self.drift) / self.drift_angle(tuning)).clamp(0.0, 1.0)
    }

    /// How fast the travel follows the nose in the air: faster in an Air Roll.
    fn air_grip(&self, input: CarInput, tuning: &CarTuning) -> f32 {
        if input.air_roll {
            tuning.air_roll_grip
        } else {
            tuning.air_grip
        }
    }

    fn steer(&mut self, input: CarInput, tuning: &CarTuning, dt: f32) {
        if self.holds_its_line(input) {
            self.yaw_rate = 0.0;
            self.kick = 0.0;
            return;
        }
        let steering_speed = self.forward_speed().max(tuning.min_steering_speed);
        // The curvature at full lock of a car that grips, on a radius that widens with speed.
        let speed_share = (steering_speed / tuning.top_speed).min(1.0);
        let gripping = 1.0
            / (tuning.turn_radius_slow
                + (tuning.turn_radius_fast - tuning.turn_radius_slow) * speed_share);
        let curvature = if self.is_drifting() {
            // The steering sets the curve the car travels on, and it is signed: centered runs
            // straight, fully to one side turns on `drift_radius_tight`, whichever side the drift
            // is on. The curve tightens as the body swings out, so a drift
            // turns harder as it gets under way rather than all at once; and that is all the body
            // does to where the car goes.
            let mut drifting = 1.0 / tuning.drift_radius_tight;
            if input.drift {
                // Holding the button pulls the drift tighter than the stick alone can, more and
                // more from the press: a tap to start a drift barely does.
                let held = (self.drift_held / DRIFT_BUTTON_TIGHTEN_TIME).min(1.0);
                drifting /= 1.0 + (tuning.drift_button_tighten - 1.0) * held;
            }
            // Past top speed the curve opens with the speed, so a boost or the turbo never turns a
            // slide faster than top speed does (since v1.0.0-rc.63).
            let over = (steering_speed / tuning.top_speed).max(1.0);
            // A slide never turns tighter than its own curve while its body swings out (since
            // v1.0.0-rc.63): started on the gripping car's, tighter at speed, it darted to the side.
            let start = gripping.min(1.0 / tuning.drift_radius_tight);
            (start + (drifting - start) * self.swung(tuning)) / over
        } else {
            gripping
        };
        // Steering right turns clockwise, a negative yaw rate. In the air the nose turns less.
        let air = if self.is_airborne() {
            if input.air_roll {
                tuning.air_roll_steering
            } else {
                tuning.air_steering
            }
        } else {
            1.0
        };
        let target_yaw_rate = -self.steering * steering_speed * curvature * air;
        // The car's weight: its rotation changes no faster than this, so it gathers steadily and
        // dies away steadily once the stick lets go. A thrown drift turns in lighter.
        let weight = if self.kick > 0.0 {
            tuning.yaw_acceleration * DRIFT_KICK_WEIGHT
        } else {
            tuning.yaw_acceleration
        };
        self.yaw_rate = move_towards(self.yaw_rate, target_yaw_rate, weight.to_radians() * dt);
        self.kick = (self.kick - dt).max(0.0);
    }

    /// A tick of gripping: the rotation turns the nose, the velocity is split along it, and
    /// whatever the rotation left sideways slides and dies out at the rate of the grip.
    fn grip(&mut self, input: CarInput, tuning: &CarTuning, dt: f32) {
        self.heading = wrap_angle(self.heading + self.yaw_rate * dt);
        let forward = self.forward();
        let right = -forward.perp();
        let speed = self.velocity.length();
        let forward_speed = self.drive(self.velocity.dot(forward), speed, input, tuning, dt);
        // Nothing grips in the air: the travel follows the nose only slowly, and not at all while
        // the car holds its line. On one wheel hardly more.
        let grip = if self.holds_its_line(input) {
            0.0
        } else if self.is_airborne() || self.wheel > 0.0 {
            self.air_grip(input, tuning)
        } else {
            tuning.grip * self.load(tuning)
        };
        let sideways_speed = self.velocity.dot(right) * decay(grip, dt);
        self.velocity = forward * forward_speed + right * sideways_speed;
    }

    /// A tick of drifting: the rotation turns the travel itself, which keeps all of its speed, so
    /// the car goes where the stick says whatever the body does.
    fn skate(&mut self, input: CarInput, tuning: &CarTuning, dt: f32) {
        let speed = self.velocity.length();
        let travel = if speed > 1e-3 {
            self.velocity.to_angle()
        } else {
            self.heading
        };
        self.heading = wrap_angle(travel + self.yaw_rate * dt);
        let speed = self.drive(speed, speed, input, tuning, dt);
        if self.is_airborne() && speed > 1e-3 {
            // In the air the travel keeps its direction, following the turn only as slowly as a
            // gripping car's follows its nose there.
            let turned =
                wrap_angle(self.heading - travel) * (1.0 - decay(self.air_grip(input, tuning), dt));
            self.velocity = Vec2::from_angle(travel + turned) * speed;
            return;
        }
        self.velocity = self.forward() * speed;
    }

    /// New forward speed after one tick of boost, accelerator or coasting, and of holding the
    /// drift button. `speed` is the whole speed, sliding included, which is what the top speeds
    /// limit. Above top speed, whatever put the car there, the excess bleeds away at
    /// `overspeed_drag`.
    fn drive(
        &self,
        forward_speed: f32,
        speed: f32,
        input: CarInput,
        tuning: &CarTuning,
        dt: f32,
    ) -> f32 {
        // The turbo is the stronger of the two, and takes over from a boost while it fires.
        let boost = if self.turbo_boost > 0.0 {
            Some((tuning.turbo_top_speed, tuning.turbo_acceleration))
        } else if self.boost > 0.0 {
            Some((tuning.boost_top_speed, tuning.boost_acceleration))
        } else {
            None
        };
        let forward_speed = if let Some((boost_top_speed, acceleration)) = boost {
            // Full push up to top speed, fading out toward the boost's own top speed.
            let fade =
                ((boost_top_speed - speed) / (boost_top_speed - tuning.top_speed)).clamp(0.0, 1.0);
            forward_speed + acceleration * fade * dt
        } else if input.accelerate && speed < tuning.top_speed {
            let fade = 1.0 - speed / tuning.top_speed;
            forward_speed + tuning.acceleration * fade * dt
        } else {
            // Faster than the engine alone goes, after a boost or down a dive, the car keeps its
            // momentum: the excess fades, a lot of it quickly and the last of it slowly.
            // In the air and on one wheel nothing takes it.
            let free = self.is_airborne() || self.wheel > 0.0;
            let excess = if free {
                0.0
            } else {
                (speed - tuning.top_speed).max(0.0)
            };
            let held_back = excess * (1.0 - decay(tuning.overspeed_drag, dt));
            let coasting = if input.accelerate {
                0.0
            } else {
                tuning.coasting * dt
            };
            move_towards(forward_speed, 0.0, held_back + coasting)
        };
        if input.drift && !self.is_airborne() && self.wheel <= 0.0 {
            // The drift button brakes, hard, for as long as it is held and whether or not it has
            // the bike in a drift yet (since v1.0.0-rc.60): a turn is slowed into, then boosted
            // out of.
            let drag = tuning.drift_button_drag + tuning.drift_button_drag_ramp * self.drift_held;
            move_towards(forward_speed, 0.0, drag * dt)
        } else {
            forward_speed
        }
    }

    /// Pushes the car back onto the road. Returns how fast it was going into the wall it ran into,
    /// in m/s, and nothing when it touched none or only ran along one.
    ///
    /// The walls are read where the car is, not from the track as a whole: through a bottleneck
    /// they stand closer in, and the road itself squeezes the car toward the centerline.
    fn collide_with_walls(&mut self, tuning: &CarTuning, track: &Track, dt: f32) -> Option<f32> {
        let projection = track.project_near(self.position, self.road);
        let limit = track.half_width_at(projection.distance) - tuning.collision_radius;
        let overlap = projection.lateral.abs() - limit;
        if overlap <= 0.0 || track.breached(projection.distance, projection.lateral) {
            return None;
        }

        let outward = (self.position - projection.closest).normalize_or_zero();
        self.position -= outward * overlap;

        let into_wall = self.velocity.dot(outward);
        if self.dash > 0.0 || self.pressed > 0.0 {
            // A Dash lands the car on the wall rather than into it: what it carried across is
            // taken, nothing more, and it stays pressed there, its speed along the wall kept.
            if into_wall > 0.0 {
                self.velocity -= outward * into_wall;
            }
            if self.dash > 0.0 {
                self.dash = 0.0;
                self.pressed = tuning.dash_press;
            }
            return None;
        }
        if into_wall > 0.0 {
            let impact = into_wall * (1.0 + tuning.wall_bounce);
            self.velocity -= outward * impact;
            // The friction of the impact: the harder the car hits, the more of its speed along the
            // wall the hit takes, so a graze costs little and a blow at an angle a lot.
            let along_wall = self.velocity - outward * self.velocity.dot(outward);
            self.velocity -= along_wall.clamp_length_max(tuning.wall_impact_friction * impact);
        }
        // A car running along the wall without pushing into it only brushes it, and loses nothing:
        // the wall rubs a car that leans on it.
        if into_wall <= WALL_BRUSH {
            return None;
        }
        let along_wall = self.velocity - outward * self.velocity.dot(outward);
        self.velocity -= along_wall * (1.0 - decay(tuning.wall_friction, dt));
        if !self.is_drifting() && along_wall.length_squared() > 1.0 {
            // The wall deflects a gripping car: its nose comes round to where the hit sent it,
            // along the wall and a little off it with the bounce, so it comes away instead of
            // grinding on with its nose in. Only the way it was already going along the wall: a
            // car that hits head on, or stands against the wall, is left to steer away by itself.
            let along = wrap_angle(self.velocity.to_angle() - self.heading);
            if along.abs() < PI / 2.0 {
                // The body keeps pointing where it did and swings back into line in its own
                // time, as it does when a drift starts: the car turns at once, the picture
                // does not jump.
                let turn = along * (1.0 - decay(tuning.wall_alignment, dt));
                self.heading = wrap_angle(self.heading + turn);
                self.body -= turn;
            }
        }
        Some(into_wall)
    }
}

/// Factor that an exponential decay at `rate` per second leaves after `dt` seconds.
fn decay(rate: f32, dt: f32) -> f32 {
    (-rate * dt).exp()
}

fn move_towards(value: f32, target: f32, max_delta: f32) -> f32 {
    if (target - value).abs() <= max_delta {
        target
    } else {
        value + (target - value).signum() * max_delta
    }
}

fn wrap_angle(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

#[cfg(test)]
mod tests {
    /// Every tweakable number can be read and scaled, and an unknown one is refused.
    #[test]
    fn a_lobby_scales_the_main_numbers() {
        let base = crate::test_support::tuning();
        for (name, _) in CarTuning::TWEAKABLE {
            let before = base.tweakable(name).expect(name);
            let doubled = base.tweaked([(name, 1.0)]).expect(name);
            assert_eq!(doubled.tweakable(name), Some(before), "{name}");
        }
        let faster = base
            .tweaked([
                ("top_speed", 1.2),
                ("boost_top_speed", 1.2),
                ("turbo_top_speed", 1.2),
            ])
            .unwrap();
        assert!((faster.top_speed - base.top_speed * 1.2).abs() < 1e-4);
        assert!(base.tweaked([("not_a_number", 2.0)]).is_err());
    }

    use super::*;
    use crate::TICK_RATE;
    use crate::test_support::{banked_oval, crossing, open_track, oval, tuning};
    use crate::track::Elevation;

    /// A car standing still in the middle of the first banked turn's arc, on the centerline, drifts
    /// down toward the inside; on flat road it stays put.
    /// Gripping, the nose unscrews into the turn without carrying the car wide: at half lock the
    /// body swings well off the travel and holds there, the travel itself staying close to where
    /// the car steers, and no drift starts. At full lock it goes past the entry angle, and the car
    /// breaks away.
    #[test]
    fn the_nose_unscrews_into_a_turn_without_carrying_the_car_wide() {
        let track = Track::build(&open_track()).unwrap();
        let mut car = at_top_speed(&track);
        run(&mut car, CarInput::new(true, 0.5), 1.5, &track);
        assert!(!car.is_drifting(), "half lock broke away");
        // Steering right: the nose is to the right of the heading, a negative angle.
        let unscrewed = -car.body.to_degrees();
        assert!(
            unscrewed > 4.0 && unscrewed < tuning().drift_entry_angle,
            "{unscrewed}"
        );
        assert!(
            car.slip.abs() < unscrewed.to_radians(),
            "carried wider than it unscrews"
        );

        let mut car = at_top_speed(&track);
        run(&mut car, CarInput::new(true, 1.0), 1.5, &track);
        assert!(car.is_drifting(), "full lock never broke away");
        assert_eq!(car.drift, 1);
    }

    /// The road holds a fast car (since v1.0.0-rc.26, docs/simulation.md#held-by-the-road): the
    /// hold grows with the square of the speed, the nose unscrews less into a gripping turn and
    /// slides less, the body swings less across a drift while its path stays the same, and a hop
    /// rises as high but comes down sooner.
    #[test]
    fn the_road_holds_a_fast_car() {
        let track = Track::build(&open_track()).unwrap();
        let held = CarTuning {
            downforce: 0.5,
            ..tuning()
        };
        let car = Car::new(Vec2::ZERO, 0.0);
        assert_eq!(car.load(&held), 1.0);
        let fast = at_top_speed(&track);
        assert!(
            (fast.load(&held) - 1.5).abs() < 0.05,
            "{}",
            fast.load(&held)
        );
        assert_eq!(fast.load(&tuning()), 1.0);

        // Gripping at half lock: less unscrewed, less slide.
        let turn = |tuning: &CarTuning| {
            let mut car = at_top_speed(&track);
            for _ in 0..ticks(1.0) {
                car.step(CarInput::new(true, 0.5), tuning, &track);
            }
            assert!(!car.is_drifting());
            (car.body.abs(), car.slip.abs())
        };
        let ((free_body, free_slip), (held_body, held_slip)) = (turn(&tuning()), turn(&held));
        assert!(
            held_body < free_body * 0.8,
            "{held_body} against {free_body}"
        );
        assert!(
            held_slip < free_slip * 0.8,
            "{held_slip} against {free_slip}"
        );

        // Drifting: the body nearer the travel, the path the same.
        let drift = |tuning: &CarTuning| {
            let mut car = at_top_speed(&track);
            let start = car.velocity.to_angle();
            for tick in 0..ticks(1.0) {
                car.step(
                    CarInput::new(true, 1.0).with_drift(tick < 3),
                    tuning,
                    &track,
                );
            }
            assert!(car.is_drifting());
            (
                car.body.abs(),
                wrap_angle(car.velocity.to_angle() - start).abs(),
            )
        };
        let ((free_body, free_path), (held_body, held_path)) = (drift(&tuning()), drift(&held));
        assert!(
            held_body < free_body * 0.8,
            "{held_body} against {free_body}"
        );
        assert!(
            (held_path - free_path).abs() < 10f32.to_radians(),
            "{held_path} against {free_path}"
        );

        // A hop: as high, shorter.
        let hop = |tuning: &CarTuning| {
            let mut car = at_top_speed(&track);
            let (mut highest, mut airborne) = (0.0f32, 0);
            for tick in 0..ticks(2.0) {
                car.step(ACCELERATE.with_jump(tick == 0), tuning, &track);
                highest = highest.max(car.altitude);
                airborne += usize::from(car.is_airborne());
            }
            assert!(!car.is_airborne(), "never came down");
            (highest, airborne)
        };
        let ((free_high, free_air), (held_high, held_air)) = (hop(&tuning()), hop(&held));
        assert!(
            (held_high - free_high).abs() < 0.05,
            "{held_high} against {free_high}"
        );
        assert!(held_air < free_air, "{held_air} ticks against {free_air}");
    }

    /// A press hops the car a little off the road and lands it soon after; held, the thruster
    /// carries it higher and keeps it up far longer, until its tank runs dry, and the tank fills
    /// again on the road.
    #[test]
    fn a_tap_hops_and_a_hold_thrusts() {
        let track = Track::build(&open_track()).unwrap();
        let flight = |hold: f32| {
            let mut car = at_top_speed(&track);
            run(&mut car, ACCELERATE, 2.0, &track);
            assert!(car.thrust > 0.0, "the tank is empty on the road");
            let (mut highest, mut airborne, mut emptiest) = (0.0f32, 0usize, f32::MAX);
            for tick in 0..ticks(4.0) {
                let held = (tick as f32 * TICK_SECONDS) < hold;
                car.step(
                    ACCELERATE.with_jump(held).with_thrust(held),
                    &tuning(),
                    &track,
                );
                highest = highest.max(car.altitude);
                airborne += usize::from(car.is_airborne());
                emptiest = emptiest.min(car.thrust);
            }
            assert!(!car.is_airborne(), "never came down");
            (highest, airborne as f32 * TICK_SECONDS, emptiest, car)
        };
        let (hop, hop_time, hop_tank, _) = flight(0.05);
        assert!(hop > 0.3 && hop < 1.0, "a hop of {hop} m");
        assert!(hop_time < 0.7, "a hop of {hop_time} s");
        assert!(
            hop_tank > tuning().thrust_seconds - 0.01,
            "a hop spent {hop_tank} of thrust"
        );

        let (thrust, thrust_time, emptiest, landed) = flight(3.0);
        assert!(thrust > 2.0 * hop, "the thruster took it {thrust} m up");
        assert!(thrust < tuning().thrust_ceiling, "{thrust} m");
        assert!(thrust_time > 2.0 * hop_time, "{thrust_time} s in the air");
        assert!(emptiest < 0.01, "the tank never ran dry: {emptiest}");

        // Back on the road, the tank fills again.
        let mut car = landed;
        run(&mut car, ACCELERATE, 3.0, &track);
        assert!(
            (car.thrust - tuning().thrust_seconds).abs() < 1e-3,
            "{}",
            car.thrust
        );
    }

    /// The jump and the thrust are two inputs: the thrust alone on the road lifts the car at once,
    /// with the kick of its ignition on the very tick (since v0.1.80), and with the jump, held from the press, it waits for the hop to have
    /// risen before it lights, with a kick that is felt as a second push: the climb jumps up on
    /// the tick it lights.
    #[test]
    fn the_car_hops_then_the_thruster_lights() {
        let track = Track::build(&open_track()).unwrap();
        let mut car = at_top_speed(&track);
        let mut first_climb = None;
        for _ in 0..ticks(1.0) {
            car.step(ACCELERATE.with_thrust(true), &tuning(), &track);
            first_climb.get_or_insert(car.climb);
            assert!(
                car.is_airborne() && car.thrusting,
                "the thrust alone did not lift the car"
            );
        }
        assert!(
            car.altitude > 1.0,
            "the thrust alone rose only {} m",
            car.altitude
        );
        // The kick: off the road on the very tick, climbing fast.
        let first_climb = first_climb.unwrap();
        assert!(first_climb > 5.0, "it lifted off at {first_climb} m/s");
        // Held down through a landing, it does not lift the car again: it takes a new press.
        let mut car = at_top_speed(&track);
        run(&mut car, ACCELERATE.with_thrust(true), 6.0, &track);
        run(&mut car, ACCELERATE.with_thrust(true), 2.0, &track);
        assert!(
            !car.is_airborne(),
            "held through a landing, the thrust lifted the car again"
        );

        let mut car = at_top_speed(&track);
        run(&mut car, ACCELERATE, 1.0, &track);
        let held = ACCELERATE.with_jump(true).with_thrust(true);
        let (mut lit_at, mut kick) = (None, 0.0_f32);
        for tick in 0..ticks(1.0) {
            let climb = car.climb;
            car.step(held, &tuning(), &track);
            if car.thrusting && lit_at.is_none() {
                lit_at = Some(tick as f32 * TICK_SECONDS);
                kick = car.climb - climb;
            }
        }
        let lit_at = lit_at.expect("the thruster never lit");
        assert!(
            (tuning().thrust_delay - TICK_SECONDS..tuning().thrust_delay + TICK_SECONDS)
                .contains(&lit_at),
            "lit at {lit_at} s"
        );
        assert!(kick > 2.0, "the ignition added {kick} m/s");
        assert!(car.altitude > 2.0, "{} m up after a second", car.altitude);
    }

    /// Pressing the drift again and again in a turn jolts it: each press throws the rotation
    /// further in, so the path turns further than one press and the stick alone; and the
    /// rotation jumps on the tick of a press (since v1.0.0-rc6).
    #[test]
    fn pressing_again_in_a_drift_jolts_it() {
        let track = Track::build(&open_track()).unwrap();
        let turned = |taps: bool| {
            let mut car = at_top_speed(&track);
            let start = car.velocity.to_angle();
            let mut jump = 0.0_f32;
            for tick in 0..ticks(1.2) {
                // A press every quarter of a second, two ticks long, the stick fully in.
                let pressed = tick < 2 || (taps && tick % 15 < 2);
                let before = car.yaw_rate;
                car.step(
                    CarInput::new(true, 1.0).with_drift(pressed),
                    &tuning(),
                    &track,
                );
                if tick > 30 {
                    jump = jump.max((car.yaw_rate - before).abs().to_degrees());
                }
                assert!(
                    car.is_drifting() || tick < 3,
                    "the drift ended at tick {tick}"
                );
            }
            (
                wrap_angle(car.velocity.to_angle() - start)
                    .to_degrees()
                    .abs(),
                jump,
            )
        };
        let (once, steady) = turned(false);
        let (spammed, jolt) = turned(true);
        assert!(spammed > once + 5.0, "{spammed} degrees against {once}");
        assert!(
            jolt > steady + tuning().drift_tap_yaw * 0.6,
            "a jolt of {jolt} against {steady}"
        );
    }

    /// A tap of the drift with the stick against the turn ends the drift and straightens the car
    /// as it is let go of (since v1.0.0-rc6, on letting go since v1.0.0-rc.24); held through
    /// instead, the button still carries the drift over to the other side.
    #[test]
    fn a_press_against_the_turn_straightens_the_car() {
        let track = Track::build(&open_track()).unwrap();
        let drifted = |held: bool| {
            let mut car = at_top_speed(&track);
            for tick in 0..ticks(1.0) {
                car.step(
                    CarInput::new(true, 1.0).with_drift(held || tick < 3),
                    &tuning(),
                    &track,
                );
            }
            assert!(car.is_drifting());
            assert!(car.body.abs().to_degrees() > 20.0);
            car
        };
        // Let go, then pressed with the stick the other way.
        let mut car = drifted(false);
        let boosted = car.pending_boost(&tuning()) > 0.0;
        // The tap is three ticks long, and straightens the car as it is let go of.
        for tick in 0..ticks(0.45) {
            car.step(
                CarInput::new(true, -1.0).with_drift(tick < 3),
                &tuning(),
                &track,
            );
            if tick < 3 {
                assert!(
                    car.is_drifting(),
                    "the tap ended the drift before it was let go of"
                );
            }
            if tick == 3 {
                assert!(!car.is_drifting(), "the tap did not end the drift");
                assert_eq!(car.boost > 0.0, boosted, "the drift's boost was not paid");
            }
        }
        assert!(!car.is_drifting(), "it drifted the other way");
        assert!(
            car.body.abs().to_degrees() < 8.0,
            "{} degrees across",
            car.body.to_degrees()
        );

        // Held through: carried over.
        let mut car = drifted(true);
        let side = car.drift;
        for _ in 0..ticks(0.4) {
            car.step(
                CarInput::new(true, -1.0).with_drift(true),
                &tuning(),
                &track,
            );
        }
        assert_eq!(car.drift, -side, "held, the drift was not carried over");
    }

    /// The user's case (v1.0.0-rc.24): a drift tapped into, the stick brought back against it to
    /// come back in line, and the button pressed again and held at once. Held, the press keeps the
    /// drift, as the car comes back in line and after, instead of straightening the car.
    #[test]
    fn a_press_held_against_the_drift_stays_in_it() {
        let track = Track::build(&open_track()).unwrap();
        for stick in [-0.6, -1.0] {
            let mut car = at_top_speed(&track);
            for tick in 0..ticks(1.0) {
                car.step(
                    CarInput::new(true, 1.0).with_drift(tick < 3),
                    &tuning(),
                    &track,
                );
            }
            assert!(car.is_drifting());
            for _ in 0..ticks(0.3) {
                car.step(
                    CarInput::new(true, stick).with_drift(true),
                    &tuning(),
                    &track,
                );
                assert!(
                    car.is_drifting(),
                    "the held press against ({stick}) ended the drift"
                );
            }
            // And straightened, held still: it stays in the drift.
            for _ in 0..ticks(1.0) {
                car.step(CarInput::new(true, 0.0).with_drift(true), &tuning(), &track);
                assert!(car.is_drifting(), "held in line ({stick}), the drift ended");
            }
        }
    }

    /// A drift carried into the air is held there: it does not end, its charge neither grows nor
    /// pays out, and it carries on when the car lands, paying its boost once the stick lets go
    /// of it on the road.
    #[test]
    fn a_drift_is_held_through_the_air_and_let_go_of_on_landing() {
        let track = Track::build(&open_track()).unwrap();
        let mut car = at_top_speed(&track);
        press_into_a_drift(&mut car, 1.0, &track);
        run(&mut car, drifting(1.0), 1.5, &track);
        assert!(car.is_drifting());
        let charge = car.drift_charge;
        // Up on the thruster, the stick let go: on the road that would end the drift.
        let flying = ACCELERATE.with_jump(true).with_thrust(true);
        let mut airborne = 0;
        for _ in 0..ticks(2.0) {
            car.step(flying, &tuning(), &track);
            if car.is_airborne() {
                airborne += 1;
                assert!(car.is_drifting(), "the drift ended in the air");
                assert!(
                    (car.drift_charge - charge).abs() < 0.05,
                    "{}",
                    car.drift_charge
                );
            }
            assert_eq!(
                car.boost,
                0.0,
                "the drift paid out, airborne {}",
                car.is_airborne()
            );
        }
        assert!(airborne > ticks(1.5), "in the air for {airborne} ticks");
        // Down again, the stick still centered: the drift ends and pays.
        let mut paid = false;
        for _ in 0..ticks(4.0) {
            car.step(ACCELERATE, &tuning(), &track);
            paid |= !car.is_airborne() && car.boost > 0.0;
        }
        assert!(!car.is_drifting());
        assert!(paid, "the drift held through the air paid nothing");
    }

    /// Coming out of a drift, the travel comes round toward the nose as the body swings back into
    /// line, rather than running on straight: it turns further into the drift's side after the
    /// drift ends than it does with `drift_exit_share` at nothing, and settles in line with the
    /// nose.
    #[test]
    fn a_drift_ends_with_the_travel_coming_round_to_the_nose() {
        let track = Track::build(&open_track()).unwrap();
        let turned_after = |share: f32| {
            let tuning = CarTuning {
                drift_exit_share: share,
                ..tuning()
            };
            let mut car = at_top_speed(&track);
            press_into_a_drift(&mut car, 1.0, &track);
            for _ in 0..ticks(1.0) {
                car.step(drifting(1.0), &tuning, &track);
            }
            // The stick let go: the drift ends some ticks later.
            let mut travel = None;
            for _ in 0..ticks(2.0) {
                car.step(ACCELERATE, &tuning, &track);
                if !car.is_drifting() && travel.is_none() {
                    travel = Some(car.velocity.to_angle());
                }
            }
            assert!(car.slip.abs() < 0.01, "still sliding {}", car.slip);
            // A drift to the right turns clockwise: how far further the travel turned that way.
            wrap_angle(travel.unwrap() - car.velocity.to_angle()).to_degrees()
        };
        let (straight, natural) = (turned_after(0.0), turned_after(tuning().drift_exit_share));
        assert!(
            natural > straight + 3.0,
            "{natural} against {straight} degrees"
        );
    }

    /// In the air nothing grips: with the stick turned, the nose turns but the travel keeps its
    /// direction, and comes round only once the car is back on the road.
    #[test]
    fn in_the_air_the_travel_keeps_its_direction() {
        let track = Track::build(&open_track()).unwrap();
        let mut car = at_top_speed(&track);
        let travel = car.velocity.to_angle();
        let flying = ACCELERATE.with_jump(true).with_thrust(true);
        run(&mut car, flying, 0.25, &track);
        let mut turned = flying;
        turned.steer = 127;
        run(&mut car, turned, 0.5, &track);
        assert!(car.is_airborne());
        let travel_turned = wrap_angle(car.velocity.to_angle() - travel)
            .abs()
            .to_degrees();
        let nose_turned = wrap_angle(car.heading - travel).abs().to_degrees();
        assert!(
            nose_turned > 2.0 * travel_turned,
            "nose {nose_turned}, travel {travel_turned}"
        );

        // The same half second on the road turns the travel much further.
        let mut grounded = at_top_speed(&track);
        let mut steered = ACCELERATE;
        steered.steer = 127;
        run(&mut grounded, steered, 0.5, &track);
        let on_road = wrap_angle(grounded.velocity.to_angle() - travel)
            .abs()
            .to_degrees();
        assert!(
            on_road > 2.0 * travel_turned,
            "road {on_road}, air {travel_turned}"
        );
    }

    /// Thrown into a drift with the stick turned, the car turns in at once: its rotation reaches
    /// what the stick asks within a tenth of a second instead of gathering it through the car's
    /// weight, and the drift then goes on as it would have. A drift broken into by turning hard gets none, nor does a press
    /// with the stick barely turned get much.
    #[test]
    fn a_drift_thrown_into_turns_in_with_a_kick() {
        let track = Track::build(&open_track()).unwrap();
        let peak_and_later = |kick: f32, steer: f32| {
            let tuning = CarTuning {
                drift_kick_time: kick,
                ..tuning()
            };
            let mut car = at_top_speed(&track);
            let (mut peak, mut at_half) = (0.0_f32, 0.0_f32);
            for tick in 0..ticks(1.0) {
                let input = CarInput::new(true, steer).with_drift(tick < 3);
                car.step(input, &tuning, &track);
                if tick < ticks(0.15) {
                    peak = peak.max(car.yaw_rate.abs());
                }
                if tick == ticks(0.6) {
                    at_half = car.yaw_rate.abs();
                }
            }
            assert!(car.is_drifting());
            (peak.to_degrees(), at_half.to_degrees())
        };
        let (kicked, kicked_later) = peak_and_later(tuning().drift_kick_time, 1.0);
        let (plain, plain_later) = peak_and_later(0.0, 1.0);
        assert!(kicked > plain + 15.0, "{kicked} against {plain} deg/s");
        // It reaches what the stick asks, the gripping car's full lock, and no more.
        let asked = (tuning().top_speed / tuning().turn_radius_fast).to_degrees();
        assert!(
            kicked < asked * 1.05,
            "{kicked} deg/s where the stick asks {asked}"
        );
        // Once it has faded, the drift turns as it would have.
        assert!(
            (kicked_later - plain_later).abs() < 15.0,
            "{kicked_later}, {plain_later}"
        );
        let (gentle, _) = peak_and_later(tuning().drift_kick_time, 0.3);
        assert!(
            gentle < kicked - 20.0,
            "a light stick kicked {gentle} deg/s"
        );
    }

    /// Thrown into a drift, the body pivots on its own axis at once: a tenth of a second in it
    /// is swung far further across the travel than a drift without the kick's swing has it.
    #[test]
    fn a_drift_thrown_into_pivots_the_body_at_once() {
        let track = Track::build(&open_track()).unwrap();
        let swung_after = |swing: f32, seconds: f32| {
            let tuning = CarTuning {
                drift_kick_swing: swing,
                ..tuning()
            };
            let mut car = at_top_speed(&track);
            for tick in 0..ticks(seconds) {
                car.step(
                    CarInput::new(true, 1.0).with_drift(tick < 3),
                    &tuning,
                    &track,
                );
            }
            assert!(car.is_drifting());
            car.body.abs().to_degrees()
        };
        let (pivoted, plain) = (swung_after(200.0, 0.1), swung_after(0.0, 0.1));
        assert!(pivoted > plain + 8.0, "{pivoted} against {plain} degrees");
        // It settles on the drift's angle rather than running on past it.
        let settled = swung_after(200.0, 1.5);
        assert!(settled <= tuning().drift_angle + 1.0, "{settled} degrees");
    }

    /// The open track with a gap `length` meters long 100 m past the line, and a checkpoint 50 m
    /// before it.
    fn gapped(length: f32) -> Track {
        use crate::track::Gap;
        let mut description = open_track();
        description.gaps = vec![Gap { at: 100.0, length }];
        description.checkpoints = vec![50.0];
        Track::build(&description).unwrap()
    }

    /// Drives `car` down the open track at top speed for `seconds`, pressing the jump while the
    /// car is between `from` and `to` meters along it.
    fn run_at_the_gap(car: &mut Car, track: &Track, seconds: f32, from: f32, to: f32) {
        for _ in 0..ticks(seconds) {
            let at = track_distance(track, car);
            let jump = (from..to).contains(&at) && car.respawns == 0;
            car.step(
                ACCELERATE.with_jump(jump).with_thrust(jump),
                &tuning(),
                track,
            );
        }
    }

    fn track_distance(track: &Track, car: &Car) -> f32 {
        track.project(car.position).distance
    }

    fn flying_start() -> Car {
        let mut car = Car::new(Vec2::ZERO, 0.0);
        car.velocity = Vec2::new(tuning().top_speed, 0.0);
        car.thrust = tuning().thrust_seconds;
        car
    }

    /// A car that drives onto a gap falls through it, and comes back on the road at the last
    /// checkpoint it passed, heading down the road, keeping its turbo meter.
    #[test]
    fn a_car_falls_through_a_gap_and_comes_back_at_its_checkpoint() {
        let track = gapped(30.0);
        let mut car = flying_start();
        car.turbo = 2.0;
        let mut lowest = 0.0_f32;
        for _ in 0..ticks(6.0) {
            car.step(ACCELERATE, &tuning(), &track);
            lowest = lowest.min(car.altitude);
            if car.respawns > 0 {
                break;
            }
        }
        assert_eq!(car.respawns, 1, "never came back");
        assert!(lowest < -FALL_BELOW + 1.0, "fell only to {lowest} m");
        assert_eq!(car.checkpoint, 1);
        assert!(car.position.distance(track.point_at(50.0).position) < 0.1);
        assert_eq!(car.altitude, 0.0);
        assert!((car.velocity.length() - RESPAWN_SPEED_SHARE * tuning().top_speed).abs() < 0.1);
        assert_eq!(car.turbo, 2.0);
    }

    /// A car that drops into a gap without jumping can still fly out of it: Fly, pressed on
    /// its own once the car has sunk well under the lip, lights at once and carries it back up
    /// onto the road beyond (until v0.1.80 the thruster was dead under the lip).
    #[test]
    fn star_fly_climbs_back_out_of_a_fall() {
        let track = gapped(60.0);
        let mut car = flying_start();
        let mut lowest = 0.0_f32;
        let mut lit_after = None;
        for tick in 0..ticks(8.0) {
            let at = track_distance(&track, &car);
            // Down into the gap with nothing pressed, then the thrust alone, held.
            let fly = car.altitude < -3.0 || lit_after.is_some();
            if fly && lit_after.is_none() {
                lit_after = Some(tick);
            }
            car.step(
                ACCELERATE.with_thrust(fly && (90.0..170.0).contains(&at)),
                &tuning(),
                &track,
            );
            lowest = lowest.min(car.altitude);
            if lit_after == Some(tick) {
                assert!(car.thrusting, "Fly did not light in the fall");
            }
        }
        assert!(lowest < -3.0, "it never fell: {lowest} m");
        assert_eq!(
            car.respawns, 0,
            "Fly did not bring the car back out of the gap"
        );
        assert_eq!(car.altitude, 0.0);
        assert!(track_distance(&track, &car) > 170.0);
    }

    /// Under the slab of the road there is nothing to fly to: a car that has sunk under the road
    /// itself cannot thrust up through it.
    #[test]
    fn star_fly_does_not_climb_through_the_road() {
        let track = gapped(30.0);
        let mut car = flying_start();
        let mut thrust_under_road = false;
        for _ in 0..ticks(3.0) {
            car.step(
                ACCELERATE.with_thrust(car.altitude < -1.0),
                &tuning(),
                &track,
            );
            let here = track.project(car.position);
            let under_road = track.within_walls(&here) && !track.in_gap(here.distance);
            thrust_under_road |= car.thrusting && under_road && car.is_falling();
            if car.respawns > 0 {
                break;
            }
        }
        assert!(
            !thrust_under_road,
            "the thruster pushed the car up under the road"
        );
    }

    /// Fly pressed on its own during a hop lights at once, without waiting for the top of
    /// the hop as the thrust held with the jump does.
    #[test]
    fn star_fly_pressed_in_a_hop_lights_at_once() {
        let track = Track::build(&open_track()).unwrap();
        let mut car = at_top_speed(&track);
        car.step(ACCELERATE.with_jump(true), &tuning(), &track);
        car.step(ACCELERATE, &tuning(), &track);
        assert!(car.is_airborne() && !car.thrusting);
        car.step(ACCELERATE.with_thrust(true), &tuning(), &track);
        assert!(car.thrusting, "Fly waited for the top of the hop");
    }

    /// A hop clears a short gap, not a long one; the thruster clears the long one.
    #[test]
    fn a_hop_clears_a_short_gap_and_the_thruster_a_long_one() {
        // Pressed for a tick or two a few meters before the lip: a hop.
        let short = gapped(12.0);
        let mut car = flying_start();
        run_at_the_gap(&mut car, &short, 5.0, 98.0, 99.5);
        assert_eq!(car.respawns, 0, "a hop fell into a 12 m gap");
        assert_eq!(car.altitude, 0.0);

        let long = gapped(50.0);
        let mut car = flying_start();
        run_at_the_gap(&mut car, &long, 6.0, 94.0, 95.5);
        assert_eq!(car.respawns, 1, "a hop cleared a 50 m gap");

        // Held from there across the gap: the thruster.
        let mut car = flying_start();
        run_at_the_gap(&mut car, &long, 6.0, 94.0, 150.0);
        assert_eq!(car.respawns, 0, "the thruster fell into a 50 m gap");
        assert_eq!(car.altitude, 0.0);
        assert!(track_distance(&long, &car) > 160.0);
    }

    /// Gates are passed in order: a car that skipped one passes none after it.
    #[test]
    fn gates_are_passed_in_order() {
        let mut description = open_track();
        description.checkpoints = vec![300.0, 600.0];
        let track = Track::build(&description).unwrap();
        let drive_from = |at: f32, checkpoint: u8| {
            let mut car = Car::new(track.point_at(at).position, 0.0);
            car.velocity = Vec2::new(tuning().top_speed, 0.0);
            car.checkpoint = checkpoint;
            for _ in 0..ticks(1.0) {
                car.step(ACCELERATE, &tuning(), &track);
            }
            car.checkpoint
        };
        assert_eq!(
            drive_from(280.0, 0),
            1,
            "the first checkpoint was not passed"
        );
        assert_eq!(
            drive_from(580.0, 1),
            2,
            "the second checkpoint was not passed"
        );
        assert_eq!(
            drive_from(580.0, 0),
            0,
            "a checkpoint was passed out of order"
        );
    }

    /// A car at top speed on the line of a 16 m oval, heading 20 degrees to the left of the road.
    fn aimed_at_the_wall() -> Car {
        let heading = 20.0_f32.to_radians();
        let mut car = Car::new(Vec2::ZERO, heading);
        car.velocity = Vec2::from_angle(heading) * tuning().top_speed;
        car.thrust = tuning().thrust_seconds;
        car
    }

    /// The walls are as high as they look and no higher: a car on the road, or in a hop, is held
    /// in; one the thruster has lifted over them flies out, is counted out while it is off the
    /// road, and comes back at its last gate.
    #[test]
    fn nothing_invisible_stands_on_the_walls() {
        let track = Track::build(&oval(400.0, 60.0, 20.0)).unwrap();
        for hop in [false, true] {
            let mut car = aimed_at_the_wall();
            for tick in 0..ticks(1.0) {
                car.step(
                    ACCELERATE
                        .with_jump(hop && tick < 2)
                        .with_thrust(hop && tick < 2),
                    &tuning(),
                    &track,
                );
                assert!(
                    track.within_walls(&track.project(car.position)),
                    "left the road"
                );
            }
            assert_eq!(car.respawns, 0);
            assert!(!car.is_astray());
        }

        let mut car = aimed_at_the_wall();
        let (mut outside, mut longest) = (false, 0.0_f32);
        for _ in 0..ticks(5.0) {
            car.step(
                ACCELERATE.with_jump(true).with_thrust(true),
                &tuning(),
                &track,
            );
            outside |= !track.within_walls(&track.project(car.position));
            longest = longest.max(car.astray);
            if car.respawns > 0 {
                break;
            }
        }
        assert!(outside, "the thruster did not carry the car over the wall");
        assert_eq!(car.respawns, 1, "never brought back");
        assert!(
            longest > 1.0 && longest <= ASTRAY_SECONDS + 0.02,
            "counted {longest} s"
        );
        assert!(
            car.position.distance(Vec2::ZERO) < 0.1,
            "{:?}",
            car.position
        );
        assert_eq!((car.altitude, car.astray), (0.0, 0.0));
    }

    /// Where a wall is missing a car drives off the edge of the road and falls.
    #[test]
    fn a_breach_lets_a_car_off_the_road() {
        use crate::track::{Breach, scenery::Side};
        let mut description = oval(400.0, 60.0, 20.0);
        description.breaches = vec![Breach {
            at: 5.0,
            length: 60.0,
            side: Side::Left,
        }];
        let track = Track::build(&description).unwrap();
        let mut car = aimed_at_the_wall();
        let mut lowest = 0.0_f32;
        for _ in 0..ticks(5.0) {
            car.step(ACCELERATE, &tuning(), &track);
            lowest = lowest.min(car.altitude);
            if car.respawns > 0 {
                break;
            }
        }
        assert!(lowest < -2.0, "fell only {lowest} m");
        assert_eq!(car.respawns, 1, "never brought back");

        // The other wall still stands.
        let mut car = aimed_at_the_wall();
        car.heading = -car.heading;
        car.velocity.y = -car.velocity.y;
        for _ in 0..ticks(1.0) {
            car.step(ACCELERATE, &tuning(), &track);
        }
        assert_eq!(car.respawns, 0);
        assert!(track.within_walls(&track.project(car.position)));
    }

    /// A car on a part of the road beyond the next gate it has yet to pass has missed that gate:
    /// it is counted out there, and brought back to the last gate it did pass.
    #[test]
    fn a_car_past_a_gate_it_missed_is_brought_back() {
        let mut description = oval(400.0, 60.0, 20.0);
        description.checkpoints = vec![150.0, 300.0];
        let track = Track::build(&description).unwrap();
        let point = track.point_at(400.0);
        let mut car = Car::new(point.position, point.direction.to_angle());
        car.checkpoint = 1;
        let mut counted = 0.0_f32;
        for _ in 0..ticks(4.0) {
            car.step(CarInput::default(), &tuning(), &track);
            counted = counted.max(car.astray);
            if car.respawns > 0 {
                break;
            }
        }
        assert!(counted > 2.0, "counted {counted} s");
        assert_eq!(car.respawns, 1);
        assert!(car.position.distance(track.point_at(150.0).position) < 0.1);
        // Where its lap has it, nothing is counted.
        let mut car = Car::new(track.point_at(200.0).position, 0.0);
        car.checkpoint = 1;
        car.step(CarInput::default(), &tuning(), &track);
        assert!(!car.is_astray());
    }

    /// A car in the air flies over a speed pad without being boosted.
    #[test]
    fn a_car_in_the_air_misses_the_pad() {
        use crate::track::Pad;
        let mut description = open_track();
        description.pads = vec![Pad {
            at: 30.0,
            lateral: 0.0,
            length: 6.0,
            width: 6.0,
        }];
        let track = Track::build(&description).unwrap();
        let mut car = Car::new(Vec2::ZERO, 0.0);
        car.velocity = Vec2::new(tuning().top_speed, 0.0);
        car.thrust = tuning().thrust_seconds;
        let mut boosted = false;
        for _ in 0..ticks(1.5) {
            car.step(
                ACCELERATE.with_jump(true).with_thrust(true),
                &tuning(),
                &track,
            );
            boosted |= car.is_boosting();
        }
        assert!(!boosted, "boosted in the air");
    }

    /// A car driving over a speed pad is boosted, for `pad_boost` once it has left it; one driving
    /// beside it is not.
    #[test]
    fn a_speed_pad_boosts_whoever_drives_over_it() {
        use crate::track::Pad;
        let mut description = open_track();
        description.pads = vec![Pad {
            at: 40.0,
            lateral: 0.0,
            length: 10.0,
            width: 6.0,
        }];
        let track = Track::build(&description).unwrap();
        let drive_past = |lateral: f32| {
            let mut car = Car::new(Vec2::new(0.0, lateral), 0.0);
            car.velocity = Vec2::new(tuning().top_speed, 0.0);
            let mut boosted = false;
            for _ in 0..ticks(2.0) {
                car.step(ACCELERATE, &tuning(), &track);
                boosted |= car.is_boosting();
            }
            (boosted, car)
        };
        let (on, car) = drive_past(0.0);
        assert!(on, "the pad gave nothing");
        assert!(
            car.velocity.length() > tuning().top_speed,
            "{}",
            car.velocity.length()
        );
        let (beside, _) = drive_past(8.0);
        assert!(!beside, "a car beside the pad was boosted");
    }

    #[test]
    fn a_banked_turn_pulls_a_standing_car_toward_the_inside() {
        for (banking, should_move) in [(30.0, true), (0.0, false)] {
            let track = Track::build(&banked_oval(100.0, 40.0, 20.0, banking)).unwrap();
            let arc_middle = 50.0 + 20.0 + (std::f32::consts::PI * 40.0 - 20.0) / 2.0;
            let point = track.point_at(arc_middle);
            let mut car = Car::new(point.position, point.direction.to_angle());
            run(&mut car, CarInput::default(), 3.0, &track);

            // The turn goes left, so the inside is on the left: positive lateral.
            let lateral = track.project(car.position).lateral;
            if should_move {
                assert!(lateral > 0.3, "{banking}: {lateral}");
            } else {
                assert!(lateral.abs() < 1e-4, "{banking}: {lateral}");
            }
        }
    }

    /// A long straight, so a car can accelerate without reaching a turn.
    fn long_track() -> Track {
        Track::build(&oval(2000.0, 60.0, 0.0)).unwrap()
    }

    /// Climbing costs speed and diving gives it: gravity pulls along the road as well as across it.
    #[test]
    fn a_climb_slows_the_car_and_a_descent_speeds_it_up() {
        // The first kilometer after the start line climbs `rise` meters, and the rest of the lap
        // comes back down.
        let sloped = |rise: f32| {
            let mut description = oval(2000.0, 60.0, 0.0);
            description.elevation = vec![
                Elevation {
                    at: 0.0,
                    height: 0.0,
                },
                Elevation {
                    at: 1000.0,
                    height: rise,
                },
            ];
            Track::build(&description).unwrap()
        };
        let speed_after = |track: &Track| {
            let mut car = Car::new(Vec2::ZERO, 0.0);
            run(&mut car, ACCELERATE, 3.0, track);
            car.forward_speed()
        };
        let flat = speed_after(&long_track());
        let climbing = speed_after(&sloped(60.0));
        let diving = speed_after(&sloped(-60.0));
        assert!(
            climbing < flat - 0.5 && diving > flat + 0.5,
            "{climbing} {flat} {diving}"
        );
    }

    fn run(car: &mut Car, input: CarInput, seconds: f32, track: &Track) {
        for _ in 0..ticks(seconds) {
            car.step(input, &tuning(), track);
        }
    }

    fn ticks(seconds: f32) -> usize {
        (seconds * TICK_RATE as f32) as usize
    }

    const ACCELERATE: CarInput = CarInput {
        accelerate: true,
        drift: false,
        steer: 0,
        turbo: false,
        jump: false,
        thrust: false,
        dash: false,
        air_roll: false,
        pitch: 0,
        reset: Reset::None,
    };

    /// Where the road crosses itself, a car keeps to the road it follows: under the bridge it
    /// drives on under it, on the bridge it drives on over it (since v1.0.0-rc10).
    #[test]
    fn a_car_keeps_to_its_road_where_the_road_crosses_itself() {
        let track = Track::build(&crossing(22.0)).unwrap();
        for (from, until) in [(100.0, 300.0), (620.0, 930.0)] {
            let point = track.point_at(from);
            let mut car = Car {
                road: Some(from),
                velocity: point.direction * 40.0,
                ..Car::new(point.position, point.direction.to_angle())
            };
            let mut furthest: f32 = from;
            for _ in 0..(3.0 * TICK_RATE as f32) as usize {
                car.step(ACCELERATE, &tuning(), &track);
                let road = car.road.expect("a car on the road knows it");
                assert!(
                    (from..until).contains(&road),
                    "left its road at {road}: {car:?}"
                );
                assert!(!car.is_falling(), "fell through at {road}");
                furthest = furthest.max(road);
            }
            assert!(furthest > from + 100.0, "{furthest}");
        }
    }

    fn drifting(steer: f32) -> CarInput {
        CarInput::new(true, steer).with_drift(true)
    }

    /// A Dash with the stick toward a wall within reach throws the car at it, lands it there
    /// pressed flat without the cost of a hit, and the next one waits; toward a wall out of
    /// reach it rolls the car to that side and moves it over a little; with the stick at rest it
    /// rolls the car over without moving it sideways.
    #[test]
    fn a_star_dash_presses_the_car_on_a_wall_and_out_of_reach_rolls_it() {
        let track = Track::build(&open_track()).unwrap();
        let tuning = tuning();
        // Ten meters from the right wall of the open track's straight.
        let mut car = at_top_speed(&track);
        let wall = track.half_width() - tuning.collision_radius;
        car.position.y = -(wall - 10.0);
        let speed = car.velocity.x;
        car.step(CarInput::new(true, 1.0).with_dash(true), &tuning, &track);
        assert!(car.dash > 0.0 && car.roll == 0.0);
        let mut rolled = 0.0_f32;
        for _ in 0..ticks(0.5) {
            car.step(ACCELERATE.with_dash(true), &tuning, &track);
            rolled = rolled.max(car.press_share().0);
            if car.pressed > 0.0 {
                break;
            }
        }
        assert!(car.pressed > 0.0, "never reached the wall");
        assert!(
            (car.position.y + wall).abs() < 0.3,
            "at {} m",
            car.position.y
        );
        // Thrown across at dash_speed, the car is over its top speed for a moment, which the
        // overspeed drag bleeds a little; the wall itself takes nothing.
        assert!(
            car.velocity.x > speed - 2.5,
            "the landing cost {} m/s",
            speed - car.velocity.x
        );
        assert!(
            rolled > 0.8 && car.press_share() == (1.0, 1.0),
            "rolled {rolled}"
        );
        // Held, the button does not dash again, and a new press waits.
        assert!(car.dash_wait > 0.0);
        run(&mut car, ACCELERATE, tuning.dash_press, &track);
        assert_eq!(car.press_share().0, 0.0, "still pressed");

        // From the middle of a road 300 m wide, the wall is out of reach: a roll and a nudge.
        let mut car = at_top_speed(&track);
        let start = car.position;
        let right = -car.forward().perp();
        car.step(CarInput::new(true, 1.0).with_dash(true), &tuning, &track);
        assert!(car.roll > 0.0 && car.roll_side == 1);
        run(&mut car, ACCELERATE, tuning.roll_time, &track);
        let across = (car.position - start).dot(right);
        assert!((0.5..4.5).contains(&across), "moved over {across} m");
        assert_eq!(car.pressed, 0.0);

        let mut car = at_top_speed(&track);
        let start = car.position;
        let right = -car.forward().perp();
        car.step(ACCELERATE.with_dash(true), &tuning, &track);
        assert!(car.roll > 0.0 && car.dash == 0.0);
        let (share, side) = car.roll_share(&tuning);
        assert!(share < 0.1 && side != 0.0);
        run(&mut car, ACCELERATE, tuning.roll_time, &track);
        assert_eq!(car.roll_share(&tuning).0, 0.0, "the roll ends");
        assert!((car.position - start).dot(right).abs() < 0.5);
    }

    /// In the air, the Air Roll dives with the stick forward and glides with it back, and turns the
    /// travel more than the air otherwise lets it.
    #[test]
    fn the_air_roll_dives_glides_and_steers() {
        let track = Track::build(&open_track()).unwrap();
        let tuning = tuning();
        let flight = |input: CarInput| {
            let mut car = at_top_speed(&track);
            // Up on the thruster, then let go with the Air Roll held.
            for _ in 0..ticks(1.0) {
                car.step(
                    ACCELERATE.with_jump(true).with_thrust(true),
                    &tuning,
                    &track,
                );
            }
            let (altitude, travel) = (car.altitude, car.velocity.to_angle());
            for _ in 0..ticks(0.2) {
                car.step(input, &tuning, &track);
            }
            (
                altitude - car.altitude,
                wrap_angle(car.velocity.to_angle() - travel).abs(),
            )
        };
        let (fallen, _) = flight(ACCELERATE);
        let (dived, _) = flight(ACCELERATE.with_air_roll(true, 1.0));
        let (glided, _) = flight(ACCELERATE.with_air_roll(true, -1.0));
        assert!(dived > fallen + 0.3, "{dived} {fallen}");
        assert!(glided < fallen - 0.3, "{glided} {fallen}");
        let (_, turned) = flight(CarInput::new(true, 1.0));
        let (_, rolled) = flight(CarInput::new(true, 1.0).with_air_roll(true, 0.0));
        assert!(rolled > 1.5 * turned, "{rolled} {turned}");
    }

    /// The drift button held off the road keeps the car as it left it, whatever the stick does:
    /// where it points, where it goes and what its drift has built.
    #[test]
    fn the_drift_button_held_in_the_air_keeps_the_line() {
        let track = Track::build(&open_track()).unwrap();
        for thrust in [false, true] {
            let mut car = at_top_speed(&track);
            press_into_a_drift(&mut car, 1.0, &track);
            run(&mut car, drifting(1.0), 1.0, &track);
            let up = drifting(1.0).with_jump(true).with_thrust(thrust);
            car.step(up, &tuning(), &track);
            car.step(up, &tuning(), &track);
            assert!(car.is_airborne() && car.is_drifting());
            let (body, travel) = (car.body_heading(), car.velocity.to_angle());
            let charge = car.drift_charge;
            let mut flown = 0;
            for _ in 0..ticks(0.5) {
                // The stick thrown the other way, as to tilt the car.
                let input = drifting(-1.0)
                    .with_jump(true)
                    .with_thrust(thrust)
                    .with_air_roll(true, 0.0);
                car.step(input, &tuning(), &track);
                if !car.is_airborne() {
                    break;
                }
                flown += 1;
                assert!(wrap_angle(car.body_heading() - body).abs() < 1e-3);
                assert!(wrap_angle(car.velocity.to_angle() - travel).abs() < 1e-3);
                assert_eq!(car.drift_charge, charge);
                assert!(car.is_drifting());
            }
            assert!(flown > 5, "{flown} ticks in the air");
        }
    }

    /// A press of the dash in the air rolls the car right round and throws it the way its body
    /// points, across its travel in a drift, its nose where it was; once a flight.
    #[test]
    fn a_dodge_throws_the_car_where_it_points_once_a_flight() {
        let track = Track::build(&open_track()).unwrap();
        let tuning = tuning();
        let mut car = at_top_speed(&track);
        press_into_a_drift(&mut car, 1.0, &track);
        run(&mut car, drifting(1.0), 1.0, &track);
        for _ in 0..2 {
            car.step(drifting(1.0).with_jump(true), &tuning, &track);
        }
        let (before, body) = (car.velocity, car.body_heading());
        car.step(drifting(0.0).with_dash(true), &tuning, &track);
        let gained = car.velocity - before;
        assert!(gained.length() > 3.0, "{gained}");
        assert!(gained.angle_to(Vec2::from_angle(body)).abs() < 0.05);
        assert!(wrap_angle(car.body_heading() - body).abs() < 1e-3);
        assert!(car.roll > 0.0 && car.dodged);
        let speed = car.velocity.length();
        car.step(drifting(0.0), &tuning, &track);
        car.step(drifting(0.0).with_dash(true), &tuning, &track);
        assert!(car.velocity.length() < speed + 0.01, "dodged twice");
        while car.is_airborne() {
            car.step(ACCELERATE, &tuning, &track);
        }
        assert!(!car.dodged, "the road gives it back");
    }

    /// Tilted by the Air Roll, the car lands on one wheel, keeps all its speed and stands there for
    /// a moment; flat, the road takes its share of what is beyond top speed.
    #[test]
    fn landing_on_one_wheel_keeps_the_speed() {
        let track = Track::build(&open_track()).unwrap();
        let tuning = tuning();
        let land = |steer: f32| {
            let mut car = at_top_speed(&track);
            car.velocity *= 1.5;
            let speed = car.velocity.length();
            car.step(ACCELERATE.with_jump(true), &tuning, &track);
            assert!(car.is_airborne());
            while car.is_airborne() {
                let rolling = CarInput::new(true, steer)
                    .with_drift(true)
                    .with_air_roll(true, 0.0);
                car.step(rolling, &tuning, &track);
            }
            (car, car.velocity.length() / speed)
        };
        let (right, kept) = land(1.0);
        assert!(right.wheel > 0.0 && right.tilt > 0.2, "{}", right.tilt);
        assert!(kept > 0.99, "{kept}");
        let (left, _) = land(-1.0);
        assert!(left.wheel > 0.0 && left.tilt < -0.2, "{}", left.tilt);
        let (flat, kept) = land(0.0);
        assert!(flat.wheel == 0.0);
        assert!(kept < 0.9, "{kept}");
        // Down on the four wheels in the end, level.
        let mut car = right;
        run(&mut car, ACCELERATE, 1.0, &track);
        assert!(car.tilt == 0.0 && car.nose == 0.0 && car.wheel == 0.0);
    }

    /// What a drift is worth in the shipped car: through a right angle and the four seconds
    /// after it, a drift held on its button carries the car further than gripping the same turn,
    /// though the button slows it on the way in (since v1.0.0-rc.64, the user's word "Le drift
    /// ralentit un peu trop, drifter n'est pas intéressant pour le gain de vitesse").
    #[test]
    fn a_shipped_drift_pays_in_speed() {
        let tuning: CarTuning = ron::from_str(include_str!("../../server/data/car.ron")).unwrap();
        // Wide enough to turn anywhere and never meet a wall.
        let mut plain = open_track();
        plain.width = 2000.0;
        for segment in &mut plain.segments {
            if let crate::track::Segment::Turn { radius, .. } = segment {
                *radius = 1500.0;
            }
        }
        let track = Track::build(&plain).unwrap();
        let way = |angle: f32, hold: bool, drift: bool| {
            let mut car = Car::new(Vec2::ZERO, 0.0);
            for _ in 0..ticks(12.0) {
                car.step(ACCELERATE, &tuning, &track);
            }
            let start = car.velocity.to_angle();
            let (mut far, mut slowest, mut fastest) = (0.0, f32::MAX, 0.0f32);
            let (mut turning, mut turned) = (true, 0.0);
            for tick in 0..ticks(5.0) {
                turning &= wrap_angle(start - car.velocity.to_angle()).to_degrees() < angle - 12.0;
                let input = if turning {
                    turned += TICK_SECONDS;
                    CarInput::new(true, if drift { 1.0 } else { 0.7 })
                        .with_drift(drift && (hold || tick < 3))
                } else {
                    ACCELERATE
                };
                car.step(input, &tuning, &track);
                let speed = car.velocity.length();
                far += speed * TICK_SECONDS;
                slowest = slowest.min(speed);
                fastest = fastest.max(speed);
            }
            println!(
                "{angle} degrees, drift {drift}, held {hold}: turning {turned:.2} s, {far:.0} m in 5 s, {slowest:.1} to {fastest:.1} m/s, {:.1} at the end",
                car.velocity.length()
            );
            far
        };
        for angle in [60.0, 90.0, 140.0] {
            let (grip, tap, held) = (
                way(angle, false, false),
                way(angle, false, true),
                way(angle, true, true),
            );
            assert!(tap > grip, "{angle}: tapped {tap}, gripping {grip}");
            assert!(held > grip + 10.0, "{angle}: held {held}, gripping {grip}");
        }
    }

    /// A reset puts the car back at its last gate, as it passed it or standing still on it, keeps
    /// its turbo and counts as a respawn; held, it does it once.
    #[test]
    fn a_reset_puts_the_car_back_at_its_checkpoint() {
        let mut description = open_track();
        description.checkpoints = vec![100.0];
        let track = Track::build(&description).unwrap();
        let tuning = tuning();
        let mut car = Car::new(Vec2::ZERO, 0.0);
        run(&mut car, ACCELERATE, 6.0, &track);
        assert_eq!(car.checkpoint, 1);
        let passed = car.passed.expect("remembered as it passed");
        car.turbo = 2.0;
        run(&mut car, CarInput::new(true, 0.6), 2.0, &track);

        let mut as_passed = car;
        as_passed.step(ACCELERATE.with_reset(Reset::AsPassed), &tuning, &track);
        assert_eq!(as_passed.position, passed.position);
        assert_eq!(as_passed.velocity, passed.velocity);
        assert_eq!(as_passed.turbo, 2.0);
        assert_eq!(as_passed.respawns, car.respawns + 1);
        // Held, it drives on from there.
        as_passed.step(ACCELERATE.with_reset(Reset::AsPassed), &tuning, &track);
        assert_ne!(as_passed.position, passed.position);

        let mut standing = car;
        standing.step(ACCELERATE.with_reset(Reset::Standing), &tuning, &track);
        assert_eq!(standing.velocity, Vec2::ZERO);
        assert!((standing.position - track.point_at(100.0).position).length() < 1e-3);
    }

    /// A car at top speed in the middle of a track too wide to meet a wall.
    fn at_top_speed(track: &Track) -> Car {
        let mut car = Car::new(Vec2::ZERO, 0.0);
        run(&mut car, ACCELERATE, 12.0, track);
        car
    }

    /// Angle between where the body points and where the car goes: the drift angle as it is seen.
    fn body_angle(car: &Car) -> f32 {
        car.velocity
            .angle_to(Vec2::from_angle(car.body_heading()))
            .abs()
    }

    #[test]
    fn accelerating_approaches_top_speed() {
        let track = long_track();
        let mut car = Car::on_grid(&track, 0);
        run(&mut car, ACCELERATE, 1.0, &track);
        let after_one_second = car.forward_speed();
        run(&mut car, ACCELERATE, 14.0, &track);

        assert!(after_one_second > 5.0, "{after_one_second}");
        let top_speed = tuning().top_speed;
        assert!(car.forward_speed() > 0.95 * top_speed && car.forward_speed() <= top_speed);
        assert!(
            car.velocity.y.abs() < 1e-3,
            "drove straight: {:?}",
            car.velocity
        );
    }

    #[test]
    fn letting_go_coasts_to_a_stop() {
        let track = long_track();
        let mut car = Car::on_grid(&track, 0);
        run(&mut car, ACCELERATE, 2.0, &track);
        run(&mut car, CarInput::default(), 30.0, &track);
        assert!(car.velocity.length() < 1e-3, "{:?}", car.velocity);
    }

    #[test]
    fn steering_right_turns_clockwise() {
        let track = long_track();
        let right = CarInput {
            steer: 127,
            ..ACCELERATE
        };
        let mut car = Car::on_grid(&track, 0);
        run(&mut car, ACCELERATE, 1.0, &track);
        run(&mut car, right, 0.3, &track);
        assert!(car.heading < -0.05, "{}", car.heading);
    }

    /// Without a brake there is no reverse: a car stopped facing a wall must still turn away.
    #[test]
    fn a_car_stopped_against_a_wall_can_turn_away() {
        let track = long_track();
        let mut car = Car::on_grid(&track, 0);
        // Facing the left wall, touching it.
        car.heading = std::f32::consts::FRAC_PI_2;
        car.position.y = track.half_width() - tuning().collision_radius;
        run(&mut car, ACCELERATE, 1.0, &track);
        assert!(car.forward_speed() < 1.0, "pushed into the wall");

        let right = CarInput {
            steer: 127,
            ..ACCELERATE
        };
        // Three seconds: while its nose still points into the wall, the car pushes against it,
        // and the friction of that push holds it back, until the wall turns it along itself.
        run(&mut car, right, 3.0, &track);
        assert!(car.heading < 1.0, "{}", car.heading);
        assert!(car.forward_speed() > 5.0, "{}", car.forward_speed());
    }

    /// A car running along the wall is squeezed toward the middle of the road by a bottleneck: the
    /// walls it meets are the ones beside it, not the width of the track as a whole.
    #[test]
    fn a_bottleneck_squeezes_the_car_toward_the_middle() {
        let mut description = oval(2000.0, 60.0, 0.0);
        description.narrows = vec![crate::track::Narrows {
            at: 300.0,
            length: 60.0,
            width: 9.0,
            blend: 40.0,
        }];
        let track = Track::build(&description).unwrap();

        // Along the left wall, on the straight that leads into the bottleneck.
        let entry = track.point_at(150.0);
        let lateral = track.half_width() - tuning().collision_radius;
        let mut car = Car::new(
            entry.position + entry.direction.perp() * lateral,
            entry.direction.to_angle(),
        );
        for _ in 0..ticks(12.0) {
            car.step(ACCELERATE, &tuning(), &track);
            let here = track.project(car.position);
            let room = track.half_width_at(here.distance) - tuning().collision_radius;
            assert!(here.lateral.abs() <= room + 1e-3, "{here:?}");
        }
        let through = track.project(car.position);
        assert!(
            through.distance > 330.0,
            "the car never reached it: {through:?}"
        );
        assert!(through.lateral < 4.5, "still out wide: {through:?}");
    }

    #[test]
    fn walls_keep_the_car_on_the_road() {
        let track = long_track();
        let mut car = Car::on_grid(&track, 0);
        let hard_left = CarInput {
            steer: -127,
            ..ACCELERATE
        };
        let limit = track.half_width() - tuning().collision_radius;
        for _ in 0..(10 * TICK_RATE) {
            car.step(hard_left, &tuning(), &track);
            let lateral = track.project(car.position).lateral;
            assert!(lateral.abs() <= limit + 1e-3, "{lateral}");
        }
    }

    /// One tick with the drift button pressed and the stick at `steer`, which must start a drift.
    fn press_into_a_drift(car: &mut Car, steer: f32, track: &Track) {
        car.step(drifting(steer), &tuning(), track);
        assert!(car.is_drifting(), "the press started nothing");
    }

    /// A tap of the button with the stick turned throws the car into a drift at once, toward the
    /// stick. A press with the stick centered has no side to drift to, and a car too slow does not
    /// drift at all.
    #[test]
    fn a_press_of_the_button_throws_the_car_into_a_drift() {
        let track = Track::build(&open_track()).unwrap();
        for (steer, side) in [(0.6, 1), (-0.6, -1)] {
            let mut car = at_top_speed(&track);
            car.step(drifting(steer), &tuning(), &track);
            assert_eq!(car.drift, side);
        }

        let mut car = at_top_speed(&track);
        car.step(drifting(0.0), &tuning(), &track);
        assert!(!car.is_drifting(), "no side");

        let mut car = Car::new(Vec2::ZERO, 0.0);
        run(&mut car, ACCELERATE, 0.3, &track);
        car.step(drifting(1.0), &tuning(), &track);
        assert!(!car.is_drifting(), "too slow");
    }

    /// A drift held through a turn climbs its three tiers in order, and each one reached raises
    /// what letting go pays by a notch.
    #[test]
    fn a_drift_climbs_its_tiers_and_each_pays_a_notch_more() {
        let track = Track::build(&open_track()).unwrap();
        let tuning = tuning();
        let mut car = at_top_speed(&track);
        car.step(drifting(1.0), &tuning, &track);
        assert_eq!(car.drift_tier(&tuning), 0);
        let (mut tier, mut boost, mut seen) = (0, 0.0, Vec::new());
        for _ in 0..ticks(6.0) {
            car.step(drifting(1.0), &tuning, &track);
            let now = car.drift_tier(&tuning);
            let pays = car.pending_boost(&tuning);
            assert!(now >= tier, "the tier fell from {tier} to {now}");
            assert!(
                pays >= boost - 1e-6,
                "the boost fell from {boost} to {pays}"
            );
            if now > tier {
                // A notch: at least the tier's own share, more than the charge alone is worth.
                let floor = DRIFT_TIERS[usize::from(now) - 1].1 * tuning.drift_max_boost;
                assert!(
                    pays >= floor - 1e-4,
                    "tier {now} pays {pays}, under {floor}"
                );
                seen.push(now);
            }
            (tier, boost) = (now, pays);
        }
        assert_eq!(seen, [1, 2, 3], "the tiers reached");
        assert!((boost - tuning.drift_max_boost).abs() < 1e-4);
        assert_eq!(drift_tier(0.0), 0);
        assert_eq!(drift_tier(0.5), 1);
        assert_eq!(drift_tier(0.7), 2);
        assert_eq!(drift_tier(1.0), 3);
    }

    /// Turning hard enough breaks the car into a drift without the button; gentle steering does
    /// not, and the side is the way the car came round.
    #[test]
    fn turning_hard_breaks_into_a_drift_without_the_button() {
        let track = Track::build(&open_track()).unwrap();

        let mut car = at_top_speed(&track);
        run(&mut car, CarInput::new(true, 0.3), 1.5, &track);
        assert!(!car.is_drifting(), "gentle, {} rad off axis", car.slip);

        for (steer, side) in [(1.0, 1), (-1.0, -1)] {
            let mut car = at_top_speed(&track);
            run(&mut car, CarInput::new(true, steer), 1.5, &track);
            assert_eq!(car.drift, side, "full lock, {} rad off axis", car.slip);
        }
    }

    /// The body comes off the travel on the very tick a drift starts, slowly, and swings faster and
    /// faster rather than lunging round, then settles on its angle: far across the travel, and
    /// further with the stick further into the drift.
    #[test]
    fn the_body_unscrews_at_once_slowly_then_faster() {
        let track = Track::build(&open_track()).unwrap();
        let full = tuning().drift_angle.to_radians();
        let mut angles = Vec::new();
        for steer in [1.0, 0.5] {
            let mut car = at_top_speed(&track);
            press_into_a_drift(&mut car, steer, &track);
            // Off the travel on the very tick, but only just.
            assert!(car.body_rate.abs() > 0.0, "the body has not moved");
            assert!(body_angle(&car) < 0.01, "{} rad", body_angle(&car));
            let mut rates = vec![car.body_rate.abs()];
            for _ in 0..ticks(0.2) {
                car.step(CarInput::new(true, steer), &tuning(), &track);
                rates.push(car.body_rate.abs());
            }
            // Faster and faster, by no more than a tick's worth of acceleration at a time.
            let most = tuning().drift_swing_acceleration.to_radians() * TICK_SECONDS * 1.01;
            assert!(
                rates
                    .windows(2)
                    .all(|pair| pair[1] > pair[0] && pair[1] - pair[0] <= most),
                "{rates:?}"
            );
            run(&mut car, CarInput::new(true, steer), 1.0, &track);
            assert!(car.is_drifting());
            angles.push(body_angle(&car));
        }
        assert!(
            angles[0] > 0.95 * full && angles[0] <= full * 1.01,
            "{} rad",
            angles[0]
        );
        assert!(
            angles[1] < angles[0] && angles[1] > 0.5 * full,
            "{angles:?}"
        );
    }

    /// No delay before the car turns: it starts to on the very tick the stick moves, gently, and
    /// turns a little harder on every tick after it as the steering comes round.
    #[test]
    fn the_car_turns_at_once_then_a_little_harder() {
        let track = Track::build(&open_track()).unwrap();
        let start = at_top_speed(&track);
        let mut settled = start;
        run(&mut settled, CarInput::new(true, 0.5), 1.0, &track);
        assert!(!settled.is_drifting());

        let mut car = start;
        let mut shares = Vec::new();
        for _ in 0..ticks(0.1) {
            car.step(CarInput::new(true, 0.5), &tuning(), &track);
            shares.push(car.yaw_rate / settled.yaw_rate);
        }
        assert!(shares[0] > 0.1 && shares[0] < 0.3, "{shares:?}");
        assert!(
            shares.windows(2).all(|pair| pair[1] > pair[0]),
            "{shares:?}"
        );
        assert!(shares[shares.len() - 1] > 0.6, "{shares:?}");
    }

    /// The car's weight: its rotation starts on the very tick the stick moves, gathers no faster
    /// than `yaw_acceleration` and, once the stick lets go, dies away no faster either, so a heavy
    /// car carries on round further than a light one.
    #[test]
    fn the_rotation_gathers_and_dies_away_with_the_weight() {
        let track = Track::build(&open_track()).unwrap();
        let start = at_top_speed(&track);
        let most = tuning().yaw_acceleration.to_radians() * TICK_SECONDS * 1.001;
        // Full lock, then the stick let go: the rotation through both, and how far the car turned
        // after letting go. The car is kept from breaking away, which would hand the rotation over
        // to a drift.
        let turned_after_letting_go = |tuning: &CarTuning| {
            let tuning = &CarTuning {
                drift_entry_angle: 45.0,
                ..tuning.clone()
            };
            let mut car = start;
            let mut rates = vec![0.0];
            for _ in 0..ticks(0.5) {
                car.step(CarInput::new(true, 1.0), tuning, &track);
                rates.push(car.yaw_rate);
            }
            let heading = car.heading;
            for _ in 0..ticks(1.0) {
                car.step(ACCELERATE, tuning, &track);
                rates.push(car.yaw_rate);
            }
            assert!(!car.is_drifting());
            (
                rates,
                Vec2::from_angle(heading).angle_to(car.forward()).abs(),
            )
        };

        let (rates, heavy) = turned_after_letting_go(&tuning());
        assert!(rates[1] < 0.0, "not turning right on the first tick");
        assert!(
            rates
                .windows(2)
                .all(|pair| (pair[1] - pair[0]).abs() <= most),
            "{rates:?}"
        );
        let light = CarTuning {
            yaw_acceleration: 1e5,
            ..tuning()
        };
        let (_, light) = turned_after_letting_go(&light);
        println!(
            "after letting go, a heavy car turns {} degrees more, a light one {}",
            heavy.to_degrees(),
            light.to_degrees()
        );
        assert!(heavy > light * 1.3, "{heavy} against {light}");
    }

    /// Above top speed the car keeps its momentum: a dive carries it past top speed, and what a
    /// boost gave fades by the same share of itself every second rather than all at once.
    #[test]
    fn momentum_carries_the_car_past_top_speed_and_fades() {
        let top_speed = tuning().top_speed;
        let mut description = oval(2000.0, 60.0, 0.0);
        description.elevation = vec![
            Elevation {
                at: 0.0,
                height: 0.0,
            },
            Elevation {
                at: 1000.0,
                height: -60.0,
            },
        ];
        let diving = Track::build(&description).unwrap();
        let mut car = Car::new(Vec2::ZERO, 0.0);
        car.velocity = Vec2::X * top_speed;
        run(&mut car, ACCELERATE, 15.0, &diving);
        assert!(
            car.velocity.length() > top_speed + 0.5,
            "{}",
            car.velocity.length()
        );

        let track = Track::build(&open_track()).unwrap();
        let mut car = at_top_speed(&track);
        car.boost = 1.0;
        run(&mut car, ACCELERATE, 1.0, &track);
        let excess = |car: &Car| car.velocity.length() - top_speed;
        let mut after = Vec::new();
        for _ in 0..3 {
            run(&mut car, ACCELERATE, 1.0, &track);
            after.push(excess(&car));
        }
        let kept = (-tuning().overspeed_drag).exp();
        println!("excess speed a second apart: {after:?}");
        assert!(after[0] > 1.0, "{after:?}");
        for pair in after.windows(2) {
            assert!((pair[1] / pair[0] - kept).abs() < 0.01, "{after:?}");
        }
    }

    /// A hit takes speed along the wall as well as into it, more the harder the car hits: a graze
    /// costs little, a blow at an angle a lot.
    #[test]
    fn a_wall_costs_more_the_harder_it_is_hit() {
        let track = long_track();
        // The speed lost on the tick the car meets the wall.
        let speed_lost_hitting = |degrees: f32| {
            let mut car = Car::new(Vec2::new(100.0, 0.0), degrees.to_radians());
            car.velocity = car.forward() * 30.0;
            let limit = track.half_width() - tuning().collision_radius;
            loop {
                let before = car.velocity.length();
                car.step(CarInput::new(true, 0.0), &tuning(), &track);
                if track.project(car.position).lateral >= limit - 1e-3 {
                    return before - car.velocity.length();
                }
            }
        };
        let graze = speed_lost_hitting(3.0);
        let blow = speed_lost_hitting(25.0);
        println!("a graze costs {graze} m/s, a blow {blow} m/s");
        assert!(graze < 2.5, "{graze}");
        assert!(blow > 4.0 * graze, "{blow} against {graze}");
    }

    /// The steering turns toward the stick rather than jumping to it, and the body swings with a
    /// speed of its own, so the nose never jerks: into a drift, tapped with a press that lasts a
    /// few ticks the way a thumb's does, or broken into by turning hard, then easing the stick,
    /// pushing it back and straightening, its rotation changes only a little from one tick to the
    /// next, and never turns faster than the travel and the fastest swing together.
    #[test]
    fn the_nose_turns_without_jerking() {
        let track = Track::build(&open_track()).unwrap();
        for tapped in [true, false] {
            let mut car = at_top_speed(&track);
            let mut heading = car.body_heading();
            let mut rate = 0.0;
            let mut sharpest: f32 = 0.0;
            let mut fastest: f32 = 0.0;
            for tick in 0..ticks(2.5) {
                let steer = match tick {
                    0..=59 => 1.0,
                    60..=83 => 0.5,
                    84..=107 => 1.0,
                    _ => 0.0,
                };
                // A tap held for 0.1 s, straight from running straight.
                let input = CarInput::new(true, steer).with_drift(tapped && tick < 6);
                car.step(input, &tuning(), &track);
                if tapped && tick == 0 {
                    assert!(car.is_drifting());
                    // The steering moves on the very tick the stick does, but only part of the
                    // way.
                    assert!(
                        car.steering > 0.1 && car.steering < 0.4,
                        "the wheel went to {}",
                        car.steering
                    );
                }
                let turned =
                    Vec2::from_angle(heading).angle_to(Vec2::from_angle(car.body_heading()));
                heading = car.body_heading();
                let new_rate = turned * TICK_RATE as f32;
                sharpest = sharpest.max((new_rate - rate).abs());
                fastest = fastest.max(new_rate.abs());
                rate = new_rate;
            }
            assert!(car.drift_charge > 0.0 || car.boost > 0.0, "no drift at all");
            // In degrees per second, from one tick to the next. A body that followed its target at
            // a plain rate jumped by some 460 on the tick a drift began, and a spring by 93 on the
            // tick turning hard broke the car away.
            println!(
                "tapped {tapped}: sharpest change of the nose's rotation {} deg/s, fastest {} deg/s",
                sharpest.to_degrees(),
                fastest.to_degrees()
            );
            assert!(sharpest.to_degrees() < 40.0, "{}", sharpest.to_degrees());
            let tightest = tuning().top_speed / (tuning().drift_radius_tight * 0.7);
            assert!(
                fastest < tightest + tuning().drift_swing_rate.to_radians() * 1.05,
                "{} deg/s",
                fastest.to_degrees()
            );
        }
    }

    /// However far the body swings, the car travels on the curve the stick asks for, a curve that
    /// tightens from the gripping car's to the drift's as the body swings out: a quarter turn at
    /// full lock takes a drifting car less far ahead than a gripping one, never wide.
    #[test]
    fn a_drift_goes_where_the_stick_says_without_running_wide() {
        let track = Track::build(&open_track()).unwrap();
        let start = at_top_speed(&track);
        let quarter_turn = |car: &mut Car| {
            let mut ticks_left = ticks(6.0);
            // Until the direction of travel has turned a quarter turn to the right.
            while start.velocity.angle_to(car.velocity) > -std::f32::consts::FRAC_PI_2 {
                car.step(CarInput::new(true, 1.0), &tuning(), &track);
                ticks_left -= 1;
                assert!(ticks_left > 0, "never turned");
            }
            (car.position - start.position).dot(start.forward())
        };
        let mut drifting = start;
        press_into_a_drift(&mut drifting, 1.0, &track);
        let drift = quarter_turn(&mut drifting);
        assert!(body_angle(&drifting) > 0.8 * tuning().drift_angle.to_radians());

        // Gripping all the way: a car that turns hard breaks into a drift, so this one is held in
        // its grip by hand, as if it never could.
        let mut gripping = start;
        let mut ticks_left = ticks(6.0);
        while start.velocity.angle_to(gripping.velocity) > -std::f32::consts::FRAC_PI_2 {
            gripping.step(CarInput::new(true, 1.0), &tuning(), &track);
            // Its nose never unscrews far enough to break away.
            gripping.body = 0.0;
            gripping.body_rate = 0.0;
            ticks_left -= 1;
            assert!(ticks_left > 0, "never turned");
        }
        let grip = (gripping.position - start.position).dot(start.forward());
        println!("a quarter turn drifting {drift} m ahead, gripping {grip} m");
        assert!(drift < grip - 2.0, "{drift} against {grip}");
        assert!(drift > tuning().drift_radius_tight, "{drift}");
    }

    /// A drift costs nothing: the car keeps its speed however long it lasts. Holding the button
    /// tightens it and brakes, harder and harder, so the button has to be let go of.
    #[test]
    fn a_drift_keeps_its_speed_and_only_the_button_brakes_it() {
        let track = Track::build(&open_track()).unwrap();
        let mut car = at_top_speed(&track);
        let top = car.velocity.length();
        press_into_a_drift(&mut car, 1.0, &track);
        run(&mut car, CarInput::new(true, 1.0), 2.0, &track);
        assert!(car.is_drifting());
        assert!(
            car.velocity.length() > top - 0.1,
            "{}",
            car.velocity.length()
        );

        let mut loose = car;
        let mut tight = car;
        run(&mut loose, CarInput::new(true, 1.0), 0.4, &track);
        run(&mut tight, drifting(1.0), 0.4, &track);
        // The same stick turns the travel further with the button held, and slower.
        let turned = |after: &Car| car.velocity.angle_to(after.velocity).abs();
        assert!(
            turned(&tight) > turned(&loose),
            "{} {}",
            turned(&tight),
            turned(&loose)
        );
        assert!(tight.velocity.length() < loose.velocity.length() - 0.5);

        let start = tight.velocity.length();
        run(&mut tight, drifting(1.0), 1.0, &track);
        let after_one = tight.velocity.length();
        run(&mut tight, drifting(1.0), 1.0, &track);
        let after_two = tight.velocity.length();
        assert!(tight.is_drifting(), "still drifting");
        assert!(
            after_one - after_two > start - after_one,
            "{start} {after_one} {after_two}"
        );
    }

    /// Straightening the stick brings the body back into line, which ends the drift and pays out
    /// its charge. Held through that moment, the button keeps the drift alive, so it can be carried
    /// down a straight and into the next turn.
    #[test]
    fn coming_back_into_line_ends_a_drift_unless_the_button_is_held() {
        let track = Track::build(&open_track()).unwrap();
        let mut car = at_top_speed(&track);
        press_into_a_drift(&mut car, 1.0, &track);
        // Held into the turn for a while, so there is a charge worth paying out.
        run(&mut car, CarInput::new(true, 1.0), 1.5, &track);

        // The boost is checked on the tick the drift ends, since it runs down from that moment.
        // The steering unwinds and the body swings back in about half a second.
        let mut released = car;
        let mut left = ticks(0.75);
        while released.is_drifting() {
            released.step(ACCELERATE, &tuning(), &track);
            left -= 1;
            assert!(left > 0, "never came back into line, {} rad", released.body);
        }
        assert!(released.boost > 0.0, "the drift paid out on the way out");

        let mut held = car;
        run(&mut held, ACCELERATE.with_drift(true), 2.0, &track);
        assert!(held.is_drifting(), "{} rad", held.body);
    }

    /// The charge grows at its usual rate up to two thirds of its paying range, then slower and
    /// slower to 0.4 of it at the end (since v0.1.19): with the shipped car, a drift held at full
    /// lock takes noticeably longer over its last third than over a third before it.
    #[test]
    fn the_last_third_of_a_drift_charges_slower_and_slower() {
        let tuning: CarTuning = ron::from_str(include_str!("../../server/data/car.ron")).unwrap();
        let start = tuning.drift_min_charge;
        let full = start + tuning.drift_max_boost / tuning.drift_boost_rate;
        let third = (full - start) / 3.0;
        assert_eq!(last_third_rate(start + third, &tuning), 1.0);
        assert_eq!(last_third_rate(start + 2.0 * third, &tuning), 1.0);
        assert!((last_third_rate(full, &tuning) - DRIFT_LAST_THIRD_RATE).abs() < 1e-5);
        assert!(last_third_rate(start + 2.5 * third, &tuning) < 1.0);

        // Ticks a car held in a drift on a wide road takes to go from one charge to another.
        let track = Track::build(&open_track()).unwrap();
        let mut car = Car::new(Vec2::ZERO, 0.0);
        for _ in 0..ticks(12.0) {
            car.step(ACCELERATE, &tuning, &track);
        }
        let mut reached = Vec::new();
        for tick in 0..ticks(8.0) {
            car.step(CarInput::new(true, 1.0).with_drift(true), &tuning, &track);
            assert!(car.is_drifting(), "the drift ended at tick {tick}");
            for (index, level) in [start + third, start + 2.0 * third, full]
                .iter()
                .enumerate()
            {
                if reached.len() == index && car.drift_charge >= *level {
                    reached.push(tick);
                }
            }
            if reached.len() == 3 {
                break;
            }
        }
        assert_eq!(
            reached.len(),
            3,
            "the charge never got full: {}",
            car.drift_charge
        );
        let middle = reached[1] - reached[0];
        let last = reached[2] - reached[1];
        // The mean of a rate falling from 1 to 0.4 is 0.7: about 1.4 times as long.
        assert!(
            last as f32 > middle as f32 * 1.3,
            "middle third {middle} ticks, last third {last}"
        );
    }

    /// The user's way of banking boost (2026-11-23: "une part du gameplay du jeu est d'accumuler du
    /// boost de drift de cette manière"): into a drift, then the stick brought back to the middle
    /// with the button still held. With the shipped car, the drift lives on for as long as the
    /// button does, charging all the while, whether the stick rests dead center or a little past
    /// it on the way back, and pays out once the button is let go of.
    #[test]
    fn a_held_drift_survives_a_recentred_stick_with_the_shipped_car() {
        let tuning: CarTuning = ron::from_str(include_str!("../../server/data/car.ron")).unwrap();
        let track = Track::build(&open_track()).unwrap();
        for rest in [0.0, 0.3, -0.3, -0.45] {
            // Started off the middle, the side the drift curls away from: at the speed of
            // v1.0.0-rc.55 its circle reached the open oval's wall from the middle.
            let mut car = Car::new(Vec2::new(0.0, 100.0), 0.0);
            for _ in 0..ticks(12.0) {
                car.step(ACCELERATE, &tuning, &track);
            }
            for _ in 0..ticks(0.3) {
                car.step(CarInput::new(true, 1.0).with_drift(true), &tuning, &track);
            }
            assert!(car.is_drifting());
            let mut charge = car.drift_charge;
            for tick in 0..ticks(2.5) {
                car.step(CarInput::new(true, rest).with_drift(true), &tuning, &track);
                assert!(
                    car.is_drifting(),
                    "stick at {rest}: the drift ended {:.2} s after the stick came back, at {:?}",
                    tick as f32 / TICK_RATE as f32,
                    car.position
                );
                assert!(car.drift_charge >= charge);
                charge = car.drift_charge;
            }
            let mut released = car;
            for _ in 0..ticks(1.5) {
                if !released.is_drifting() {
                    break;
                }
                released.step(ACCELERATE, &tuning, &track);
            }
            assert!(
                !released.is_drifting(),
                "stick at {rest}: let go of, it never ended"
            );
            assert!(
                released.boost > 0.0,
                "stick at {rest}: let go of, it paid nothing"
            );
        }
    }

    /// With the button held, the stick well against the drift carries it over to the other side,
    /// charge and all: an S is one drift. The body swings all the way across, twice the angle, at
    /// its fastest swing.
    #[test]
    fn a_held_button_carries_a_drift_over_to_the_other_side() {
        let track = Track::build(&open_track()).unwrap();
        let mut car = at_top_speed(&track);
        press_into_a_drift(&mut car, 1.0, &track);
        // Held from the press on: a fresh press against the turn would straighten the car
        // instead (`a_press_against_the_turn_straightens_the_car`).
        run(&mut car, drifting(1.0), 1.0, &track);
        let charge = car.drift_charge;

        run(&mut car, drifting(-1.0), 1.2, &track);
        assert_eq!(car.drift, -1);
        assert!(car.drift_charge > charge, "{} {charge}", car.drift_charge);
        // Swung across to the left: the nose to the left of the travel.
        assert!(
            car.body > 0.5 * tuning().drift_angle.to_radians(),
            "{}",
            car.body
        );
    }

    #[test]
    fn a_boost_pushes_hard_even_at_top_speed() {
        let track = Track::build(&open_track()).unwrap();
        let mut car = at_top_speed(&track);
        car.boost = 0.5;
        run(&mut car, ACCELERATE, 0.5, &track);
        let (top_speed, boost_top_speed) = (tuning().top_speed, tuning().boost_top_speed);
        let speed = car.velocity.length();
        assert!(
            speed > top_speed + 0.5 * (boost_top_speed - top_speed),
            "{speed}"
        );
    }

    #[test]
    fn a_short_drift_gives_no_boost() {
        let track = Track::build(&open_track()).unwrap();
        let mut car = at_top_speed(&track);
        press_into_a_drift(&mut car, 1.0, &track);
        // Straightened again at once: too little charge to be worth anything.
        run(&mut car, ACCELERATE, 1.0, &track);
        assert!(!car.is_drifting());
        assert_eq!(car.boost, 0.0);
    }

    #[test]
    fn a_drift_into_a_wall_is_lost_until_the_button_is_pressed_again() {
        let track = long_track();
        let mut car = Car::on_grid(&track, 0);
        run(&mut car, ACCELERATE, 5.0, &track);

        let mut drifted = false;
        let mut hit = false;
        for _ in 0..ticks(3.0) {
            let before = car.is_drifting();
            car.step(drifting(-1.0), &tuning(), &track);
            drifted |= car.is_drifting();
            hit |= before && !car.is_drifting();
        }
        assert!(drifted && hit, "{drifted} {hit}");
        assert!(
            !car.is_drifting(),
            "the held button does not start another drift"
        );

        run(&mut car, ACCELERATE, 0.5, &track);
        assert_eq!(car.boost, 0.0);
        // The body settles back into line on its own.
        assert!(car.body.abs() < 0.05, "{}", car.body);
    }

    /// A press made a moment before the stick is turned still starts its drift; one made long
    /// before does not.
    #[test]
    fn a_press_just_before_the_stick_turns_still_starts_a_drift() {
        let track = Track::build(&open_track()).unwrap();
        for (wait, starts) in [(0.1, true), (0.4, false)] {
            let mut car = at_top_speed(&track);
            // A tap of two ticks with the stick still centered.
            run(&mut car, drifting(0.0), 2.0 / TICK_RATE as f32, &track);
            assert!(!car.is_drifting());
            run(&mut car, ACCELERATE, wait - 2.0 / TICK_RATE as f32, &track);
            car.step(CarInput::new(true, 0.6), &tuning(), &track);
            assert_eq!(car.is_drifting(), starts, "{wait} s after the press");
        }
    }

    /// A car set drifting along the left wall of a long straight, `into_wall` m/s into it.
    fn drifting_into_the_wall(track: &Track, into_wall: f32) -> Car {
        let mut car = Car::new(
            Vec2::new(100.0, track.half_width() - tuning().collision_radius - 0.01),
            0.0,
        );
        car.velocity = Vec2::new(30.0, into_wall);
        car.heading = car.velocity.to_angle();
        car.drift = -1;
        car.drift_charge = 1.0;
        car.steering = -1.0;
        car
    }

    /// A drift survives a graze of the wall, building nothing up while it touches; a real hit
    /// loses it.
    #[test]
    fn a_drift_survives_a_graze_and_is_lost_to_a_hit() {
        let track = long_track();
        let mut grazing = drifting_into_the_wall(&track, 1.5);
        let turbo = grazing.turbo;
        grazing.step(CarInput::new(true, -1.0), &tuning(), &track);
        assert!(grazing.is_drifting());
        assert_eq!(grazing.drift_charge, 1.0);
        assert_eq!(grazing.turbo, turbo);

        let mut hitting = drifting_into_the_wall(&track, 8.0);
        hitting.step(CarInput::new(true, -1.0), &tuning(), &track);
        assert!(!hitting.is_drifting());
        assert_eq!(hitting.boost, 0.0);
    }

    /// A wall turns the nose of a gripping car that runs into it along itself, so the car comes
    /// away from it: without that, it grinds along with its nose in and loses far more speed.
    #[test]
    fn a_wall_deflects_the_car_along_itself() {
        let track = long_track();
        // A hit too shallow to break the car away into a drift, which follows the wall by itself.
        let shallow = CarTuning {
            drift_entry_angle: 9.0,
            ..tuning()
        };
        let after_hitting = |tuning: &CarTuning| {
            let mut car = Car::new(Vec2::new(100.0, 0.0), 7f32.to_radians());
            car.velocity = car.forward() * 35.0;
            for _ in 0..ticks(2.0) {
                car.step(ACCELERATE, tuning, &track);
            }
            car
        };
        let deflected = after_hitting(&shallow);
        let stubborn = after_hitting(&CarTuning {
            wall_alignment: 0.0,
            ..shallow.clone()
        });
        println!(
            "two seconds after a hit at 7 degrees: {} m/s deflected, {} m/s left alone",
            deflected.velocity.length(),
            stubborn.velocity.length()
        );
        assert!(deflected.heading.abs() < 1f32.to_radians(), "{deflected:?}");
        assert!(deflected.body.abs() < 1f32.to_radians(), "{deflected:?}");
        assert!(stubborn.heading > 6f32.to_radians(), "{stubborn:?}");
        assert!(deflected.velocity.length() > stubborn.velocity.length() + 10.0);

        // The body does not jump with the car: it is left pointing where it did, and swings back.
        let mut car = Car::new(Vec2::new(100.0, 0.0), 7f32.to_radians());
        car.velocity = car.forward() * 35.0;
        let mut pointing = car.body_heading();
        while car.body == 0.0 {
            pointing = car.body_heading();
            car.step(ACCELERATE, &shallow, &track);
        }
        let jumped = wrap_angle(car.body_heading() - pointing).abs();
        assert!(jumped < 0.5f32.to_radians(), "{jumped}");
    }

    /// Drifting fills the turbo meter, up to its three charges and no further. A press spends one
    /// charge on a boost faster than a drift's; a held button spends no more, and an empty meter
    /// fires nothing.
    #[test]
    fn drifting_fills_the_turbo_and_a_press_fires_a_charge() {
        let track = Track::build(&open_track()).unwrap();
        let mut car = at_top_speed(&track);
        car.step(ACCELERATE.with_turbo(true), &tuning(), &track);
        assert_eq!(car.turbo_boost, 0.0, "nothing to fire");
        car.step(ACCELERATE, &tuning(), &track);

        press_into_a_drift(&mut car, 1.0, &track);
        run(&mut car, CarInput::new(true, 1.0), 4.0, &track);
        assert!(car.turbo > 1.0 && car.turbo < 2.0, "{}", car.turbo);
        run(&mut car, CarInput::new(true, 1.0), 20.0, &track);
        assert_eq!(car.turbo, TURBO_CHARGES);
        // Brought back to the middle of the track, heading down it, so the run out of the drift
        // meets no wall wherever the drift went.
        car.position = Vec2::ZERO;
        car.velocity = Vec2::new(car.velocity.length(), 0.0);
        car.heading = 0.0;

        // Out of the drift, and its boost left to run out.
        run(&mut car, ACCELERATE, 6.0, &track);
        assert!(!car.is_boosting());
        let turbo = ACCELERATE.with_turbo(true);
        car.step(turbo, &tuning(), &track);
        assert_eq!(car.turbo, TURBO_CHARGES - 1.0);
        assert!(car.turbo_boost > 0.0);
        run(&mut car, turbo, 1.5, &track);
        assert_eq!(car.turbo, TURBO_CHARGES - 1.0, "held, it fires once");
        let speed = car.velocity.length();
        assert!(
            speed > tuning().boost_top_speed && speed <= tuning().turbo_top_speed,
            "{speed}"
        );
        run(&mut car, turbo, 1.0, &track);
        assert!(!car.is_boosting());
    }

    #[test]
    fn input_quantization_round_trips() {
        assert_eq!(CarInput::new(true, -1.0).steer(), -1.0);
        assert!((CarInput::new(true, 0.5).steer() - 0.5).abs() < 0.01);
        assert_eq!(CarInput::new(false, 3.0).steer, 127);
        assert!(CarInput::new(true, 0.0).with_drift(true).drift);
        let hostile = CarInput {
            steer: i8::MIN,
            ..CarInput::default()
        };
        assert_eq!(hostile.steer(), -1.0);
    }

    #[test]
    fn invalid_tuning_is_refused() {
        let mut broken = tuning();
        broken.turn_radius_fast = 0.0;
        assert!(broken.validate().is_err());
        let mut broken = tuning();
        broken.wall_bounce = f32::NAN;
        assert!(broken.validate().is_err());
        let mut broken = tuning();
        broken.min_steering_speed = -1.0;
        assert!(broken.validate().is_err());
        let mut broken = tuning();
        broken.drift_entry_angle = 0.0;
        assert!(broken.validate().is_err());
        let mut broken = tuning();
        broken.boost_top_speed = broken.top_speed;
        assert!(broken.validate().is_err());
        // A body that never swung past the exit angle would end every drift as it began.
        let mut broken = tuning();
        broken.drift_angle = DRIFT_EXIT_ANGLE;
        assert!(broken.validate().is_err());
        let mut broken = tuning();
        broken.drift_angle = 95.0;
        assert!(broken.validate().is_err());
        let mut broken = tuning();
        broken.drift_button_tighten = 1.5;
        assert!(broken.validate().is_err());
        assert!(tuning().validate().is_ok());
    }

    /// The shipped car's drift, measured at full lock from top speed: thrown with a tap, thrown
    /// with the button held, broken into without it, let go of, and carried over through an S.
    /// The figures are those of v0.1.55, before its tuning lost eleven numbers (v0.1.57,
    /// docs/simulation.md#fewer-drift-numbers): a change to the drift's code or to `car.ron`
    /// that moves them fails here, to be measured again and written down on purpose.
    #[test]
    fn the_shipped_drift_keeps_its_measured_feel() {
        let tuning: CarTuning = ron::from_str(include_str!("../../server/data/car.ron")).unwrap();
        tuning.validate().unwrap();
        let track = Track::build(&open_track()).unwrap();
        let fast = || {
            let mut car = Car::new(Vec2::ZERO, 0.0);
            for _ in 0..ticks(12.0) {
                car.step(ACCELERATE, &tuning, &track);
            }
            car
        };
        let off = std::cell::RefCell::new(Vec::new());
        let near = |what: &str, value: f32, expected: f32, margin: f32| {
            if (value - expected).abs() > margin {
                off.borrow_mut().push(format!(
                    "{what}: {value:.2} where it was measured at {expected}"
                ));
            }
        };
        // Body angle and how far the travel has turned, in degrees, after `seconds`, the button
        // held for `hold` ticks.
        let drift = |hold: usize, seconds: f32| {
            let mut car = fast();
            let start = car.velocity.to_angle();
            for tick in 0..ticks(seconds) {
                car.step(
                    CarInput::new(true, 1.0).with_drift(tick < hold),
                    &tuning,
                    &track,
                );
            }
            let turned = wrap_angle(car.velocity.to_angle() - start)
                .to_degrees()
                .abs();
            (car.body.abs().to_degrees(), turned)
        };
        // Since v1.0.0-rc.26 the road holds the car (`downforce`, docs/simulation.md#held-by-the-road):
        // at top speed the body swings out to 41 degrees rather than 55, a held drift's to 26.5
        // rather than 36, and a drift comes out sooner.
        // Since v1.0.0-rc.48 the car is a tenth faster on the same drift radius, so the path turns
        // a little further in the same time: 35.1 degrees at half a second rather than 32.6.
        // The same version pivots the body more clearly (`drift_angle` 60, `drift_swing_acceleration`
        // 340, `drift_swing_rate` 125, `drift_kick_swing` 170): 14.9 degrees out at a tenth of a
        // second rather than 11.4, 32.1 at a quarter rather than 26.4, the path unchanged.
        // Since v1.0.0-rc.55 the car is 35 % faster on the same drift radius, so the path turns
        // that much further in the same time (47.4 degrees at half a second), and the body swings
        // round slower (`drift_swing_rate` 110, `drift_kick_swing` 140): 12.0 degrees out at a
        // tenth of a second, 28.5 at a quarter.
        // Since v1.0.0-rc.63 the free slide is calmer, at the user's word "Quand on glisse [...] on
        // déporte encore trop et trop vite": the body half as far out at a quarter of a second and
        // 28 degrees at most rather than 45, the path turning 111 degrees in 1.5 s rather than 142.
        for (seconds, body, path) in [(0.1, 6.2, 4.8), (0.25, 15.2, 15.7), (0.5, 27.0, 34.6)] {
            let (b, p) = drift(3, seconds);
            near(&format!("tapped, body at {seconds} s"), b, body, 2.0);
            near(&format!("tapped, path at {seconds} s"), p, path, 2.0);
        }
        near("tapped, path at 1.5 s", drift(3, 1.5).1, 110.6, 3.0);
        // Held, since v0.1.78: calmer than it was (94 degrees at 1 s), the body settling at 36
        // degrees instead of 55, no speed lost, and charging 1.7 times faster than a tap.
        // Since v1.0.0-rc.60 the button brakes: the path turns 84.8 degrees in that second rather
        // than 101.1, and the body, less held by the road at that speed, stands 33.5 out.
        // 76.3 since v1.0.0-rc.63, the slide starting calmer; 82.5, the body 31.0 out, since
        // v1.0.0-rc.64, the button braking at 20 m/s² rather than 32.
        near("held, path at 1 s", drift(usize::MAX, 1.0).1, 82.5, 3.0);
        near("held, body at 1 s", drift(usize::MAX, 1.0).0, 31.0, 2.0);
        let held_for = |hold: usize| {
            let mut car = fast();
            let speed = car.velocity.length();
            for tick in 0..ticks(1.0) {
                car.step(
                    CarInput::new(true, 1.0).with_drift(tick < hold),
                    &tuning,
                    &track,
                );
            }
            (car.velocity.length() - speed, car.drift_charge)
        };
        let ((held_lost, held_charge), (_, tapped_charge)) = (held_for(usize::MAX), held_for(3));
        // Since v1.0.0-rc.60 the button brakes hard, at the user's word "vraiment grosse perte de
        // vitesse sur touche de drift": held a second from top speed, 93 km/h gone.
        near("held, speed lost in a second", -held_lost, 16.3, 1.5);
        near(
            "held, charge against a tap's",
            held_charge / tapped_charge,
            1.67,
            0.1,
        );
        // Since v1.0.0-rc.37 the car turns in a little quicker (`yaw_acceleration` 480 and
        // `steering_rate` 20, docs/simulation.md#the-phone-calibrated), so a drift broken into
        // has turned 33.6 degrees by half a second rather than 31.2.
        // At the speed of v1.0.0-rc.55, 40.6 degrees by half a second, the body slower to swing.
        for (seconds, body, path) in [(0.5, 14.4, 36.2), (0.75, 26.6, 55.3)] {
            let (b, p) = drift(0, seconds);
            near(&format!("broken into, body at {seconds} s"), b, body, 2.0);
            near(&format!("broken into, path at {seconds} s"), p, path, 2.0);
        }

        // Since v1.0.0-rc14 the car turns more crisply (docs/simulation.md#crisp-not-soapy): a drift
        // broken into has turned further by the time it breaks, and one let go of turns on 15
        // degrees, not 21.5.
        // Let go of after a second: back to gripping in under half a second, on a curve.
        let mut car = fast();
        for tick in 0..ticks(1.0) {
            car.step(
                CarInput::new(true, 1.0).with_drift(tick < 3),
                &tuning,
                &track,
            );
        }
        let travel = car.velocity.to_angle();
        let mut ticks_out = 0;
        while car.is_drifting() && ticks_out < 300 {
            car.step(CarInput::new(true, 0.0), &tuning, &track);
            ticks_out += 1;
        }
        near(
            "let go of, seconds",
            ticks_out as f32 * TICK_SECONDS,
            0.43,
            0.04,
        );
        let turned = wrap_angle(car.velocity.to_angle() - travel)
            .to_degrees()
            .abs();
        near("let go of, path", turned, 13.3, 2.0);

        // Carried over through an S, the button held: the body 20 degrees past the line (45 until
        // v0.1.77, when a held drift swung out to 55 degrees; 30 until v1.0.0-rc.26, when it
        // stopped at 36; it stops at 26.5 at top speed now, held by the road). In 0.92 s since
        // v1.0.0-rc.63 (0.55 before), the body swinging at 60 degrees a second rather than 110.
        let mut car = fast();
        for _ in 0..ticks(1.0) {
            car.step(drifting(1.0), &tuning, &track);
        }
        let mut ticks_over = 0;
        while car.body.to_degrees() <= 20.0 && ticks_over < 300 {
            car.step(drifting(-1.0), &tuning, &track);
            ticks_over += 1;
        }
        near(
            "carried over, seconds",
            ticks_over as f32 * TICK_SECONDS,
            0.92,
            0.04,
        );
        let off = off.into_inner();
        assert!(
            off.is_empty(),
            "
{}",
            off.join(
                "
"
            )
        );
    }

    /// The drift traced tick by tick on the shipped car, in five ways in: what the body, the path
    /// and the place a pivot 0.9 m ahead (`race::SWING_PIVOT`) puts the drawn body do. Run by
    /// hand: `cargo test --workspace how_the_shipped_drift_moves -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measure, run by hand"]
    fn how_the_shipped_drift_moves() {
        let tuning: CarTuning = ron::from_str(include_str!("../../server/data/car.ron")).unwrap();
        let track = Track::build(&open_track()).unwrap();
        let fast = || {
            let mut car = Car::new(Vec2::ZERO, 0.0);
            for _ in 0..ticks(12.0) {
                car.step(ACCELERATE, &tuning, &track);
            }
            car
        };
        type Input = fn(usize) -> CarInput;
        let ways: [(&str, Input); 5] = [
            ("tapped, full lock 1.5 s, let go", |t| {
                let steer = if t < ticks(1.5) { 1.0 } else { 0.0 };
                CarInput::new(true, steer).with_drift(t < 3)
            }),
            ("held, full lock 1.5 s, let go", |t| {
                let steer = if t < ticks(1.5) { 1.0 } else { 0.0 };
                CarInput::new(true, steer).with_drift(t < ticks(1.5))
            }),
            ("steered alone, full lock 1.5 s", |t| {
                CarInput::new(true, if t < ticks(1.5) { 1.0 } else { 0.0 })
            }),
            ("tapped, then half lock from 0.5 s", |t| {
                let steer = if t < ticks(0.5) {
                    1.0
                } else if t < ticks(1.5) {
                    0.5
                } else {
                    0.0
                };
                CarInput::new(true, steer).with_drift(t < 3)
            }),
            ("tapped, then counter-steered at 0.8 s", |t| {
                let steer = if t < ticks(0.8) {
                    1.0
                } else if t < ticks(1.5) {
                    -0.4
                } else {
                    0.0
                };
                CarInput::new(true, steer).with_drift(t < 3)
            }),
        ];
        for (name, input) in ways {
            let mut car = fast();
            let start = car.velocity.to_angle();
            let origin = car.position;
            println!("{name}:");
            for t in 0..ticks(2.5) {
                car.step(input(t), &tuning, &track);
                if (t + 1) % 3 == 0 {
                    let heading = Vec2::from_angle(car.heading);
                    let pivot = (heading - Vec2::from_angle(car.body_heading())) * 0.9;
                    let travel = car.velocity.normalize_or_zero();
                    // Where the car is across a straight line from its start, and how far its
                    // travel is off where its heading (the drift's path) points.
                    let across = (car.position - origin).dot(Vec2::from_angle(start).perp());
                    println!(
                        "  t{:.2} drift {:2} body {:6.1} rate {:6.0}/s path {:6.1} yaw {:5.0}/s slip {:5.1} drawn out {:5.2} m across {:6.1} speed {:4.1}",
                        (t + 1) as f32 * TICK_SECONDS,
                        car.drift,
                        car.body.to_degrees(),
                        car.body_rate.to_degrees(),
                        wrap_angle(car.velocity.to_angle() - start).to_degrees(),
                        car.yaw_rate.to_degrees(),
                        wrap_angle(car.heading - car.velocity.to_angle()).to_degrees(),
                        pivot.dot(travel.perp()),
                        across,
                        car.velocity.length(),
                    );
                }
            }
        }
    }

    /// How the shipped car follows the stick while gripping, printed: run by hand,
    /// `--ignored --nocapture`.
    #[test]
    #[ignore = "a measure, run by hand"]
    fn how_the_shipped_car_turns() {
        let tuning: CarTuning = ron::from_str(include_str!("../../server/data/car.ron")).unwrap();
        let track = Track::build(&open_track()).unwrap();
        let fast = || {
            let mut car = Car::new(Vec2::ZERO, 0.0);
            for _ in 0..ticks(12.0) {
                car.step(ACCELERATE, &tuning, &track);
            }
            car
        };
        for lock in [0.3f32, 0.5, 0.75, 1.0] {
            let mut car = fast();
            let start = car.velocity.to_angle();
            let mut line = format!("lock {lock:.2}:");
            let mut released_at = None;
            for tick in 1..=ticks(2.5) {
                let steer = if tick <= ticks(1.0) { lock } else { 0.0 };
                car.step(CarInput::new(true, steer), &tuning, &track);
                let path = wrap_angle(car.velocity.to_angle() - start).to_degrees();
                let slip = wrap_angle(car.heading - car.velocity.to_angle()).to_degrees();
                if [
                    ticks(0.05),
                    ticks(0.1),
                    ticks(0.2),
                    ticks(0.3),
                    ticks(0.5),
                    ticks(1.0),
                ]
                .contains(&tick)
                {
                    line += &format!(
                        " t{:.2} path {path:.1} yaw {:.0}/s slip {slip:.1} body {:.1} drift {} |",
                        tick as f32 * TICK_SECONDS,
                        car.yaw_rate.to_degrees(),
                        car.body.to_degrees(),
                        car.drift
                    );
                }
                if tick == ticks(1.0) {
                    released_at = Some(path);
                }
                if tick == ticks(2.5) {
                    line += &format!(
                        " after release the path turned {:.1} more, yaw {:.0}/s, speed {:.1}",
                        path - released_at.unwrap(),
                        car.yaw_rate.to_degrees(),
                        car.velocity.length()
                    );
                }
            }
            println!("{line}");
        }
        // Released: the path still turning, tick by tick after letting go of full lock at 1 s.
        let mut car = fast();
        for _ in 0..ticks(1.0) {
            car.step(CarInput::new(true, 0.6), &tuning, &track);
        }
        let mut line = String::from("let go of 0.6:");
        let mut last = car.velocity.to_angle();
        for tick in 1..=ticks(0.8) {
            car.step(CarInput::new(true, 0.0), &tuning, &track);
            if tick % 3 == 0 {
                let now = car.velocity.to_angle();
                line += &format!(
                    " {:.1}",
                    wrap_angle(now - last).to_degrees() / (3.0 * TICK_SECONDS)
                );
                last = now;
            }
        }
        println!("{line} deg/s");
    }
}
