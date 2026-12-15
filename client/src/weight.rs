//! The cars' weight, seen. The simulation moves a car over the road and nothing more; how its body
//! moves on top of that is drawn here, so that it looks as heavy as it drives (see
//! `docs/simulation.md#weight`).
//!
//! Every bike leans into its turns, wheels and all, and its body rides on springs of its own over
//! its wheels. It pitches back as the bike gathers speed, sinks into a bowl and at the foot of a dive and lifts over a crest, then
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
const PITCH: Spring = Spring {
    frequency: 1.3,
    damping: 0.65,
    gain: 0.09 * PI / 180.0,
    limit: 4.0 * PI / 180.0,
};
/// The whole bike leaning into its turn, about its own length at the road, wheels and rider with
/// it (since v1.0.0-rc.61, the cyber-bikes; the cars' bodies rolled to the outside): about 17
/// degrees in a turn at 30 m/s², toward 40 in the hardest drift. Quick, so the lean goes with the
/// stick, and damped, so a bike comes upright without swinging past.
const LEAN: Spring = Spring {
    frequency: 2.0,
    damping: 0.8,
    gain: 0.6 * PI / 180.0,
    limit: 40.0 * PI / 180.0,
};
/// How far from the middle of a tire its edge carries a leaning bike, in meters: it rises as it
/// leans rather than sink its tires into the road.
const TIRE_EDGE: f32 = 0.18;
/// The body sinking toward the road when it is pressed into it, and rising when it is lightened,
/// in meters. Stiffer than the rest: a banking transition taken off the centerline lifts the car
/// at four or five times gravity, and a softer body would bob through every one of them.
/// Damped to 0.75 since v1.0.0-rc.26 (0.55 before), and with room for the road's hold (0.08 m
/// before), so the car settles onto the road rather than bobbing over it.
/// Bouncy since v1.0.0-rc.44 (see [`PITCH`]): damped to 0.32, with room to sink 15 cm into the
/// raised ride height ([`RIDE_HEIGHT`]), so a landing or a hit makes the body bounce two or three
/// times on its springs. Damped to 0.5 since v1.0.0-rc.55 (see [`PITCH`]): one bounce, a heavy one.
const HEAVE: Spring = Spring {
    frequency: 1.8,
    damping: 0.5,
    gain: 0.006,
    limit: 0.15,
};
/// How high the body rides over its wheels, in meters, beyond where it was drawn: the car stands
/// on its suspension (since v1.0.0-rc.44, the user's word "tu peux lever légèrement les voitures
/// par rapport aux roues"). The wheels stay on the road; only the body sways.
/// Less since v1.0.0-rc.61: a bike's shell sits close over its wheels.
pub const RIDE_HEIGHT: f32 = 0.06;
/// How fast a hit sends the body down onto its springs, in m/s per m/s of speed lost at once:
/// every jolt shakes it up and down as well as about.
const HIT_BOUNCE: f32 = 0.08;
/// How hard the road's hold (`Car::load`) presses the body onto its springs, in m/s² per unit of
/// hold beyond the car's weight: at top speed, the shipped hold of 0.35 sinks the body 5 cm
/// (since v1.0.0-rc.26, the user's word "Il faut qu'il y ait une force d'adhérence avec la
/// route").
const HOLD_PRESS: f32 = 3.0 * GRAVITY;
/// The body turns about this point of the car, low and in the middle, where its wheels would be.
const PIVOT: Vec3 = Vec3::new(0.0, 0.25, 0.0);

/// A car whose displayed position jumps further than this in a frame, in meters, or whose speed
/// does by more than this, in m/s, was put somewhere else, lined up on a new grid most likely: its
/// body is not thrown about for it.
const TELEPORT_DISTANCE: f32 = 6.0;
const TELEPORT_SPEED: f32 = 45.0;
/// Driving never changes the velocity faster than this, in m/s²: a boost pushes at 35 and the
/// tightest drift turns the car at about 90. Beyond it, the car hit something.
const IMPACT_ACCELERATION: f32 = 150.0;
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

/// A bike's wheels: they stay on the road under the swaying body, leaning with it, and turning
/// over with it in a barrel roll or pressed onto a wall.
#[derive(Component)]
pub struct CarWheels;

/// A car's springs, and how it moved last frame.
#[derive(Component, Default)]
pub struct Sway {
    motion: Motion,
    pitch: Oscillator,
    lean: Oscillator,
    heave: Oscillator,
}

impl Sway {
    /// Brings the body to rest, its springs neither stretched nor moving.
    fn rest(&mut self) {
        self.pitch = Oscillator::default();
        self.lean = Oscillator::default();
        self.heave = Oscillator::default();
    }

    /// How the bike stands, `seconds` after the last frame, pushed by `push`, or by nothing but gravity
    /// when there is nothing to tell. `travel` is how the car would sit on the road along its
    /// path, `body` how its body is turned there, swung across that path in a drift.
    ///
    /// The springs feel the push along the path (since v1.0.0-rc.25): felt in the body's frame, a
    /// drift's turn, the hardest push there is, went into the pitch as the body swung 55 degrees
    /// across, so every drift rocked the nose (the user's word "on dirait que la voiture se
    /// balance"). A drifting bike leans into its turn, about its own length, however far it is
    /// swung.
    ///
    /// `load` is how hard the road holds the car (`Car::load`, 1 with no hold): it presses the
    /// body down onto its springs.
    fn settle(
        &mut self,
        push: Option<Push>,
        travel: Quat,
        body: Quat,
        load: f32,
        seconds: f32,
    ) -> Posture {
        let acceleration = push.map_or(Vec3::ZERO, |push| push.acceleration);
        // What the springs feel, along the path: `+x` ahead, `+y` up from the road and `+z` to the
        // right. Gravity presses the car into the road, and pulls it sideways on a bank and back
        // or forth on a slope.
        let felt = travel.inverse() * (acceleration + Vec3::Y * GRAVITY);
        // Pushed ahead, the body stays behind: its nose lifts. Pushed to the right, as in a right
        // turn, the bike leans right, a positive turn about `+x`. Pressed into the road harder than
        // gravity alone, it sinks.
        self.pitch.step(&PITCH, felt.x, seconds);
        if let Some(push) = push {
            self.heave.kick(-push.impact * HIT_BOUNCE);
        }
        let load = load.max(1.0);
        self.lean.step(&LEAN, felt.z, seconds);
        self.heave.step(
            &HEAVE,
            -(felt.y - GRAVITY) - (load - 1.0) * HOLD_PRESS,
            seconds,
        );

        let along_path = Quat::from_rotation_z(self.pitch.shown(&PITCH));
        // The same pitch, about the path's axes as the body sees them.
        let across = body.inverse() * travel;
        let rotation = across * along_path * across.inverse();
        let lean = self.lean.shown(&LEAN);
        Posture {
            lean: Transform::from_xyz(0.0, TIRE_EDGE * lean.sin().abs(), 0.0)
                .with_rotation(Quat::from_rotation_x(lean)),
            sprung: Transform::from_translation(
                PIVOT - rotation * PIVOT + Vec3::Y * self.heave.shown(&HEAVE),
            )
            .with_rotation(rotation),
        }
    }
}

/// How a bike stands on the road: how it leans, its wheels with it, and how its body has moved on
/// its springs over them.
#[derive(Debug, Default, Clone, Copy)]
struct Posture {
    lean: Transform,
    sprung: Transform,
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
        Some(Push {
            acceleration,
            impact: (along.length() - IMPACT_ACCELERATION).max(0.0) * seconds,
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
const ROLL_AXIS_HEIGHT: f32 = 0.9;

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
        let posture = sway.settle(push, travel, place.rotation, load, seconds);
        let mut body = posture.lean * Transform::from_xyz(0.0, RIDE_HEIGHT, 0.0) * posture.sprung;
        // The wheels share the lean and the turns below, not the springs.
        let mut under = posture.lean;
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

    /// A drift's turn leans the bike into it, however far it is swung across its path: its nose
    /// neither dips nor lifts for it (since v1.0.0-rc.25).
    #[test]
    fn a_swung_bike_leans_into_its_turn_without_pitching() {
        // The path along `+x`, turning right: pushed toward `+z`.
        let push = Some(Push {
            acceleration: Vec3::Z * 40.0,
            impact: 0.0,
        });
        let tilt = |swung: f32| {
            let body = Quat::from_rotation_y(swung.to_radians());
            let mut sway = Sway::default();
            let mut posture = Posture::default();
            for _ in 0..120 {
                posture = sway.settle(push, Quat::IDENTITY, body, 1.0, FRAME);
            }
            // Where the bike's top and its nose point, in the world.
            let shown = body * posture.lean.rotation * posture.sprung.rotation;
            (shown * Vec3::Y, shown * Vec3::X)
        };
        let straight = tilt(0.0);
        let swung = tilt(55.0);
        for (top, nose) in [straight, swung] {
            assert!(top.z > 0.2, "no lean: {top}");
            assert!((top.y - straight.0.y).abs() < 1e-3, "{top}");
            assert!(nose.y.abs() < 1e-3, "the nose pitched: {nose}");
        }
    }

    /// Drives a car along `+x` for `seconds` with a world acceleration of `acceleration`, starting
    /// at `speed`, and returns its body as it stands then.
    fn pushed(acceleration: Vec3, speed: f32, seconds: f32) -> (Sway, Posture) {
        let mut sway = Sway::default();
        let mut position = Vec3::ZERO;
        let mut velocity = Vec3::X * speed;
        let mut body = Posture::default();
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
        let nose = body.sprung.rotation * Vec3::X;
        let settled = PITCH.limit * (PITCH.gain * 20.0 / PITCH.limit).tanh();
        assert!(nose.y > 0.0, "{nose}");
        assert!((nose.y.asin() - settled).abs() < 0.002, "{nose} {settled}");
    }

    /// Turning right, the bike is pushed to its right, `+z`, and leans that way, upright again once
    /// the road runs straight.
    #[test]
    fn a_turn_leans_the_bike_into_it() {
        let (_, body) = pushed(Vec3::Z * 30.0, 30.0, 2.0);
        let top = body.lean.rotation * Vec3::Y;
        assert!(top.z > 0.2 && top.y > 0.75, "{top}");
        let (_, straight) = pushed(Vec3::X * 10.0, 30.0, 2.0);
        assert!((straight.lean.rotation * Vec3::Y).z.abs() < 1e-3);
    }

    /// Pressed into the road, as in a banked bowl or at the foot of a dive, the body sinks; standing
    /// still, it stays where it is.
    #[test]
    fn pressed_into_the_road_the_body_sinks() {
        let (_, pressed) = pushed(Vec3::Y * 8.0, 0.0, 2.0);
        assert!(pressed.sprung.translation.y < -0.02, "{pressed:?}");
        let (_, still) = pushed(Vec3::ZERO, 0.0, 2.0);
        for part in [still.lean, still.sprung] {
            assert!(part.translation.length() < 1e-4, "{still:?}");
            assert!(part.rotation.angle_between(Quat::IDENTITY) < 1e-3);
        }
    }

    /// A hit or a landing sets the body bouncing: down onto its springs, back up past where it
    /// rests, and settled a second or two later (since v1.0.0-rc.44).
    #[test]
    fn a_hit_sets_the_body_bouncing() {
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
            heights.push(body.sprung.translation.y);
        }
        let lowest = heights.iter().copied().fold(f32::MAX, f32::min);
        let highest = heights[..90].iter().copied().fold(f32::MIN, f32::max);
        assert!(lowest < -0.03, "{lowest}");
        assert!(highest > 0.005, "it never bounced back up: {highest}");
        assert!(heights[179].abs() < 0.005, "{}", heights[179]);
    }

    /// The springs never go past their limits, and stay calm at a low frame rate.
    #[test]
    fn the_springs_stay_within_their_limits_at_any_frame_rate() {
        for frame in [1.0 / 300.0, 1.0 / 15.0] {
            let mut oscillator = Oscillator::default();
            for _ in 0..(5.0 / frame) as usize {
                oscillator.step(&LEAN, 500.0, frame);
                assert!(oscillator.shown(&LEAN).abs() <= LEAN.limit);
            }
            oscillator.step(&LEAN, 0.0, 10.0);
            assert!(oscillator.shown(&LEAN).abs() < 1e-3, "{oscillator:?}");
        }
    }

    /// A wall changes the velocity at once, which counts as a hit; driving never does.
    #[test]
    fn a_hit_is_told_apart_from_driving() {
        let mut motion = Motion::default();
        assert_eq!(motion.update(Vec3::ZERO, Vec3::X * 40.0, FRAME), None);
        // A drift as tight as they come, a full second of it.
        let drifting = motion
            .update(Vec3::X * 0.67, Vec3::new(40.0, 0.0, 1.5), FRAME)
            .unwrap();
        assert_eq!(drifting.impact, 0.0, "{drifting:?}");
        // Into a wall at 15 degrees: the speed into it gone in a tick.
        let hit = motion
            .update(Vec3::X * 1.34, Vec3::new(39.0, 0.0, -9.0), FRAME)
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
