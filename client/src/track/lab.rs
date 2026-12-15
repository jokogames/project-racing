//! The test hall: the world of a circuit whose theme is `Theme::Lab` (since v1.0.0-rc.59, the
//! user's word: "Un peu portal, un peu une pure belle zone de test, textures de test").
//!
//! A bright hall of pale panels closed over the circuit, its floor and its road gridded by the
//! meter, so speed, distance and the height of a hop can be read off the ground. One color per use:
//! orange for what holds a car in, white for measures, gray for everything else. Nothing is read
//! from the file's scenery: the hall is worked out from the road alone, so any circuit can be put
//! in it by naming the theme.

use std::f32::consts::FRAC_PI_4;

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use project_racing_sim::track::Track;

use super::{
    MARKING, MARKING_HEIGHT, SLAB, WALL_HEIGHT, WALL_THICKNESS, beside, girders, markings, on_road,
    road, start_line, underside, walls,
};
use crate::dice::Dice;
use crate::geometry::{Frame, Geometry};
use crate::world;

const ROAD: Color = Color::srgb(0.42, 0.435, 0.46);
const FLOOR: Color = Color::srgb(0.5, 0.515, 0.54);
const PANEL: Color = Color::srgb(0.83, 0.845, 0.86);
const CONCRETE: Color = Color::srgb(0.6, 0.61, 0.62);
const DARK: Color = Color::srgb(0.16, 0.17, 0.19);
const ORANGE: Color = Color::srgb(0.95, 0.42, 0.06);
const WHITE: Color = Color::srgb(0.93, 0.94, 0.95);
/// What glows: the ceiling's lamps and the windows of the observation rooms.
const LAMP: Color = Color::srgb(0.97, 0.985, 1.0);
const WINDOW: Color = Color::srgb(0.62, 0.86, 0.97);

/// How many meters a texture's tile covers.
const TILE: f32 = 8.0;
/// How far the hall's walls stand from the road's edge, how far under the road its floor lies and
/// how high over it its ceiling hangs.
const MARGIN: f32 = 60.0;
const DEPTH: f32 = 8.0;
const CLEARANCE: f32 = 72.0;
/// The side of one of the hall's wall panels.
const CELL: f32 = 16.0;
/// The gantries: how far apart along the lap, and how high over the road.
const GANTRY_EVERY: f32 = 250.0;
const GANTRY_HEIGHT: f32 = 17.0;

/// Builds the circuit and the hall around it, every entity marked with `marker`, and answers how
/// many triangles that took.
pub(super) fn spawn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    track: &Track,
    marker: impl Component + Clone,
) -> usize {
    let hall = build(track);
    let triangles = [
        &hall.gridded,
        &hall.ground,
        &hall.panels,
        &hall.plain,
        &hall.neon,
    ]
    .iter()
    .map(|part| part.triangles())
    .sum();
    let grid = materials.add(matte(Some(images.add(grid_texture()))));
    let panel = materials.add(matte(Some(images.add(panel_texture()))));
    let plain = materials.add(matte(None));
    let neon = materials.add(StandardMaterial {
        unlit: true,
        ..default()
    });
    commands.spawn((
        marker.clone(),
        Mesh3d(meshes.add(hall.gridded.into_tiled_mesh(TILE))),
        MeshMaterial3d(grid.clone()),
    ));
    commands.spawn((
        marker.clone(),
        Mesh3d(meshes.add(hall.plain.into_mesh())),
        MeshMaterial3d(plain),
    ));
    // The hall itself casts no shadow: the light comes from above its ceiling.
    commands.spawn((
        marker.clone(),
        Mesh3d(meshes.add(hall.ground.into_tiled_mesh(TILE))),
        MeshMaterial3d(grid),
        NotShadowCaster,
    ));
    commands.spawn((
        marker.clone(),
        Mesh3d(meshes.add(hall.panels.into_tiled_mesh(TILE))),
        MeshMaterial3d(panel),
        NotShadowCaster,
    ));
    commands.spawn((
        marker,
        Mesh3d(meshes.add(hall.neon.into_mesh())),
        MeshMaterial3d(neon),
        NotShadowCaster,
    ));
    triangles
}

/// A painted surface of the hall, under `texture` if it has one.
fn matte(texture: Option<Handle<Image>>) -> StandardMaterial {
    StandardMaterial {
        base_color_texture: texture,
        perceptual_roughness: 0.85,
        reflectance: 0.25,
        ..default()
    }
}

/// A square of gridded ground, so the loading screen makes the pipelines of textured surfaces
/// before a race needs them (see `warm_up.rs`).
pub fn sample(
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> (Handle<Mesh>, Handle<StandardMaterial>) {
    let mut square = Geometry::default();
    square.quad_facing_up(
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, z)| Vec3::new(x, 0.1, z)),
        ROAD,
    );
    (
        meshes.add(square.into_tiled_mesh(TILE)),
        materials.add(matte(Some(images.add(grid_texture())))),
    )
}

/// The hall split by material: gridded solids that cast shadows, the gridded floor, the panels of
/// the walls and the ceiling, plain painted surfaces, and what glows.
#[derive(Default)]
struct Hall {
    gridded: Geometry,
    ground: Geometry,
    panels: Geometry,
    plain: Geometry,
    neon: Geometry,
}

fn build(track: &Track) -> Hall {
    let mut hall = Hall::default();
    // Light added to a bright road would not show: what throws it goes nowhere.
    let mut glow = Geometry::default();
    road(&mut hall.gridded, track, ROAD);
    underside(&mut hall.plain, track);
    walls(&mut hall.plain, &mut hall.neon, track, |distance| {
        let striped = (distance / CELL) as usize % 4 == 3;
        (false, if striped { WHITE } else { ORANGE })
    });
    start_line(&mut hall.plain, track);
    markings::edge_lines(&mut hall.plain, track);
    markings::grid_boxes(&mut hall.plain, track);
    markings::pads(&mut hall.neon, &mut glow, track);
    markings::gap_lips(&mut hall.plain, &mut hall.neon, &mut glow, track);
    markings::checkpoints(&mut hall.neon, &mut glow, track);
    girders::girders(&mut hall.plain, &mut hall.neon, track);
    measures(&mut hall.plain, track);
    gantries(&mut hall, track);

    let room = Room::around(track);
    pillars(&mut hall.gridded, track, &room);
    shell(&mut hall, &room);
    blocks(&mut hall.gridded, track, &room);
    hall
}

/// The inside of the hall, in world coordinates.
struct Room {
    min: Vec3,
    max: Vec3,
}

impl Room {
    fn around(track: &Track) -> Self {
        let (mut min, mut max) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for point in track.points() {
            let reach = Vec3::new(point.half_width, 0.0, point.half_width);
            let at = world::position(point.position, point.height);
            min = min.min(at - reach);
            max = max.max(at + reach);
        }
        // Whole panels, so none is cut at a corner.
        let down = |v: f32| ((v - MARGIN) / CELL).floor() * CELL;
        let up = |v: f32| ((v + MARGIN) / CELL).ceil() * CELL;
        let floor = min.y - DEPTH;
        let height = ((max.y + CLEARANCE - floor) / CELL).ceil() * CELL;
        Self {
            min: Vec3::new(down(min.x), floor, down(min.z)),
            max: Vec3::new(up(max.x), floor + height, up(max.z)),
        }
    }
}

/// Floor, walls and ceiling.
fn shell(hall: &mut Hall, room: &Room) {
    let (min, max) = (room.min, room.max);
    let level = |y: f32| {
        [
            Vec3::new(min.x, y, min.z),
            Vec3::new(max.x, y, min.z),
            Vec3::new(max.x, y, max.z),
            Vec3::new(min.x, y, max.z),
        ]
    };
    hall.ground.quad(level(min.y), Vec3::Y, FLOOR);
    hall.panels.quad(level(max.y), Vec3::NEG_Y, CONCRETE);
    // Rows of lamps the length of the ceiling.
    let rows = ((max.z - min.z) / 64.0).floor().max(1.0);
    for row in 0..rows as usize {
        let z = min.z + (row as f32 + 0.5) * (max.z - min.z) / rows;
        let mut x = min.x + 12.0;
        while x + 24.0 < max.x {
            hall.neon.quad(
                [
                    (x, z - 2.0),
                    (x + 24.0, z - 2.0),
                    (x + 24.0, z + 2.0),
                    (x, z + 2.0),
                ]
                .map(|(x, z)| Vec3::new(x, max.y - 0.3, z)),
                Vec3::NEG_Y,
                LAMP,
            );
            x += 40.0;
        }
    }
    // The four walls, each in a frame whose x runs along it and whose z points into the hall.
    let middle = (min + max) / 2.0;
    let (wide, deep) = (max.x - min.x, max.z - min.z);
    let at = |x: f32, z: f32| Vec3::new(x, min.y, z);
    let mut dice = Dice::new(0x1AB);
    for (name, origin, along, inward, length) in [
        ("A", at(middle.x, min.z), Vec3::X, Vec3::Z, wide),
        ("B", at(middle.x, max.z), Vec3::NEG_X, Vec3::NEG_Z, wide),
        ("T", at(min.x, middle.z), Vec3::NEG_Z, Vec3::X, deep),
        ("S", at(max.x, middle.z), Vec3::Z, Vec3::NEG_X, deep),
    ] {
        let frame = Frame::new(origin, along, inward);
        wall(hall, &frame, length, max.y - min.y, &mut dice);
        // A sign the height of a house, every quarter of a kilometer.
        let count = (length / 256.0).ceil().max(1.0) as usize;
        let to_the_right = Vec3::Y.cross(inward).dot(along).signum();
        for sign in 0..count {
            let x = (sign as f32 + 0.5 - count as f32 / 2.0) * length / count as f32;
            write(
                &mut hall.plain,
                &format!("{name}{}", sign + 1),
                Vec2::new(26.0, 30.0),
                |p| frame.point(Vec3::new(x + to_the_right * p.x, 14.0 + p.y, 4.3)),
                inward,
                DARK,
            );
        }
    }
}

/// One wall of `length` by `height`: panels, some pushed out of line, a dark plinth, an orange
/// line, and the windows of rooms someone may be watching from.
fn wall(hall: &mut Hall, frame: &Frame, length: f32, height: f32, dice: &mut Dice) {
    let columns = (length / CELL).round() as usize;
    let rows = (height / CELL).round() as usize;
    let out = frame.point(Vec3::Z) - frame.point(Vec3::ZERO);
    for column in 0..columns {
        let x = column as f32 * CELL - length / 2.0;
        for row in 0..rows {
            let y = row as f32 * CELL;
            let flat = |z: f32| {
                [(0.0, 0.0), (CELL, 0.0), (CELL, CELL), (0.0, CELL)]
                    .map(|(dx, dy)| frame.point(Vec3::new(x + dx, y + dy, z)))
            };
            if row == 3 && column % 12 == 5 {
                hall.neon.quad(flat(0.5), out, WINDOW);
                for edge in [0.0, CELL / 2.0, CELL] {
                    hall.plain.block(
                        frame,
                        Vec3::new(x + edge - 0.3, y, 0.0),
                        Vec3::new(x + edge + 0.3, y + CELL, 2.0),
                        DARK,
                    );
                }
                for edge in [0.0, CELL] {
                    hall.plain.block(
                        frame,
                        Vec3::new(x - 0.3, y + edge - 0.4, 0.0),
                        Vec3::new(x + CELL + 0.3, y + edge + 0.4, 3.0),
                        DARK,
                    );
                }
                continue;
            }
            let pushed = dice.below(7) == 0;
            let shade = PANEL.to_srgba() * dice.range(0.9, 1.0);
            let color = Color::srgb(shade.red, shade.green, shade.blue);
            if pushed {
                hall.panels.block(
                    frame,
                    Vec3::new(x, y, -0.1),
                    Vec3::new(x + CELL, y + CELL, dice.range(1.0, 4.0)),
                    color,
                );
            } else {
                hall.panels.quad(flat(0.0), out, color);
            }
        }
    }
    let half = length / 2.0;
    for (low, high, depth, color) in [(0.0, 6.0, 4.2, DARK), (6.0, 7.2, 4.4, ORANGE)] {
        hall.plain.block(
            frame,
            Vec3::new(-half, low, 0.0),
            Vec3::new(half, high, depth),
            color,
        );
    }
}

/// What holds the road up: pairs of square pillars from the hall's floor.
fn pillars(gridded: &mut Geometry, track: &Track, room: &Room) {
    const EVERY: f32 = 40.0;
    for index in 0..(track.length() / EVERY) as usize {
        let point = track.point_at(index as f32 * EVERY);
        for side in [-0.6, 0.6] {
            let lateral = side * point.half_width;
            let top = track.height_beside(&point, lateral) - SLAB + 0.1;
            let frame = Frame::new(
                world::position(beside(point, lateral), room.min.y),
                world::direction(point.direction),
                world::direction(point.direction.perp()),
            );
            gridded.block(
                &frame,
                Vec3::new(-2.0, 0.0, -2.0),
                Vec3::new(2.0, top - room.min.y, 2.0),
                CONCRETE,
            );
        }
    }
}

/// Test blocks standing about the hall: cubes of 8 m, stacked, and ramps, one in five orange.
fn blocks(gridded: &mut Geometry, track: &Track, room: &Room) {
    const SIDE: f32 = 8.0;
    let mut dice = Dice::new(0xB10C);
    let area = (room.max.x - room.min.x) * (room.max.z - room.min.z);
    let cell = |from: f32, to: f32, dice: &mut Dice| {
        (dice.range(from + 2.0 * SIDE, to - 2.0 * SIDE) / SIDE).round() * SIDE
    };
    let mut standing: Vec<Vec2> = Vec::new();
    for _ in 0..(area / 2500.0) as usize {
        let at = Vec2::new(
            cell(room.min.x, room.max.x, &mut dice),
            cell(room.min.z, room.max.z, &mut dice),
        );
        let clear_of_road = track.points().iter().all(|point| {
            let road = world::position(point.position, 0.0);
            Vec2::new(road.x, road.z).distance(at) > point.half_width + 16.0
        });
        if !clear_of_road || standing.iter().any(|other| other.distance(at) < 3.0 * SIDE) {
            continue;
        }
        standing.push(at);
        let color = if dice.below(5) == 0 { ORANGE } else { PANEL };
        let frame = Frame::new(Vec3::new(at.x, room.min.y, at.y), Vec3::X, Vec3::Z);
        if dice.below(4) == 0 {
            // A ramp: a wedge two cubes long.
            let corners = |near: f32, far: f32| {
                [
                    (-SIDE, near, -SIDE / 2.0),
                    (SIDE, far, -SIDE / 2.0),
                    (SIDE, far, SIDE / 2.0),
                    (-SIDE, near, SIDE / 2.0),
                ]
                .map(|(x, y, z)| frame.point(Vec3::new(x, y, z)))
            };
            gridded.solid(corners(0.0, 0.0), corners(0.1, SIDE), color, color);
            continue;
        }
        for level in 0..1 + dice.below(4) {
            // Each a little out of line with the one under it.
            let slip = if level == 0 { 0.0 } else { 1.5 };
            let (dx, dz) = (dice.range(-slip, slip), dice.range(-slip, slip));
            let low = level as f32 * SIDE;
            gridded.block(
                &frame,
                Vec3::new(dx - SIDE / 2.0, low, dz - SIDE / 2.0),
                Vec3::new(dx + SIDE / 2.0, low + SIDE, dz + SIDE / 2.0),
                color,
            );
        }
    }
}

/// The distances painted on the road: a tick at both edges every 10 m, a line across it every 50,
/// and either side of the middle, every 100, the number of meters since the line.
fn measures(plain: &mut Geometry, track: &Track) {
    let length = track.length();
    let painted = |distance: f32| !track.in_gap(distance) && distance < length - 4.0;
    for tick in 1..(length / 10.0) as usize {
        let distance = tick as f32 * 10.0;
        if !painted(distance) {
            continue;
        }
        let half = track.half_width_at(distance) - 1.0;
        if tick % 5 == 0 {
            stripe(plain, track, distance, (-half, half), 0.35);
        } else {
            stripe(plain, track, distance, (half - 5.0, half), 0.3);
            stripe(plain, track, distance, (-half, 5.0 - half), 0.3);
        }
    }
    for hundred in 1..(length / 100.0) as usize {
        let distance = hundred as f32 * 100.0;
        let point = track.point_at(distance);
        let half = point.half_width;
        // Flat digits would sink into a banked road.
        let banked = (track.height_beside(&point, half) - track.height_beside(&point, 0.0)).abs();
        if !painted(distance) || !painted(distance + 20.0) || banked > 0.05 {
            continue;
        }
        for middle in [-half / 2.0, half / 2.0] {
            write(
                plain,
                &format!("{}", hundred * 100),
                Vec2::new(9.0, 16.0),
                |p| {
                    let point = track.point_at(distance + 2.0 + p.y);
                    on_road(track, point, middle - p.x, MARKING_HEIGHT)
                },
                Vec3::Y,
                MARKING,
            );
        }
    }
}

/// A painted line `thick` meters along the road, across it between two distances from its middle,
/// cut in pieces so it follows a banked turn.
fn stripe(plain: &mut Geometry, track: &Track, distance: f32, across: (f32, f32), thick: f32) {
    let (from, to) = across;
    let pieces = ((to - from).abs() / 5.0).ceil().max(1.0);
    let (a, b) = (
        track.point_at(distance - thick / 2.0),
        track.point_at(distance + thick / 2.0),
    );
    for piece in 0..pieces as usize {
        let at = |piece: usize| from + (to - from) * piece as f32 / pieces;
        let (left, right) = (at(piece), at(piece + 1));
        plain.quad_facing_up(
            [(a, left), (a, right), (b, right), (b, left)]
                .map(|(point, lateral)| on_road(track, point, lateral, MARKING_HEIGHT)),
            MARKING,
        );
    }
}

/// Measuring gantries over the road, each with its distance on a board facing the cars.
fn gantries(hall: &mut Hall, track: &Track) {
    for index in 0..(track.length() / GANTRY_EVERY) as usize {
        let distance = index as f32 * GANTRY_EVERY;
        let point = track.point_at(distance);
        let reach = point.half_width + WALL_THICKNESS + 1.5;
        let edge = |side: f32| track.height_beside(&point, side * point.half_width);
        let (low, high) = (edge(-1.0).min(edge(1.0)), edge(-1.0).max(edge(1.0)));
        // x along the road, z to its left.
        let frame = Frame::new(
            world::position(point.position, high),
            world::direction(point.direction),
            world::direction(point.direction.perp()),
        );
        let beam = GANTRY_HEIGHT;
        for side in [-1.0f32, 1.0] {
            let post = side * reach;
            hall.plain.block(
                &frame,
                Vec3::new(-1.2, low - high - SLAB, post - 1.2),
                Vec3::new(1.2, beam + 3.0, post + 1.2),
                WHITE,
            );
            hall.plain.block(
                &frame,
                Vec3::new(-1.3, WALL_HEIGHT + 1.0, post - 1.3),
                Vec3::new(1.3, WALL_HEIGHT + 3.0, post + 1.3),
                ORANGE,
            );
        }
        hall.plain.block(
            &frame,
            Vec3::new(-0.9, beam, -reach),
            Vec3::new(0.9, beam + 3.0, reach),
            WHITE,
        );
        // Its lamp, under the beam.
        hall.neon.block(
            &frame,
            Vec3::new(-0.5, beam - 0.3, 2.0 - reach),
            Vec3::new(0.5, beam, reach - 2.0),
            LAMP,
        );
        let label = if index == 0 {
            "TEST 01".to_owned()
        } else {
            format!("{distance:.0} M")
        };
        let wide = label.len() as f32 * 2.0 + 3.0;
        hall.plain.block(
            &frame,
            Vec3::new(-1.6, beam - 1.5, -wide),
            Vec3::new(1.2, beam + 6.5, wide),
            DARK,
        );
        write(
            &mut hall.plain,
            &label,
            Vec2::new(4.0, 5.0),
            |p| frame.point(Vec3::new(-1.65, beam + p.y, -p.x)),
            world::direction(-point.direction),
            WHITE,
        );
    }
}

/// Writes `text` in strokes, centered on the origin of a plane whose `x` runs to the reader's right
/// and `y` up from the foot of the letters; `place` puts a point of it in the world, `facing` is
/// the way it looks, and `size` the room of a letter, its width and its height.
fn write(
    geometry: &mut Geometry,
    text: &str,
    size: Vec2,
    place: impl Fn(Vec2) -> Vec3,
    facing: Vec3,
    color: Color,
) {
    /// The strokes' half thickness, in shares of a letter's height.
    const HALF: f32 = 0.075;
    let count = text.chars().count() as f32;
    // A letter takes most of its room.
    let letter = Vec2::new(size.x * 0.72, size.y);
    let half = HALF * size.y.min(size.x * 1.4);
    for (index, character) in text.chars().enumerate() {
        let left = (index as f32 - count / 2.0) * size.x + (size.x - letter.x) / 2.0;
        for stroke in strokes(character) {
            // A round joint at every point, so no corner of a stroke sticks out.
            for (x, y) in *stroke {
                let at = Vec2::new(left, 0.0) + Vec2::new(*x, *y) * letter;
                let round = |index: usize| {
                    place(at + Vec2::from_angle((index as f32 + 0.5) * FRAC_PI_4) * half)
                };
                for corners in [[0, 1, 2, 3], [0, 3, 4, 7], [4, 5, 6, 7]] {
                    geometry.quad(corners.map(round), facing, color);
                }
            }
            for pair in stroke.windows(2) {
                let [from, to] = [pair[0], pair[1]]
                    .map(|(x, y)| Vec2::new(left, 0.0) + Vec2::new(x, y) * letter);
                let across = (to - from).normalize_or_zero().perp() * half;
                geometry.quad(
                    [from + across, to + across, to - across, from - across].map(&place),
                    facing,
                    color,
                );
            }
        }
    }
}

type Stroke = &'static [(f32, f32)];

const LOOP: Stroke = &[
    (0.25, 0.0),
    (0.75, 0.0),
    (1.0, 0.15),
    (1.0, 0.85),
    (0.75, 1.0),
    (0.25, 1.0),
    (0.0, 0.85),
    (0.0, 0.15),
    (0.25, 0.0),
];
const FIVE: Stroke = &[
    (1.0, 1.0),
    (0.0, 1.0),
    (0.0, 0.55),
    (0.75, 0.55),
    (1.0, 0.4),
    (1.0, 0.15),
    (0.75, 0.0),
    (0.25, 0.0),
    (0.0, 0.15),
];
const TWO: Stroke = &[
    (0.0, 0.85),
    (0.25, 1.0),
    (0.75, 1.0),
    (1.0, 0.85),
    (1.0, 0.6),
    (0.0, 0.0),
    (1.0, 0.0),
];
const THREE: Stroke = &[
    (0.0, 0.85),
    (0.25, 1.0),
    (0.75, 1.0),
    (1.0, 0.85),
    (1.0, 0.65),
    (0.75, 0.52),
    (1.0, 0.38),
    (1.0, 0.15),
    (0.75, 0.0),
    (0.25, 0.0),
    (0.0, 0.15),
];
const SIX: Stroke = &[
    (1.0, 0.85),
    (0.75, 1.0),
    (0.25, 1.0),
    (0.0, 0.85),
    (0.0, 0.15),
    (0.25, 0.0),
    (0.75, 0.0),
    (1.0, 0.15),
    (1.0, 0.4),
    (0.75, 0.55),
    (0.0, 0.55),
];
const NINE: Stroke = &[
    (0.0, 0.15),
    (0.25, 0.0),
    (0.75, 0.0),
    (1.0, 0.15),
    (1.0, 0.85),
    (0.75, 1.0),
    (0.25, 1.0),
    (0.0, 0.85),
    (0.0, 0.6),
    (0.25, 0.45),
    (1.0, 0.45),
];
const B: Stroke = &[
    (0.0, 0.0),
    (0.0, 1.0),
    (0.75, 1.0),
    (1.0, 0.85),
    (1.0, 0.65),
    (0.75, 0.52),
    (1.0, 0.38),
    (1.0, 0.15),
    (0.75, 0.0),
    (0.0, 0.0),
];
const M: Stroke = &[(0.0, 0.0), (0.0, 1.0), (0.5, 0.45), (1.0, 1.0), (1.0, 0.0)];

/// The strokes of the few characters the hall uses, in a box of 1 by 1; nothing for any other.
fn strokes(character: char) -> &'static [Stroke] {
    match character {
        '0' => &[LOOP],
        '1' => &[&[(0.15, 0.8), (0.5, 1.0), (0.5, 0.0)]],
        '2' => &[TWO],
        '3' => &[THREE, &[(0.35, 0.52), (0.75, 0.52)]],
        '4' => &[&[(0.75, 0.0), (0.75, 1.0), (0.0, 0.28), (1.0, 0.28)]],
        '5' | 'S' => &[FIVE],
        '6' => &[SIX],
        '7' => &[&[(0.0, 1.0), (1.0, 1.0), (0.35, 0.0)]],
        '8' => &[LOOP, &[(0.0, 0.5), (1.0, 0.5)]],
        '9' => &[NINE],
        'A' => &[
            &[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)],
            &[(0.2, 0.32), (0.8, 0.32)],
        ],
        'B' => &[B, &[(0.0, 0.52), (0.75, 0.52)]],
        'E' => &[
            &[(1.0, 1.0), (0.0, 1.0), (0.0, 0.0), (1.0, 0.0)],
            &[(0.0, 0.52), (0.8, 0.52)],
        ],
        'M' => &[M],
        'T' => &[&[(0.0, 1.0), (1.0, 1.0)], &[(0.5, 1.0), (0.5, 0.0)]],
        _ => &[],
    }
}

/// The test grid, pale, to be tinted: a square of 8 m with a line every meter, a stronger one every
/// 4 m, and a cross where those meet.
fn grid_texture() -> Image {
    picture(512, |u, v| {
        let (x, y) = (u * TILE, v * TILE);
        let off = |t: f32, step: f32| {
            let t = t.rem_euclid(step);
            t.min(step - t)
        };
        let fine = off(x, 1.0).min(off(y, 1.0)) < 0.018;
        let (cx, cy) = (off(x, 4.0), off(y, 4.0));
        // Every other square of 4 m a shade darker.
        let checked = ((x / 4.0) as i32 + (y / 4.0) as i32) % 2 == 0;
        if cx.max(cy) < 0.3 && cx.min(cy) < 0.05 {
            1.0
        } else if cx.min(cy) < 0.035 {
            0.62
        } else if fine {
            0.76
        } else if checked {
            0.88
        } else {
            0.94
        }
    })
}

/// The hall's panels, pale, to be tinted: plates of 4 m with a dark joint, a lit upper edge and a
/// bolt in each corner.
fn panel_texture() -> Image {
    picture(512, |u, v| {
        let (x, y) = ((u * 2.0).fract() * 4.0, (v * 2.0).fract() * 4.0);
        let (from_side, from_end) = (x.min(4.0 - x), y.min(4.0 - y));
        if from_side.min(from_end) < 0.04 {
            0.45
        } else if y < 0.1 {
            1.0
        } else if Vec2::new(from_side - 0.3, from_end - 0.3).length() < 0.06 {
            0.6
        } else {
            // A little darker toward the foot of each plate.
            0.96 - 0.012 * y
        }
    })
}

/// A gray picture `size` pixels a side, a power of two, `paint` giving the shade of each pixel from
/// its place in the tile, 0 to 1 both ways, with every smaller version of it, so nothing shimmers
/// far down the road.
fn picture(size: usize, paint: impl Fn(f32, f32) -> f32) -> Image {
    let mut level: Vec<f32> = (0..size * size)
        .map(|index| {
            let at = |pixel: usize| (pixel as f32 + 0.5) / size as f32;
            paint(at(index % size), at(index / size))
        })
        .collect();
    let mut data = Vec::with_capacity(size * size * 6);
    let (mut side, mut levels) = (size, 0);
    loop {
        for shade in &level {
            let shade = (shade.clamp(0.0, 1.0) * 255.0) as u8;
            data.extend([shade, shade, shade, 255]);
        }
        levels += 1;
        if side == 1 {
            break;
        }
        let half = side / 2;
        level = (0..half * half)
            .map(|index| {
                let (x, y) = (2 * (index % half), 2 * (index / half));
                let at = |dx: usize, dy: usize| level[(y + dy) * side + x + dx];
                (at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4.0
            })
            .collect();
        side = half;
    }
    let mut image = Image::new_uninit(
        Extent3d {
            width: size as u32,
            height: size as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = levels;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    });
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bunny() -> Track {
        let file = include_str!("../../../server/data/tracks/bunny.ron");
        Track::build(&ron::from_str(file).unwrap()).unwrap()
    }

    #[test]
    fn a_picture_carries_every_smaller_one() {
        let image = picture(8, |u, _| u);
        assert_eq!(image.texture_descriptor.mip_level_count, 4);
        // 64 + 16 + 4 + 1 pixels of four bytes.
        assert_eq!(image.data.unwrap().len(), 85 * 4);
    }

    /// The hall holds the whole road, and nothing that stands in it stands on the road.
    #[test]
    fn the_hall_closes_over_the_road_and_leaves_it_clear() {
        let track = bunny();
        let room = Room::around(&track);
        for point in track.points() {
            let at = world::position(point.position, point.height);
            assert!(at.cmpgt(room.min).all() && at.cmplt(room.max).all(), "{at}");
        }
        let mut standing = Geometry::default();
        blocks(&mut standing, &track, &room);
        assert!(standing.triangles() > 500);
        for corner in standing.positions() {
            let nearest = track
                .points()
                .iter()
                .map(|point| {
                    let road = world::position(point.position, corner.y);
                    road.distance(corner) - point.half_width
                })
                .fold(f32::MAX, f32::min);
            assert!(nearest > 3.0, "{corner} {nearest}");
        }
    }

    #[test]
    fn everything_written_has_its_strokes() {
        for character in "0123456789TESTMAB".chars() {
            assert!(!strokes(character).is_empty(), "{character}");
        }
    }
}
