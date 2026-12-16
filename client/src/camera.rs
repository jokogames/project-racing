//! The camera chasing the player's car, and the light.
//!
//! One camera, two ways of holding it. While the player drives, it hangs behind the car, lags a
//! little through a turn and feels the car's weight (see `weight.rs`). From the moment they cross
//! the finish line to the next grid, results included, their car drives itself (see
//! `docs/lobbies.md`) and the camera cuts between fixed shots instead, the way a race is shown on
//! television: there is nothing left to steer, so the camera stops serving the driving and starts
//! showing it.
//!
//! The camera sees the night through a bloom that makes the neon glow, and, in a race, through a
//! haze that gives the city its depth; the light is the moon's (see `docs/night.md`).

use std::f32::consts::PI;
use std::sync::Arc;

use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::light::{CascadeShadowConfigBuilder, GlobalAmbientLight};
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter};
use bevy::post_process::effect_stack::ChromaticAberration;
use bevy::post_process::motion_blur::MotionBlur;
use bevy::prelude::*;
use racing_protocol::PlayerStatus;
use racing_sim::car::Car;
use racing_sim::track::Track;

use crate::lobby::CurrentLobby;
use crate::race::{RaceUpdate, RaceView, shortest_angle};
use crate::screen::Screen;
use crate::track::{CurrentTrack, Roofs, SLAB, WALL_THICKNESS};
use crate::weight::{FollowedPush, Oscillator, Push, Spring, sway};
use crate::world;

/// Distance behind the car and height, in meters.
const DISTANCE: f32 = 8.5;
const HEIGHT: f32 = 3.2;
/// The camera aims this far ahead of the car, this high.
const LOOK_AHEAD: f32 = 6.0;
const LOOK_HEIGHT: f32 = 1.0;
/// How quickly the camera swings back behind the car when it turns, per second. The slight lag
/// shows the car turning, instead of the whole world rotating around a fixed car. 7 since
/// v1.0.0-rc14, back to 5 since v1.0.0-rc.24 with a heavier car: the camera swinging round more
/// slowly makes the car's turn felt rather than the world's.
const HEADING_FOLLOW: f32 = 5.0;
/// The field of view widens with speed, up to `FOV_FAST` at `FOV_FULL_SPEED` m/s.
const FOV_SLOW: f32 = 65.0 * PI / 180.0;
const FOV_FAST: f32 = 74.0 * PI / 180.0;
const FOV_FULL_SPEED: f32 = 64.0;
/// A boost or the turbo punches the field of view open by up to this much more, the rush of it
/// (since v1.0.0-rc.50, the user's word "des effets de caméra également, accélération, etc...
/// avec du bloom"): a drift's boost about two thirds of it, the turbo all of it.
const FOV_RUSH: f32 = 7.0 * PI / 180.0;
/// How quickly the rush comes in and dies away, per second: in at once, out over a second.
const RUSH_IN: f32 = 9.0;
const RUSH_OUT: f32 = 1.6;
/// How much of the rush a drift's or the start's boost is worth, the turbo being 1.
const RUSH_BOOST: f32 = 0.65;
/// A drift's boost of this many seconds or more is worth all of [`RUSH_BOOST`], a shorter one its
/// share: a big exit from a drift rushes, a small one barely (since v1.0.0-rc.53).
const RUSH_BIG_BOOST: f32 = 1.2;
/// Motion blur (since v1.0.0-rc.53, the user's word "Mets du motion blur quand on turbote ou fait
/// une grosse sortie de drift"): the shutter opens with the square of the rush, to this at most,
/// and stays shut outside it, so the race is crisp until the car surges.
const BLUR_RUSH: f32 = 1.4;
/// The bloom glows this much brighter at the height of the rush, and the image splits into its
/// colors at its edges this much.
const BLOOM_RUSH: f32 = 0.16;
const ABERRATION_REST: f32 = 0.0002;
const ABERRATION_RUSH: f32 = 0.01;
/// At speed the camera trembled, as a mount does on a fast car; no longer since v1.0.0-rc.54 (the
/// user's word "La caméra gigote trop"), the numbers kept at zero to bring it back: from `RUMBLE_FROM` of top speed,
/// up to `RUMBLE_MOST` meters at top speed, and `RUMBLE_RUSH` more in the rush.
const RUMBLE_FROM: f32 = 0.55;
const RUMBLE_MOST: f32 = 0.0;
const RUMBLE_RUSH: f32 = 0.0;
/// The camera leans into a turn as a pilot does: this many degrees for every m/s² the car is
/// turned at, up to `ROLL_MOST`, and `ROLL_DRIFT` more in a drift, all eased in at `ROLL_FOLLOW`.
const ROLL_PER_LATERAL: f32 = 0.05 * PI / 180.0;
const ROLL_MOST: f32 = 1.2 * PI / 180.0;
const ROLL_DRIFT: f32 = 0.4 * PI / 180.0;
const ROLL_FOLLOW: f32 = 2.0;
/// Below this forward speed, in m/s, the camera follows the heading rather than the direction of
/// travel.
const MIN_TRAVEL_SPEED: f32 = 5.0;
/// The car's weight, felt from behind it (see weight.rs). The camera hangs back as the car pulls
/// away and closes in as it slows, in meters along the road: a boost takes it about a meter
/// further back, a wall throws it toward the car.
const LAG: Spring = Spring {
    // Firmer since v1.0.0-rc.64, with the car's own springs (weight.rs).
    frequency: 1.4,
    damping: 1.0,
    gain: 0.012,
    limit: 0.8,
};
/// It trails the car's rises and falls as a mount on a spring would, in meters: it dips as the
/// road sags under the car and rises over a crest. The gain is the one such a mount has, one over
/// its frequency squared; the road heaves the car through banking transitions hard enough that any
/// more would make the camera seasick.
const DIP: Spring = Spring {
    frequency: 2.0,
    damping: 1.0,
    gain: 0.003,
    limit: 0.1,
};
/// It shakes when the car hits something: this far, in meters, for every m/s the hit took, up to
/// `SHAKE_MOST`, dying away in about `SHAKE_FADE` seconds.
/// Half of it since v1.0.0-rc.63, at the user's word "Ca tremble trop" (see `weight.rs`,
/// `IMPACT_BRAKING`, for the shaking that was no hit at all).
const SHAKE_PER_IMPACT: f32 = 0.006;
const SHAKE_MOST: f32 = 0.06;
const SHAKE_FADE: f32 = 0.2;
/// No camera goes lower than this over the road beneath it, in meters: a shot worked out from the
/// car alone would otherwise end up under a road that climbs toward it, or rises into a bank.
const ROAD_CLEARANCE: f32 = 0.8;
/// Nor does any go higher than this under the roof of a tunnel, in meters, or a shot from high up
/// would show the roof rather than the car under it.
const ROOF_CLEARANCE: f32 = 1.5;

/// How long one shot of the finish lasts, in seconds. Short enough that no shot outstays its
/// welcome, long enough to read what the car is doing.
const SHOT_SECONDS: f64 = 3.6;
/// The shots play in this order, over and over until the race ends. They alternate near and far, and
/// left and right, so two shots in a row never look alike.
const SHOTS: [Shot; 6] = [
    Shot::Crane,
    Shot::Beside { left: true },
    Shot::TrackSide { left: false },
    Shot::Low,
    Shot::Beside { left: false },
    Shot::Ahead,
];
/// The field of view of a shot that does not follow the car, and the one of a shot that hangs back
/// from it.
const FOV_FIXED: f32 = 42.0 * PI / 180.0;
const FOV_WIDE: f32 = 55.0 * PI / 180.0;
/// The camera keeping pace beside the car stands this far to its side and this high, and stays at
/// least this far inside the edge of the road.
const BESIDE_OUT: f32 = 6.0;
const BESIDE_HEIGHT: f32 = 2.8;
const BESIDE_EDGE: f32 = 1.5;
/// The camera on a post stands this far down the road, on top of the wall, and this high over the
/// road's edge. On the wall rather than beyond it, where the buildings of a circuit stand. Without a
/// track, it stands `TRACK_SIDE_OUT` meters out to the side of the car's way instead.
const TRACK_SIDE_AHEAD: f32 = 45.0;
const TRACK_SIDE_OUT: f32 = 6.0;
const TRACK_SIDE_HEIGHT: f32 = 9.0;

/// The glow around what is brightest. Only what stands above the threshold glows, and the glow is
/// added on top of the image rather than taken from what glows, so the dark road, the buildings and
/// the cars stay as crisp as they were, and the neon, drawn at full brightness, wears a halo.
pub(crate) const BLOOM: Bloom = Bloom {
    intensity: 0.2,
    low_frequency_boost: 0.55,
    low_frequency_boost_curvature: 0.9,
    high_pass_frequency: 0.85,
    prefilter: BloomPrefilter {
        threshold: 0.55,
        threshold_softness: 0.35,
    },
    composite_mode: BloomCompositeMode::Additive,
    ..Bloom::NATURAL
};
/// The haze of a race: deep indigo, thickening as the square of the distance, so the road ahead
/// stays sharp and the city across the gaps fades into the night.
pub(crate) const HAZE: Color = Color::srgb(0.05, 0.05, 0.11);
pub(crate) const HAZE_DENSITY: f32 = 0.0016;
/// Moonlight, a cool white, and the deep blue the surfaces it does not reach are left in.
pub(crate) const MOONLIGHT: Color = Color::srgb(0.78, 0.85, 1.0);
pub(crate) const NIGHT_AMBIENT: Color = Color::srgb(0.5, 0.58, 1.0);

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(GlobalAmbientLight {
            color: NIGHT_AMBIENT,
            ..default()
        })
        .add_systems(Startup, spawn_camera_and_light)
        .add_systems(OnEnter(Screen::Lobby), (reset_chase, haze_in))
        .add_systems(OnExit(Screen::Lobby), haze_out)
        .add_systems(
            Update,
            (follow_car, glow_with_the_rush)
                .chain()
                .in_set(FollowCar)
                .after(RaceUpdate)
                .after(sway)
                .run_if(in_state(Screen::Lobby)),
        )
        .add_systems(
            PostUpdate,
            hide_cars_at_the_lens
                .before(bevy::transform::TransformSystems::Propagate)
                .run_if(in_state(Screen::Lobby)),
        );
    }
}

/// Where the chase camera is placed; a spectator's cameras come after it (see `spectator.rs`).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct FollowCar;

/// Where the camera is last moved in a frame, in `PostUpdate`: the results' page takes it to a
/// stage of its own (see `ui/podium.rs`). What follows the camera, the sky first, comes after.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct CameraPlaced;

/// The camera the game is seen through: over the menus' backdrop, then behind the car.
#[derive(Component)]
pub struct MainCamera;

#[derive(Component, Default)]
struct ChaseCamera {
    /// The heading the camera looks along, lagging behind the car's.
    heading: Option<f32>,
    /// How steeply the road climbs along that heading, lagging the same way: the camera climbs
    /// and dives with the road rather than staying level behind the car.
    grade: Option<f32>,
    /// How far the car's weight has thrown the camera back and down, and how hard it shakes.
    lag: Oscillator,
    dip: Oscillator,
    shake: f32,
    /// How far into the rush of a boost the camera is, 0 to 1, and how far it leans, in radians.
    rush: f32,
    roll: f32,
    /// How far the right stick has turned the camera round the car and up over it, in radians, and
    /// how long ago the stick was let go of, in seconds.
    orbit: Vec2,
    orbit_idle: f32,
    /// The shot playing since the player finished: its place in [`SHOTS`], and when it started.
    shot: Option<(usize, f64)>,
    /// Where a shot that stands still was put when it started.
    stand: Option<Vec3>,
}

/// One way of showing a car that drives itself. Most shots are worked out from the car alone; the
/// two that would otherwise end up inside a wall read the road instead.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Shot {
    /// Low and close behind: the road rushing past under the car.
    Low,
    /// Keeping pace alongside, at the height of the walls.
    Beside { left: bool },
    /// Ahead of the car, looking back at it coming.
    Ahead,
    /// High behind, looking down on the line the car takes.
    Crane,
    /// Planted beside the road ahead, panning as the car goes by and away: the shot a camera on a
    /// post takes.
    TrackSide { left: bool },
}

/// How much of a car's height over the road, in a jump, the camera rises with it.
const FOLLOW_ALTITUDE: f32 = 0.7;

/// How far the camera follows a car falling through a gap, in meters under the road, before it
/// stays there and watches it drop away.
const FALL_FOLLOWED: f32 = 4.0;

fn spawn_camera_and_light(mut commands: Commands) {
    commands.spawn((
        MainCamera,
        Camera3d::default(),
        // Without tone mapping, neon colors stay as saturated as they are written. The bloom
        // renders in high dynamic range, and adds light without anything to compress.
        Tonemapping::None,
        BLOOM,
        // Always there, at rest too faint to see, so its pipeline is made behind the loading bar
        // rather than on the first boost of a race.
        ChromaticAberration {
            intensity: ABERRATION_REST,
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            fov: FOV_SLOW,
            ..default()
        }),
        Transform::default(),
        ChaseCamera::default(),
    ));

    commands.spawn((
        DirectionalLight {
            color: MOONLIGHT,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(30.0, 100.0, 50.0).looking_at(Vec3::ZERO, Vec3::Y),
        // Shadows only matter near the camera; fewer cascades are cheaper on modest GPUs. WebGL2
        // supports a single one.
        CascadeShadowConfigBuilder {
            num_cascades: if cfg!(target_arch = "wasm32") { 1 } else { 2 },
            first_cascade_far_bound: 25.0,
            maximum_distance: 120.0,
            ..default()
        }
        .build(),
    ));
}

/// A new lobby starts with the camera straight behind the car, not swinging from the last one.
fn reset_chase(mut cameras: Query<&mut ChaseCamera>) {
    for mut chase in &mut cameras {
        *chase = ChaseCamera::default();
    }
}

/// The race's haze, in place of the menus' fog while the player is in a lobby. The sky ignores
/// both.
fn haze_in(mut commands: Commands, cameras: Query<Entity, With<MainCamera>>) {
    for camera in &cameras {
        commands.entity(camera).insert(DistanceFog {
            color: HAZE,
            falloff: FogFalloff::ExponentialSquared {
                density: HAZE_DENSITY,
            },
            ..default()
        });
    }
}

/// Out of the lobby, the haze goes, and the menus bring their own fog back.
fn haze_out(mut commands: Commands, cameras: Query<Entity, With<MainCamera>>) {
    for camera in &cameras {
        commands.entity(camera).remove::<DistanceFog>();
    }
}

fn follow_car(
    view: Res<RaceView>,
    current: Res<CurrentLobby>,
    track: Option<Res<CurrentTrack>>,
    roofs: Option<Res<Roofs>>,
    push: Res<FollowedPush>,
    time: Res<Time>,
    held: Res<crate::controls::HeldActions>,
    mut cameras: Query<(&mut Transform, &mut Projection, &mut ChaseCamera)>,
) {
    let Some((_, car)) = view.followed else {
        return;
    };
    let Ok((mut transform, mut projection, mut chase)) = cameras.single_mut() else {
        return;
    };
    let finished = current.0.as_ref().is_some_and(|membership| {
        matches!(
            membership.own_status(),
            Some(PlayerStatus::Finished { .. } | PlayerStatus::Retired)
        )
    });

    let track = track.map(|track| Arc::clone(&track.0));
    let ground = Ground {
        track: track.as_deref(),
        roofs: roofs.as_deref(),
        road: car.road,
    };
    // In the air the camera rises after the car, though not quite as high, so a jump is seen as
    // the car lifting off the road rather than the road dropping away.
    // Beside the road there is no road to see the car leave: the camera goes with it all the
    // way, up or down, to wherever it lands or is lost.
    let off_road = track
        .as_deref()
        .is_some_and(|track| !track.within_walls(&track.project_near(car.position, car.road)));
    let followed = if off_road {
        car.altitude
    } else {
        car.altitude.max(-FALL_FOLLOWED) * FOLLOW_ALTITUDE
    };
    let car_position = world::position(car.position, view.followed_height + followed);
    let slope = view.followed_gradient;
    let fov = if finished {
        show_finish(
            &mut transform,
            &mut chase,
            ground,
            &car,
            car_position,
            slope,
            &time,
        )
    } else {
        // Back behind the car, from wherever the last shot left the camera.
        if chase.shot.take().is_some() {
            chase.heading = None;
            chase.grade = None;
        }
        chase_car(
            &mut transform,
            &mut chase,
            ground,
            &car,
            car_position,
            slope,
            push.0,
            &time,
        )
    };
    if finished {
        chase.orbit = Vec2::ZERO;
    } else {
        (chase.orbit, chase.orbit_idle) =
            turned_round(chase.orbit, chase.orbit_idle, held.orbit, time.delta_secs());
        if chase.orbit != Vec2::ZERO {
            let center = car_position + Vec3::Y * LOOK_HEIGHT;
            let (eye, look) = round_the_car(
                transform.translation - center,
                transform.forward().as_vec3(),
                chase.orbit,
            );
            transform.translation = ground.frame(center + eye);
            transform.look_at(center + look, Vec3::Y);
        }
    }
    // The rear view, while its button is held: the chase camera turned round, in front of the car
    // looking back at it and at whoever follows.
    if held.rear_view
        && !finished
        && let Some(heading) = chase.heading
    {
        let forward = along_the_road(heading, chase.grade.unwrap_or(0.0));
        transform.translation = ground.frame(car_position + forward * DISTANCE + Vec3::Y * HEIGHT);
        transform.look_at(
            car_position - forward * LOOK_AHEAD + Vec3::Y * LOOK_HEIGHT,
            Vec3::Y,
        );
    }

    if let Projection::Perspective(perspective) = projection.as_mut() {
        perspective.fov = fov;
    }
}

/// The camera hanging behind the car the player drives. Returns the field of view to see it with,
/// which widens with speed.
///
/// It hangs behind along the road rather than level with the car, so it climbs a hill behind the
/// car and dives with it: level, it would sink into a climb behind a car going downhill, and look
/// into the road ahead of one going up. It feels the car's weight as it is pushed (`push`), on a
/// mount of its own.
#[allow(clippy::too_many_arguments)]
fn chase_car(
    transform: &mut Transform,
    chase: &mut ChaseCamera,
    ground: Ground,
    car: &Car,
    car_position: Vec3,
    slope: Vec2,
    push: Option<Push>,
    time: &Time,
) -> f32 {
    let follow = 1.0 - (-HEADING_FOLLOW * time.delta_secs()).exp();
    let target = travel_heading(car);
    let heading = match chase.heading {
        Some(current) => current + shortest_angle(current, target) * follow,
        None => target,
    };
    chase.heading = Some(heading);
    let target_grade = slope.dot(Vec2::from_angle(heading));
    let grade = match chase.grade {
        Some(current) => current + (target_grade - current) * follow,
        None => target_grade,
    };
    chase.grade = Some(grade);

    let forward = along_the_road(heading, grade);
    // The car's weight: the camera hangs back as the car pulls away and closes in as it slows,
    // dips as the road sags under it, and shakes when it hits something.
    let seconds = time.delta_secs();
    let (acceleration, impact) =
        push.map_or((Vec3::ZERO, 0.0), |push| (push.acceleration, push.impact));
    chase.lag.step(&LAG, acceleration.dot(forward), seconds);
    chase.dip.step(&DIP, acceleration.y, seconds);
    chase.shake =
        (chase.shake * (-seconds / SHAKE_FADE).exp() + impact * SHAKE_PER_IMPACT).min(SHAKE_MOST);
    let speed_share = (car.velocity.length() / FOV_FULL_SPEED).min(1.0);
    chase.rush = ease_rush(chase.rush, rush_of(car), seconds);
    let rumble = rumble(speed_share, chase.rush);
    let shake = shaking(chase.shake, time.elapsed_secs())
        + rumble
            * Vec3::new(
                (time.elapsed_secs() * 23.0).sin(),
                (time.elapsed_secs() * 31.0).sin(),
                (time.elapsed_secs() * 17.0).sin(),
            );
    let distance = DISTANCE + chase.lag.shown(&LAG);
    let height = HEIGHT - chase.dip.shown(&DIP);

    transform.translation =
        ground.frame(car_position - forward * distance + Vec3::Y * height + shake);
    transform.look_at(
        car_position + forward * LOOK_AHEAD + Vec3::Y * LOOK_HEIGHT + shake * 0.5,
        Vec3::Y,
    );
    // Leaning into the turn: the sideways push on the car, to its right as the camera sees it.
    let right = forward.cross(Vec3::Y).normalize_or_zero();
    let target_roll = lean(acceleration.dot(right), car.drift);
    chase.roll += (target_roll - chase.roll) * (1.0 - (-ROLL_FOLLOW * seconds).exp());
    transform.rotate_local_z(chase.roll);

    fov(speed_share, chase.rush)
}

/// How fast the right stick turns the camera round the car and up over it, in radians per second;
/// how far up and down it goes from where the chase camera hangs, in radians; how long after the
/// stick is let go of it starts back behind the car, in seconds, and how fast, per second.
const ORBIT_RATE: Vec2 = Vec2::new(3.6, 1.8);
const ORBIT_UP: f32 = 0.95;
const ORBIT_DOWN: f32 = -0.22;
const ORBIT_REST: f32 = 0.35;
const ORBIT_BACK: f32 = 5.0;

/// The orbit and the time since the stick was let go of, `seconds` later, the right stick at
/// `stick` (since v1.0.0-rc.64, the user's word "On doit maintenant pouvoir faire tourner la
/// caméra en orbital avec le stick droit"). It stays where the stick left it for a moment, then
/// comes back behind the car the short way round, the driver having a road to see.
fn turned_round(orbit: Vec2, idle: f32, stick: Vec2, seconds: f32) -> (Vec2, f32) {
    if stick != Vec2::ZERO {
        let round = shortest_angle(0.0, orbit.x + stick.x * ORBIT_RATE.x * seconds);
        // Pushed up, it looks up: the camera goes down.
        let up = (orbit.y - stick.y * ORBIT_RATE.y * seconds).clamp(ORBIT_DOWN, ORBIT_UP);
        return (Vec2::new(round, up), 0.0);
    }
    let idle = idle + seconds;
    if idle < ORBIT_REST || orbit == Vec2::ZERO {
        return (orbit, idle);
    }
    let left = orbit * (-ORBIT_BACK * seconds).exp();
    let back = left.length() < 2e-3;
    (if back { Vec2::ZERO } else { left }, idle)
}

/// Where a camera standing at `eye` from the car and looking along `forward` goes once turned
/// `orbit` round the car, and the point it looks at, from the car too: ahead of it as the chase
/// camera does, then the car itself as it comes off its line.
fn round_the_car(eye: Vec3, forward: Vec3, orbit: Vec2) -> (Vec3, Vec3) {
    let rise = eye.y.atan2(Vec2::new(eye.x, eye.z).length()) + orbit.y;
    let round = Quat::from_rotation_y(-orbit.x);
    let out = round * Vec3::new(eye.x, 0.0, eye.z).normalize_or_zero();
    let turned = (out * rise.cos() + Vec3::Y * rise.sin()) * eye.length();
    let ahead = eye + forward * (eye.length() + LOOK_AHEAD);
    let off = (orbit.length() / 0.6).min(1.0);
    (turned, round * ahead * (1.0 - off))
}

/// How much of the rush `car` is in now: all of it on the turbo, some of it on another boost.
fn rush_of(car: &Car) -> f32 {
    if car.turbo_boost > 0.0 {
        1.0
    } else if car.boost > 0.0 {
        RUSH_BOOST * (car.boost / RUSH_BIG_BOOST).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The rush `seconds` later, coming in quickly and dying away slowly.
fn ease_rush(rush: f32, target: f32, seconds: f32) -> f32 {
    let rate = if target > rush { RUSH_IN } else { RUSH_OUT };
    rush + (target - rush) * (1.0 - (-rate * seconds).exp())
}

/// How far the camera trembles at `speed_share` of top speed and `rush`, in meters.
fn rumble(speed_share: f32, rush: f32) -> f32 {
    let fast = ((speed_share - RUMBLE_FROM) / (1.0 - RUMBLE_FROM)).clamp(0.0, 1.0);
    RUMBLE_MOST * fast * fast + RUMBLE_RUSH * rush
}

/// The roll leaning into a turn pushed `lateral` m/s² to the camera's right, in a drift to `drift`.
/// A positive roll banks the camera to its left, as in a turn to the left: the horizon on screen
/// tips the other way, as it does for someone leaning into the turn.
fn lean(lateral: f32, drift: i8) -> f32 {
    let turned = (-lateral * ROLL_PER_LATERAL).clamp(-ROLL_MOST, ROLL_MOST);
    turned - f32::from(drift.signum()) * ROLL_DRIFT
}

/// The field of view at `speed_share` of top speed and `rush`.
fn fov(speed_share: f32, rush: f32) -> f32 {
    FOV_SLOW + (FOV_FAST - FOV_SLOW) * speed_share + FOV_RUSH * rush
}

/// The bloom and the split of colors following the rush of the chase camera. A camera with no
/// bloom, at the lowest graphics levels, keeps none.
fn glow_with_the_rush(
    mut cameras: Query<(
        &ChaseCamera,
        Option<&mut Bloom>,
        Option<&mut ChromaticAberration>,
        Option<&mut MotionBlur>,
    )>,
) {
    for (chase, bloom, aberration, blur) in &mut cameras {
        let rush = if chase.shot.is_some() {
            0.0
        } else {
            chase.rush
        };
        if let Some(mut bloom) = bloom {
            let intensity = BLOOM.intensity + BLOOM_RUSH * rush;
            if (bloom.intensity - intensity).abs() > 1e-4 {
                bloom.intensity = intensity;
            }
        }
        if let Some(mut aberration) = aberration {
            let intensity = ABERRATION_REST + ABERRATION_RUSH * rush * rush;
            if (aberration.intensity - intensity).abs() > 1e-5 {
                aberration.intensity = intensity;
            }
        }
        if let Some(mut blur) = blur {
            let shutter = BLUR_RUSH * rush * rush;
            if (blur.shutter_angle - shutter).abs() > 1e-3 {
                blur.shutter_angle = shutter;
            }
        }
    }
}

/// Where a camera shaking `amplitude` meters stands `seconds` into the game, from where it should:
/// three quick frequencies that never line up, so the shake never settles into a pattern.
fn shaking(amplitude: f32, seconds: f32) -> Vec3 {
    amplitude
        * Vec3::new(
            (seconds * 71.0).sin(),
            (seconds * 89.0).sin(),
            (seconds * 113.0).sin(),
        )
}

/// The camera once the player has finished: a shot that holds for [`SHOT_SECONDS`], then a cut to
/// the next one.
fn show_finish(
    transform: &mut Transform,
    chase: &mut ChaseCamera,
    ground: Ground,
    car: &Car,
    car_position: Vec3,
    slope: Vec2,
    time: &Time,
) -> f32 {
    let now = time.elapsed_secs_f64();
    let (index, started) = match chase.shot {
        Some((index, started)) if now - started < SHOT_SECONDS => (index, started),
        // A cut: the next shot, and a stand to be chosen again if it needs one.
        Some((index, _)) => {
            chase.stand = None;
            ((index + 1) % SHOTS.len(), now)
        }
        None => {
            chase.stand = None;
            (0, now)
        }
    };
    chase.shot = Some((index, started));

    let shot = SHOTS[index];
    let heading = travel_heading(car);
    // Along the road, climbing or diving with it, so a shot ahead or behind the car stays over it.
    let forward = along_the_road(heading, slope.dot(Vec2::from_angle(heading)));
    let left_of_car = world::direction(Vec2::from_angle(heading).perp());
    let elapsed = (now - started) as f32;
    // Without a track — which should not happen in a lobby — every shot falls back to the car.
    let from_car = |elapsed| shot.eye(car_position, forward, left_of_car, elapsed);

    let eye = match (shot, ground.track) {
        // A shot that stands still is worked out once, when it starts.
        (Shot::TrackSide { left }, Some(track)) => *chase
            .stand
            .get_or_insert_with(|| track_side(track, car, left)),
        (Shot::TrackSide { .. }, None) => *chase.stand.get_or_insert_with(|| from_car(0.0)),
        (Shot::Beside { left }, Some(track)) => beside_over_the_road(track, car, left, elapsed),
        _ => from_car(elapsed),
    };
    transform.translation = ground.frame(eye);
    transform.look_at(car_position + Vec3::Y * LOOK_HEIGHT, Vec3::Y);
    shot.fov(car)
}

/// The world direction of `heading`, climbing by `grade` meters per meter: along a road that climbs
/// or dives.
fn along_the_road(heading: f32, grade: f32) -> Vec3 {
    (world::direction(Vec2::from_angle(heading)) + Vec3::Y * grade).normalize()
}

/// What a camera must keep clear of: the road, and the roofs over it.
#[derive(Clone, Copy)]
struct Ground<'a> {
    track: Option<&'a Track>,
    roofs: Option<&'a Roofs>,
    /// The road the followed car is on (`Car::road`): where the road crosses itself, the one the
    /// camera keeps over, the other being a roof if it passes over it.
    road: Option<f32>,
}

impl Ground<'_> {
    /// `eye`, lifted if need be to stand at least [`ROAD_CLEARANCE`] over the road beneath it, and
    /// lowered to stand [`ROOF_CLEARANCE`] under the roof of a tunnel over it. Beside the road, the
    /// road is the height of its nearest edge, and the roof reaches as far as the walls.
    fn frame(self, eye: Vec3) -> Vec3 {
        let Some(track) = self.track else {
            return eye;
        };
        let plane = Vec2::new(eye.x, -eye.z);
        let projection = track.project_near(plane, self.road);
        let road = track.surface_at(&projection).height;
        let mut height = eye.y.max(road + ROAD_CLEARANCE);
        // A bridge over the road is a roof: a shot under it stays under its deck (since
        // v1.0.0-rc10, docs/tracks.md#crossings).
        for other in track.candidates(plane) {
            let deck = track.surface_at(&other).height - SLAB;
            let over = other.lateral.abs() <= track.half_width_at(other.distance) + WALL_THICKNESS;
            if over && deck > road + ROAD_CLEARANCE + ROOF_CLEARANCE {
                height = height.min(deck - ROOF_CLEARANCE);
            }
        }
        let covered =
            projection.lateral.abs() <= track.half_width_at(projection.distance) + WALL_THICKNESS;
        if covered
            && let Some(clearance) = self
                .roofs
                .and_then(|roofs| roofs.clearance_at(projection.distance, track.length()))
        {
            height = height.min(road + clearance - ROOF_CLEARANCE);
        }
        Vec3::new(eye.x, height, eye.z)
    }
}

/// A camera on a post planted on the wall ahead, high over the road: the car comes to it, goes by
/// and away. Read from the track rather than from the car, or a turn would put the post behind a
/// wall, or on the road itself.
fn track_side(track: &Track, car: &Car, left: bool) -> Vec3 {
    let here = track.project_near(car.position, car.road);
    let ahead = track.point_at(here.distance + TRACK_SIDE_AHEAD);
    let side = if left { 1.0 } else { -1.0 };
    let lateral = side * (ahead.half_width + WALL_THICKNESS / 2.0);
    world::position(
        ahead.position + ahead.direction.perp() * lateral,
        track.height_beside(&ahead, lateral) + TRACK_SIDE_HEIGHT,
    )
}

/// The camera keeping pace beside the car, staying over the road: a fixed offset would push it
/// into a wall, or under the raised edge of a banked turn, whenever the car runs close to one. It
/// takes the roomier side when the car hugs the side it was meant to film from.
fn beside_over_the_road(track: &Track, car: &Car, left: bool, elapsed: f32) -> Vec3 {
    let here = track.project_near(car.position, car.road);
    let room = track.half_width_at(here.distance) - BESIDE_EDGE;
    let preferred = if left { 1.0 } else { -1.0 };
    let side = if here.lateral * preferred > room - BESIDE_OUT {
        -preferred
    } else {
        preferred
    };
    let lateral = (here.lateral + side * BESIDE_OUT).clamp(-room, room);
    // Sliding gently forward along the car, from its door toward its nose.
    let point = track.point_at(here.distance + elapsed * 0.9 - 1.0);
    world::position(
        point.position + point.direction.perp() * lateral,
        track.height_beside(&point, lateral) + BESIDE_HEIGHT,
    )
}

impl Shot {
    /// Where the camera stands for this shot, `elapsed` seconds into it, knowing only the car.
    /// [`Shot::Beside`] and [`Shot::TrackSide`] are placed from the track instead, whenever the
    /// lobby has one.
    fn eye(self, car: Vec3, forward: Vec3, left: Vec3, elapsed: f32) -> Vec3 {
        let side = |left_side: bool| if left_side { left } else { -left };
        match self {
            // Creeping closer, so the road speeds up under the car.
            Self::Low => car - forward * (6.5 - elapsed * 0.35) + Vec3::Y * 1.1,
            Self::Beside { left } => {
                car + side(left) * BESIDE_OUT
                    + forward * (elapsed * 0.9 - 1.0)
                    + Vec3::Y * BESIDE_HEIGHT
            }
            Self::Ahead => car + forward * 10.0 + Vec3::Y * 2.2,
            // Rising, which opens the track out under the car.
            Self::Crane => car - forward * 9.0 + Vec3::Y * (8.0 + elapsed * 1.2),
            Self::TrackSide { left } => {
                car + forward * TRACK_SIDE_AHEAD
                    + side(left) * (TRACK_SIDE_OUT + 8.0)
                    + Vec3::Y * TRACK_SIDE_HEIGHT
            }
        }
    }

    /// How wide the shot is: the closer the camera and the faster the car, the wider.
    fn fov(self, car: &Car) -> f32 {
        let speed_share = (car.velocity.length() / FOV_FULL_SPEED).min(1.0);
        match self {
            Self::Low | Self::Beside { .. } => FOV_SLOW + (FOV_FAST - FOV_SLOW) * speed_share,
            Self::Ahead | Self::Crane => FOV_WIDE,
            Self::TrackSide { .. } => FOV_FIXED,
        }
    }
}

/// Where the camera looks along: where the car goes once it moves forward, so a drift shows the car
/// sliding sideways instead of the whole view swinging with it; where it points otherwise, such as
/// after bouncing off a wall.
fn travel_heading(car: &Car) -> f32 {
    if car.forward_speed() > MIN_TRAVEL_SPEED {
        car.velocity.to_angle()
    } else {
        car.heading
    }
}

#[cfg(test)]
mod tests {
    /// The right stick turns the camera round the car at the same distance, looking at it; let go
    /// of, it stays a moment, then comes back exactly where it was.
    #[test]
    fn the_right_stick_turns_the_camera_round_the_car() {
        use bevy::prelude::{Vec2, Vec3};
        let eye = Vec3::new(-8.5, 3.0, 0.0);
        let forward = (Vec3::X * super::LOOK_AHEAD - eye).normalize();
        let (mut orbit, mut idle) = (Vec2::ZERO, 0.0);
        for _ in 0..30 {
            (orbit, idle) = super::turned_round(orbit, idle, Vec2::X, 1.0 / 60.0);
        }
        assert!(orbit.x > 1.5, "{orbit}");
        let (turned, look) = super::round_the_car(eye, forward, orbit);
        assert!((turned.length() - eye.length()).abs() < 1e-3);
        // Looking right, the camera stands to the left of a car heading along `+x`.
        assert!(turned.z < -7.0 && look.length() < 1e-3, "{turned} {look}");
        let left = orbit;
        for _ in 0..15 {
            (orbit, idle) = super::turned_round(orbit, idle, Vec2::ZERO, 1.0 / 60.0);
        }
        assert_eq!(orbit, left, "it left at once");
        for _ in 0..180 {
            (orbit, idle) = super::turned_round(orbit, idle, Vec2::ZERO, 1.0 / 60.0);
        }
        assert_eq!(orbit, Vec2::ZERO);
    }

    /// The rush opens the field of view, comes in at once and dies away over about a second.
    #[test]
    fn the_rush_comes_in_fast_and_goes_slowly() {
        let mut rush = 0.0;
        for _ in 0..6 {
            rush = super::ease_rush(rush, 1.0, 1.0 / 60.0);
        }
        assert!(rush > 0.5, "{rush}");
        for _ in 0..30 {
            rush = super::ease_rush(rush, 0.0, 1.0 / 60.0);
        }
        assert!(rush > 0.25 && rush < 0.5, "{rush}");
        // Calmer since v1.0.0-rc.53 ("un peu trop de mouvements de caméra"): 7 degrees, not 12.
        assert!(super::fov(1.0, 1.0) > super::fov(1.0, 0.0) + 0.1);
        assert!(super::fov(1.0, 1.0) < 95f32.to_radians());
    }

    /// The camera leans into the turn, never past its limit, further in a drift; still at a crawl.
    #[test]
    fn the_camera_leans_into_the_turn() {
        assert_eq!(super::lean(0.0, 0), 0.0);
        let left = super::lean(-20.0, 0);
        assert!(left > 0.0 && left <= super::ROLL_MOST);
        assert_eq!(super::lean(20.0, 0), -left);
        assert!(super::lean(-500.0, 0) <= super::ROLL_MOST + 1e-6);
        assert!(super::lean(-20.0, -1) > left);
        assert_eq!(super::rumble(0.3, 0.0), 0.0);
        assert_eq!(super::rumble(1.0, 1.0), 0.0);
        assert!(super::rumble(1.0, 1.0) < 0.06);
    }
    use racing_sim::track::{Elevation, Segment, TrackDescription};

    use crate::track::Roof;

    use super::*;

    /// A car at the origin, heading along `+x`, which the world maps to `+x` on the ground.
    fn scene() -> (Vec3, Vec3, Vec3) {
        (Vec3::ZERO, Vec3::X, Vec3::NEG_Z)
    }

    #[test]
    fn every_shot_stands_clear_of_the_car_and_off_the_ground() {
        let (car, forward, left) = scene();
        for shot in SHOTS {
            for elapsed in [0.0, SHOT_SECONDS as f32] {
                let eye = shot.eye(car, forward, left, elapsed);
                let distance = eye.distance(car);
                assert!((4.0..60.0).contains(&distance), "{shot:?}: {distance} m");
                assert!(eye.y > 0.8, "{shot:?}: {} m up", eye.y);
            }
        }
    }

    #[test]
    fn shots_look_at_the_car_from_different_sides() {
        let (car, forward, left) = scene();
        let eyes: Vec<Vec3> = SHOTS
            .iter()
            .map(|shot| shot.eye(car, forward, left, 0.0))
            .collect();
        // Behind, beside on either side, and ahead: no two shots stand in the same place.
        for (index, eye) in eyes.iter().enumerate() {
            for other in &eyes[index + 1..] {
                assert!(eye.distance(*other) > 2.0, "{eye} and {other}");
            }
        }
        // One shot at least looks back at the car from in front of it.
        assert!(eyes.iter().any(|eye| (*eye - car).dot(forward) > 5.0));
        // And one from each side.
        assert!(eyes.iter().any(|eye| (*eye - car).dot(left) > 3.0));
        assert!(eyes.iter().any(|eye| (*eye - car).dot(left) < -3.0));
    }

    #[test]
    fn a_shot_that_stands_still_is_the_one_the_car_drives_past() {
        let (car, forward, left) = scene();
        let stand = Shot::TrackSide { left: false }.eye(car, forward, left, 0.0);
        // It waits well down the road, so the car comes to it before going away.
        assert!((stand - car).dot(forward) > 30.0);
    }

    /// A banked oval, as tight as the drift circuit's hairpins: a shot placed by dead reckoning
    /// alone would end up through a wall here.
    fn oval() -> Track {
        oval_through(Vec::new())
    }

    /// [`oval`], climbing and diving through the heights of `elevation`.
    fn oval_through(elevation: Vec<Elevation>) -> Track {
        let turn = Segment::Turn {
            angle: 180.0,
            radius: 20.0,
            transition: 10.0,
            banking: 20.0,
        };
        Track::build(&TrackDescription {
            name: "Oval".into(),
            width: 16.0,
            segments: vec![
                Segment::Straight { length: 30.0 },
                turn,
                Segment::Straight { length: 60.0 },
                turn,
                Segment::Straight { length: 30.0 },
            ],
            elevation,
            widths: Vec::new(),
            narrows: Vec::new(),
            scenery: Vec::new(),
            pads: Vec::new(),
            gaps: Vec::new(),
            checkpoints: Vec::new(),
            breaches: Vec::new(),
            theme: Default::default(),
        })
        .unwrap()
    }

    #[test]
    fn along_the_road_climbs_with_it() {
        let forward = along_the_road(0.0, 0.25);
        // A quarter of a meter up for every meter along `+x`, the world direction of heading 0.
        assert!((forward.y / forward.x - 0.25).abs() < 1e-5, "{forward}");
        assert!(forward.z.abs() < 1e-6 && (forward.length() - 1.0).abs() < 1e-5);
    }

    /// A shot worked out from the car alone can end up under a road that climbs toward it: it is
    /// lifted back over the road, and a shot already over it is left where it is.
    #[test]
    fn no_shot_goes_under_the_road() {
        let track = oval_through(vec![
            Elevation {
                at: 0.0,
                height: 0.0,
            },
            Elevation {
                at: 100.0,
                height: 15.0,
            },
        ]);
        let point = track.point_at(60.0);
        let road = track.height_beside(&point, 0.0);
        assert!(road > 5.0, "{road} m up");

        let ground = Ground {
            track: Some(&track),
            roofs: None,
            road: None,
        };
        let under = world::position(point.position, road - 2.0);
        let lifted = ground.frame(under);
        assert!(
            (lifted.y - (road + ROAD_CLEARANCE)).abs() < 0.05,
            "{lifted}"
        );
        let over = world::position(point.position, road + 4.0);
        assert_eq!(ground.frame(over), over);
    }

    /// Under a tunnel, a shot from high up is brought down under the roof, and only there: past the
    /// mouth, or out beside the walls, it stays where it is.
    #[test]
    fn no_shot_goes_through_a_tunnel_roof() {
        let track = oval();
        let roofs = Roofs(vec![Roof {
            at: 20.0,
            length: 40.0,
            clearance: 9.0,
        }]);
        let ground = Ground {
            track: Some(&track),
            roofs: Some(&roofs),
            road: None,
        };
        let high = |at: f32, lateral: f32| {
            let point = track.point_at(at);
            world::position(
                point.position + point.direction.perp() * lateral,
                track.height_beside(&point, lateral) + 12.0,
            )
        };
        let inside = ground.frame(high(40.0, 0.0));
        let road = track.height_beside(&track.point_at(40.0), 0.0);
        assert!(
            (inside.y - (road + 9.0 - ROOF_CLEARANCE)).abs() < 0.05,
            "{inside}"
        );
        for outside in [high(80.0, 0.0), high(40.0, track.half_width() + 5.0)] {
            assert_eq!(ground.frame(outside), outside);
        }
    }

    /// A car `lateral` meters from the centerline, `at` meters along the lap.
    fn car_on_track(track: &Track, at: f32, lateral: f32) -> Car {
        let point = track.point_at(at);
        let mut car = Car::new(
            point.position + point.direction.perp() * lateral,
            point.direction.to_angle(),
        );
        car.velocity = point.direction * 40.0;
        car
    }

    /// The lateral offset of a world position from the centerline, positive on the left.
    fn lateral_of(track: &Track, position: Vec3) -> f32 {
        track.project(Vec2::new(position.x, -position.z)).lateral
    }

    #[test]
    fn the_camera_on_a_post_stands_on_the_wall_and_down_the_road() {
        let track = oval();
        // In a turn, where dead reckoning would put the post through the outer wall.
        let car = car_on_track(&track, 45.0, 0.0);
        for left in [true, false] {
            let stand = track_side(&track, &car, left);
            let lateral = lateral_of(&track, stand);
            // On the wall, short of where the buildings of a circuit stand.
            let wall = lateral.abs() - track.half_width();
            assert!((0.0..=WALL_THICKNESS).contains(&wall), "{wall} m out");
            assert_eq!(lateral.signum(), if left { 1.0 } else { -1.0 });
            // High enough to look over a wall, and far enough down the road to be driven past.
            assert!(stand.y > 5.0, "{} m up", stand.y);
            let ahead = track.project(Vec2::new(stand.x, -stand.z)).distance;
            let along = (ahead - 45.0).rem_euclid(track.length());
            assert!((30.0..60.0).contains(&along), "{along} m down the road");
        }
    }

    #[test]
    fn the_camera_beside_the_car_stays_over_the_road() {
        let track = oval();
        let room = track.half_width() - BESIDE_EDGE;
        // Including a car hugging either wall, where a fixed offset would leave the road.
        for lateral in [0.0, room, -room] {
            let car = car_on_track(&track, 45.0, lateral);
            for left in [true, false] {
                let eye = beside_over_the_road(&track, &car, left, 0.0);
                let beside = lateral_of(&track, eye);
                assert!(beside.abs() <= room + 0.1, "{beside} m from the centerline");
                assert!(
                    (beside - lateral).abs() > 2.0,
                    "{beside} m, right on the car at {lateral} m"
                );
            }
        }
    }
}

/// How close to the camera another car may come before it is not drawn, in meters: nearer, it
/// fills the picture from inside (since v1.0.0-rc4: the short film showed a car swept across the
/// lens, and a wheel the size of the screen).
const LENS_CLEARANCE: f32 = 4.5;

/// Hides every car but the one followed while it is within [`LENS_CLEARANCE`] of the camera,
/// whichever camera that is: the chase camera behind a car overtaking, a spectator's orbit.
fn hide_cars_at_the_lens(
    view: Res<RaceView>,
    cameras: Query<&Transform, With<MainCamera>>,
    mut cars: Query<(&crate::race::CarVisual, &Transform, &mut Visibility), Without<MainCamera>>,
) {
    let Ok(camera) = cameras.single() else {
        return;
    };
    let followed = view.followed.map(|(id, _)| id);
    for (visual, place, mut visibility) in &mut cars {
        let near = Some(visual.0) != followed
            && place.translation.distance(camera.translation) < LENS_CLEARANCE;
        visibility.set_if_neq(if near {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}
