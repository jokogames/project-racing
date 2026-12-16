//! The cars' weight, seen. The simulation moves a car over the road and nothing more; how its body
//! moves on top of that is drawn here, so that it looks as heavy as it drives (see
//! `docs/simulation.md#weight`).
//!
//! Every car's body rides on springs of its own. It pitches back as the car gathers speed, rolls to
//! the outside of a turn, sinks into a bowl and at the foot of a dive and lifts over a crest, then
//! settles slowly, overshooting a little, as something heavy does. Nothing is scripted: what pushes
//! the springs is the acceleration the car really has, read from how its displayed velocity changes
//! from one frame to the next, gravity included. A wall jolts the body because it changes the
//! velocity all at once.
//!
//! The camera chasing the player feels the same push (see `camera.rs`): it hangs back as the car
//! pulls away, closes in as it slows, dips as the road sags under it, and shakes when the car hits
//! something.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;

use crate::race::{CarVisual, RaceUpdate, RaceView};
use crate::screen::Screen;
use crate::track::CurrentTrack;
use crate::world;

/// Earth's, in m/s²: what a car standing still feels, and what its springs carry without moving.
const GRAVITY: f32 = 9.81;

/// The body pitching about the car's width: nose up as it gathers speed, down as it loses it. Damped
/// to 0.7 since v1.0.0-rc14 (0.35 at 1.2 Hz before), so the nose no longer bobs after a boost.
/// Bouncy again since v1.0.0-rc.44, at the user's word "fais qu'on se sente + sur des suspensions,
/// que la voiture soit un peu bouncy": a little softer, further, and damped to 0.4, so the nose
/// overshoots once or twice before it settles. The drift no longer pitches it (see `settle`), so
/// this does not bring back the rocking of rc.24.
/// Heavier since v1.0.0-rc.55, at the user's word "Les voitures doivent paraître plus lourdes [...]
/// La voiture paraît trop fragile, un peu trop de basculement": slower, half as far (4 degrees at
/// most) and damped to 0.65, so the nose settles with barely an overshoot.
/// Firm since v1.0.0-rc.64, at the user's word "La voiture gigote un peu trop, on doit la sentir
/// plus "ferme" sur elle même": twice as quick, hardly overshooting, and half as far again.
const PITCH: Spring = Spring {
    frequency: 2.6,
    damping: 0.95,
    gain: 0.045 * PI / 180.0,
    limit: 2.0 * PI / 180.0,
};
/// The body rolling about the car's length, to the outside of a turn. Heavier since v0.1.44, at
/// the user's word for more weight: slower to lean and to come back (1 Hz, 1.3 before), and
/// further, 9 degrees where 6 was already reached at half lock at 209 km/h. Firmer since
/// v1.0.0-rc14, at the user's word "la voiture est savonneuse dans ses trajectoires": at 1 Hz and
/// 0.4 the body rocked like a boat out of every turn and swung back past level. Now it leans less,
/// 5 degrees at most, and settles without swinging back. Bouncy since v1.0.0-rc.44 (see
/// [`PITCH`]): it leans further, 7 degrees at most, and rocks back once past level as it rights
/// itself. Heavier since v1.0.0-rc.55 (see [`PITCH`]): half the lean, 3.5 degrees at most, slower
/// and damped to 0.7, so the body no longer tips out of a turn and back.
/// Firm since v1.0.0-rc.64 (see [`PITCH`]).
const ROLL: Spring = Spring {
    frequency: 2.6,
    damping: 0.95,
    gain: 0.025 * PI / 180.0,
    limit: 1.8 * PI / 180.0,
};
/// The body sinking toward the road when it is pressed into it, and rising when it is lightened,
/// in meters. Stiffer than the rest: a banking transition taken off the centerline lifts the car
/// at four or five times gravity, and a softer body would bob through every one of them.
/// Damped to 0.75 since v1.0.0-rc.26 (0.55 before), and with room for the road's hold (0.08 m
/// before), so the car settles onto the road rather than bobbing over it.
/// Bouncy since v1.0.0-rc.44 (see [`PITCH`]): damped to 0.32, with room to sink 15 cm into the
/// raised ride height ([`RIDE_HEIGHT`]), so a landing or a hit makes the body bounce two or three
/// times on its springs. Damped to 0.5 since v1.0.0-rc.55 (see [`PITCH`]): one bounce, a heavy one.
/// Firm since v1.0.0-rc.64 (see [`PITCH`]): it sinks and comes back, without a bounce.
const HEAVE: Spring = Spring {
    frequency: 3.2,
    damping: 0.9,
    gain: 0.003,
    limit: 0.08,
};
/// How high the body rides over its wheels, in meters, beyond where it was drawn: the car stands
/// on its suspension (since v1.0.0-rc.44, the user's word "tu peux lever légèrement les voitures
/// par rapport aux roues"). The wheels stay on the road; only the body sways.
pub const RIDE_HEIGHT: f32 = 0.15;
/// How fast a hit sends the body down onto its springs, in m/s per m/s of speed lost at once:
/// every jolt shakes it up and down as well as about.
const HIT_BOUNCE: f32 = 0.05;
/// How hard the road's hold (`Car::load`) presses the body onto its springs, in m/s² per unit of
/// hold beyond the car's weight: at top speed, the shipped hold of 0.35 sinks the body 5 cm
/// (since v1.0.0-rc.26, the user's word "Il faut qu'il y ait une force d'adhérence avec la
/// route"). The same hold stiffens the roll: the car leans out of a turn `load` times less.
const HOLD_PRESS: f32 = 3.0 * GRAVITY;
/// The body turns about this point of the car, low and in the middle, where its wheels would be.
const PIVOT: Vec3 = Vec3::new(0.0, 0.25, 0.0);

/// A car whose displayed position jumps further than this in a frame, in meters, or whose speed
/// does by more than this, in m/s, was put somewhere else, lined up on a new grid most likely: its
/// body is not thrown about for it.
const TELEPORT_DISTANCE: f32 = 6.0;
const TELEPORT_SPEED: f32 = 45.0;
/// A hit takes more than this from the car, in m/s²: what its velocity changed by beyond it is how
/// hard it was.
const IMPACT_ACCELERATION: f32 = 150.0;
/// And it slows the car harder than anything driving does, in m/s²: the drift button brakes at 32,
/// the overspeed after a turbo fades at 15, a climb takes a few more. Told by the change of velocity
/// alone until v1.0.0-rc.62, a hit was also any fast turn: since the cars of v1.0.0-rc.55 a drift at
/// full lock turns them at 140 m/s², over 200 on the turbo, so every one of them shook the camera,
/// knocked the body down on its springs and rumbled the pad from start to end (the user's word
/// "Ca tremble trop").
const IMPACT_BRAKING: f32 = 65.0;
/// The springs are stepped this finely at most, in seconds, so a slow frame cannot make them blow
/// up.
const MAX_STEP: f32 = 1.0 / 120.0;

pub struct WeightPlugin;

impl Plugin for WeightPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FollowedPush>().add_systems(
            Update,
            sway.after(RaceUpdate).run_if(in_state(Screen::Lobby)),
        );
    }
}

/// How the car the camera follows is pushed this frame, for the camera.
#[derive(Resource, Default)]
pub struct FollowedPush(pub Option<Push>);

/// How a car is pushed: its acceleration in the world, and how hard it hit something.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Push {
    /// In m/s², gravity left out.
    pub acceleration: Vec3,
    /// The speed the car lost at once, beyond anything driving does, in m/s. Zero but on a hit.
    pub impact: f32,
}

/// The part of a car that rides on the springs, under the car's place on the road.
#[derive(Component)]
pub struct CarBody;

/// A car's wheels: they stay on the road under the swaying body, turning over with it only in a
/// barrel roll or pressed onto a wall.
#[derive(Component)]
pub struct CarWheels;

/// A car's springs, and how it moved last frame.
#[derive(Component, Default)]
pub struct Sway {
    motion: Motion,
    pitch: Oscillator,
    roll: Oscillator,
    heave: Oscillator,
}

impl Sway {
    /// Brings the body to rest, its springs neither stretched nor moving.
    fn rest(&mut self) {
        self.pitch = Oscillator::default();
        self.roll = Oscillator::default();
        self.heave = Oscillator::default();
    }

    /// The car's body, `seconds` after the last frame, pushed by `push`, or by nothing but gravity
    /// when there is nothing to tell. `travel` is how the car would sit on the road along its
    /// path, `body` how its body is turned there, swung across that path in a drift.
    ///
    /// The springs feel the push along the path and lean the body about the path's own axes
    /// (since v1.0.0-rc.25): felt in the body's frame, a drift's turn, the hardest push there is,
    /// went from the roll into the pitch as the body swung 55 degrees across, so every drift
    /// pitched the car's nose and set it back again, rocking it (the user's word "on dirait que la
    /// voiture se balance"). Now a drifting car leans to the outside of its turn, however far its
    /// body is swung.
    ///
    /// `load` is how hard the road holds the car (`Car::load`, 1 with no hold): it presses the
    /// body down onto its springs and stiffens its roll.
    fn settle(
        &mut self,
        push: Option<Push>,
        travel: Quat,
        body: Quat,
        load: f32,
        seconds: f32,
    ) -> Transform {
        let acceleration = push.map_or(Vec3::ZERO, |push| push.acceleration);
        // What the springs feel, along the path: `+x` ahead, `+y` up from the road and `+z` to the
        // right. Gravity presses the car into the road, and pulls it sideways on a bank and back
        // or forth on a slope.
        let felt = travel.inverse() * (acceleration + Vec3::Y * GRAVITY);
        // Pushed ahead, the body stays behind: its nose lifts. Pushed to the right, as in a right
        // turn, its top swings left, a negative turn about `+x`. Pressed into the road harder than
        // gravity alone, it sinks.
        self.pitch.step(&PITCH, felt.x, seconds);
        if let Some(push) = push {
            self.heave.kick(-push.impact * HIT_BOUNCE);
        }
        let load = load.max(1.0);
        self.roll.step(&ROLL, -felt.z / load, seconds);
        self.heave.step(
            &HEAVE,
            -(felt.y - GRAVITY) - (load - 1.0) * HOLD_PRESS,
            seconds,
        );

        let along_path = Quat::from_rotation_z(self.pitch.shown(&PITCH))
            * Quat::from_rotation_x(self.roll.shown(&ROLL));
        // The same lean, about the path's axes as the body sees them.
        let across = body.inverse() * travel;
        let rotation = across * along_path * across.inverse();
        Transform::from_translation(PIVOT - rotation * PIVOT + Vec3::Y * self.heave.shown(&HEAVE))
            .with_rotation(rotation)
    }
}

/// How a car moved last frame, to tell how it is pushed in this one.
#[derive(Debug, Default, Clone, Copy)]
struct Motion {
    /// Its position and velocity, in the world.
    last: Option<(Vec3, Vec3)>,
}

impl Motion {
    /// The car is at `position` with `velocity`, both in the world, `seconds` after the last
    /// frame. `None` when there is nothing to tell: on its first frame, and on one that put it
    /// somewhere else.
    fn update(&mut self, position: Vec3, velocity: Vec3, seconds: f32) -> Option<Push> {
        let (last_position, last_velocity) = self.last.replace((position, velocity))?;
        let change = velocity - last_velocity;
        if seconds <= 0.0
            || position.distance(last_position) > TELEPORT_DISTANCE
            || change.length() > TELEPORT_SPEED
        {
            return None;
        }
        let acceleration = change / seconds;
        // A hit is told by the speed lost along the road: landing stops the car falling all at
        // once, which the springs feel, but it is not a hit.
        let along = Vec3::new(acceleration.x, 0.0, acceleration.z);
        let flat = |velocity: Vec3| Vec2::new(velocity.x, velocity.z).length();
        let braked = (flat(last_velocity) - flat(velocity)) / seconds;
        let impact = if braked > IMPACT_BRAKING {
            (along.length() - IMPACT_ACCELERATION).max(0.0) * seconds
        } else {
            0.0
        };
        Some(Push {
            acceleration,
            impact,
        })
    }
}

/// A spring as heavy as a car's suspension, or a camera's mount: how quickly it swings, how much
/// it is damped, how far an acceleration holds it, and how far it can go.
#[derive(Debug, Clone, Copy)]
pub struct Spring {
    /// In hertz. Lower is heavier: slower to swing and to settle.
    pub frequency: f32,
    /// As a share of critical damping: below 1, it overshoots a little before it settles.
    pub damping: f32,
    /// Where a steady acceleration of 1 m/s² holds it, in its own unit.
    pub gain: f32,
    /// How far it can go, approached softly rather than hit.
    pub limit: f32,
}

/// Where a spring stands, and how fast it moves.
#[derive(Debug, Default, Clone, Copy)]
pub struct Oscillator {
    value: f32,
    rate: f32,
}

impl Oscillator {
    /// Lets `spring` swing for `seconds` under an acceleration of `acceleration` m/s². A short,
    /// hard push, a wall's, swings it as far as the speed it changes calls for, however short the
    /// frame that carried it.
    pub fn step(&mut self, spring: &Spring, acceleration: f32, seconds: f32) {
        let omega = TAU * spring.frequency;
        let steps = (seconds / MAX_STEP).ceil().max(1.0);
        let dt = seconds / steps;
        for _ in 0..steps as u32 {
            let pull = omega * omega * (spring.gain * acceleration - self.value)
                - 2.0 * spring.damping * omega * self.rate;
            self.rate += pull * dt;
            self.value += self.rate * dt;
        }
    }

    /// Sets it moving at `rate` more, as a sharp blow would.
    pub fn kick(&mut self, rate: f32) {
        self.rate += rate;
    }

    /// Where it shows: where it stands, eased into its limit.
    pub fn shown(&self, spring: &Spring) -> f32 {
        spring.limit * (self.value / spring.limit).tanh()
    }
}

/// How high over the road a barrel roll turns the car about, in meters: about the middle of its
/// body.
const ROLL_AXIS_HEIGHT: f32 = 0.6;
/// Where the wheels stand, in meters ahead of the car's middle and out from it.
const WHEEL_AHEAD: f32 = 1.5;
const WHEEL_OUT: f32 = 1.0;

/// The edge a car pressed onto a wall rolls over: low on its side, about where its hull's
/// widest point meets the road, so the underside comes to lie against the wall.
const PRESS_EDGE_HEIGHT: f32 = 0.2;
const PRESS_EDGE_OUT: f32 = 1.1;

/// Sways every car's body with how it is pushed, and tells the camera how its car is.
pub(crate) fn sway(
    time: Res<Time>,
    view: Res<RaceView>,
    track: Option<Res<CurrentTrack>>,
    mut followed: ResMut<FollowedPush>,
    mut cars: Query<(&CarVisual, &Transform, &mut Sway, &Children)>,
    mut bodies: Query<&mut Transform, (With<CarBody>, Without<CarVisual>)>,
    mut wheels: Query<&mut Transform, (With<CarWheels>, Without<CarBody>, Without<CarVisual>)>,
    current: Res<crate::lobby::CurrentLobby>,
) {
    let seconds = time.delta_secs();
    let tuning = current
        .0
        .as_ref()
        .and_then(|membership| membership.state.as_ref())
        .map(|state| &state.tuning);
    followed.0 = None;
    for (visual, place, mut sway, children) in &mut cars {
        let Some(car) = view
            .cars
            .iter()
            .find(|car| car.id == visual.0)
            .map(|snapshot| snapshot.car)
        else {
            continue;
        };
        // Climbing or diving, the car's velocity has a part up or down the road; in the air, its
        // own climb, so landing stops it falling all at once and the body sinks onto its springs.
        let gradient = track.as_ref().map_or(Vec2::ZERO, |track| {
            track.0.surface_near(car.position, car.road).gradient
        });
        let vertical = if car.is_airborne() {
            car.climb
        } else {
            gradient.dot(car.velocity)
        };
        let velocity = world::direction(car.velocity) + Vec3::Y * vertical;
        let push = sway.motion.update(place.translation, velocity, seconds);
        if push.is_none() {
            // A car seen for the first time, or put somewhere else: its body starts at rest.
            sway.rest();
        }
        let travel = world::rotation_on_surface(car.heading, gradient);
        // In the air nothing holds it.
        let load = match tuning {
            Some(tuning) if !car.is_airborne() => car.load(tuning),
            _ => 1.0,
        };
        let mut body = Transform::from_xyz(0.0, RIDE_HEIGHT, 0.0)
            * sway.settle(push, travel, place.rotation, load, seconds);
        // The wheels share only the turns below, not the springs.
        let mut under = Transform::default();
        // A barrel roll (a Dash with the stick at rest): once round along the car's length,
        // about its middle, easing in and out.
        if let Some(tuning) = tuning {
            let (share, side) = car.roll_share(tuning);
            if share > 0.0 {
                let eased = share * share * (3.0 - 2.0 * share);
                let axis = Vec3::Y * ROLL_AXIS_HEIGHT;
                let roll = Quat::from_rotation_x(side * std::f32::consts::TAU * eased);
                let turn = Transform::from_translation(axis)
                    * Transform::from_rotation(roll)
                    * Transform::from_translation(-axis);
                body = body * turn;
                under = under * turn;
            }
        }
        // Tilted by an Air Roll, and standing on the one wheel it lands on: turned about its
        // middle, and raised so its lowest wheel touches the road rather than goes through it.
        if car.tilt != 0.0 || car.nose != 0.0 {
            let axis = Vec3::Y * ROLL_AXIS_HEIGHT;
            let turned = Quat::from_rotation_x(car.tilt) * Quat::from_rotation_z(-car.nose);
            let lowest = [
                Vec3::new(WHEEL_AHEAD, 0.0, WHEEL_OUT),
                Vec3::new(WHEEL_AHEAD, 0.0, -WHEEL_OUT),
                Vec3::new(-WHEEL_AHEAD, 0.0, WHEEL_OUT),
                Vec3::new(-WHEEL_AHEAD, 0.0, -WHEEL_OUT),
            ]
            .map(|wheel| (turned * (wheel - axis) + axis).y)
            .into_iter()
            .fold(0.0, f32::min);
            let turn = Transform::from_translation(axis + Vec3::Y * -lowest)
                * Transform::from_rotation(turned)
                * Transform::from_translation(-axis);
            body = turn * body;
            under = turn * under;
        }
        // Pressed onto a wall by a Dash: rolled a quarter turn over its edge on that side,
        // so its underside, where its wheels would be, lies flat against the wall (since
        // v1.0.0-rc1). The body's `+z` is the car's right.
        let (pressed, side) = car.press_share();
        if pressed > 0.0 {
            let eased = pressed * pressed * (3.0 - 2.0 * pressed);
            let edge = Vec3::new(0.0, PRESS_EDGE_HEIGHT, side * PRESS_EDGE_OUT);
            let roll = Quat::from_rotation_x(-side * std::f32::consts::FRAC_PI_2 * eased);
            let turn = Transform::from_translation(edge)
                * Transform::from_rotation(roll)
                * Transform::from_translation(-edge);
            body = turn * body;
            under = turn * under;
        }
        for child in children.iter() {
            if let Ok(mut transform) = bodies.get_mut(child) {
                *transform = body;
            }
            if let Ok(mut transform) = wheels.get_mut(child) {
                *transform = under;
            }
        }
        if view.followed.is_some_and(|(id, _)| id == visual.0) {
            followed.0 = push;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 60.0;

    /// A drift's turn leans the body to the outside of its path, however far the body is swung
    /// across it: the body's nose neither dips nor lifts for it (since v1.0.0-rc.25).
    #[test]
    fn a_swung_body_leans_out_of_its_turn_without_pitching() {
        // The path along `+x`, turning right: pushed toward `+z`.
        let push = Some(Push {
            acceleration: Vec3::Z * 40.0,
            impact: 0.0,
        });
        let tilt = |swung: f32| {
            let body = Quat::from_rotation_y(swung.to_radians());
            let mut sway = Sway::default();
            let mut lean = Transform::default();
            for _ in 0..120 {
                lean = sway.settle(push, Quat::IDENTITY, body, 1.0, FRAME);
            }
            // Where the body's top points, in the world.
            body * lean.rotation * Vec3::Y
        };
        let straight = tilt(0.0);
        let swung = tilt(55.0);
        assert!(straight.z < -0.01, "no lean: {straight}");
        assert!(
            (swung - straight).length() < 1e-3,
            "{swung} against {straight}"
        );
        assert!(swung.x.abs() < 1e-3, "the nose pitched: {swung}");
    }

    /// Drives a car along `+x` for `seconds` with a world acceleration of `acceleration`, starting
    /// at `speed`, and returns its body as it stands then.
    fn pushed(acceleration: Vec3, speed: f32, seconds: f32) -> (Sway, Transform) {
        let mut sway = Sway::default();
        let mut position = Vec3::ZERO;
        let mut velocity = Vec3::X * speed;
        let mut body = Transform::default();
        for _ in 0..(seconds / FRAME) as usize {
            let push = sway.motion.update(position, velocity, FRAME);
            body = sway.settle(push, Quat::IDENTITY, Quat::IDENTITY, 1.0, FRAME);
            velocity += acceleration * FRAME;
            position += velocity * FRAME;
        }
        (sway, body)
    }

    #[test]
    fn gathering_speed_lifts_the_nose_and_it_settles() {
        let (_, body) = pushed(Vec3::X * 20.0, 10.0, 3.0);
        let nose = body.rotation * Vec3::X;
        let settled = PITCH.limit * (PITCH.gain * 20.0 / PITCH.limit).tanh();
        assert!(nose.y > 0.0, "{nose}");
        assert!((nose.y.asin() - settled).abs() < 0.002, "{nose} {settled}");
    }

    /// Turning right, the car is pushed to its right, `+z`, and its body leans out to the left.
    #[test]
    fn a_turn_rolls_the_body_to_the_outside() {
        let (_, body) = pushed(Vec3::Z * 30.0, 30.0, 2.0);
        let top = body.rotation * Vec3::Y;
        assert!(top.z < -0.01, "{top}");
    }

    /// Pressed into the road, as in a banked bowl or at the foot of a dive, the body sinks; standing
    /// still, it stays where it is.
    #[test]
    fn pressed_into_the_road_the_body_sinks() {
        let (_, pressed) = pushed(Vec3::Y * 8.0, 0.0, 2.0);
        assert!(pressed.translation.y < -0.02, "{pressed:?}");
        let (_, still) = pushed(Vec3::ZERO, 0.0, 2.0);
        assert!(still.translation.length() < 1e-4, "{still:?}");
        assert!(still.rotation.angle_between(Quat::IDENTITY) < 1e-4);
    }

    /// A hit or a landing sends the body down onto its springs and it comes back at once, without
    /// bouncing (since v1.0.0-rc.64; it bounced from v1.0.0-rc.44).
    #[test]
    fn a_hit_sinks_the_body_and_it_comes_back_firmly() {
        let mut sway = Sway::default();
        let hit = Some(Push {
            acceleration: Vec3::ZERO,
            impact: 10.0,
        });
        let still = Some(Push {
            acceleration: Vec3::ZERO,
            impact: 0.0,
        });
        let mut heights = Vec::new();
        for frame in 0..180 {
            let push = if frame == 0 { hit } else { still };
            let body = sway.settle(push, Quat::IDENTITY, Quat::IDENTITY, 1.0, FRAME);
            heights.push(body.translation.y);
        }
        let lowest = heights.iter().copied().fold(f32::MAX, f32::min);
        let highest = heights[..90].iter().copied().fold(f32::MIN, f32::max);
        assert!(lowest < -0.005, "{lowest}");
        assert!(highest < 0.001, "it bounced: {highest}");
        assert!(heights[30].abs() < 0.001, "{}", heights[30]);
    }

    /// The springs never go past their limits, and stay calm at a low frame rate.
    #[test]
    fn the_springs_stay_within_their_limits_at_any_frame_rate() {
        for frame in [1.0 / 300.0, 1.0 / 15.0] {
            let mut oscillator = Oscillator::default();
            for _ in 0..(5.0 / frame) as usize {
                oscillator.step(&ROLL, 500.0, frame);
                assert!(oscillator.shown(&ROLL).abs() <= ROLL.limit);
            }
            oscillator.step(&ROLL, 0.0, 10.0);
            assert!(oscillator.shown(&ROLL).abs() < 1e-3, "{oscillator:?}");
        }
    }

    /// A wall changes the velocity at once, which counts as a hit; driving never does.
    /// The shipped car sliding at full lock on the turbo, then braked by the drift button: pushed
    /// far harder than a hit used to be told by, and nothing of it is a hit.
    #[test]
    fn the_hardest_drift_is_not_a_hit() {
        use racing_sim::car::{Car, CarInput, CarTuning};
        use racing_sim::track::{Track, TrackDescription};

        let tuning: CarTuning = ron::from_str(include_str!("../../server/data/car.ron")).unwrap();
        let description: TrackDescription =
            ron::from_str(include_str!("../../server/data/tracks/bunny.ron")).unwrap();
        let track = Track::build(&description).unwrap();
        let mut car = Car::on_grid(&track, 0);
        let start = track.point_at(400.0);
        car.position = start.position;
        car.velocity = start.direction * tuning.turbo_top_speed;
        car.heading = start.direction.to_angle();
        let mut motion = Motion::default();
        let mut hardest = 0.0f32;
        for tick in 0..45 {
            // Swerving one way and the other, the button tapped then held.
            let steer = if tick / 15 % 2 == 0 { 1.0 } else { -1.0 };
            let drift = !(3..30).contains(&tick);
            car.step(
                CarInput::new(true, steer).with_drift(drift),
                &tuning,
                &track,
            );
            let place = world::position(car.position, 0.0);
            let velocity = world::direction(car.velocity);
            if let Some(push) = motion.update(place, velocity, racing_sim::TICK_SECONDS) {
                hardest = hardest.max(push.acceleration.length());
                assert_eq!(push.impact, 0.0, "tick {tick}: {push:?}");
            }
        }
        assert!(hardest > 120.0, "{hardest}");
    }

    #[test]
    fn a_hit_is_told_apart_from_driving() {
        let mut motion = Motion::default();
        assert_eq!(motion.update(Vec3::ZERO, Vec3::X * 40.0, FRAME), None);
        // A drift as tight as they come, a full second of it.
        let drifting = motion
            .update(Vec3::X * 0.67, Vec3::new(40.0, 0.0, 1.5), FRAME)
            .unwrap();
        assert_eq!(drifting.impact, 0.0, "{drifting:?}");
        // Into a wall at 15 degrees: the speed into it gone in a tick, and half as much along it
        // (`wall_impact_friction`).
        let hit = motion
            .update(Vec3::X * 1.34, Vec3::new(34.0, 0.0, -9.0), FRAME)
            .unwrap();
        assert!(hit.impact > 5.0, "{hit:?}");
    }

    /// A car put on a new grid stands there; it did not crash into it.
    #[test]
    fn a_car_put_somewhere_else_is_not_thrown_about() {
        let mut motion = Motion::default();
        motion.update(Vec3::ZERO, Vec3::X * 40.0, FRAME);
        assert_eq!(motion.update(Vec3::X * 50.0, Vec3::ZERO, FRAME), None);
        assert!(motion.update(Vec3::X * 50.0, Vec3::ZERO, FRAME).is_some());
    }
}
