//! The loading screen: every render pipeline a race needs, made before the first screen (since
//! v1.0.0-rc.23, the user's word on 2026-11-30: "Il faut faire quelque chose pour les temps de
//! freeze en web, c'est la compilation des shaders ? On compile tout au début avec une barre de
//! chargement non ?").
//!
//! A browser compiles a pipeline on the page's only thread, so each one made while racing froze
//! the race: the circuit, its city and the cars on entering a lobby (about sixty), then a turbo,
//! a car model seen for the first time. Natively Bevy makes them off the main thread
//! and nothing shows. So the game now draws, once, behind a loading screen, a piece of everything
//! a race shows -- a night circuit and its city, a surface of the test hall, every car, every turbo skin, a jump's
//! ring, a gauge -- in front of the camera as the menu sets it, with a fog as a race has, and
//! goes to the first screen once every pipeline is made and no new one has come for a moment.
//! The pipelines stay in the cache for the rest of the run. See docs/web.md#shaders-compiled-mid-race.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::render::render_resource::{CachedPipelineState, PipelineCache};
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::ui_render::ui_material::MaterialNode;
use racing_protocol::{CAR_MODELS, CarLook};
use racing_sim::track::{Track, TrackDescription};

use crate::i18n::tr;
use crate::quality::Quality;
use crate::race::CarAssets;
use crate::screen::Screen;
use crate::ui::gauges::{ArcMaterial, BarMaterial};
use crate::ui::theme::{self, Fonts};

/// The circuit drawn: an oval at night, so the road, walls, scenery and city of the circuits the
/// level editor makes are ready too. The test hall's own surface is drawn with the effects.
pub(crate) const NIGHT_CIRCUIT: &str = include_str!("warm_up/night.ron");

/// Where the scene is set, in front of the menu's camera (`ui/backdrop.rs`): the grid's first slot
/// this far down and ahead of it, the road running away from it.
const IN_FRONT: Vec3 = Vec3::new(0.0, -1.0, -16.0);

/// Frames with no pipeline waiting and none new before the next piece is set, or before the
/// loading is over: a mesh or a material takes a frame or two to reach the renderer, and only then
/// asks for its pipelines.
const SETTLE_FRAMES: u32 = 8;
const FINISH_FRAMES: u32 = 30;

/// However it goes, the first screen comes after this many seconds.
const GIVE_UP_SECONDS: f32 = 25.0;

pub struct WarmUpPlugin;

impl Plugin for WarmUpPlugin {
    fn build(&self, app: &mut App) {
        let pipelines = Pipelines::default();
        app.insert_resource(pipelines.clone())
            .init_resource::<Progress>()
            .add_systems(OnEnter(Screen::Loading), spawn_screen)
            .add_systems(
                Update,
                (advance, show_progress)
                    .chain()
                    .run_if(in_state(Screen::Loading)),
            )
            .add_systems(OnExit(Screen::Loading), clear);
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render
                .insert_resource(pipelines)
                .add_systems(Render, count.in_set(RenderSystems::Cleanup));
        }
    }
}

/// How many pipelines the renderer has made and how many it is still making, written by the
/// render world and read by the main one.
#[derive(Resource, Clone, Default)]
struct Pipelines {
    made: Arc<AtomicU32>,
    waiting: Arc<AtomicU32>,
}

fn count(cache: Res<PipelineCache>, pipelines: Res<Pipelines>) {
    let (mut made, mut waiting) = (0, 0);
    for pipeline in cache.pipelines() {
        match pipeline.state {
            CachedPipelineState::Queued | CachedPipelineState::Creating(_) => waiting += 1,
            CachedPipelineState::Ok(_) | CachedPipelineState::Err(_) => made += 1,
        }
    }
    pipelines.made.store(made, Ordering::Relaxed);
    pipelines.waiting.store(waiting, Ordering::Relaxed);
}

/// The pieces set in front of the camera, one after the other so the bar moves between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
enum Step {
    /// Waiting for the renderer to say what the machine is, the level fitted to it, and the
    /// assets made at startup.
    #[default]
    Start,
    Road,
    City,
    Cars,
    Effects,
    Done,
}

const STEPS: f32 = Step::Done as u8 as f32;

impl Step {
    fn next(self) -> Self {
        match self {
            Step::Start => Step::Road,
            Step::Road => Step::City,
            Step::City => Step::Cars,
            Step::Cars => Step::Effects,
            Step::Effects | Step::Done => Step::Done,
        }
    }
}

#[derive(Resource, Default)]
struct Progress {
    step: Step,
    /// Frames since anything changed: a piece set, a pipeline made or asked for.
    quiet: u32,
    last: (u32, u32),
    seconds: f32,
    shown: f32,
    track: Option<Arc<Track>>,
    landmarks: Option<crate::city::Landmarks>,
    /// When the first pipeline count was read, to say how many the loading made.
    first_made: Option<u32>,
}

/// Everything set for the loading, which goes with it.
#[derive(Component, Clone)]
struct WarmUpScene;

/// The parent everything is set under, placing the circuit's grid in front of the camera.
#[derive(Component)]
struct WarmUpRoot;

#[derive(Component)]
struct LoadingRing;

#[derive(Component)]
struct LoadingText;

fn spawn_screen(
    mut commands: Commands,
    fonts: Res<Fonts>,
    mut arcs: ResMut<Assets<ArcMaterial>>,
    mut bars: ResMut<Assets<BarMaterial>>,
    mut progress: ResMut<Progress>,
) {
    *progress = Progress::default();
    commands
        .spawn((
            DespawnOnExit(Screen::Loading),
            GlobalZIndex(1000),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: Val::Px(28.0),
                ..default()
            },
            BackgroundColor(Color::BLACK),
        ))
        .with_children(|screen| {
            screen.spawn((
                Text::new("RACING"),
                fonts.display(64.0),
                TextColor(theme::TEXT),
                theme::TEXT_SHADOW,
            ));
            // An unlit gauge in the corner, so the gauges' pipeline is made here too.
            screen.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    bottom: Val::Px(0.0),
                    width: Val::Px(2.0),
                    height: Val::Px(2.0),
                    ..default()
                },
                MaterialNode(bars.add(BarMaterial::new(4.0, true, 1.0))),
            ));
            screen.spawn((
                LoadingRing,
                Node {
                    width: Val::Px(84.0),
                    height: Val::Px(84.0),
                    ..default()
                },
                MaterialNode(arcs.add(ArcMaterial::ring(36.0, 5.0, 0.6, theme::NEON))),
            ));
            screen.spawn((
                LoadingText,
                Text::new(tr("LOADING")),
                fonts.caption(15.0),
                TextColor(theme::TEXT_DIM),
                theme::CAPTION_SPACING,
            ));
        });
}

#[allow(clippy::too_many_arguments)]
fn advance(
    mut commands: Commands,
    mut progress: ResMut<Progress>,
    pipelines: Res<Pipelines>,
    quality: Res<Quality>,
    time: Res<Time<Real>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut car_assets: Option<ResMut<CarAssets>>,
    turbo: Option<Res<crate::turbo_fx::TurboAssets>>,
    ring: Option<Res<crate::burst::RingMesh>>,
    roots: Query<Entity, With<WarmUpRoot>>,
    loose: Query<Entity, (With<WarmUpScene>, Without<ChildOf>, Without<WarmUpRoot>)>,
    mut next: ResMut<NextState<Screen>>,
) {
    progress.seconds += time.delta_secs();
    let now = (
        pipelines.made.load(Ordering::Relaxed),
        pipelines.waiting.load(Ordering::Relaxed),
    );
    progress.first_made.get_or_insert(now.0);
    if now != progress.last || now.1 > 0 {
        progress.quiet = 0;
    } else {
        progress.quiet += 1;
    }
    progress.last = now;

    // What spawn_scene and city::spawn leave at the top of the world goes under the root.
    if let Ok(root) = roots.single() {
        for entity in &loose {
            commands.entity(entity).insert(ChildOf(root));
        }
    }

    if progress.seconds > GIVE_UP_SECONDS {
        warn!(
            step = ?progress.step,
            made = now.0,
            waiting = now.1,
            "the loading took too long: going on without it"
        );
        next.set(Screen::Login);
        return;
    }
    if progress.step == Step::Done {
        if progress.quiet >= FINISH_FRAMES {
            info!(
                pipelines = now.0 - progress.first_made.unwrap_or(0),
                seconds = %format_args!("{:.1}", progress.seconds),
                "every pipeline made"
            );
            next.set(Screen::Login);
        }
        return;
    }
    let ready = match progress.step {
        Step::Start => {
            quality.is_applied() && car_assets.is_some() && turbo.is_some() && ring.is_some()
        }
        _ => progress.quiet >= SETTLE_FRAMES,
    };
    if !ready {
        return;
    }
    progress.step = progress.step.next();
    progress.quiet = 0;
    let detail = quality.level.look().detail;
    match progress.step {
        Step::Start | Step::Done => {}
        Step::Road => {
            let description: TrackDescription = match ron::from_str(NIGHT_CIRCUIT) {
                Ok(description) => description,
                Err(error) => {
                    error!("the loading's circuit cannot be read: {error}");
                    progress.step = Step::Done;
                    return;
                }
            };
            let track = match Track::build(&description) {
                Ok(track) => Arc::new(track),
                Err(error) => {
                    error!("the loading's circuit cannot be built: {error:?}");
                    progress.step = Step::Done;
                    return;
                }
            };
            // The grid's first slot in front of the camera, the road running away from it.
            let (slot, heading) = track.grid_slot(0);
            let at = crate::world::position(slot, track.point_at(track.grid_distance(0)).height);
            let forward = crate::world::rotation_on_surface(heading, Vec2::ZERO) * Vec3::X;
            let turn = Quat::from_rotation_arc(forward.normalize(), Vec3::NEG_Z);
            commands.spawn((
                WarmUpRoot,
                WarmUpScene,
                Transform::from_rotation(turn).with_translation(IN_FRONT - turn * at),
                Visibility::default(),
                DespawnOnExit(Screen::Loading),
            ));
            let (_, landmarks) = crate::track::spawn_scene(
                &mut commands,
                &mut meshes,
                &mut materials,
                &track,
                &description.scenery,
                detail,
                WarmUpScene,
            );
            progress.track = Some(track);
            progress.landmarks = Some(landmarks);
        }
        Step::City => {
            if let (Some(track), Some(landmarks)) = (&progress.track, &progress.landmarks) {
                crate::city::spawn(
                    &mut commands,
                    &mut meshes,
                    &mut materials,
                    track,
                    landmarks,
                    WarmUpScene,
                );
            }
        }
        Step::Cars => {
            let (Some(assets), Some(track)) = (car_assets.as_deref_mut(), &progress.track) else {
                return;
            };
            let Ok(root) = roots.single() else {
                return;
            };
            for model in 0..CAR_MODELS {
                let (slot, heading) = track.grid_slot(usize::from(model) + 1);
                let at = crate::world::position(slot, 0.0);
                let look = CarLook {
                    model,
                    ..CarLook::default()
                };
                crate::race::spawn_car(
                    &mut commands,
                    assets,
                    &mut meshes,
                    look,
                    None,
                    false,
                    (
                        WarmUpScene,
                        ChildOf(root),
                        Transform::from_translation(at)
                            .with_rotation(crate::world::rotation_on_surface(heading, Vec2::ZERO)),
                        Visibility::default(),
                    ),
                );
            }
        }
        Step::Effects => {
            let (Some(turbo), Some(ring)) = (turbo, ring) else {
                return;
            };
            let Ok(root) = roots.single() else {
                return;
            };
            let Some(track) = &progress.track else {
                return;
            };
            let (slot, heading) = track.grid_slot(0);
            let at = crate::world::position(slot, 0.0);
            let facing = crate::world::rotation_on_surface(heading, Vec2::ZERO);
            let place = Transform::from_translation(at).with_rotation(facing);
            // Every turbo skin, burning.
            for layers in &turbo.meshes {
                for mesh in layers {
                    commands.spawn((
                        WarmUpScene,
                        ChildOf(root),
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(turbo.material.clone()),
                        place,
                        NotShadowCaster,
                    ));
                }
            }
            // A textured surface of the test hall.
            let (mesh, material) =
                crate::track::lab::sample(&mut meshes, &mut materials, &mut images);
            commands.spawn((
                WarmUpScene,
                ChildOf(root),
                Mesh3d(mesh),
                MeshMaterial3d(material),
                place,
            ));
            // A drift mark.
            let mark = crate::skid_marks::geometry(
                &[[
                    Vec3::new(-1.0, 0.04, -0.2),
                    Vec3::new(-1.0, 0.04, 0.2),
                    Vec3::new(-3.0, 0.04, 0.2),
                    Vec3::new(-3.0, 0.04, -0.2),
                ]],
                bevy::color::LinearRgba::BLACK,
            );
            commands.spawn((
                WarmUpScene,
                ChildOf(root),
                Mesh3d(meshes.add(mark.into_mesh())),
                MeshMaterial3d(materials.add(crate::skid_marks::material())),
                place,
                NotShadowCaster,
            ));
            // A jump's ring.
            commands.spawn((
                WarmUpScene,
                ChildOf(root),
                Mesh3d(ring.0.clone()),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: Color::BLACK,
                    unlit: true,
                    alpha_mode: AlphaMode::Add,
                    cull_mode: None,
                    ..default()
                })),
                place,
                NotShadowCaster,
            ));
        }
    }
}

/// The ring and the percentage: the steps passed, and the pipelines made of those asked for, never
/// going back.
fn show_progress(
    mut progress: ResMut<Progress>,
    pipelines: Res<Pipelines>,
    rings: Query<&MaterialNode<ArcMaterial>, With<LoadingRing>>,
    mut arcs: ResMut<Assets<ArcMaterial>>,
    mut texts: Query<&mut Text, With<LoadingText>>,
) {
    let made = pipelines.made.load(Ordering::Relaxed) as f32;
    let waiting = pipelines.waiting.load(Ordering::Relaxed) as f32;
    let steps = progress.step as u8 as f32 / STEPS;
    let share = if made + waiting > 0.0 {
        made / (made + waiting)
    } else {
        1.0
    };
    let target = (0.85 * steps + 0.15 * share * steps).min(0.99);
    progress.shown = progress.shown.max(target);
    for ring in &rings {
        if let Some(mut arc) = arcs.get_mut(&ring.0) {
            arc.set_share(progress.shown);
        }
    }
    for mut text in &mut texts {
        let label = format!("{}  {:.0}%", tr("LOADING"), progress.shown * 100.0);
        if text.0 != label {
            text.0 = label;
        }
    }
}

fn clear(mut progress: ResMut<Progress>) {
    progress.track = None;
    progress.landmarks = None;
}
