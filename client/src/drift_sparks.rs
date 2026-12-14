//! Drift sparks (since v1.0.0-rc.48, the user's word "améliorer le drift encore et toujours", on
//! the proposal of tiers in blue, orange and violet): while a car drifts, sparks spray from both
//! rear corners of its body in the color of the tier its charge has reached
//! (`project_racing_sim::car::DRIFT_TIERS`), so every player reads at a glance how much a drift
//! will pay, their own and everyone else's. None before the first tier, more and bigger at each.
//! Drawn only: the simulation never sees them.
//!
//! The pieces hang under the body `turbo_fx::TurboSkinned` marks, like the turbo's, and follow
//! the race as it is shown: the player's own car from its prediction, the others from the
//! snapshots.

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use project_racing_protocol::CarId;
use project_racing_sim::car::{Car, drift_tier};

use crate::geometry::Geometry;
use crate::lobby::CurrentLobby;
use crate::race::RaceView;
use crate::turbo_fx::TurboSkinned;
use crate::ui::gauges::tier_color;

/// Sparks on each side of a car.
const PER_SIDE: usize = 12;

/// How many of a side's sparks show at each tier, from the first.
const SHOWN: [usize; 3] = [5, 8, PER_SIDE];

/// Half the width of a car's tail, where the sparks leave it, in meters.
const HALF_WIDTH: f32 = 1.05;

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
}

pub struct DriftSparksPlugin;

impl Plugin for DriftSparksPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, create_assets)
            .add_systems(Update, (dress_cars, spray).chain());
    }
}

fn create_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mesh = meshes.add(spark().into_mesh());
    let materials = [1, 2, 3].map(|tier| {
        // Brighter than white so it blooms, and added to what is behind, as the turbo's are.
        let color = LinearRgba::from(tier_color(tier)) * 6.0;
        materials.add(StandardMaterial {
            base_color: Color::LinearRgba(LinearRgba { alpha: 1.0, ..color }),
            unlit: true,
            alpha_mode: AlphaMode::Add,
            cull_mode: None,
            ..default()
        })
    });
    commands.insert_resource(SparkAssets { mesh, materials });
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

/// The tier `car` shows: its own if the player drives it, from its prediction; from the
/// snapshot's gauge otherwise.
fn tier_of(view: &RaceView, lobby: &CurrentLobby, id: CarId) -> u8 {
    let membership = lobby.0.as_ref();
    let tuning = membership.and_then(|membership| membership.state.as_ref()).map(|state| &state.tuning);
    if let (Some(own), Some(tuning), Some(membership)) = (view.own_car.as_ref(), tuning, membership)
        && membership.car == id
    {
        return own_tier(own, tuning);
    }
    view.cars
        .iter()
        .find(|car| car.id == id)
        .filter(|car| car.car.is_drifting() && !car.car.is_airborne())
        .map_or(0, |car| drift_tier(car.drift_gauge))
}

fn own_tier(car: &Car, tuning: &project_racing_sim::car::CarTuning) -> u8 {
    if car.is_airborne() {
        0
    } else {
        car.drift_tier(tuning)
    }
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
    let mut tiers: Vec<(CarId, u8)> = Vec::new();
    for (spark, mut transform, mut visibility, mut material) in &mut sparks {
        let tier = match tiers.iter().find(|(id, _)| *id == spark.car) {
            Some((_, tier)) => *tier,
            None => {
                let tier = tier_of(&view, &lobby, spark.car);
                tiers.push((spark.car, tier));
                tier
            }
        };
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

    /// More sparks at each tier, all of them at the last.
    #[test]
    fn each_tier_shows_more_sparks() {
        assert!(SHOWN.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(SHOWN[2], PER_SIDE);
    }
}
