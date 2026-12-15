//! How a cyber-bike is built (since v1.0.0-rc.61): two fat wheels in line, a long shell over them,
//! a dark engine slung between, fairings down the flanks, thrusters at the tail and a rider lying
//! along it all, every part a smooth surface through a few drawn stations. The bikes themselves,
//! data for this code, are in `designs.rs`.

use std::f32::consts::{PI, TAU};

use super::*;

/// A station of a smooth body: where it stands along the bike, how high its middle is, and how
/// far it reaches to each side and up and down.
pub(super) type Station = [f32; 4];

/// A wheel: where its axle is along the bike, its radius and its width.
pub(super) struct Wheel {
    pub x: f32,
    pub radius: f32,
    pub width: f32,
}

impl Wheel {
    fn axle(&self) -> Vec3 {
        Vec3::new(self.x, WHEEL_CLEARANCE + self.radius, 0.0)
    }

    /// The radius of the rim, inside the tire.
    fn rim(&self) -> f32 {
        self.radius - TIRE_THICKNESS
    }
}

/// Where the rider's joints are, on the right side: along, up, and out.
pub(super) struct Rider {
    pub hip: Vec3,
    pub shoulder: Vec3,
    pub head: Vec3,
    pub hand: Vec3,
    pub knee: Vec3,
    pub foot: Vec3,
}

/// A plate seen from the side, `(x, y)` round its outline: a fin, standing `z` out, leaning out
/// `lean` for every meter up. Mirrored when it stands off the middle.
pub(super) struct Fin {
    pub outline: &'static [(f32, f32)],
    pub z: f32,
    pub lean: f32,
}

/// A plate seen from above, `(x, z)` round its outline on the right side: a winglet at `y`, its
/// tip `rise` higher. Always mirrored.
pub(super) struct Winglet {
    pub outline: &'static [(f32, f32)],
    pub y: f32,
    pub rise: f32,
}

/// Everything a bike is built from.
pub(super) struct Design {
    pub front: Wheel,
    pub rear: Wheel,
    /// How square the bodies are cut: 2 is round, more is boxier.
    pub square: f32,
    /// The painted shell from the tail to the nose.
    pub shell: &'static [Station],
    /// The dark engine between the wheels.
    pub engine: &'static [Station],
    /// The fairings, `z` out from the middle.
    pub flanks: &'static [(f32, &'static [Station])],
    pub rider: Rider,
    pub fins: &'static [Fin],
    pub winglets: &'static [Winglet],
    pub nozzles: &'static [Nozzle],
    /// A bar of headlights across the bike: along, up, and how far to each side.
    pub light_bar: Option<(f32, f32, f32)>,
    /// Crash-test roundels on the flanks: along, up, and their radius.
    pub roundel: Option<(f32, f32, f32)>,
}

const TIRE_THICKNESS: f32 = 0.14;
const TIRE: Color = Color::srgb(0.045, 0.045, 0.052);
/// The rider's suit.
const SUIT: Color = Color::srgb(0.105, 0.11, 0.135);
const YELLOW: Color = Color::srgb(0.96, 0.78, 0.06);
const BLACK: Color = Color::srgb(0.03, 0.03, 0.03);

/// How finely the parts are cut.
#[derive(Clone, Copy)]
struct Cut {
    /// Rings between two stations of a body, and points round each.
    along: usize,
    around: usize,
    /// Rings along a limb, and points round it.
    limb: (usize, usize),
    /// Pieces round a wheel, and round its tire.
    wheel: (usize, usize),
}

impl Cut {
    fn of(model: CarModel, detail: Detail) -> Self {
        let sides = detail.wheel_sides;
        // The mule is all roundness: cut finer than the others at every level.
        let finer = if model == CarModel::Mule { 2 } else { 1 };
        // Multiples of four keep the top, the bottom and the two sides of a part at every level,
        // and with them its size.
        Self {
            along: (sides / 5).max(1) * finer,
            around: (sides + 5) / 4 * 4 * finer,
            limb: (sides.div_ceil(4).max(2) * 2 * finer, (sides + 2) / 4 * 4),
            wheel: (sides * 2 / 4 * 4 * finer, (sides / 8 + 1) * 4 * finer),
        }
    }
}

/// The point at `angle` of a rounded square of half a side 1.
fn rounded(angle: f32, square: f32) -> Vec2 {
    let power = |v: f32| v.signum() * v.abs().powf(2.0 / square);
    Vec2::new(power(angle.cos()), power(angle.sin()))
}

/// The body `share` of the way through `stations`, along a curve through them that never goes
/// past the two it lies between.
fn station(stations: &[Station], share: f32) -> Station {
    let last = stations.len() - 1;
    let at = share.clamp(0.0, 1.0) * last as f32;
    let index = (at as usize).min(last - 1);
    let t = at - index as f32;
    let get = |index: usize, number: usize| stations[index.min(last)][number];
    std::array::from_fn(|number| {
        let (b, c) = (get(index, number), get(index + 1, number));
        if number == 0 {
            return b + (c - b) * t;
        }
        let (a, d) = (get(index.saturating_sub(1), number), get(index + 2, number));
        let value = 0.5
            * (2.0 * b
                + (c - a) * t
                + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                + (3.0 * b - a - 3.0 * c + d) * t * t * t);
        value.clamp(b.min(c), b.max(c))
    })
}

/// The body through `stations` at `x`.
fn station_at(stations: &[Station], x: f32) -> Station {
    let last = stations.len() - 1;
    let share = stations
        .windows(2)
        .position(|pair| x >= pair[0][0] && x <= pair[1][0])
        .map_or(if x < stations[0][0] { 0.0 } else { 1.0 }, |index| {
            let (a, b) = (stations[index][0], stations[index + 1][0]);
            (index as f32 + (x - a) / (b - a)) / last as f32
        });
    station(stations, share)
}

/// A smooth body through `stations`, `z` out from the middle, painted `upper` and, from a little
/// under its middle down, `lower`.
fn skin(
    g: &mut Geometry,
    stations: &[Station],
    z: f32,
    square: f32,
    cut: Cut,
    (upper, lower): (Color, Color),
) {
    g.surface(
        cut.along * (stations.len() - 1),
        cut.around,
        |u, v| {
            let [x, y, wide, high] = station(stations, u);
            let ring = rounded(v * TAU, square);
            Vec3::new(x, y + high * ring.y, z + wide * ring.x)
        },
        |at| {
            let [_, y, _, high] = station_at(stations, at.x);
            if at.y < y - 0.45 * high { lower } else { upper }
        },
    );
}

/// A limb from `from` to `to`, round at both ends, `thick` at each, `wide` times as wide across
/// the bike as it is thick.
fn limb(
    g: &mut Geometry,
    (from, to): (Vec3, Vec3),
    thick: (f32, f32),
    wide: f32,
    cut: Cut,
    color: Color,
) {
    let axis = (to - from).normalize_or(Vec3::X);
    let up = (Vec3::Y - axis * axis.y).normalize_or(Vec3::NEG_X);
    let side = axis.cross(up);
    let (start, end) = (from - axis * thick.0, to + axis * thick.1);
    g.surface(
        cut.limb.0,
        cut.limb.1,
        |u, v| {
            let along = rounded((u - 0.5) * PI, 3.0);
            let share = (along.y + 1.0) / 2.0;
            let radius = (thick.0 + (thick.1 - thick.0) * share) * along.x;
            let (sin, cos) = (v * TAU).sin_cos();
            start.lerp(end, share) + (side * cos * wide + up * sin) * radius
        },
        |_| color,
    );
}

/// The same part on both sides of the bike: what its points on the right are multiplied by.
const BOTH: [Vec3; 2] = [Vec3::new(1.0, 1.0, -1.0), Vec3::ONE];

/// A plate between two copies of its outline, `across` to either side of it.
fn plate(g: &mut Geometry, outline: &[Vec3], across: Vec3, color: Color) {
    let low: Vec<Vec3> = outline.iter().map(|at| *at - across).collect();
    let high: Vec<Vec3> = outline.iter().map(|at| *at + across).collect();
    g.prism(&low, &high, color, color);
}

/// Both sides for a part off the middle, one for a part on it.
fn sides_of(z: f32) -> &'static [f32] {
    if z == 0.0 { &[1.0] } else { &[-1.0, 1.0] }
}

/// Where a fin's outline stands on one side.
fn fin_outline(fin: &Fin, side: f32) -> Vec<Vec3> {
    let foot = fin.outline.iter().map(|at| at.1).fold(f32::MAX, f32::min);
    fin.outline
        .iter()
        .map(|&(x, y)| Vec3::new(x, y, side * (fin.z + fin.lean * (y - foot))))
        .collect()
}

/// Where a winglet's outline stands on one side.
fn winglet_outline(winglet: &Winglet, side: f32) -> Vec<Vec3> {
    let reach = winglet.outline.iter().map(|at| at.1).fold(0.0, f32::max);
    winglet
        .outline
        .iter()
        .map(|&(x, z)| Vec3::new(x, winglet.y + winglet.rise * z / reach, side * z))
        .collect()
}

/// Everything that takes the light, but the wheels.
pub(super) fn hull(livery: &Livery, detail: Detail) -> Geometry {
    let design = livery.model.design();
    let cut = Cut::of(livery.model, detail);
    let paint = livery.body;
    let mut geometry = Geometry::default();
    let g = &mut geometry;

    skin(g, design.shell, 0.0, design.square, cut, (paint, GRAPHITE));
    skin(g, design.engine, 0.0, 3.0, cut, (GRAPHITE, UNDERSIDE));
    for &(z, stations) in design.flanks {
        for side in [-1.0f32, 1.0] {
            skin(g, stations, side * z, design.square, cut, (paint, GRAPHITE));
        }
    }
    arms(g, design, cut);
    ride(g, &design.rider, cut, paint);

    // The screen before the rider, set into the shell behind its nose.
    let x = design.rider.hand.x + 0.1;
    let [_, middle, wide, high] = station_at(design.shell, x);
    let y = middle + high;
    let screen = [
        [x - 0.3, y + 0.14, 0.02, 0.02],
        [x - 0.12, y + 0.09, wide * 0.7, 0.15],
        [x + 0.2, y, wide * 0.72, 0.14],
        [x + 0.62, y - 0.1, 0.03, 0.03],
    ];
    skin(g, &screen, 0.0, 2.2, cut, (GLASS_SHEEN, GLASS));

    for fin in design.fins {
        for &side in sides_of(fin.z) {
            plate(g, &fin_outline(fin, side), Vec3::Z * 0.025, paint);
        }
    }
    for winglet in design.winglets {
        for side in [-1.0f32, 1.0] {
            plate(g, &winglet_outline(winglet, side), Vec3::Y * 0.02, paint);
        }
    }
    for nozzle in design.nozzles {
        exhaust(g, nozzle, cut);
    }
    if let Some((x, y, half)) = design.light_bar {
        let ends = (Vec3::new(x, y, -half), Vec3::new(x, y, half));
        limb(g, ends, (0.085, 0.085), 1.0, cut, GRAPHITE);
    }
    if let Some((x, y, radius)) = design.roundel {
        let (z, stations) = design.flanks[0];
        for side in [-1.0f32, 1.0] {
            roundel(g, cut.wheel.0, radius, |p| {
                let (x, y) = (x + p.x, y + p.y);
                let [_, middle, wide, high] = station_at(stations, x);
                let up = ((y - middle) / high).abs().min(0.98);
                let out = (1.0 - up.powf(design.square)).powf(1.0 / design.square);
                Vec3::new(x, y, side * (z + wide * out + 0.012))
            });
        }
    }
    geometry
}

/// The arms that hold the wheels, and the bars the rider holds.
fn arms(g: &mut Geometry, design: &Design, cut: Cut) {
    let (front, rear) = (design.front.axle(), design.rear.axle());
    let hand = design.rider.hand;
    for side in BOTH {
        for (from, to, thick, wide) in [
            (
                Vec3::new(rear.x + 0.95, rear.y + 0.06, 0.2),
                rear + Vec3::Z * (design.rear.width / 2.0 + 0.07),
                (0.1, 0.06),
                0.6,
            ),
            (
                Vec3::new(front.x - 0.42, front.y + 0.56, 0.2),
                front + Vec3::Z * (design.front.width / 2.0 + 0.06),
                (0.07, 0.05),
                0.7,
            ),
            (
                Vec3::new(hand.x + 0.1, hand.y, hand.z * 0.25),
                hand + Vec3::Z * 0.08,
                (0.03, 0.03),
                1.0,
            ),
        ] {
            limb(g, (side * from, side * to), thick, wide, cut, HUB);
        }
    }
}

/// The rider: boots, legs, back, arms, painted guards over the knees and the shoulders, a helmet
/// in the bike's paint and its dark visor.
fn ride(g: &mut Geometry, rider: &Rider, cut: Cut, paint: Color) {
    let hip = rider.hip + Vec3::new(0.0, -0.04, 0.12);
    let toe = rider.foot + Vec3::new(0.2, -0.04, 0.0);
    let shoulder = rider.shoulder + Vec3::Z * 0.2;
    let elbow = shoulder.lerp(rider.hand, 0.5) + Vec3::new(-0.06, -0.1, 0.14);
    let guard = rider.knee + Vec3::new(0.04, 0.02, 0.02);
    let shin = rider.knee.lerp(rider.foot, 0.4) + Vec3::new(0.03, 0.02, 0.03);
    let pad = shoulder + Vec3::new(0.0, 0.03, 0.02);
    for side in BOTH {
        for (from, to, thick, color) in [
            (hip, rider.knee, (0.13, 0.095), SUIT),
            (rider.knee, rider.foot, (0.09, 0.065), SUIT),
            (rider.foot, toe, (0.07, 0.05), GRAPHITE),
            (guard, shin, (0.1, 0.06), paint),
            (shoulder, elbow, (0.095, 0.07), SUIT),
            (elbow, rider.hand, (0.07, 0.055), SUIT),
            (pad, pad.lerp(elbow, 0.35), (0.115, 0.08), paint),
        ] {
            limb(g, (side * from, side * to), thick, 1.0, cut, color);
        }
    }
    let look = (rider.head - rider.shoulder).normalize_or(Vec3::X) * 0.04 + Vec3::X * 0.04;
    let visor = rider.head + Vec3::new(0.09, -0.01, 0.0);
    for (from, to, thick, wide, color) in [
        (rider.hip, rider.shoulder, (0.15, 0.17), 1.35, SUIT),
        (rider.shoulder, rider.head, (0.08, 0.08), 1.0, SUIT),
        (
            rider.head - look,
            rider.head + look,
            (0.15, 0.14),
            0.92,
            paint,
        ),
        (visor, visor + Vec3::X * 0.03, (0.11, 0.1), 1.15, GLASS),
    ] {
        limb(g, (from, to), thick, wide, cut, color);
    }
}

/// A thruster's can: a dark barrel swelling toward its open mouth.
fn exhaust(g: &mut Geometry, nozzle: &Nozzle, cut: Cut) {
    let Nozzle { at, half } = *nozzle;
    g.surface(
        6,
        cut.around,
        |u, v| {
            // From inside the mouth, round its lip, then forward along the outside.
            let (x, size) = match u * 3.0 {
                t if t < 1.0 => (0.14 * (1.0 - t), 0.86),
                t if t < 2.0 => (0.0, 0.86 + 0.34 * (t - 1.0)),
                t => (0.75 * (t - 2.0), 1.2 - 0.5 * (t - 2.0)),
            };
            let (sin, cos) = (v * TAU).sin_cos();
            at + Vec3::new(x, half.y * size * sin, half.x * size * cos)
        },
        |_| GRAPHITE,
    );
}

/// The mark of a crash test: a disc in four quarters, yellow and black, in a black ring. `place`
/// lays it on a flank, facing away from the middle of the bike.
fn roundel(g: &mut Geometry, around: usize, radius: f32, place: impl Fn(Vec2) -> Vec3) {
    let middle = place(Vec2::ZERO);
    let inside = Vec3::new(middle.x, middle.y, 0.0);
    for (inner, outer, ring) in [(0.0, 0.45, false), (0.45, 0.88, false), (0.88, 1.0, true)] {
        for side in 0..around {
            let at = |index: usize, share: f32| {
                let angle = index as f32 / around as f32 * TAU;
                place(Vec2::from_angle(angle) * radius * share)
            };
            let color = if ring || (side * 4 / around).is_multiple_of(2) {
                BLACK
            } else {
                YELLOW
            };
            g.quad_facing_away(
                [
                    at(side, inner),
                    at(side, outer),
                    at(side + 1, outer),
                    at(side + 1, inner),
                ],
                inside,
                color,
            );
        }
    }
}

/// A flat ring on a wheel's face, between two radii, `z` out.
fn face(g: &mut Geometry, axle: Vec3, z: f32, radii: (f32, f32), around: usize, color: Color) {
    let at = |index: usize, radius: f32| {
        let angle = index as f32 / around as f32 * TAU;
        axle + Vec3::new(radius * angle.cos(), radius * angle.sin(), z)
    };
    for side in 0..around {
        g.quad(
            [
                at(side, radii.0),
                at(side, radii.1),
                at(side + 1, radii.1),
                at(side + 1, radii.0),
            ],
            Vec3::Z * z.signum(),
            color,
        );
    }
}

/// The two wheels: a fat round tire, and inside its rim a dark dish with blades.
pub(super) fn wheels(livery: &Livery, detail: Detail) -> Geometry {
    let design = livery.model.design();
    let cut = Cut::of(livery.model, detail);
    let mut geometry = Geometry::default();
    let g = &mut geometry;
    for wheel in [&design.front, &design.rear] {
        let axle = wheel.axle();
        let half = wheel.width / 2.0;
        g.surface(
            cut.wheel.0,
            cut.wheel.1,
            |u, v| {
                let across = rounded(v * TAU, 2.6);
                let radius = wheel.radius + TIRE_THICKNESS / 2.0 * (across.x - 1.0);
                let (sin, cos) = (u * TAU).sin_cos();
                axle + Vec3::new(radius * cos, radius * sin, half * across.y)
            },
            |_| TIRE,
        );
        for side in [-1.0f32, 1.0] {
            let z = side * half * 0.8;
            let dish = (0.0, wheel.rim() + 0.04);
            face(g, axle, z, dish, cut.wheel.0, GRAPHITE);
            let blades = 7;
            for blade in 0..blades {
                let spoke = |share: f32, turn: f32| {
                    let angle = (blade as f32 + turn) / blades as f32 * TAU;
                    let out = wheel.rim() * share;
                    axle + Vec3::new(out * angle.cos(), out * angle.sin(), z * 1.04)
                };
                g.quad(
                    [
                        spoke(0.2, 0.0),
                        spoke(0.74, 0.35),
                        spoke(0.74, 0.7),
                        spoke(0.2, 0.5),
                    ],
                    Vec3::Z * side,
                    HUB,
                );
            }
            if livery.model == CarModel::Mule {
                roundel(g, cut.wheel.0, wheel.rim() * 0.7, |p| {
                    axle + Vec3::new(p.x, p.y, side * half * 0.88)
                });
            }
        }
    }
    geometry
}

/// The ring of neon inside each rim, on both faces.
pub(super) fn wheel_lights(livery: &Livery, detail: Detail) -> Geometry {
    let design = livery.model.design();
    let cut = Cut::of(livery.model, detail);
    let mut geometry = Geometry::default();
    for wheel in [&design.front, &design.rear] {
        for side in [-1.0f32, 1.0] {
            face(
                &mut geometry,
                wheel.axle(),
                side * wheel.width / 2.0 * 0.92,
                (wheel.rim() * 0.82, wheel.rim() * 0.97),
                cut.wheel.0,
                Color::LinearRgba(livery.accent),
            );
        }
    }
    geometry
}

/// What shines by itself on the body: the thrusters' mouths, the neon down the flanks, along the
/// rider's back and round the fins, the headlights and the tail light.
pub(super) fn lights(livery: &Livery, detail: Detail) -> Geometry {
    let design = livery.model.design();
    let cut = Cut::of(livery.model, detail);
    let accent = Color::LinearRgba(livery.accent);
    let mut geometry = Geometry::default();
    let g = &mut geometry;
    let frame = Frame::new(Vec3::ZERO, Vec3::X, Vec3::Z);
    for nozzle in design.nozzles {
        let Nozzle { at, half } = *nozzle;
        g.surface(
            4,
            cut.around,
            |u, v| {
                let (a, b) = ((u - 0.5) * PI, v * TAU);
                at + Vec3::new(
                    0.07 + 0.05 * a.sin(),
                    half.y * 0.85 * a.cos() * b.sin(),
                    half.x * 0.85 * a.cos() * b.cos(),
                )
            },
            |_| Color::LinearRgba(THRUSTER),
        );
    }
    for side in [-1.0f32, 1.0] {
        // A line along each flank, at its widest, and one along the shell's shoulder to the tail.
        for &(z, stations) in design.flanks {
            let pieces = cut.along * 6;
            let line: Vec<Vec3> = (0..=pieces)
                .map(|piece| {
                    let share = 0.1 + 0.8 * piece as f32 / pieces as f32;
                    let [x, y, wide, _] = station(stations, share);
                    Vec3::new(x, y, side * (z + wide + 0.006))
                })
                .collect();
            neon(g, &frame, &line, 0.035, accent);
        }
        let corner = rounded(0.5, design.square);
        let pieces = cut.along * 4;
        let line: Vec<Vec3> = (0..=pieces)
            .map(|piece| {
                let share = 0.05 + 0.4 * piece as f32 / pieces as f32;
                let [x, y, wide, high] = station(design.shell, share);
                Vec3::new(
                    x,
                    y + high * corner.y + 0.006,
                    side * (wide * corner.x + 0.006),
                )
            })
            .collect();
        neon(g, &frame, &line, 0.03, accent);
    }
    // Along the rider's back, what a chaser sees best.
    let rider = &design.rider;
    let spine = (rider.shoulder - rider.hip).normalize_or(Vec3::X);
    let up = Vec3::new(-spine.y, spine.x, 0.0);
    let back: Vec<Vec3> = [(0.05, 0.155), (0.35, 0.172), (0.65, 0.18), (0.95, 0.178)]
        .into_iter()
        .map(|(share, out)| rider.hip.lerp(rider.shoulder, share) + up * out)
        .collect();
    neon(g, &frame, &back, 0.035, accent);
    // Round the fins and along the winglets' tips.
    for fin in design.fins {
        for &side in sides_of(fin.z) {
            neon(g, &frame, &fin_outline(fin, side)[1..], 0.035, accent);
        }
    }
    for winglet in design.winglets {
        for side in [-1.0f32, 1.0] {
            let outline = winglet_outline(winglet, side);
            neon(g, &frame, &outline[1..3], 0.04, accent);
        }
    }
    // Headlights in two slits either side of the nose; the tail light across the tail's end.
    let nose = design.shell[design.shell.len() - 1][0];
    let tail = design.shell[0][0];
    for side in [-1.0f32, 1.0] {
        let slit = |x: f32| {
            let [_, y, wide, high] = station_at(design.shell, x);
            let corner = rounded(0.45, design.square);
            Vec3::new(x, y + high * corner.y, side * (wide * corner.x + 0.008))
        };
        let points = [slit(nose - 0.62), slit(nose - 0.45), slit(nose - 0.28)];
        neon(g, &frame, &points, 0.045, Color::LinearRgba(HEADLIGHT));
        let [x, y, wide, high] = station_at(design.shell, tail + 0.14);
        g.bar(
            &frame,
            Vec3::new(x, y + 0.2 * high, side * (wide + 0.01)),
            Vec3::new(tail - 0.015, y + 0.2 * high, 0.0),
            0.05,
            Color::LinearRgba(TAIL_LIGHT),
        );
    }
    if let Some((x, y, half)) = design.light_bar {
        for lamp in 0..4 {
            let z = half * 0.75 * (lamp as f32 / 1.5 - 1.0);
            g.block(
                &frame,
                Vec3::new(x + 0.06, y - 0.04, z - 0.07),
                Vec3::new(x + 0.1, y + 0.04, z + 0.07),
                Color::LinearRgba(HEADLIGHT),
            );
        }
    }
    geometry
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A smooth surface is lit from outside, whichever way a limb points.
    #[test]
    fn limbs_and_skins_face_outward() {
        let cut = Cut::of(CarModel::Comet, Detail::STANDARD);
        for direction in [
            Vec3::X,
            -Vec3::X,
            Vec3::Y,
            Vec3::Z,
            Vec3::new(-0.4, 0.7, -0.5),
        ] {
            let mut g = Geometry::default();
            limb(&mut g, (-direction, direction), (0.3, 0.3), 1.0, cut, SUIT);
            for (at, normal) in g.positions().zip(g.normals()) {
                assert!(at.dot(normal) > 0.0, "{direction}: {at} {normal}");
            }
        }
        let mut g = Geometry::default();
        let ball = [
            [-1.0, 0.0, 0.02, 0.02],
            [0.0, 0.0, 0.8, 0.8],
            [1.0, 0.0, 0.02, 0.02],
        ];
        skin(&mut g, &ball, 0.0, 2.4, cut, (SUIT, SUIT));
        for (at, normal) in g.positions().zip(g.normals()) {
            assert!(at.dot(normal) > -1e-3, "{at} {normal}");
        }
    }
}
