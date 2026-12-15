//! The bikes, as drawn: cyber-bikes of the future, at the user's word on 2026-12-15 ("project
//! racing devient un jeu de cyber-moto"), each with its rider. The code still says "car" for what
//! the simulation drives and the wire numbers; what is drawn and said to the player is a bike.
//!
//! Six to choose from in the garage, every one driving the same, since the handling is the
//! simulation's and the simulation knows nothing of looks:
//!
//! - **COMET**: a needle, its nose far out over the front wheel, one big thruster, one fin.
//! - **BOLT**: a brute, a swollen tank, a huge rear wheel, two thrusters.
//! - **PULSE**: short and round, two big wheels under a drop of a shell.
//! - **PHANTOM**: the lowest, its rider flat along it, twin fins, three thrusters.
//! - **TITAN**: high on huge tires, a bar of lights, its rider upright.
//! - **NOVA**: a bare racer, a blade over its engine, a wing at each end.
//!
//! They stand on the road on two wheels ringed with neon and lean into their turns (see
//! `weight.rs`), a soft shadow and colored light on the road under them. Thrusters glow at the
//! back, their flames lengthening with the speed and roaring out on a boost. The player picks the
//! paint, which covers the shell and the rider's helmet and guards, and the neon, which lines
//! them, rings the wheels and lights the road (see [`PAINTS`], [`NEONS`]); the neon and the
//! thrusters are drawn brighter than white, so the bloom gives them a halo.
//!
//! The models are written along `+x`, the direction of a zero heading, `y` up and `z` to the right,
//! their origin on the road under the middle of the bike, where the simulation places it. They are
//! 4 to 5 m long, about the 2.4 m circle the simulation collides, and about a meter wide. How one
//! is built is in `bike.rs`, the seven themselves in `designs.rs`.

use bevy::color::LinearRgba;
use bevy::prelude::*;
use racing_protocol::CarLook;

use crate::geometry::{Frame, Geometry};
use crate::quality::Detail;

mod bike;
mod designs;

/// The cars, in the order the garage offers them and the wire numbers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CarModel {
    Comet,
    Bolt,
    Pulse,
    Phantom,
    Titan,
    Nova,
    /// The test hall's bike, which everyone is drawn on there: not the garage's nor the wire's.
    Mule,
}

impl CarModel {
    pub const ALL: [Self; 6] = [
        Self::Comet,
        Self::Bolt,
        Self::Pulse,
        Self::Phantom,
        Self::Titan,
        Self::Nova,
    ];

    /// The car numbered `index` on the wire; an unknown one is the first.
    pub fn of(index: u8) -> Self {
        Self::ALL
            .get(usize::from(index))
            .copied()
            .unwrap_or(Self::Comet)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Comet => "COMET",
            Self::Bolt => "BOLT",
            Self::Pulse => "PULSE",
            Self::Phantom => "PHANTOM",
            Self::Titan => "TITAN",
            Self::Nova => "NOVA",
            Self::Mule => "MULE",
        }
    }

    /// A line about it, for the garage.
    pub fn blurb(self) -> &'static str {
        match self {
            Self::Comet => "A needle, one fin, one big thruster.",
            Self::Bolt => "A brute on a huge rear wheel, two thrusters.",
            Self::Pulse => "Short and round on two big wheels.",
            Self::Phantom => "The lowest of all, its rider flat along it.",
            Self::Titan => "High on huge tires, a bar of lights in front.",
            Self::Nova => "A bare racer with a wing at each end.",
            Self::Mule => "The test hall's own bike.",
        }
    }

    fn design(self) -> &'static bike::Design {
        match self {
            Self::Comet => &designs::COMET,
            Self::Bolt => &designs::BOLT,
            Self::Pulse => &designs::PULSE,
            Self::Phantom => &designs::PHANTOM,
            Self::Titan => &designs::TITAN,
            Self::Nova => &designs::NOVA,
            Self::Mule => &designs::MULE,
        }
    }
}

/// The paints, in the order the wire numbers them, with their names: a palette of sixteen.
pub const PAINTS: [(&str, Color); 16] = [
    ("ORANGE", Color::srgb(0.95, 0.36, 0.08)),
    ("BLUE", Color::srgb(0.14, 0.36, 0.86)),
    ("CRIMSON", Color::srgb(0.78, 0.07, 0.12)),
    ("LIME", Color::srgb(0.45, 0.80, 0.12)),
    ("GOLD", Color::srgb(0.95, 0.70, 0.12)),
    ("VIOLET", Color::srgb(0.46, 0.18, 0.82)),
    ("TEAL", Color::srgb(0.05, 0.60, 0.60)),
    ("PEARL", Color::srgb(0.85, 0.86, 0.90)),
    ("ROSE", Color::srgb(0.95, 0.30, 0.60)),
    ("CARBON", Color::srgb(0.20, 0.21, 0.24)),
    ("SKY", Color::srgb(0.30, 0.65, 0.95)),
    ("MINT", Color::srgb(0.35, 0.90, 0.65)),
    ("CORAL", Color::srgb(1.00, 0.45, 0.35)),
    ("PLUM", Color::srgb(0.45, 0.12, 0.40)),
    ("SAND", Color::srgb(0.85, 0.72, 0.50)),
    ("JADE", Color::srgb(0.00, 0.42, 0.28)),
];

/// The neon colors, brighter than white so they bloom, with their names: a palette of twelve,
/// which the trails take their colors from too.
pub const NEONS: [(&str, LinearRgba); 12] = [
    ("ORANGE", LinearRgba::new(3.2, 0.95, 0.15, 1.0)),
    ("MAGENTA", LinearRgba::new(2.4, 0.35, 2.6, 1.0)),
    ("CYAN", LinearRgba::new(0.2, 2.4, 3.2, 1.0)),
    ("GREEN", LinearRgba::new(0.4, 3.0, 0.6, 1.0)),
    ("RED", LinearRgba::new(3.2, 0.25, 0.25, 1.0)),
    ("YELLOW", LinearRgba::new(3.0, 2.6, 0.3, 1.0)),
    ("PURPLE", LinearRgba::new(1.6, 0.5, 3.2, 1.0)),
    ("WHITE", LinearRgba::new(2.6, 2.6, 2.8, 1.0)),
    ("ICE", LinearRgba::new(1.2, 2.6, 3.2, 1.0)),
    ("LIME", LinearRgba::new(1.6, 3.2, 0.3, 1.0)),
    ("PINK", LinearRgba::new(3.2, 0.6, 1.6, 1.0)),
    ("AMBER", LinearRgba::new(3.2, 1.6, 0.2, 1.0)),
];

/// How a car is built and painted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Livery {
    pub model: CarModel,
    /// The body.
    pub body: Color,
    /// The neon lines along the body, the wheels' rings and the light under the car.
    pub accent: LinearRgba,
}

impl Livery {
    /// What a look on the wire draws, anything out of range brought back in.
    pub fn of(look: CarLook) -> Self {
        let look = look.checked();
        Self {
            model: CarModel::of(look.model),
            body: PAINTS[usize::from(look.paint)].1,
            accent: NEONS[usize::from(look.neon)].1,
        }
    }
}

/// The dark parts: the engine, the shell's and the fairings' undersides, the wheels' dishes.
const GRAPHITE: Color = Color::srgb(0.075, 0.08, 0.095);
/// The underside, which the road never lights.
const UNDERSIDE: Color = Color::srgb(0.025, 0.025, 0.035);
/// The screen and the visor: dark, with a lighter sheen on top where the sky shows in it.
const GLASS: Color = Color::srgb(0.03, 0.05, 0.09);
const GLASS_SHEEN: Color = Color::srgb(0.12, 0.26, 0.38);
/// The bare metal: the wheels' blades, the arms that hold them, the bars.
const HUB: Color = Color::srgb(0.16, 0.17, 0.2);
/// The inside of a thruster, white hot and a little blue.
const THRUSTER: LinearRgba = LinearRgba::new(2.2, 2.9, 3.6, 1.0);
/// The headlights, a cold white, and the tail lights, red; both bloom.
const HEADLIGHT: LinearRgba = LinearRgba::new(3.2, 3.4, 3.8, 1.0);
const TAIL_LIGHT: LinearRgba = LinearRgba::new(3.0, 0.12, 0.2, 1.0);
/// A thruster's flame where it leaves the nozzle, fading to nothing at its tip.
const FLAME: LinearRgba = LinearRgba::new(0.28, 0.5, 1.5, 1.0);

/// A thruster: where the middle of its mouth is, and its half width (along `z`) and half height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Nozzle {
    pub at: Vec3,
    pub half: Vec2,
}

/// Where the lowest point of every wheel is: just over the road, which is banked under it.
const WHEEL_CLEARANCE: f32 = 0.03;

/// Where a car's thrusters are, whose flames are drawn from them.
pub fn nozzles(model: CarModel) -> &'static [Nozzle] {
    model.design().nozzles
}

/// A bike and its rider, everything but its wheels.
pub fn hull_geometry(livery: &Livery, detail: Detail) -> Geometry {
    bike::hull(livery, detail)
}

/// The two wheels, apart from the body: they stay on the road while the body rides its suspension
/// above them (see weight.rs).
pub fn wheels_geometry(livery: &Livery, detail: Detail) -> Geometry {
    bike::wheels(livery, detail)
}

/// The ring of neon inside each wheel's rim, drawn unlit and brighter than white; it goes with
/// the wheels, not with the body.
pub fn wheel_lights_geometry(livery: &Livery, detail: Detail) -> Geometry {
    bike::wheel_lights(livery, detail)
}

/// The parts of the body that shine by themselves, drawn unlit and brighter than white: the
/// thrusters' mouths, the neon lines, the head and tail lights. The wheels' rings are apart
/// ([`wheel_lights_geometry`]).
pub fn lights_geometry(livery: &Livery, detail: Detail) -> Geometry {
    bike::lights(livery, detail)
}

/// A neon line through `points`.
fn neon(geometry: &mut Geometry, frame: &Frame, points: &[Vec3], width: f32, color: Color) {
    for pair in points.windows(2) {
        geometry.bar(frame, pair[0], pair[1], width, color);
    }
}

/// A car's outline on the road, as an oval: half its length and half its width, about the same for
/// every car.
/// The light and the shadow under the car are drawn in multiples of it.
const FOOTPRINT: Vec2 = Vec2::new(2.1, 0.62);

/// Around the oval the light and the shadow are drawn as, in this many steps: enough that its
/// rim never shows a corner.
const OVAL_STEPS: usize = 24;

/// Concentric ovals on the road under the car, from its middle outward: each ring is a size, in
/// multiples of [`FOOTPRINT`], and the color everything at that size takes, blended between rings.
/// A first ring of size 0 is the middle itself. The road may curve away under a flat shape on a
/// banked turn, so whatever is drawn this way fades to nothing at its rim, where it would sink.
fn oval_rings(height: f32, rings: &[(f32, Color)]) -> Geometry {
    let mut geometry = Geometry::default();
    let point = |size: f32, step: usize| {
        let angle = step as f32 / OVAL_STEPS as f32 * std::f32::consts::TAU;
        let at = FOOTPRINT * size * Vec2::new(angle.cos(), angle.sin());
        Vec3::new(at.x, height, at.y)
    };
    for pair in rings.windows(2) {
        let ((inner, inner_color), (outer, outer_color)) = (pair[0], pair[1]);
        for step in 0..OVAL_STEPS {
            geometry.quad_shaded(
                [
                    point(inner, step),
                    point(inner, step + 1),
                    point(outer, step + 1),
                    point(outer, step),
                ],
                Vec3::Y,
                [inner_color, inner_color, outer_color, outer_color],
            );
        }
    }
    geometry
}

/// The light the car throws on the road under it, added to whatever it falls on. It spills out
/// from under the hull's edge: none in the middle, which the hull hides and the shadow darkens,
/// most of it just outside the hull's outline, and none a meter and a half beyond.
///
/// It used to be a rectangle as wide as the car and a half, evenly lit to its middle: from the
/// chase camera a slab of muddy orange, wider than the car, whose straight edge cut across a
/// banked road.
pub fn under_glow_geometry(livery: &Livery) -> Geometry {
    let glow = |share: f32| {
        Color::LinearRgba(LinearRgba::new(
            livery.accent.red * share,
            livery.accent.green * share,
            livery.accent.blue * share,
            1.0,
        ))
    };
    oval_rings(
        0.11,
        &[
            (0.7, glow(0.0)),
            (1.0, glow(GLOW)),
            (1.2, glow(GLOW * 0.4)),
            (1.5, glow(0.0)),
        ],
    )
}

/// How much of a livery's neon the light under the car is at its brightest, just outside the hull.
const GLOW: f32 = 0.1;

/// The shadow under the car: a dark oval, darkest under the middle of the hull and fading out by
/// the hull's edge, laid over the road with its own transparency (see `race.rs`). The moon casts
/// a shadow of the car too, but it is nearly overhead and dim against the night's ambient, so the
/// car hovered over nothing; this is what sits it over the road, the way a hovercraft's air
/// cushion would darken what it presses on.
pub fn shadow_geometry() -> Geometry {
    let shade = |alpha: f32| Color::LinearRgba(LinearRgba::new(0.0, 0.0, 0.0, alpha));
    oval_rings(
        0.09,
        &[
            (0.0, shade(SHADOW)),
            (0.55, shade(SHADOW)),
            (0.9, shade(SHADOW * 0.55)),
            (1.15, shade(0.0)),
        ],
    )
}

/// How dark the shadow is at its darkest, from 0 to 1.
const SHADOW: f32 = 0.7;

/// One thruster's flame, one meter long and pointing back from the origin, its mouth a unit square
/// either side of it: the entity it hangs from stands at the nozzle, scales it across to the
/// nozzle's size and along `x` to the length the speed calls for (see [`flame_scale`]). Its color
/// fades from the mouth to nothing at the tip, and it is added to what is behind it.
pub fn flame_geometry() -> Geometry {
    let mut geometry = Geometry::default();
    let base = Color::LinearRgba(FLAME);
    let tip_color = Color::LinearRgba(LinearRgba::BLACK);
    let tip = -Vec3::X;
    let corners = [
        Vec3::new(0.0, -1.0, -1.0),
        Vec3::new(0.0, -1.0, 1.0),
        Vec3::new(0.0, 1.0, 1.0),
        Vec3::new(0.0, 1.0, -1.0),
    ];
    let inside = -Vec3::X * 0.3;
    for face in 0..4 {
        let a = corners[face];
        let b = corners[(face + 1) % 4];
        geometry.quad_facing_away_shaded(
            [a, b, tip, tip],
            inside,
            [base, base, tip_color, tip_color],
        );
    }
    geometry
}

/// Where a nozzle's flame hangs from: just behind its mouth.
pub fn flame_origin(nozzle: &Nozzle) -> Vec3 {
    nozzle.at - Vec3::X * 0.02
}

/// How a nozzle's flame is scaled across: a little inside its mouth.
pub fn flame_scale(nozzle: &Nozzle, length: f32) -> Vec3 {
    Vec3::new(length, nozzle.half.y * 0.9, nozzle.half.x * 0.9)
}

/// How long a car's flames are, in meters: a short blue tongue at rest, longer with the speed, and
/// roaring out on a boost. `flicker` is from -1 to 1, a different one every frame.
pub fn flame_length(speed_share: f32, boosting: bool, flicker: f32) -> f32 {
    let steady = 0.3 + 0.6 * speed_share.clamp(0.0, 1.3);
    let roar = if boosting { 0.85 } else { 0.0 };
    (steady + roar) * (1.0 + 0.08 * flicker.clamp(-1.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(geometry: &Geometry) -> (Vec3, Vec3) {
        geometry.positions().fold(
            (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
            |(min, max), point| (min.min(point), max.max(point)),
        )
    }

    fn livery(model: CarModel) -> Livery {
        Livery {
            model,
            body: PAINTS[0].1,
            accent: NEONS[1].1,
        }
    }

    /// Every bike is about as big as what the simulation collides, it stands on the road, and its
    /// nose points forward.
    #[test]
    fn every_bike_is_the_size_of_its_collisions_and_stands_on_the_road() {
        for model in CarModel::ALL.into_iter().chain([CarModel::Mule]) {
            for detail in [Detail::VERY_LOW, Detail::STANDARD, Detail::ULTRA] {
                let hull = hull_geometry(&livery(model), detail);
                let (hull_min, hull_max) = bounds(&hull);
                let (wheels_min, wheels_max) = bounds(&wheels_geometry(&livery(model), detail));
                let (min, max) = (hull_min.min(wheels_min), hull_max.max(wheels_max));
                assert!(max.x > 2.0 && max.x < 2.75, "{model:?} {max}");
                assert!(min.x > -2.35, "{model:?} {min}");
                assert!(max.z < 0.9 && min.z > -0.9, "{model:?} {min} {max}");
                assert!(
                    (0.0..0.05).contains(&wheels_min.y),
                    "{model:?} {wheels_min}"
                );
                assert!(hull_min.y > 0.15, "{model:?}: the engine drags: {hull_min}");
                assert!(max.y > 1.5 && max.y < 2.5, "{model:?} {max}");
                // The tip of the nose is on the middle of the bike.
                let tip = hull.positions().max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
                assert!(tip.z.abs() < 0.1, "{model:?} {tip}");
            }
        }
    }

    /// Every car's thrusters are at the back, and the flames hang behind them.
    #[test]
    fn the_thrusters_are_at_the_tail() {
        for model in CarModel::ALL {
            let (min, _) = bounds(&hull_geometry(&livery(model), Detail::STANDARD));
            for nozzle in nozzles(model) {
                assert!(nozzle.at.x - min.x < 0.8, "{model:?} {nozzle:?} {min}");
                assert!(flame_origin(nozzle).x < nozzle.at.x);
            }
        }
    }

    #[test]
    fn every_car_stays_light_to_draw() {
        for model in CarModel::ALL {
            let livery = livery(model);
            let triangles = hull_geometry(&livery, Detail::STANDARD).triangles()
                + lights_geometry(&livery, Detail::STANDARD).triangles()
                + wheels_geometry(&livery, Detail::STANDARD).triangles()
                + wheel_lights_geometry(&livery, Detail::STANDARD).triangles()
                + under_glow_geometry(&livery).triangles()
                + shadow_geometry().triangles()
                + flame_geometry().triangles() * nozzles(model).len();
            // Smooth all over since v1.0.0-rc.61: some tens of thousands for a full grid of eight,
            // against the hundreds of thousands of a circuit and its city.
            assert!(triangles < 12_000, "{model:?} {triangles}");
        }
    }

    /// The levels cut the same car into fewer or more polygons: the coarsest is cheaper than the
    /// standard one, the finest dearer, and still affordable for a grid of eight.
    #[test]
    fn the_levels_cut_the_cars_finer_or_coarser() {
        for model in CarModel::ALL {
            let livery = livery(model);
            let count = |detail: Detail| {
                hull_geometry(&livery, detail).triangles()
                    + lights_geometry(&livery, detail).triangles()
                    + wheels_geometry(&livery, detail).triangles()
                    + wheel_lights_geometry(&livery, detail).triangles()
            };
            let (coarse, standard, fine) = (
                count(Detail::VERY_LOW),
                count(Detail::STANDARD),
                count(Detail::ULTRA),
            );
            assert!(
                coarse < standard && standard < fine,
                "{model:?} {coarse} {standard} {fine}"
            );
            assert!(fine < 32_000, "{model:?} {fine}");
            // The same size whatever the level: a coarse car is no smaller a target to see.
            let (low_min, low_max) = bounds(&hull_geometry(&livery, Detail::VERY_LOW));
            let (high_min, high_max) = bounds(&hull_geometry(&livery, Detail::ULTRA));
            assert!(
                (low_min - high_min).length() < 0.1,
                "{model:?} {low_min} {high_min}"
            );
            assert!(
                (low_max - high_max).length() < 0.1,
                "{model:?} {low_max} {high_max}"
            );
        }
    }

    /// The neon and the thrusters are brighter than white, so they bloom; the hull is not, whatever
    /// its paint.
    #[test]
    fn the_lights_glow_and_the_hull_does_not() {
        let brightest = |geometry: Geometry| {
            geometry
                .colors()
                .map(|[r, g, b, _]| r.max(g).max(b))
                .fold(0.0f32, f32::max)
        };
        for model in CarModel::ALL {
            for paint in 0..PAINTS.len() {
                let livery = Livery::of(CarLook {
                    model: model as u8,
                    paint: paint as u8,
                    neon: 0,
                    mark_style: 1,
                    mark_glow: 2,
                    horn: 0,
                    turbo: 0,
                    mark_color: 3,
                });
                assert!(brightest(hull_geometry(&livery, Detail::STANDARD)) <= 1.0);
            }
            for neon in 0..NEONS.len() {
                let livery = Livery::of(CarLook {
                    model: model as u8,
                    paint: 0,
                    neon: neon as u8,
                    mark_style: 1,
                    mark_glow: 2,
                    horn: 0,
                    turbo: 0,
                    mark_color: 3,
                });
                assert!(
                    brightest(lights_geometry(&livery, Detail::STANDARD)) > 2.0,
                    "{model:?} {neon}"
                );
                assert!(
                    brightest(wheel_lights_geometry(&livery, Detail::STANDARD)) > 2.0,
                    "{model:?} {neon}"
                );
            }
        }
    }

    /// The lists match what the wire allows, and every look on it draws.
    #[test]
    fn every_look_on_the_wire_draws() {
        use racing_protocol::{CAR_MODELS, CAR_NEONS, CAR_PAINTS};
        assert_eq!(CarModel::ALL.len(), usize::from(CAR_MODELS));
        assert_eq!(PAINTS.len(), usize::from(CAR_PAINTS));
        assert_eq!(NEONS.len(), usize::from(CAR_NEONS));
        for (index, model) in CarModel::ALL.into_iter().enumerate() {
            assert_eq!(CarModel::of(index as u8), model);
        }
        let wild = Livery::of(CarLook {
            model: 200,
            paint: 200,
            neon: 200,
            mark_style: 1,
            mark_glow: 2,
            horn: 0,
            turbo: 0,
            mark_color: 3,
        });
        assert!(CarModel::ALL.contains(&wild.model));
    }

    /// The light and the shadow under the car are ovals around it, fading to nothing at their rim,
    /// where a banked road could curve up through them; the light is brightest at the hull's edge,
    /// not in its middle, and is never a lit sheet that blooms.
    #[test]
    fn the_light_and_the_shadow_under_the_car_fade_out_at_their_rims() {
        let reach = |geometry: &Geometry| {
            geometry
                .positions()
                .map(|point| (point.x / FOOTPRINT.x).hypot(point.z / FOOTPRINT.y))
                .fold(0.0f32, f32::max)
        };
        let glow = under_glow_geometry(&livery(CarModel::Comet));
        let shadow = shadow_geometry();
        // Round: every point of the rim is as far out, in the oval's own measure.
        for geometry in [&glow, &shadow] {
            let rim = reach(geometry);
            let colors: Vec<_> = geometry.colors().collect();
            for (point, color) in geometry.positions().zip(colors) {
                let out = (point.x / FOOTPRINT.x).hypot(point.z / FOOTPRINT.y);
                if (out - rim).abs() < 1e-3 {
                    assert!(
                        color
                            .iter()
                            .all(|&channel| channel == 0.0 || channel == 1.0)
                    );
                    assert!(color[3] == 0.0 || color[..3] == [0.0; 3], "{color:?}");
                }
            }
        }
        assert!(reach(&glow) < 1.7 && reach(&shadow) < 1.2);
        // Brightest at the hull's edge, dim in the middle, and nowhere near blooming.
        let brightness_at = |size: f32| {
            glow.positions()
                .zip(glow.colors())
                .filter(|(point, _)| {
                    ((point.x / FOOTPRINT.x).hypot(point.z / FOOTPRINT.y) - size).abs() < 1e-3
                })
                .map(|(_, [r, g, b, _])| r.max(g).max(b))
                .fold(0.0f32, f32::max)
        };
        assert_eq!(brightness_at(0.7), 0.0);
        assert!(brightness_at(1.0) < 0.5);
    }

    #[test]
    fn the_flames_grow_with_the_speed_and_roar_on_a_boost() {
        let resting = flame_length(0.0, false, 0.0);
        let cruising = flame_length(1.0, false, 0.0);
        let boosting = flame_length(1.0, true, 0.0);
        assert!(resting > 0.2 && resting < cruising && cruising < boosting);
        assert!(boosting > 1.8 * cruising);
        assert!((flame_length(1.0, false, 1.0) / cruising - 1.08).abs() < 1e-4);
    }
}
