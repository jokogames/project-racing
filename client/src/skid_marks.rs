//! Drift marks: the dark lines a car's rear wheels leave on the road while it drifts, which stay
//! there until the next race (since v1.0.0-rc.24, the user's word on 2026-11-30: "les voitures
//! laissent maintenant des traces de drift sur la route, visibles des autres joueurs et restant
//! toute la race").
//!
//! Every client lays them for every car it draws, from what the snapshots already say -- where the
//! car is, where its body points, whether it drifts -- so every player sees everyone's marks without
//! anything new on the wire. They are laid under the body as it is drawn, swung about its front
//! (`race::swing_offset`), so a drift's tail swinging out draws its arc wider than the nose's line,
//! as tyres would. Nothing is laid in the air or over a gap.
//!
//! Since v1.0.0-rc.54 the marks are the one thing a car leaves behind (the neon trail is gone, the
//! user's word "On simplifie les perks : on enlève les trails. Les marks au sol doivent être plus
//! customizables"): besides their color, a style ([`MARK_STYLES`]: two lines, wide bands, dashes or
//! twin lines under each wheel) and a glow ([`MARK_GLOWS`]: none, soft, or bright enough to bloom).
//!
//! A car's marks go in chunks of at most [`CHUNK_QUADS`] quads: only the newest is built again as
//! it grows, the older ones staying as they are, so a whole race of drifting costs a mesh rebuild
//! of a few hundred quads at most a frame.

use std::collections::HashMap;

use bevy::color::LinearRgba;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use project_racing_protocol::{
    CAR_MARK_COLORS, CAR_MARK_GLOWS, CAR_MARK_STYLES, CarId, CarLook, LobbyPhase,
};
use project_racing_sim::car::Car;

use crate::geometry::Geometry;
use crate::lobby::CurrentLobby;
use crate::race::{RaceUpdate, RaceView};
use crate::screen::Screen;
use crate::track::CurrentTrack;
use crate::world;

/// Where the rear wheels touch the road, from the middle of the drawn body: meters back, and out
/// to each side.
const REAR: f32 = -1.4;
const WHEEL_OUT: f32 = 1.15;
/// How wide a mark is, and how far apart its points are laid, in meters.
const WIDTH: f32 = 0.34;
const SPACING: f32 = 1.2;
/// How high over the road the marks are laid.
const LIFT: f32 = 0.035;
/// How much of the road a mark covers: its color over the road's at this share.
const DARKNESS: f32 = 0.6;
/// A neon mark's color, against the neon itself: tyre marks glowing faintly, not lines of light.
const NEON_SHARE: f32 = 0.35;
/// Quads in a chunk before the next one is started.
const CHUNK_QUADS: usize = 256;

pub struct SkidMarksPlugin;

impl Plugin for SkidMarksPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Laying>()
            .add_systems(Startup, create_material)
            .add_systems(OnExit(Screen::Lobby), forget_marks)
            .add_systems(
                Update,
                lay_marks.after(RaceUpdate).run_if(in_state(Screen::Lobby)),
            );
    }
}

/// The drift marks' styles by their number on the wire, with their names.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MarkStyle {
    /// A line under each wheel, as tyres leave.
    Lines,
    /// One band twice as wide under each wheel.
    Bands,
    /// Lines broken into dashes.
    Dashes,
    /// Two thin lines under each wheel.
    Twin,
}

pub const MARK_STYLES: [(&str, MarkStyle); CAR_MARK_STYLES as usize] = [
    ("LINES", MarkStyle::Lines),
    ("BANDS", MarkStyle::Bands),
    ("DASHES", MarkStyle::Dashes),
    ("TWIN", MarkStyle::Twin),
];

/// The drift marks' glows by their number on the wire: their names, and how much brighter than a
/// plain mark their neon is drawn (past about 2 it blooms).
pub const MARK_GLOWS: [(&str, f32); CAR_MARK_GLOWS as usize] =
    [("NONE", 1.0), ("SOFT", 2.2), ("BRIGHT", 5.0)];

/// A look's marks, as they are drawn: the color with its glow, and the style.
pub fn mark_look(look: CarLook) -> (LinearRgba, MarkStyle) {
    let look = look.checked();
    let (_, color) = mark_color(look.mark_color);
    let glow = MARK_GLOWS[usize::from(look.mark_glow)].1;
    (color * glow, MARK_STYLES[usize::from(look.mark_style)].1)
}

/// A drift marks' color by its number on the wire, with its name: black rubber, then the
/// twelve neons of the cars (`car_model::NEONS`), dimmed.
pub fn mark_color(index: u8) -> (&'static str, LinearRgba) {
    let index = index % CAR_MARK_COLORS;
    if index == 0 {
        return ("RUBBER", LinearRgba::BLACK);
    }
    let (name, neon) = crate::car_model::NEONS[usize::from(index - 1)];
    (name, neon * NEON_SHARE)
}

/// What every mark is drawn with: unlit, blended over the road, its color the vertices'.
#[derive(Resource)]
pub struct SkidMaterial(pub Handle<StandardMaterial>);

fn create_material(mut commands: Commands, mut materials: ResMut<Assets<StandardMaterial>>) {
    commands.insert_resource(SkidMaterial(materials.add(material())));
}

/// The marks' material, also made by the loading screen (`warm_up.rs`).
pub fn material() -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgba(1.0, 1.0, 1.0, DARKNESS),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        ..default()
    }
}

/// A piece of a car's marks, drawn as one mesh.
#[derive(Component)]
struct MarkChunk {
    car: CarId,
    color: LinearRgba,
    style: MarkStyle,
    quads: Vec<[Vec3; 4]>,
    mesh: Handle<Mesh>,
}

/// Where each car's wheels last laid a point, while it drifts on the road; and which race the
/// marks belong to.
#[derive(Resource, Default)]
struct Laying {
    last: HashMap<CarId, [Vec3; 2]>,
    /// Counts each car's laid steps, so dashes alternate.
    steps: HashMap<CarId, u32>,
    race: Option<u32>,
}

fn forget_marks(
    mut commands: Commands,
    mut laying: ResMut<Laying>,
    mut meshes: ResMut<Assets<Mesh>>,
    chunks: Query<(Entity, &MarkChunk)>,
) {
    for (entity, chunk) in &chunks {
        meshes.remove(&chunk.mesh);
        commands.entity(entity).despawn();
    }
    *laying = Laying::default();
}

/// Where a car's rear wheels touch the road, as its body is drawn, in the plane.
fn rear_wheels(car: &Car) -> [Vec2; 2] {
    let heading = Vec2::from_angle(car.body_heading());
    let middle = car.position + crate::race::swing_offset(car) + heading * REAR;
    let out = heading.perp() * WHEEL_OUT;
    [middle + out, middle - out]
}

/// The quad of a mark from `from` to `to`, [`WIDTH`] across.
#[cfg(test)]
fn mark_quad(from: Vec3, to: Vec3) -> Option<[Vec3; 4]> {
    band(from, to, WIDTH, 0.0)
}

/// A quad `width` across from `from` to `to`, moved `out` meters sideways.
fn band(from: Vec3, to: Vec3, width: f32, out: f32) -> Option<[Vec3; 4]> {
    let along = to - from;
    let side = Vec3::new(-along.z, 0.0, along.x).try_normalize()?;
    let (from, to) = (from + side * out, to + side * out);
    let across = side * (width * 0.5);
    Some([from - across, from + across, to + across, to - across])
}

/// What one wheel lays from `from` to `to` in `style`, at its `step`-th step.
fn style_quads(style: MarkStyle, from: Vec3, to: Vec3, step: u32) -> Vec<[Vec3; 4]> {
    match style {
        MarkStyle::Lines => band(from, to, WIDTH, 0.0).into_iter().collect(),
        MarkStyle::Bands => band(from, to, WIDTH * 2.0, 0.0).into_iter().collect(),
        MarkStyle::Dashes => {
            if step % 2 == 0 {
                band(from, to, WIDTH, 0.0).into_iter().collect()
            } else {
                Vec::new()
            }
        }
        MarkStyle::Twin => [-1.0, 1.0]
            .into_iter()
            .filter_map(|side| band(from, to, WIDTH * 0.4, side * WIDTH * 0.6))
            .collect(),
    }
}

#[allow(clippy::too_many_arguments)]
fn lay_marks(
    mut commands: Commands,
    view: Res<RaceView>,
    track: Option<Res<CurrentTrack>>,
    current: Res<CurrentLobby>,
    material: Res<SkidMaterial>,
    mut laying: ResMut<Laying>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut chunks: Query<(Entity, &mut MarkChunk)>,
) {
    let Some(track) = track else {
        return;
    };
    // A new race starts on a clean road.
    let race = current.0.as_ref().and_then(|membership| {
        membership
            .state
            .as_ref()
            .and_then(|state| match state.phase {
                LobbyPhase::Racing { start_tick } => Some(start_tick),
                _ => None,
            })
    });
    if race.is_some() && race != laying.race {
        for (entity, chunk) in &chunks {
            meshes.remove(&chunk.mesh);
            commands.entity(entity).despawn();
        }
        laying.last.clear();
        laying.race = race;
        return;
    }

    let look_of = |id: CarId| {
        let look = current
            .0
            .as_ref()
            .and_then(|membership| membership.player(id))
            .map_or(CarLook::default(), |player| player.look.checked());
        mark_look(look)
    };
    let mut changed: HashMap<CarId, Vec<[Vec3; 4]>> = HashMap::new();
    for snapshot in &view.cars {
        let car = &snapshot.car;
        let wheels = rear_wheels(car).map(|wheel| {
            let projection = track.0.project_near(wheel, car.road);
            let on_road = track.0.over_road(&projection);
            let height = track.0.surface_at(&projection).height + LIFT;
            (world::position(wheel, height), on_road)
        });
        let laying_now =
            car.is_drifting() && car.altitude <= 0.05 && wheels.iter().all(|(_, on_road)| *on_road);
        if !laying_now {
            laying.last.remove(&snapshot.id);
            continue;
        }
        let points = wheels.map(|(at, _)| at);
        match laying.last.get(&snapshot.id).copied() {
            None => {
                laying.last.insert(snapshot.id, points);
            }
            Some(last) if last[0].distance(points[0]) >= SPACING => {
                // Brought back to a checkpoint mid-drift: no line across the circuit.
                if last[0].distance(points[0]) < SPACING * 8.0 {
                    let style = look_of(snapshot.id).1;
                    let step = laying.steps.entry(snapshot.id).or_default();
                    *step = step.wrapping_add(1);
                    let step = *step;
                    let quads = changed.entry(snapshot.id).or_default();
                    for (from, to) in last.into_iter().zip(points) {
                        quads.extend(style_quads(style, from, to, step));
                    }
                }
                laying.last.insert(snapshot.id, points);
            }
            Some(_) => {}
        }
    }

    for (car, quads) in changed {
        if quads.is_empty() {
            continue;
        }
        let (color, style) = look_of(car);
        // A car that changed its look in the garage between two races starts a new chunk.
        let open = chunks.iter_mut().find(|(_, chunk)| {
            chunk.car == car
                && chunk.color == color
                && chunk.style == style
                && chunk.quads.len() < CHUNK_QUADS
        });
        match open {
            Some((_, mut chunk)) => {
                chunk.quads.extend(quads);
                if let Some(mut mesh) = meshes.get_mut(&chunk.mesh) {
                    *mesh = geometry(&chunk.quads, color).into_mesh();
                }
            }
            None => {
                let mesh = meshes.add(geometry(&quads, color).into_mesh());
                commands.spawn((
                    MarkChunk {
                        car,
                        color,
                        style,
                        quads,
                        mesh: mesh.clone(),
                    },
                    Mesh3d(mesh),
                    MeshMaterial3d(material.0.clone()),
                    Transform::default(),
                    Visibility::default(),
                    NotShadowCaster,
                ));
            }
        }
    }
}

/// The curve the garage sweeps a drift out on behind its turning car, from the far end to just
/// behind the tail, in the car's own coordinates.
fn preview_points() -> Vec<Vec3> {
    let count = 20;
    (0..count)
        .map(|index| {
            let share = index as f32 / (count - 1) as f32;
            let back = 1.9 + 9.0 * (1.0 - share);
            let swing = 1.6 * (1.0 - share) * (1.0 - share);
            Vec3::new(-back + 0.5, LIFT, swing)
        })
        .collect()
}

/// Drift marks as the garage draws them under its turning car, in `style`: under each rear wheel
/// along [`preview_points`].
pub fn preview_quads(style: MarkStyle) -> Vec<[Vec3; 4]> {
    let points = preview_points();
    let mut quads = Vec::new();
    for (step, pair) in points.windows(2).enumerate() {
        for side in [-1.0, 1.0] {
            let at = |point: Vec3| point + Vec3::Z * (side * WHEEL_OUT);
            quads.extend(style_quads(style, at(pair[0]), at(pair[1]), step as u32));
        }
    }
    quads
}

/// The marks' triangles, in `color`.
pub fn geometry(quads: &[[Vec3; 4]], color: LinearRgba) -> Geometry {
    let mut geometry = Geometry::default();
    for quad in quads {
        geometry.quad_facing_up(*quad, Color::LinearRgba(color));
    }
    geometry
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rubber_first_then_every_neon_dimmed() {
        assert_eq!(mark_color(0), ("RUBBER", LinearRgba::BLACK));
        for index in 1..CAR_MARK_COLORS {
            let (name, color) = mark_color(index);
            assert_eq!(name, crate::car_model::NEONS[usize::from(index - 1)].0);
            assert!(
                color.red.max(color.green).max(color.blue) < 1.2,
                "{name} glows"
            );
        }
    }

    /// Every style lays something, the dashes every other step only.
    #[test]
    fn every_style_lays_its_marks() {
        let (from, to) = (Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0));
        for (name, style) in MARK_STYLES {
            assert!(!style_quads(style, from, to, 0).is_empty(), "{name}");
        }
        assert!(style_quads(MarkStyle::Dashes, from, to, 1).is_empty());
        assert_eq!(style_quads(MarkStyle::Twin, from, to, 1).len(), 2);
        assert!(MARK_GLOWS.windows(2).all(|pair| pair[0].1 < pair[1].1));
    }

    #[test]
    fn a_mark_is_as_wide_as_said_and_runs_from_point_to_point() {
        let quad = mark_quad(Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0)).unwrap();
        assert!((quad[0].distance(quad[1]) - WIDTH).abs() < 1e-5);
        assert!((quad[1].distance(quad[2]) - 2.0).abs() < 1e-5);
        assert!(mark_quad(Vec3::ONE, Vec3::ONE).is_none());
    }

    #[test]
    fn the_wheels_sit_behind_the_body_on_either_side() {
        let car = Car::default();
        let [left, right] = rear_wheels(&car);
        let heading = Vec2::from_angle(car.body_heading());
        assert!((left - car.position).dot(heading) < 0.0);
        assert!((left.distance(right) - 2.0 * WHEEL_OUT).abs() < 1e-4);
    }
}
