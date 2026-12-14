//! The results between two races, as a page of their own (since v1.0.0-rc.41, the user's word on
//! 2026-12-09: "Un page fixe stylisée, avec tout le monde montré dans une liste et sa voiture en
//! petit à coté, sauf le premier, très en évidence, et le deuxième grand mais plus petit").
//!
//! The winner has a large card of their own, their car large in it; the second a card nearly as
//! large under it; everyone else a row of the list beside them, their car small at its head. Each
//! card and row says the position, the name, the time and, in a ranked match, what the race did to
//! the rating. Under it all, the countdown to what comes next and what the race paid the player.
//!
//! The cars are the real ones, in their looks; the first two turn slowly, as on a podium (the
//! user's word: "A. mais que pour premier et deuxieme"), the list's stand still. They are drawn by the one camera
//! there is, which the page takes away from the race to a stage of its own, high above the city
//! and out of sight of it, with only the sky behind: every frame each car is set in front of the
//! camera where its slot of the page is, and scaled to fill it. The slots have no background, so
//! the cars show through the page, whose cards hold the words.

use std::f32::consts::PI;

use bevy::prelude::*;
use bevy::transform::TransformSystems;
use bevy::ui::{ComputedNode, UiGlobalTransform};
use project_racing_protocol::ranked::Tier;
use project_racing_protocol::rewards::{self, Reward};
use project_racing_protocol::{CarId, CarLook, LobbyPhase, RaceResult, RatingChange};
use project_racing_sim::TICK_RATE;

use super::hud::{Kind, name_color, ordinal, race_time};
use super::theme::{self, Fonts};
use super::touch::Touchscreen;
use crate::camera::{CameraPlaced, MainCamera};
use crate::car_model::CarModel;
use crate::lobby::{CurrentLobby, Membership, PlayerProgress};
use crate::race::{CarAssets, RaceView, spawn_car};
use crate::screen::Screen;
use crate::sound::horn::HORNS;

/// Where the camera stands while the page is shown: far above everything on a circuit, beyond
/// the kilometer past which it sees nothing, so only the sky, which follows it, is behind the cars.
const STAGE: Vec3 = Vec3::new(0.0, 5000.0, 0.0);
/// How far in front of the camera the cars stand, in meters, and the field of view they are seen
/// through: narrow, so a car at the edge of the screen is not stretched.
const STAGE_DEPTH: f32 = 20.0;
const STAGE_FOV: f32 = 30.0 * PI / 180.0;
/// A car's length, in meters at scale one, which its slot's width is filled with.
const CAR_LENGTH: f32 = 4.6;
/// Its slot is filled to this share, so it turns without touching the slot's edges.
const FILL: f32 = 0.74;
/// How much of a slot's height a car's length may take, so it is not too tall for a narrow slot.
const LENGTH_PER_HEIGHT: f32 = 1.9;
/// How high above its origin the middle of a car stands, in its lengths: it is centered in its
/// slot by its middle.
const CAR_MIDDLE: f32 = 0.12;
/// How far the cars are tipped toward the camera, so they are seen from a little above, and how
/// fast they turn, in radians per second.
const TILT: f32 = 0.38;
const TURN: f32 = 0.35;
/// How a car of the list stands: three quarters from the front, its nose to the right.
const STILL: f32 = -0.6;

/// The winner's gold, the second's silver and the third's bronze.
const GOLD: Color = theme::AMBER;
const SILVER: Color = Color::srgb(0.8, 0.85, 0.95);
const BRONZE: Color = Color::srgb(0.85, 0.52, 0.28);

pub struct PodiumPlugin;

impl Plugin for PodiumPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ShownResults>()
            .add_systems(OnExit(Screen::Lobby), |mut shown: ResMut<ShownResults>| {
                shown.0 = None;
            })
            .add_systems(
                Update,
                (show_page, update_page)
                    .chain()
                    .run_if(in_state(Screen::Lobby)),
            )
            .add_systems(
                PostUpdate,
                (
                    // Before the camera's projection is worked out from its field of view.
                    stage_camera
                        .in_set(CameraPlaced)
                        .before(bevy::camera::CameraUpdateSystems),
                    place_cars.after(CameraPlaced),
                )
                    .before(TransformSystems::Propagate)
                    .run_if(in_state(Screen::Lobby)),
            );
    }
}

/// The results shown, by the tick they end on: a new race's results are a new page.
#[derive(Resource, Default)]
struct ShownResults(Option<u32>);

/// Everything the page is made of, its nodes, its cars and its light, gone with it.
#[derive(Component)]
struct PodiumPart;

/// A car on the page, standing where its slot is.
#[derive(Component)]
struct PodiumCar {
    slot: Entity,
    /// Where it starts its turn, so no two cars turn alike.
    phase: f32,
    /// Only the first two turn, shown off as on a podium; the list's cars stand still.
    turns: bool,
}

/// The lines of the page that change while it is shown.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum PodiumText {
    /// What comes next, and when: the next race, or back to the menu after a ranked match.
    Footer,
    /// What the race paid the player, and what it unlocked.
    Reward,
}

/// Where a player finished, and how much of the page they get.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    First,
    Second,
    /// Third and after: a row of the list.
    Listed,
}

impl Place {
    fn of(index: usize) -> Self {
        match index {
            0 => Self::First,
            1 => Self::Second,
            _ => Self::Listed,
        }
    }
}

/// One player on the page.
#[derive(Debug, Clone, PartialEq)]
struct Entry {
    /// Counted from 1.
    position: usize,
    place: Place,
    nickname: String,
    time_ms: Option<u32>,
    /// `None` for a player gone from the lobby since, whose car is no longer known.
    look: Option<CarLook>,
    own: bool,
    kind: Kind,
    /// What the race did to their rating, in a ranked match.
    rating: Option<i32>,
}

/// Everyone on the page, best first, as the results list them.
fn entries(
    membership: &Membership,
    results: &[RaceResult],
    ratings: &[RatingChange],
) -> Vec<Entry> {
    results
        .iter()
        .enumerate()
        .map(|(index, result)| {
            let player = membership.player(result.car);
            Entry {
                position: index + 1,
                place: Place::of(index),
                nickname: result.nickname.clone(),
                time_ms: result.time_ms,
                look: player.map(|player| player.look),
                own: result.car == membership.car,
                kind: player.map_or(Kind::Account, Kind::of),
                rating: rating_change(ratings, result.car),
            }
        })
        .collect()
}

fn rating_change(ratings: &[RatingChange], car: CarId) -> Option<i32> {
    ratings
        .iter()
        .find(|change| change.car == car)
        .map(|change| change.after - change.before)
}

/// The color a position is written in: gold, silver and bronze for the first three.
fn position_color(position: usize) -> Color {
    match position {
        1 => GOLD,
        2 => SILVER,
        3 => BRONZE,
        _ => theme::TEXT,
    }
}

fn time_text(time_ms: Option<u32>) -> (String, Color) {
    match time_ms {
        Some(time_ms) => (race_time(time_ms), theme::TEXT),
        None => ("DID NOT FINISH".into(), theme::TEXT_FAINT),
    }
}

fn rating_text(rating: Option<i32>) -> (String, Color) {
    match rating {
        Some(gained) if gained >= 0 => (format!("{gained:+}"), theme::GREEN),
        Some(gained) => (format!("{gained:+}"), theme::RED),
        None => (String::new(), theme::TEXT),
    }
}

/// The scale that fits a car in a slot `slot` logical pixels large, standing `depth` meters in
/// front of a camera whose view is `viewport_height` logical pixels high through `fov` radians.
fn car_scale(slot: Vec2, viewport_height: f32, fov: f32, depth: f32) -> f32 {
    let meters_per_pixel = 2.0 * depth * (fov / 2.0).tan() / viewport_height.max(1.0);
    let length = slot.x.min(slot.y * LENGTH_PER_HEIGHT) * FILL * meters_per_pixel;
    length / CAR_LENGTH
}

/// What the results say right now, if they are what the lobby is showing.
fn results_of(current: &CurrentLobby) -> Option<(&Membership, &LobbyPhase)> {
    let membership = current.0.as_ref()?;
    let phase = &membership.state.as_ref()?.phase;
    matches!(phase, LobbyPhase::Results { .. }).then_some((membership, phase))
}

/// Builds the page when results come, and takes it down when they go.
#[allow(clippy::too_many_arguments)]
fn show_page(
    mut commands: Commands,
    current: Res<CurrentLobby>,
    mut shown: ResMut<ShownResults>,
    parts: Query<Entity, With<PodiumPart>>,
    fonts: Res<Fonts>,
    touchscreen: Res<Touchscreen>,
    assets: Option<ResMut<CarAssets>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let results = results_of(&current);
    let wanted = results.and_then(|(_, phase)| match phase {
        LobbyPhase::Results { end_tick, .. } => Some(*end_tick),
        _ => None,
    });
    if wanted == shown.0 {
        return;
    }
    shown.0 = wanted;
    for part in &parts {
        commands.entity(part).despawn();
    }
    let Some((
        membership,
        LobbyPhase::Results {
            results, ratings, ..
        },
    )) = results
    else {
        return;
    };
    let entries = entries(membership, results, ratings);
    let slots = spawn_page(&mut commands, &fonts, *touchscreen, &entries);

    let Some(mut assets) = assets else {
        return;
    };
    for (index, (slot, look, place)) in slots.into_iter().enumerate() {
        let Some(look) = look else {
            continue;
        };
        spawn_car(
            &mut commands,
            &mut assets,
            &mut meshes,
            look,
            None,
            false,
            (
                PodiumPart,
                PodiumCar {
                    slot,
                    phase: -0.7 + index as f32 * 1.3,
                    turns: place != Place::Listed,
                },
                Transform::from_translation(STAGE),
                // Shown once it has found its slot.
                Visibility::Hidden,
            ),
        );
    }
    // A light over the stage, a little in front of the cars, so their tops and noses catch it.
    commands.spawn((
        PodiumPart,
        PointLight {
            intensity: 1_400_000.0,
            range: 60.0,
            color: Color::srgb(0.88, 0.92, 1.0),
            ..default()
        },
        Transform::from_translation(STAGE + Vec3::new(-3.0, 9.0, -STAGE_DEPTH + 8.0)),
    ));
}

/// Lays the page out, and returns every car's slot with the look of the car to put in it and the
/// place it is for.
fn spawn_page(
    commands: &mut Commands,
    fonts: &Fonts,
    touchscreen: Touchscreen,
    entries: &[Entry],
) -> Vec<(Entity, Option<CarLook>, Place)> {
    let pick = |desk: f32, phone: f32| touchscreen.pick(desk, phone);
    let mut slots = Vec::new();
    commands
        .spawn((
            PodiumPart,
            DespawnOnExit(Screen::Lobby),
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                // Clear of the player's card in the top right corner.
                padding: UiRect {
                    left: px(pick(40.0, 24.0)),
                    right: px(pick(40.0, 24.0)),
                    top: px(pick(72.0, 46.0)),
                    bottom: px(pick(22.0, 12.0)),
                },
                row_gap: px(pick(12.0, 6.0)),
                ..default()
            },
        ))
        .with_children(|page| {
            page.spawn((
                Text::new("RESULTS"),
                fonts.display(pick(40.0, 26.0)),
                TextColor(theme::TEXT),
                TextShadow {
                    offset: Vec2::new(3.0, 3.0),
                    color: theme::GREEN.with_alpha(0.6),
                },
            ));
            page.spawn(Node {
                flex_grow: 1.0,
                min_height: px(0),
                column_gap: px(pick(24.0, 14.0)),
                ..default()
            })
            .with_children(|body| {
                // The first two, large, on the left.
                body.spawn(Node {
                    width: percent(52),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(pick(14.0, 8.0)),
                    ..default()
                })
                .with_children(|podium| {
                    for entry in entries.iter().filter(|entry| entry.place != Place::Listed) {
                        let slot = spawn_card(podium, fonts, touchscreen, entry);
                        slots.push((slot, entry.look, entry.place));
                    }
                });
                // Everyone else, in a list.
                body.spawn(Node {
                    flex_grow: 1.0,
                    flex_direction: FlexDirection::Column,
                    row_gap: px(pick(5.0, 3.0)),
                    ..default()
                })
                .with_children(|list| {
                    for entry in entries.iter().filter(|entry| entry.place == Place::Listed) {
                        let slot = spawn_row(list, fonts, touchscreen, entry);
                        slots.push((slot, entry.look, entry.place));
                    }
                });
            });
            page.spawn(Node {
                justify_content: JustifyContent::SpaceBetween,
                column_gap: px(20),
                ..default()
            })
            .with_children(|footer| {
                footer.spawn((
                    PodiumText::Footer,
                    Text::default(),
                    fonts.caption(pick(14.0, 11.0)),
                    theme::CAPTION_SPACING,
                    TextColor(theme::TEXT_DIM),
                    theme::TEXT_SHADOW,
                ));
                footer.spawn((
                    PodiumText::Reward,
                    Text::default(),
                    fonts.caption(pick(14.0, 11.0)),
                    theme::CAPTION_SPACING,
                    TextColor(GOLD),
                    theme::TEXT_SHADOW,
                ));
            });
        });
    slots
}

/// The winner's card, or the second's, smaller: the car on the left, large, then the position,
/// the name, the time and the rating. Returns the car's slot.
fn spawn_card(
    parent: &mut ChildSpawnerCommands,
    fonts: &Fonts,
    touchscreen: Touchscreen,
    entry: &Entry,
) -> Entity {
    let pick = |desk: f32, phone: f32| touchscreen.pick(desk, phone);
    let first = entry.place == Place::First;
    let size = |first_size: f32, second_size: f32| if first { first_size } else { second_size };
    let color = position_color(entry.position);
    let (time, time_color) = time_text(entry.time_ms);
    let (rating, rating_color) = rating_text(entry.rating);
    let mut slot = Entity::PLACEHOLDER;
    parent
        .spawn((
            Node {
                height: px(size(pick(300.0, 170.0), pick(190.0, 110.0))),
                width: percent(size(100.0, 86.0)),
                border: px(size(2.0, 1.5)).all(),
                border_radius: BorderRadius::all(px(theme::RADIUS)),
                overflow: Overflow::clip(),
                ..default()
            },
            // No glow around it: a shadow fills the whole card under its nodes, and would hide
            // the car standing behind the slot.
            BorderColor::all(color.with_alpha(size(0.9, 0.6))),
        ))
        .with_children(|card| {
            slot = card
                .spawn((
                    Node {
                        width: percent(46),
                        height: percent(100),
                        ..default()
                    },
                    // Only a tint, the car showing through it.
                    BackgroundColor(color.with_alpha(0.05)),
                ))
                .id();
            card.spawn((
                Node {
                    flex_grow: 1.0,
                    flex_basis: px(0),
                    min_width: px(0),
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::Center,
                    padding: UiRect::axes(px(pick(22.0, 12.0)), px(10)),
                    row_gap: px(size(6.0, 4.0)),
                    ..default()
                },
                BackgroundColor(theme::PANEL),
            ))
            .with_children(|info| {
                info.spawn((
                    Text::new(ordinal(entry.position).to_uppercase()),
                    fonts.display(size(pick(76.0, 40.0), pick(48.0, 28.0))),
                    TextColor(color),
                    TextShadow {
                        offset: Vec2::new(3.0, 3.0),
                        color: color.with_alpha(0.35),
                    },
                ));
                info.spawn(Node {
                    min_width: px(0),
                    overflow: Overflow::clip(),
                    ..default()
                })
                .with_child((
                    Text::new(entry.nickname.clone()),
                    fonts.text(size(pick(34.0, 20.0), pick(24.0, 15.0)), 700),
                    TextColor(name_color(entry.own, entry.kind)),
                    TextLayout::no_wrap(),
                ));
                info.spawn(Node {
                    column_gap: px(14),
                    ..default()
                })
                .with_children(|line| {
                    line.spawn((
                        Text::new(time),
                        fonts.text(size(pick(22.0, 15.0), pick(18.0, 13.0)), 600),
                        TextColor(time_color),
                    ));
                    line.spawn((
                        Text::new(rating),
                        fonts.text(size(pick(22.0, 15.0), pick(18.0, 13.0)), 700),
                        TextColor(rating_color),
                    ));
                });
            });
        });
    slot
}

/// A row of the list: the car small, then the position, the name, the time and the rating.
/// Returns the car's slot.
fn spawn_row(
    parent: &mut ChildSpawnerCommands,
    fonts: &Fonts,
    touchscreen: Touchscreen,
    entry: &Entry,
) -> Entity {
    let pick = |desk: f32, phone: f32| touchscreen.pick(desk, phone);
    let (time, time_color) = time_text(entry.time_ms);
    let (rating, rating_color) = rating_text(entry.rating);
    let mut slot = Entity::PLACEHOLDER;
    parent
        .spawn(Node {
            height: px(pick(32.0, 22.0)),
            flex_shrink: 0.0,
            align_items: AlignItems::Center,
            column_gap: px(pick(8.0, 5.0)),
            ..default()
        })
        .with_children(|row| {
            slot = row
                .spawn(Node {
                    width: px(pick(84.0, 52.0)),
                    height: percent(100),
                    ..default()
                })
                .id();
            row.spawn((
                Node {
                    flex_grow: 1.0,
                    height: percent(100),
                    align_items: AlignItems::Center,
                    column_gap: px(12),
                    padding: UiRect::horizontal(px(10)),
                    border: px(1).all(),
                    border_radius: BorderRadius::all(px(theme::RADIUS_SMALL)),
                    ..default()
                },
                BackgroundColor(theme::PANEL),
                BorderColor::all(if entry.own {
                    theme::OWN.with_alpha(0.7)
                } else {
                    theme::ROW_BORDER
                }),
            ))
            .with_children(|line| {
                line.spawn((
                    Text::new(ordinal(entry.position).to_uppercase()),
                    fonts.display(pick(20.0, 14.0)),
                    TextColor(position_color(entry.position)),
                    Node {
                        width: px(pick(46.0, 32.0)),
                        ..default()
                    },
                ));
                line.spawn(Node {
                    flex_grow: 1.0,
                    flex_basis: px(0),
                    min_width: px(0),
                    overflow: Overflow::clip(),
                    ..default()
                })
                .with_child((
                    Text::new(entry.nickname.clone()),
                    fonts.text(pick(16.0, 12.0), 600),
                    TextColor(name_color(entry.own, entry.kind)),
                    TextLayout::no_wrap(),
                ));
                line.spawn((
                    Text::new(time),
                    fonts.text(pick(15.0, 11.0), 600),
                    TextColor(time_color),
                ));
                if !rating.is_empty() {
                    line.spawn((
                        Text::new(rating),
                        fonts.text(pick(15.0, 11.0), 700),
                        TextColor(rating_color),
                    ));
                }
            });
        });
    slot
}

/// The countdown and the reward, which change while the page is shown.
fn update_page(
    current: Res<CurrentLobby>,
    view: Res<RaceView>,
    progress: Res<PlayerProgress>,
    mut texts: Query<(&PodiumText, &mut Text)>,
) {
    let Some((membership, phase)) = results_of(&current) else {
        return;
    };
    let LobbyPhase::Results {
        end_tick, ratings, ..
    } = phase
    else {
        return;
    };
    let ranked = membership.state.as_ref().is_some_and(|state| state.ranked);
    let tick = view.own_tick.or(view.tick).unwrap_or(0.0);
    let seconds = ((f64::from(*end_tick) - tick) / f64::from(TICK_RATE))
        .ceil()
        .max(0.0);
    let footer = match ratings.iter().find(|change| change.car == membership.car) {
        Some(change) => format!(
            "{} {}  ·  BACK TO THE MENU IN {seconds}",
            Tier::of(change.after).name(),
            change.after
        ),
        None if ranked => format!("BACK TO THE MENU IN {seconds}"),
        None => format!("NEXT RACE IN {seconds}"),
    };
    let reward = reward_text(membership, phase, &progress).unwrap_or_default();
    for (which, mut text) in &mut texts {
        let wanted = match which {
            PodiumText::Footer => &footer,
            PodiumText::Reward => &reward,
        };
        if text.0 != *wanted {
            text.0.clone_from(wanted);
        }
    }
}

/// What the race paid the player, the level it leaves them at, and anything it unlocked, named,
/// for the garage.
fn reward_text(
    membership: &Membership,
    phase: &LobbyPhase,
    progress: &PlayerProgress,
) -> Option<String> {
    // Nothing of XP and levels in open testing (since v1.0.0-rc.54).
    if rewards::OPEN_TESTING {
        return None;
    }
    let LobbyPhase::Results { xp, .. } = phase else {
        return None;
    };
    let gain = xp.iter().find(|gain| gain.car == membership.car)?;
    let level = rewards::level(progress.xp.unwrap_or(0));
    let mut line = format!("+{} XP  ·  LEVEL {level}", gain.gained);
    for reward in &progress.unlocked {
        let (kind, name) = match *reward {
            Reward::Car(index) => ("CAR", CarModel::of(index).name()),
            Reward::Horn(index) => ("HORN", HORNS[usize::from(index)]),
            Reward::Turbo(index) => ("TURBO", crate::turbo_fx::TURBOS[usize::from(index)].name),
            Reward::MarkColor(index) => ("MARKS", crate::skid_marks::mark_color(index).0),
        };
        line.push_str(&format!("  ·  NEW {kind}: {name}"));
    }
    Some(line)
}

/// While the page is shown, the camera stands on its stage, looking level along `-z`.
fn stage_camera(
    shown: Res<ShownResults>,
    mut cameras: Query<(&mut Transform, &mut Projection), With<MainCamera>>,
) {
    if shown.0.is_none() {
        return;
    }
    for (mut transform, mut projection) in &mut cameras {
        transform.set_if_neq(Transform::from_translation(STAGE).looking_to(Vec3::NEG_Z, Vec3::Y));
        if let Projection::Perspective(perspective) = projection.as_mut()
            && perspective.fov != STAGE_FOV
        {
            perspective.fov = STAGE_FOV;
        }
    }
}

/// Sets every car of the page in front of the camera where its slot is, filling it, turning.
fn place_cars(
    time: Res<Time>,
    cameras: Query<(&Camera, &Transform), With<MainCamera>>,
    slots: Query<(&ComputedNode, &UiGlobalTransform)>,
    mut cars: Query<(&PodiumCar, &mut Transform, &mut Visibility), Without<MainCamera>>,
) {
    let Ok((camera, camera_transform)) = cameras.single() else {
        return;
    };
    let Some(viewport) = camera.logical_viewport_size() else {
        return;
    };
    // The camera has no parent: where it stands is its global transform, already this frame's.
    let global = GlobalTransform::from(*camera_transform);
    let forward = camera_transform.forward();
    for (car, mut transform, mut visibility) in &mut cars {
        let placed = slots.get(car.slot).ok().and_then(|(node, ui)| {
            // From the UI's physical pixels to the window's logical ones, which the camera's
            // viewport is measured in.
            let to_logical = 1.0 / camera.target_scaling_factor().unwrap_or(1.0);
            let size = node.size() * to_logical;
            if size.min_element() < 1.0 {
                return None;
            }
            let ray = camera
                .viewport_to_world(&global, ui.translation * to_logical)
                .ok()?;
            let along = ray.direction.dot(*forward);
            if along <= 0.0 {
                return None;
            }
            let at = ray.origin + *ray.direction * (STAGE_DEPTH / along);
            Some((at, car_scale(size, viewport.y, STAGE_FOV, STAGE_DEPTH)))
        });
        let Some((at, scale)) = placed else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let turn = if car.turns {
            car.phase + TURN * time.elapsed_secs()
        } else {
            STILL
        };
        transform.translation = at - Vec3::Y * (CAR_MIDDLE * CAR_LENGTH * scale);
        transform.rotation = Quat::from_rotation_x(TILT) * Quat::from_rotation_y(turn);
        transform.scale = Vec3::splat(scale);
        visibility.set_if_neq(Visibility::Inherited);
    }
}

#[cfg(test)]
mod tests {
    use project_racing_protocol::{LobbyId, LobbyPlayer, LobbySettings, LobbyState, PlayerStatus};
    use project_racing_sim::car::CarTuning;

    use super::*;

    fn player(car: u16, nickname: &str, bot: bool) -> LobbyPlayer {
        LobbyPlayer {
            car: CarId(car),
            nickname: nickname.into(),
            guest: false,
            bot,
            look: CarLook::default(),
            status: PlayerStatus::Finished { time_ms: 60_000 },
            start: None,
            rating: None,
        }
    }

    fn result(car: u16, nickname: &str, time_ms: Option<u32>) -> RaceResult {
        RaceResult {
            car: CarId(car),
            nickname: nickname.into(),
            time_ms,
        }
    }

    fn membership(players: Vec<LobbyPlayer>) -> Membership {
        Membership {
            lobby: LobbyId(1),
            car: CarId(2),
            settings: LobbySettings {
                name: "Friday night".into(),
                track: "hippodrome".into(),
                laps: 3,
                min_players: 2,
                max_players: 8,
                bots: 0,
                tuning: Vec::new(),
            },
            state: Some(LobbyState {
                phase: LobbyPhase::Waiting { solo_tick: None },
                ranked: false,
                players,
                tuning: tuning(),
            }),
        }
    }

    fn tuning() -> CarTuning {
        ron::from_str(include_str!("../../../server/data/car.ron")).unwrap()
    }

    #[test]
    fn the_first_two_get_cards_and_everyone_else_a_row() {
        let membership = membership(vec![
            player(1, "ada", false),
            player(2, "me", false),
            player(3, "bot", true),
        ]);
        let results = [
            result(2, "me", Some(61_250)),
            result(1, "ada", Some(62_000)),
            result(3, "bot", Some(63_000)),
            // Gone from the lobby since: still listed, without a car.
            result(4, "gone", None),
        ];
        let ratings = [RatingChange {
            car: CarId(2),
            before: 1000,
            after: 1024,
        }];
        let entries = entries(&membership, &results, &ratings);
        let places: Vec<_> = entries.iter().map(|entry| entry.place).collect();
        assert_eq!(
            places,
            [Place::First, Place::Second, Place::Listed, Place::Listed]
        );
        let positions: Vec<_> = entries.iter().map(|entry| entry.position).collect();
        assert_eq!(positions, [1, 2, 3, 4]);
        assert!(entries[0].own && !entries[1].own);
        assert_eq!(entries[0].rating, Some(24));
        assert_eq!(entries[1].rating, None);
        assert!(entries[2].kind == Kind::Bot);
        assert!(entries[2].look.is_some());
        assert!(entries[3].look.is_none());
        assert_eq!(time_text(entries[3].time_ms).0, "DID NOT FINISH");
    }

    #[test]
    fn a_rating_lost_is_red_and_signed() {
        assert_eq!(rating_text(Some(-12)), ("-12".to_string(), theme::RED));
        assert_eq!(rating_text(Some(0)), ("+0".to_string(), theme::GREEN));
        assert_eq!(rating_text(None).0, "");
    }

    #[test]
    fn the_podium_is_gold_silver_and_bronze() {
        assert_eq!(position_color(1), GOLD);
        assert_eq!(position_color(2), SILVER);
        assert_eq!(position_color(3), BRONZE);
        assert_eq!(position_color(4), theme::TEXT);
    }

    /// The car seen as large on screen as its slot, less the room it turns in.
    #[test]
    fn a_car_fills_its_slot() {
        let (height, fov, depth) = (720.0, STAGE_FOV, STAGE_DEPTH);
        let meters_per_pixel = 2.0 * depth * (fov / 2.0).tan() / height;
        let wide = Vec2::new(300.0, 300.0);
        let length = car_scale(wide, height, fov, depth) * CAR_LENGTH;
        assert!((length / meters_per_pixel - 300.0 * FILL).abs() < 0.01);
        // A low slot holds a car by its height.
        let low = Vec2::new(300.0, 30.0);
        let length = car_scale(low, height, fov, depth) * CAR_LENGTH;
        assert!((length / meters_per_pixel - 30.0 * LENGTH_PER_HEIGHT * FILL).abs() < 0.01);
        // Twice the slot, twice the car.
        let double = car_scale(wide * 2.0, height, fov, depth);
        assert!((double / car_scale(wide, height, fov, depth) - 2.0).abs() < 1e-4);
    }
}
