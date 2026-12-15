//! Drift sparks (since v1.0.0-rc.48, the user's word "améliorer le drift encore et toujours", on
//! the proposal of tiers in blue, orange and violet): while a car drifts, sparks spray from both
//! rear corners of its body in the color of the tier its charge has reached
//! (`racing_sim::car::DRIFT_TIERS`), so every player reads at a glance how much a drift
//! will pay, their own and everyone else's. None before the first tier, more and bigger at each.
//! Drawn only: the simulation never sees them.
//!
//! And smoke (the same version, the user's pick of "plus de toucher [...] les étincelles et la
//! fumée suivent la charge"): from the first moment of a drift, puffs roll off both rear corners,
//! more of them, bigger and longer-lived as the charge grows, pale at first and taking on the
//! tier's color.
//!
//! The pieces hang under the body `turbo_fx::TurboSkinned` marks, like the turbo's, and follow
//! the race as it is shown: the player's own car from its prediction, the others from the
//! snapshots.

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use racing_protocol::CarId;
use racing_sim::car::{Car, CarTuning, drift_tier};

use crate::geometry::Geometry;
use crate::lobby::CurrentLobby;
use crate::race::RaceView;
use crate::turbo_fx::TurboSkinned;
use crate::ui::gauges::tier_color;

/// Sparks on each side of a car.
const PER_SIDE: usize = 12;

/// How many of a side's sparks show at each tier, from the first.
const SHOWN: [usize; 3] = [5, 8, PER_SIDE];

/// Half the width of a bike's rear wheel and a little more, where the sparks leave it, in meters.
const HALF_WIDTH: f32 = 0.35;

/// Puffs of smoke on each side of a car.
const PUFFS: usize = 8;

/// One puff of smoke.
#[derive(Component)]
struct Puff {
    car: CarId,
    side: f32,
    index: usize,
    rear: f32,
}

/// One spark.
#[derive(Component)]
struct Spark {
    car: CarId,
    /// -1 on the left, 1 on the right.
    side: f32,
    index: usize,
    rear: f32,
}

/// The spark's mesh, and one material per tier.
#[derive(Resource)]
pub(crate) struct SparkAssets {
    pub(crate) mesh: Handle<Mesh>,
    pub(crate) materials: [Handle<StandardMaterial>; 3],
    /// A soft round puff, and its material before the first tier and at each.
    pub(crate) puff: Handle<Mesh>,
    pub(crate) smoke: [Handle<StandardMaterial>; 4],
}

pub struct DriftSparksPlugin;

impl Plugin for DriftSparksPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, create_assets)
            .add_systems(Update, (dress_cars, (spray, smoke)).chain());
    }
}

fn create_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mesh = meshes.add(spark().into_mesh());
    let sparks = [1, 2, 3].map(|tier| {
        // Brighter than white so it blooms, and added to what is behind, as the turbo's are.
        let color = LinearRgba::from(tier_color(tier)) * 6.0;
        materials.add(StandardMaterial {
            base_color: Color::LinearRgba(LinearRgba {
                alpha: 1.0,
                ..color
            }),
            unlit: true,
            alpha_mode: AlphaMode::Add,
            cull_mode: None,
            ..default()
        })
    });
    let puff = meshes.add(puff().into_mesh());
    let smoke = [0, 1, 2, 3].map(|tier| {
        // Dim and added, so puffs over one another thicken into a haze: a pale grey, then more
        // and more of the tier's color.
        let grey = LinearRgba::rgb(0.5, 0.55, 0.65);
        let tint = LinearRgba::from(tier_color(tier));
        let share = [0.15, 0.45, 0.55, 0.65][usize::from(tier)];
        let color = grey * (1.0 - share) + tint * share;
        materials.add(StandardMaterial {
            base_color: Color::LinearRgba(LinearRgba {
                alpha: 1.0,
                ..color * 0.12
            }),
            unlit: true,
            alpha_mode: AlphaMode::Add,
            cull_mode: None,
            ..default()
        })
    });
    commands.insert_resource(SparkAssets {
        mesh,
        materials: sparks,
        puff,
        smoke,
    });
}

/// A spark at unit size: three crossed diamonds, white in the middle and dark at the tips, the
/// material giving it its tier's color.
fn spark() -> Geometry {
    let bright = Color::WHITE;
    let dark = Color::BLACK;
    let mut geometry = Geometry::default();
    for (up, side) in [(Vec3::Y, Vec3::Z), (Vec3::Y, Vec3::X), (Vec3::X, Vec3::Z)] {
        geometry.quad_shaded(
            [up, side, -up, -side],
            up.cross(side),
            [dark, bright, dark, bright],
        );
    }
    geometry
}

/// A puff at unit size: three crossed discs, bright in the middle and fading to nothing at the
/// rim, so it reads as a soft ball from any side.
fn puff() -> Geometry {
    let middle = Color::WHITE;
    let rim = Color::BLACK;
    let mut geometry = Geometry::default();
    let sides = 10;
    for (a, b) in [(Vec3::Y, Vec3::Z), (Vec3::Y, Vec3::X), (Vec3::X, Vec3::Z)] {
        let normal = a.cross(b);
        for i in 0..sides {
            let (u, v) = (
                i as f32 / sides as f32 * std::f32::consts::TAU,
                (i + 1) as f32 / sides as f32 * std::f32::consts::TAU,
            );
            let p = a * u.cos() + b * u.sin();
            let q = a * v.cos() + b * v.sin();
            geometry.quad_shaded(
                [Vec3::ZERO, p, q, Vec3::ZERO],
                normal,
                [middle, rim, rim, middle],
            );
        }
    }
    geometry
}

/// Gives every newly drawn car in a race its sparks, hidden until it drifts.
fn dress_cars(
    mut commands: Commands,
    cars: Query<(Entity, &TurboSkinned), Added<TurboSkinned>>,
    assets: Option<Res<SparkAssets>>,
) {
    let Some(assets) = assets else {
        return;
    };
    for (body, skinned) in &cars {
        let Some(car) = skinned.car else {
            continue;
        };
        commands.entity(body).with_children(|parts| {
            for side in [-1.0, 1.0] {
                for index in 0..PUFFS {
                    parts.spawn((
                        Puff {
                            car,
                            side,
                            index,
                            rear: skinned.rear,
                        },
                        Mesh3d(assets.puff.clone()),
                        MeshMaterial3d(assets.smoke[0].clone()),
                        Transform::default(),
                        Visibility::Hidden,
                        NotShadowCaster,
                    ));
                }
                for index in 0..PER_SIDE {
                    parts.spawn((
                        Spark {
                            car,
                            side,
                            index,
                            rear: skinned.rear,
                        },
                        Mesh3d(assets.mesh.clone()),
                        MeshMaterial3d(assets.materials[0].clone()),
                        Transform::default(),
                        Visibility::Hidden,
                        NotShadowCaster,
                    ));
                }
            }
        });
    }
}

/// Where a spark is and how big, `t` seconds into the app's clock, at `tier` (1 to 3): each
/// leaves the corner in turn, flies back and out, rises a little and falls, and dies away.
fn place(spark: &Spark, t: f32, tier: u8) -> Transform {
    let i = spark.index as f32;
    // A spark of its own pace and angle, so the spray never looks like a pattern.
    let seed = (i * 12.9898 + spark.side * 78.233).sin() * 43_758.547;
    let jitter = seed - seed.floor();
    let phase = (t * (2.6 + jitter) + i / PER_SIDE as f32).fract();
    let reach = 2.2 + 0.6 * f32::from(tier);
    let x = spark.rear + 0.2 - phase * reach;
    let y = -0.05 + phase * (1.1 + jitter) - phase * phase * 1.6;
    let z = spark.side * (HALF_WIDTH + phase * (0.4 + 0.9 * jitter));
    let size = (0.16 + 0.06 * f32::from(tier)) * (1.0 - phase);
    Transform::from_xyz(x, y, z).with_scale(Vec3::splat(size))
}

/// How far `car`'s drift is charged, as the share of the longest boost it would pay, or `None`
/// while it does not drift on the road: the player's own from its prediction, the others' from
/// the snapshot's gauge.
fn drift_of(view: &RaceView, lobby: &CurrentLobby, id: CarId) -> Option<f32> {
    let membership = lobby.0.as_ref();
    let tuning = membership
        .and_then(|membership| membership.state.as_ref())
        .map(|state| &state.tuning);
    if let (Some(own), Some(tuning), Some(membership)) = (view.own_car.as_ref(), tuning, membership)
        && membership.car == id
    {
        return own_share(own, tuning);
    }
    view.cars
        .iter()
        .find(|car| car.id == id)
        .filter(|car| car.car.is_drifting() && !car.car.is_airborne())
        .map(|car| car.drift_gauge)
}

fn own_share(car: &Car, tuning: &CarTuning) -> Option<f32> {
    if !car.is_drifting() || car.is_airborne() || tuning.drift_max_boost <= 0.0 {
        return None;
    }
    Some((car.pending_boost(tuning) / tuning.drift_max_boost).clamp(0.0, 1.0))
}

/// Every drifting car's charge this frame, looked up once a car.
fn drifts(
    view: &RaceView,
    lobby: &CurrentLobby,
    ids: impl Iterator<Item = CarId>,
) -> Vec<(CarId, Option<f32>)> {
    let mut found: Vec<(CarId, Option<f32>)> = Vec::new();
    for id in ids {
        if !found.iter().any(|(seen, _)| *seen == id) {
            found.push((id, drift_of(view, lobby, id)));
        }
    }
    found
}

/// Every spark where its car's drift puts it, in its tier's color, or hidden.
fn spray(
    view: Res<RaceView>,
    lobby: Res<CurrentLobby>,
    time: Res<Time>,
    assets: Option<Res<SparkAssets>>,
    mut sparks: Query<(
        &Spark,
        &mut Transform,
        &mut Visibility,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let Some(assets) = assets else {
        return;
    };
    let t = time.elapsed_secs();
    let charges = drifts(&view, &lobby, sparks.iter().map(|(spark, ..)| spark.car));
    for (spark, mut transform, mut visibility, mut material) in &mut sparks {
        let tier = charges
            .iter()
            .find(|(id, _)| *id == spark.car)
            .and_then(|(_, share)| *share)
            .map_or(0, drift_tier);
        if tier == 0 || spark.index >= SHOWN[usize::from(tier) - 1] {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        let wanted = &assets.materials[usize::from(tier) - 1];
        if material.0 != *wanted {
            material.0 = wanted.clone();
        }
        visibility.set_if_neq(Visibility::Inherited);
        *transform = place(spark, t, tier);
    }
}

/// Where a puff is and how big, `t` seconds into the app's clock, the drift charged to `share`:
/// each rolls off the rear corner in turn, drifts back and up and out, swelling, then thins away.
/// The more charged the drift, the bigger the puffs and the farther they go.
fn place_puff(puff: &Puff, t: f32, share: f32) -> Transform {
    let i = puff.index as f32;
    let seed = (i * 7.31 + puff.side * 19.17).sin() * 24_634.634;
    let jitter = seed - seed.floor();
    let phase = (t * (1.3 + 0.4 * jitter) + i / PUFFS as f32).fract();
    let reach = 3.0 + 3.0 * share;
    let x = puff.rear + 0.3 - phase * reach;
    let y = 0.1 + phase * (0.6 + 0.6 * jitter);
    let z = puff.side * (HALF_WIDTH - 0.2 + phase * (0.8 + 0.8 * jitter));
    // Swells from small, and thins away over the last third.
    let swell = (0.35 + 1.4 * phase) * (0.7 + 0.5 * share);
    let fade = ((1.0 - phase) * 3.0).min(1.0);
    Transform::from_xyz(x, y, z).with_scale(Vec3::splat(swell * fade))
}

/// How many of a side's puffs show for a drift charged to `share`: a few from the start, all of
/// them once it pays the most.
fn puffs_shown(share: f32) -> usize {
    (3.0 + share * (PUFFS - 3) as f32).round() as usize
}

/// Every puff where its car's drift puts it, in the color of its tier, or hidden.
fn smoke(
    view: Res<RaceView>,
    lobby: Res<CurrentLobby>,
    time: Res<Time>,
    assets: Option<Res<SparkAssets>>,
    mut puffs: Query<(
        &Puff,
        &mut Transform,
        &mut Visibility,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let Some(assets) = assets else {
        return;
    };
    let t = time.elapsed_secs();
    let charges = drifts(&view, &lobby, puffs.iter().map(|(puff, ..)| puff.car));
    for (puff, mut transform, mut visibility, mut material) in &mut puffs {
        let share = charges
            .iter()
            .find(|(id, _)| *id == puff.car)
            .and_then(|(_, share)| *share);
        let Some(share) = share.filter(|share| puff.index < puffs_shown(*share)) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let wanted = &assets.smoke[usize::from(drift_tier(share))];
        if material.0 != *wanted {
            material.0 = wanted.clone();
        }
        visibility.set_if_neq(Visibility::Inherited);
        *transform = place_puff(puff, t, share);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every spark leaves the car's tail and stays behind it and beside it, never ahead of the car
    /// nor inside its body, and dies away as it goes.
    #[test]
    fn the_sparks_spray_back_and_out_from_the_tail() {
        for side in [-1.0, 1.0] {
            for index in 0..PER_SIDE {
                let spark = Spark {
                    car: CarId(0),
                    side,
                    index,
                    rear: -2.0,
                };
                for tier in 1..=3 {
                    for t in [0.0, 0.21, 0.9, 3.7] {
                        let placed = place(&spark, t, tier);
                        assert!(placed.translation.x <= -1.7, "{placed:?}");
                        assert!(placed.translation.z * side >= HALF_WIDTH - 1e-4);
                        assert!(placed.scale.x >= 0.0 && placed.scale.x < 0.4);
                    }
                }
            }
        }
    }

    /// Smoke rolls back from the tail and out to its side, more and bigger as the drift charges.
    #[test]
    fn the_smoke_grows_with_the_charge() {
        assert!(puffs_shown(0.0) >= 2 && puffs_shown(0.0) < puffs_shown(0.5));
        assert_eq!(puffs_shown(1.0), PUFFS);
        for side in [-1.0, 1.0] {
            for index in 0..PUFFS {
                let puff = Puff {
                    car: CarId(0),
                    side,
                    index,
                    rear: -2.0,
                };
                for t in [0.0, 0.33, 1.7] {
                    let small = place_puff(&puff, t, 0.0);
                    let big = place_puff(&puff, t, 1.0);
                    assert!(big.translation.x <= -1.6 && small.translation.x <= -1.6);
                    assert!(big.translation.z * side > 0.0);
                    assert!(big.scale.x >= small.scale.x && big.scale.x < 4.0);
                }
            }
        }
    }

    /// More sparks at each tier, all of them at the last.
    #[test]
    fn each_tier_shows_more_sparks() {
        assert!(SHOWN.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(SHOWN[2], PER_SIDE);
    }
}
