//! The test mule: the car every driver is drawn in on a circuit of the test hall (since
//! v1.0.0-rc.59, the user's word: "voitures riches en polygones mais basiques").
//!
//! A plain shape, a rounded body, a rounded cabin, four round tires, but cut so fine and shaded so
//! smoothly that no facet shows; and the yellow and black roundels of a crash test on its doors, its
//! bonnet and its hubs. It keeps its driver's paint and neon.

use std::f32::consts::{PI, TAU};

use super::*;

/// What the rest of the model asks of a car: where its wheels and its thruster are. Its body is
/// drawn by [`hull`], from round surfaces rather than from these sections.
pub(super) const MULE: Design = Design {
    body: &[section(-2.2, 0.9, 0.34, 0.9), section(2.5, 0.9, 0.34, 0.7)],
    cabin: &[],
    axles: [axle(1.45, 1.24, 0.42, 0.36), axle(-1.4, 1.24, 0.42, 0.36)],
    wings: &[],
    fins: &[],
    nozzles: &[nozzle(-2.2, 0.55, 0.0, 0.3, 0.13)],
    stripe: &[],
    light_bar: None,
};

const TIRE: Color = Color::srgb(0.05, 0.05, 0.055);
const YELLOW: Color = Color::srgb(0.96, 0.78, 0.06);
const BLACK: Color = Color::srgb(0.03, 0.03, 0.03);

/// How square the body is, along and around: 2 is an ellipse, more is boxier.
const SQUARE: f32 = 4.5;
/// The middle of the body along the car, and how far it reaches either way.
const MIDDLE: f32 = 0.15;
const REACH: f32 = 2.35;

/// The point at `angle` of a rounded square of half a side 1.
fn rounded(angle: f32, square: f32) -> Vec2 {
    let power = |v: f32| v.signum() * v.abs().powf(2.0 / square);
    Vec2::new(power(angle.cos()), power(angle.sin()))
}

/// How far one way a rounded square still reaches, `share` of the way out the other.
fn left_over(share: f32) -> f32 {
    (1.0 - share.abs().min(1.0).powf(SQUARE)).powf(1.0 / SQUARE)
}

/// The body's half width, underside and top at `x`, before its ends are rounded off: a wedge, low
/// at the nose.
fn body_section(x: f32) -> (f32, f32, f32) {
    let share = ((x - MIDDLE) / REACH).clamp(-1.0, 1.0);
    (0.93 - 0.07 * share * share, 0.3, 0.97 - 0.13 * share)
}

/// How far out the flank stands at `x` and height `y`.
fn flank(x: f32, y: f32) -> f32 {
    let (half, bottom, top) = body_section(x);
    let round = left_over((x - MIDDLE) / REACH);
    let up = (y - (top + bottom) / 2.0) / ((top - bottom) / 2.0 * round);
    half * round * left_over(up)
}

/// How high the top stands at `x`, `z` out from the middle.
fn deck(x: f32, z: f32) -> f32 {
    let (half, bottom, top) = body_section(x);
    let round = left_over((x - MIDDLE) / REACH);
    (top + bottom) / 2.0 + (top - bottom) / 2.0 * round * left_over(z / (half * round))
}

/// Steps around a round part. Fine at every level: this car is its roundness.
fn steps(detail: Detail) -> usize {
    detail.wheel_sides.max(14) * 3
}

pub(super) fn hull(livery: &Livery, detail: Detail) -> Geometry {
    let mut geometry = Geometry::default();
    let g = &mut geometry;
    let around = steps(detail);
    let paint = livery.body;
    // The body, its foot dark.
    g.surface(
        around,
        around,
        |u, v| {
            let along = rounded((u - 0.5) * PI, SQUARE);
            let ring = rounded(v * TAU, SQUARE);
            let x = MIDDLE + REACH * along.y;
            let (half, bottom, top) = body_section(x);
            Vec3::new(
                x,
                (top + bottom) / 2.0 + (top - bottom) / 2.0 * along.x * ring.y,
                half * along.x * ring.x,
            )
        },
        |at| if at.y < 0.42 { GRAPHITE } else { paint },
    );
    // The cabin: glass all round, its roof painted.
    g.surface(
        around,
        around,
        |u, v| {
            let along = rounded((u - 0.5) * PI, 2.6);
            let ring = rounded(v * TAU, 2.8);
            Vec3::new(
                -0.35 + 1.25 * along.y,
                0.86 + 0.62 * along.x * ring.y,
                0.74 * along.x * ring.x,
            )
        },
        |at| if at.y > 1.4 { paint } else { GLASS },
    );
    // The thruster's housing, a ring round its mouth.
    let mouth = MULE.nozzles[0];
    let thick = 0.06;
    g.surface(
        around,
        12,
        |u, v| {
            let (a, b) = (u * TAU, -v * TAU);
            let out = thick + thick * b.cos();
            mouth.at
                + Vec3::new(
                    0.04 + thick * b.sin(),
                    (mouth.half.y + out) * a.sin(),
                    (mouth.half.x + out) * a.cos(),
                )
        },
        |_| GRAPHITE,
    );
    // The roundels: both doors and the bonnet.
    for side in [-1.0f32, 1.0] {
        roundel(g, around, 0.22, |p| {
            let (x, y) = (0.1 + p.x, 0.64 + p.y);
            Vec3::new(x, y, side * (flank(x, y) + 0.008))
        });
    }
    roundel(g, around, 0.3, |p| {
        let x = 1.6 + p.x;
        Vec3::new(x, deck(x, p.y) + 0.035, p.y)
    });
    geometry
}

/// The mark of a crash test: a disc in four quarters, yellow and black, in a black ring. `place`
/// lays it on a surface, facing away from the middle of the car.
fn roundel(g: &mut Geometry, around: usize, radius: f32, place: impl Fn(Vec2) -> Vec3) {
    let sides = around.div_ceil(4) * 4;
    let middle = place(Vec2::ZERO);
    let inside = if middle.y > 0.8 {
        Vec3::new(middle.x, 0.0, 0.0)
    } else {
        Vec3::new(middle.x, middle.y, 0.0)
    };
    for (inner, outer, ring) in [(0.0, 0.45, false), (0.45, 0.88, false), (0.88, 1.0, true)] {
        for side in 0..sides {
            let at = |index: usize, share: f32| {
                let angle = index as f32 / sides as f32 * TAU;
                place(Vec2::from_angle(angle) * radius * share)
            };
            let color = if ring || (side * 4 / sides).is_multiple_of(2) {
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

pub(super) fn wheels(detail: Detail) -> Geometry {
    let mut geometry = Geometry::default();
    let around = steps(detail);
    for axle in &MULE.axles {
        for side in [-1.0f32, 1.0] {
            let center = Vec3::new(
                axle.x,
                WHEEL_CLEARANCE + axle.radius,
                side * (axle.out - axle.width / 2.0),
            );
            // The tire, round at its shoulders.
            geometry.surface(
                around,
                16,
                |u, v| {
                    let across = rounded(v * TAU, 3.0);
                    let radius = axle.radius - 0.13 + 0.13 * across.x;
                    let angle = u * TAU;
                    center
                        + Vec3::new(
                            radius * angle.cos(),
                            radius * angle.sin(),
                            axle.width / 2.0 * across.y,
                        )
                },
                |_| TIRE,
            );
            // Its hub, marked so its turning would show.
            roundel(&mut geometry, around, axle.radius - 0.12, |p| {
                center + Vec3::new(p.x, p.y, side * (axle.width / 2.0 - 0.02))
            });
        }
    }
    geometry
}

pub(super) fn lights(livery: &Livery, detail: Detail) -> Geometry {
    let mut geometry = Geometry::default();
    let g = &mut geometry;
    let frame = Frame::new(Vec3::ZERO, Vec3::X, Vec3::Z);
    // The thruster's mouth, oval in its housing.
    let mouth = MULE.nozzles[0];
    g.surface(
        12,
        steps(detail),
        |u, v| {
            let (a, b) = ((u - 0.5) * PI, v * TAU);
            mouth.at
                + Vec3::new(
                    0.04 * a.sin(),
                    mouth.half.y * a.cos() * b.sin(),
                    mouth.half.x * a.cos() * b.cos(),
                )
        },
        |_| Color::LinearRgba(THRUSTER),
    );
    for side in [-1.0f32, 1.0] {
        // A neon line along each flank, a round headlight and a tail light.
        let pieces = steps(detail);
        let line: Vec<Vec3> = (0..=pieces)
            .map(|index| {
                let x = -1.95 + 4.1 * index as f32 / pieces as f32;
                Vec3::new(x, 0.46, side * (flank(x, 0.46) + 0.005))
            })
            .collect();
        neon(g, &frame, &line, 0.04, Color::LinearRgba(livery.accent));
        for (x, y, z, color) in [(2.42, 0.6, 0.5, HEADLIGHT), (-2.12, 0.74, 0.58, TAIL_LIGHT)] {
            let at = Vec3::new(x, y, side * z);
            g.surface(
                24,
                12,
                |u, v| {
                    let (a, b) = ((u - 0.5) * PI, v * TAU);
                    at + 0.1 * Vec3::new(a.sin(), a.cos() * b.sin(), a.cos() * b.cos())
                },
                |_| Color::LinearRgba(color),
            );
        }
    }
    geometry
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As big as what the simulation collides, clear of the road, rich at every level and still
    /// affordable for a full grid.
    #[test]
    fn the_mule_is_the_size_of_its_collisions_and_rich() {
        let livery = Livery {
            model: CarModel::Mule,
            body: PAINTS[0].1,
            accent: NEONS[1].1,
        };
        for detail in [Detail::VERY_LOW, Detail::STANDARD, Detail::ULTRA] {
            let hull = hull_geometry(&livery, detail);
            let wheels = wheels_geometry(&livery, detail);
            let (min, max) = hull.positions().chain(wheels.positions()).fold(
                (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
                |(min, max), point| (min.min(point), max.max(point)),
            );
            assert!(max.x > 2.1 && max.x < 2.75 && min.x > -2.35, "{min} {max}");
            assert!(max.z < 1.65 && min.z > -1.65 && min.y > 0.2, "{min} {max}");
            assert!(max.y > 1.3 && max.y < 1.65, "{max}");
            let triangles = hull.triangles() + wheels.triangles();
            assert!((8_000..50_000).contains(&triangles), "{triangles}");
        }
    }

    /// A smooth surface is lit from outside.
    #[test]
    fn a_smooth_surface_faces_outward() {
        let mut ball = Geometry::default();
        ball.surface(
            24,
            24,
            |u, v| {
                let (a, b) = ((u - 0.5) * PI, v * TAU);
                Vec3::new(a.sin(), a.cos() * b.sin(), a.cos() * b.cos())
            },
            |_| Color::WHITE,
        );
        for (at, normal) in ball.positions().zip(ball.normals()) {
            assert!(at.dot(normal) > 0.95, "{at} {normal}");
        }
    }
}
