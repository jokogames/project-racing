//! The garage: where the player picks their car, paints it, and chooses its trail, its drift marks,
//! its turbo and its horn.
//!
//! Laid out anew in v1.0.0-rc.24 (the user's word on 2026-11-30, "repense complètement le garage",
//! and their choice of a showroom with tabs): the car stands large in the middle on a lit podium,
//! turning slowly with its trail and its drift marks swept out behind it; along the bottom, a panel
//! of tabs, CAR, PAINT, TRAIL, MARKS, TURBO and HORN, each a grid of what there is to choose, as
//! named tiles or as color swatches, what is not won yet dimmed with the level that unlocks it (see
//! `protocol::rewards`). A pick shows at once on the car; the horn sounds and the turbo fires as
//! they are picked. The shoulders, or Q and E, change tab; the arrows move between tiles, and A or
//! Enter picks. The title and the player's level stand at the top left, DONE at the top right.
//!
//! Reached from the first screen, connected or not. What is chosen, of what is unlocked, is kept
//! with the menu choices and sent to the server, which shows it to everyone in the next lobby the
//! player enters; a locked choice can be looked at, and goes back to the last unlocked one on
//! leaving. Every car drives the same: this is how a car looks and sounds, never how it handles.

use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::light::NotShadowCaster;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;
use bevy::ui::auto_directional_navigation::AutoDirectionalNavigation;
use bevy::ui_widgets::{Activate, Button};
use project_racing_protocol::rewards::{self, Reward};
use project_racing_protocol::{
    CAR_HORNS, CAR_MARK_COLORS, CAR_MODELS, CAR_NEONS, CAR_PAINTS, CAR_TRAIL_COLORS, CAR_TRAILS,
    CAR_TURBOS, CarLook,
};

use super::navigation::{MenuInput, PointerLeads};
use super::safe_area::SafePadding;
use super::theme::{self, Fonts};
use super::touch::Touchscreen;
use super::widgets::{ButtonKind, button, button_of_size, hint, hint_row, panel};
use crate::car_model::{CarModel, NEONS, PAINTS};
use crate::lobby::PlayerProgress;
use crate::net::Network;
use crate::preferences::{LookPreference, StoredPreferences};
use crate::race::{CarAssets, spawn_car};
use crate::screen::Screen;
use crate::settings::Script;
use crate::skid_marks::{self, SkidMaterial};
use crate::sound::Sounds;
use crate::sound::horn::HORNS;
use crate::trail::{self, Effect, TRAIL_COLORS, TRAILS, TrailMaterial};

/// Where the car stands in front of the garage's camera (`backdrop.rs`), which looks down on it: in
/// the middle, on its podium, in the space between the title and the panel of tabs.
const PREVIEW_AT: Vec3 = Vec3::new(0.0, 0.5, -8.0);
/// A phone's screen is short and its panel takes more of it: the car stands higher and further.
const PREVIEW_AT_PHONE: Vec3 = Vec3::new(0.0, 1.3, -9.5);
/// The podium's radius and thickness, in meters.
const PODIUM_RADIUS: f32 = 3.3;
const PODIUM_THICKNESS: f32 = 0.18;
/// How fast it turns, in radians per second.
const TURN_RATE: f32 = 0.45;
/// How far it turns as it is dragged, in radians per pixel the mouse or a finger moves across.
const DRAG_RATE: f32 = 0.01;
/// How long after it is let go it starts turning by itself again, in seconds.
const DRAG_REST: f32 = 2.5;

pub struct GaragePlugin;

impl Plugin for GaragePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Drag>()
            .insert_resource(OpenTab(Tab::Car))
            .insert_resource(Chosen(CarLook::default()))
            .add_systems(OnEnter(Screen::Login), open_scripted)
            .add_systems(OnEnter(Screen::Garage), spawn_garage)
            .add_observer(activate_tile)
            .add_observer(press_tile)
            .add_observer(activate_tab)
            .add_systems(
                Update,
                (
                    change_tab,
                    fill_tab,
                    style_tabs,
                    style_tiles,
                    show_info,
                    show_level,
                    show_preview,
                    drag_preview,
                    turn_preview,
                    leave,
                )
                    .chain()
                    .run_if(in_state(Screen::Garage)),
            );
    }
}

/// The tabs, left to right.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Car,
    Paint,
    Trail,
    Marks,
    Turbo,
    Horn,
}

impl Tab {
    const ALL: [Tab; 6] = [
        Tab::Car,
        Tab::Paint,
        Tab::Trail,
        Tab::Marks,
        Tab::Turbo,
        Tab::Horn,
    ];

    fn label(self) -> &'static str {
        match self {
            Tab::Car => "CAR",
            Tab::Paint => "PAINT",
            Tab::Trail => "TRAIL",
            Tab::Marks => "MARKS",
            Tab::Turbo => "TURBO",
            Tab::Horn => "HORN",
        }
    }

    /// What the tab holds: each part under its own title.
    fn sections(self) -> &'static [(&'static str, Part)] {
        match self {
            Tab::Car => &[("MODEL", Part::Model)],
            Tab::Paint => &[("BODY", Part::Paint), ("NEON", Part::Neon)],
            Tab::Trail => &[("STYLE", Part::Trail), ("COLOR", Part::TrailColor)],
            Tab::Marks => &[("DRIFT MARKS", Part::MarkColor)],
            Tab::Turbo => &[("TURBO", Part::Turbo)],
            Tab::Horn => &[("HORN", Part::Horn)],
        }
    }
}

/// The tab open, kept between visits.
#[derive(Resource)]
struct OpenTab(Tab);

/// The look as the tiles now say it, whether or not it is unlocked.
#[derive(Resource)]
struct Chosen(CarLook);

/// Which part of the look a tile picks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Model,
    Paint,
    Neon,
    Trail,
    TrailColor,
    MarkColor,
    Horn,
    /// The turbo skin (since v0.1.10).
    Turbo,
}

impl Part {
    /// How many there are to choose from.
    fn count(self) -> u8 {
        match self {
            Part::Model => CAR_MODELS,
            Part::Paint => CAR_PAINTS,
            Part::Neon => CAR_NEONS,
            Part::Trail => CAR_TRAILS,
            Part::TrailColor => CAR_TRAIL_COLORS,
            Part::MarkColor => CAR_MARK_COLORS,
            Part::Horn => CAR_HORNS,
            Part::Turbo => CAR_TURBOS,
        }
    }

    /// Whether its tiles are color swatches rather than names.
    fn is_palette(self) -> bool {
        matches!(
            self,
            Part::Paint | Part::Neon | Part::TrailColor | Part::MarkColor
        )
    }

    /// The reward `value` is, if the part holds things to win.
    fn reward(self, value: u8) -> Option<Reward> {
        match self {
            Part::Model => Some(Reward::Car(value)),
            Part::Trail => Some(Reward::Trail(value)),
            Part::Horn => Some(Reward::Horn(value)),
            Part::Turbo => Some(Reward::Turbo(value)),
            Part::MarkColor => Some(Reward::MarkColor(value)),
            _ => None,
        }
    }

    fn get(self, look: &CarLook) -> u8 {
        match self {
            Part::Model => look.model,
            Part::Paint => look.paint,
            Part::Neon => look.neon,
            Part::Trail => look.trail,
            Part::TrailColor => look.trail_color,
            Part::MarkColor => look.mark_color,
            Part::Horn => look.horn,
            Part::Turbo => look.turbo,
        }
    }

    fn set(self, look: &mut CarLook, value: u8) {
        let slot = match self {
            Part::Model => &mut look.model,
            Part::Paint => &mut look.paint,
            Part::Neon => &mut look.neon,
            Part::Trail => &mut look.trail,
            Part::TrailColor => &mut look.trail_color,
            Part::MarkColor => &mut look.mark_color,
            Part::Horn => &mut look.horn,
            Part::Turbo => &mut look.turbo,
        };
        *slot = value;
    }

    /// The name of `value`.
    fn name(self, value: u8) -> &'static str {
        let index = usize::from(value);
        match self {
            Part::Model => CarModel::of(value).name(),
            Part::Paint => PAINTS[index].0,
            Part::Neon => NEONS[index].0,
            Part::Trail => TRAILS[index].0,
            Part::TrailColor => TRAIL_COLORS[index].0,
            Part::MarkColor => skid_marks::mark_color(value).0,
            Part::Horn => HORNS[index],
            Part::Turbo => crate::turbo_fx::TURBOS[index].name,
        }
    }

    /// The color of a swatch, as it is seen: neon brought down to what a screen shows.
    fn color(self, value: u8) -> Color {
        let seen = |neon: LinearRgba| {
            let max = neon.red.max(neon.green).max(neon.blue);
            if max <= 0.0 {
                // Black rubber, lifted so it shows on the dark panel.
                return Color::srgb(0.07, 0.07, 0.08);
            }
            Color::LinearRgba(neon * (1.0 / max)).with_alpha(1.0)
        };
        let index = usize::from(value);
        match self {
            Part::Paint => PAINTS[index].1,
            Part::Neon => seen(NEONS[index].1),
            Part::TrailColor => seen(TRAIL_COLORS[index].1),
            Part::MarkColor => seen(skid_marks::mark_color(value).1),
            _ => Color::NONE,
        }
    }
}

/// The level that unlocks `value` of `part`, when the player has not reached it.
fn locked_until(part: Part, value: u8, xp: u32) -> Option<u32> {
    part.reward(value)
        .filter(|reward| !rewards::is_unlocked(*reward, xp))
        .map(rewards::unlock_level)
}

/// A tab's button.
#[derive(Component)]
struct TabButton(Tab);

/// Where the open tab's tiles go.
#[derive(Component)]
struct TabContent;

/// Something to pick: `value` of `part`.
#[derive(Component, Clone, Copy)]
struct Tile {
    part: Part,
    value: u8,
}

/// The name of what the open tab has chosen, and the line under it.
#[derive(Component)]
struct InfoName;

#[derive(Component)]
struct InfoLine;

/// The player's level, under the title.
#[derive(Component)]
struct LevelLine;

/// The panel of tabs, which a press must miss to turn the car.
#[derive(Component)]
struct Card;

/// The car on its podium, the look it is drawn in, and the meshes of its trail and marks.
#[derive(Component)]
struct Preview(CarLook, Handle<Mesh>, Handle<Mesh>);

fn xp_of(progress: &PlayerProgress) -> u32 {
    progress.xp.unwrap_or(0)
}

fn preview_at(touchscreen: &Touchscreen) -> Vec3 {
    touchscreen.pick(PREVIEW_AT, PREVIEW_AT_PHONE)
}

#[allow(clippy::too_many_arguments)]
fn spawn_garage(
    mut commands: Commands,
    fonts: Res<Fonts>,
    preferences: Res<StoredPreferences>,
    touchscreen: Res<Touchscreen>,
    mut chosen: ResMut<Chosen>,
    mut tab: ResMut<OpenTab>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let pick = |desk: f32, phone: f32| touchscreen.pick(desk, phone);
    chosen.0 = preferences.get().car_look();
    // Touched, so the open tab's tiles are laid out again.
    tab.set_changed();

    commands
        .spawn((
            DespawnOnExit(Screen::Garage),
            SafePadding::default(),
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                padding: UiRect::axes(px(pick(32.0, 14.0)), px(pick(20.0, 8.0))),
                ..default()
            },
        ))
        .with_children(|root| {
            // At the top: the title and the level on the left, DONE and the hints on the right.
            root.spawn(Node {
                width: percent(100),
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::FlexStart,
                ..default()
            })
            .with_children(|top| {
                top.spawn(Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(2),
                    ..default()
                })
                .with_children(|title| {
                    title.spawn((
                        Text::new("GARAGE"),
                        fonts.display(pick(46.0, 28.0)),
                        TextColor(theme::TEXT),
                        TextShadow {
                            offset: Vec2::new(3.0, 3.0),
                            color: theme::NEON.with_alpha(0.8),
                        },
                    ));
                    title.spawn((
                        LevelLine,
                        Text::default(),
                        fonts.caption(pick(13.0, 11.0)),
                        theme::CAPTION_SPACING,
                        TextColor(theme::TEXT_DIM),
                    ));
                });
                top.spawn(Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::FlexEnd,
                    row_gap: px(10),
                    ..default()
                })
                .with_children(|right| {
                    right
                        .spawn(button(&fonts, ButtonKind::Primary, "DONE"))
                        .insert(RelativeCursorPosition::default())
                        .observe(done);
                    right.spawn((
                        Node {
                            display: touchscreen.pick(Display::Flex, Display::None),
                            ..default()
                        },
                        children![(
                            hint_row(),
                            children![
                                hint(&fonts, "Q E", "LB RB", "Tab"),
                                hint(&fonts, "Enter", "A", "Pick"),
                                hint(&fonts, "Esc", "B", "Done"),
                            ],
                        )],
                    ));
                });
            });

            // At the bottom: the tabs, what is chosen, and the tiles.
            root.spawn((
                Card,
                RelativeCursorPosition::default(),
                Node {
                    width: percent(100),
                    max_width: px(1080),
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::axes(px(pick(20.0, 10.0)), px(pick(14.0, 8.0))),
                    row_gap: px(pick(10.0, 6.0)),
                    border: px(1).all(),
                    border_radius: BorderRadius::all(px(theme::RADIUS)),
                    ..default()
                },
                panel(),
            ))
            .with_children(|card| {
                card.spawn(Node {
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    column_gap: px(16),
                    flex_wrap: FlexWrap::Wrap,
                    row_gap: px(6),
                    ..default()
                })
                .with_children(|head| {
                    head.spawn(Node {
                        column_gap: px(pick(6.0, 4.0)),
                        ..default()
                    })
                    .with_children(|tabs| {
                        for tab in Tab::ALL {
                            tabs.spawn((
                                button_of_size(
                                    &fonts,
                                    ButtonKind::Quiet,
                                    tab.label(),
                                    pick(15.0, 12.0),
                                ),
                                TabButton(tab),
                            ))
                            .insert(Node {
                                padding: UiRect::axes(px(pick(16.0, 9.0)), px(pick(8.0, 6.0))),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                border: px(1.5).all(),
                                border_radius: BorderRadius::all(px(theme::RADIUS_SMALL)),
                                ..default()
                            });
                        }
                    });
                    head.spawn(Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::FlexEnd,
                        flex_grow: 1.0,
                        ..default()
                    })
                    .with_children(|info| {
                        info.spawn((
                            InfoName,
                            Text::default(),
                            fonts.display(pick(24.0, 17.0)),
                            TextColor(theme::TEXT),
                        ));
                        info.spawn((
                            InfoLine,
                            Text::default(),
                            fonts.text(pick(13.0, 11.0), 500),
                            TextColor(theme::TEXT_DIM),
                        ));
                    });
                });
                card.spawn((
                    TabContent,
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: px(pick(10.0, 6.0)),
                        min_height: px(pick(96.0, 70.0)),
                        ..default()
                    },
                ));
            });
        });

    // The podium: a disc of road lined with neon, under a light of its own, so the drift marks show
    // on it as they do on the road.
    let at = preview_at(&touchscreen);
    commands.spawn((
        DespawnOnExit(Screen::Garage),
        Mesh3d(meshes.add(Cylinder::new(PODIUM_RADIUS, PODIUM_THICKNESS))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.2, 0.2, 0.23),
            perceptual_roughness: 0.9,
            ..default()
        })),
        Transform::from_translation(at - Vec3::Y * (PODIUM_THICKNESS * 0.5)),
    ));
    commands.spawn((
        DespawnOnExit(Screen::Garage),
        Mesh3d(meshes.add(Torus::new(PODIUM_RADIUS - 0.05, PODIUM_RADIUS + 0.05))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: LinearRgba::from(theme::NEON) * 6.0,
            unlit: true,
            ..default()
        })),
        Transform::from_translation(at - Vec3::Y * 0.02),
        NotShadowCaster,
    ));
    commands.spawn((
        DespawnOnExit(Screen::Garage),
        PointLight {
            intensity: 320_000.0,
            range: 30.0,
            color: Color::srgb(0.85, 0.9, 1.0),
            ..default()
        },
        Transform::from_translation(at + Vec3::new(-2.5, 5.0, 4.0)),
    ));
    commands.spawn((
        DespawnOnExit(Screen::Garage),
        PointLight {
            intensity: 90_000.0,
            range: 20.0,
            color: Color::srgb(0.6, 0.3, 1.0),
            ..default()
        },
        Transform::from_translation(at + Vec3::new(4.0, 1.5, -3.0)),
    ));
}

/// `--garage` opens it at once, for unattended looks at it.
fn open_scripted(
    mut script: ResMut<Script>,
    mut tab: ResMut<OpenTab>,
    mut next: ResMut<NextState<Screen>>,
) {
    if std::mem::take(&mut script.garage) {
        next.set(Screen::Garage);
        if let Some(wanted) = script.garage_tab.take()
            && let Some(open) = Tab::ALL
                .into_iter()
                .find(|tab| tab.label().eq_ignore_ascii_case(&wanted))
        {
            tab.0 = open;
        }
    }
}

/// The shoulders, or Q and E, step through the tabs, wrapping round.
fn change_tab(input: MenuInput, mut tab: ResMut<OpenTab>, mut focus: ResMut<InputFocus>) {
    let left = input.key(KeyCode::KeyQ)
        || input.gamepad(GamepadButton::LeftTrigger)
        || input.gamepad(GamepadButton::LeftTrigger2);
    let right = input.key(KeyCode::KeyE)
        || input.gamepad(GamepadButton::RightTrigger)
        || input.gamepad(GamepadButton::RightTrigger2);
    let step: isize = match (left, right) {
        (true, false) => -1,
        (false, true) => 1,
        _ => return,
    };
    let count = Tab::ALL.len() as isize;
    let at = Tab::ALL.iter().position(|t| *t == tab.0).unwrap_or(0) as isize;
    tab.0 = Tab::ALL[(at + step).rem_euclid(count) as usize];
    // The focus goes to the new tab's chosen tile, once it is laid out.
    focus.clear();
}

/// A tab's button pressed opens it.
fn activate_tab(activate: On<Activate>, buttons: Query<&TabButton>, mut tab: ResMut<OpenTab>) {
    if let Ok(button) = buttons.get(activate.entity)
        && tab.0 != button.0
    {
        tab.0 = button.0;
    }
}

/// Lays out the open tab's tiles, again whenever another tab opens; the focus goes to the chosen
/// tile of its first part when nothing in the garage has it.
#[allow(clippy::too_many_arguments)]
fn fill_tab(
    mut commands: Commands,
    tab: Res<OpenTab>,
    fonts: Res<Fonts>,
    touchscreen: Res<Touchscreen>,
    chosen: Res<Chosen>,
    contents: Query<Entity, With<TabContent>>,
    tiles: Query<Entity, With<Tile>>,
    mut focus: ResMut<InputFocus>,
    existing: Query<(), Or<(With<Tile>, With<TabButton>, With<Button>)>>,
) {
    if !tab.is_changed() {
        return;
    }
    let Ok(content) = contents.single() else {
        return;
    };
    let pick = |desk: f32, phone: f32| touchscreen.pick(desk, phone);
    commands.entity(content).despawn_related::<Children>();
    // Whatever had the focus in the tab just closed loses it.
    let lost = focus
        .get()
        .is_none_or(|entity| tiles.contains(entity) || !existing.contains(entity));
    let mut to_focus = None;
    for (title, part) in tab.0.sections() {
        let section = commands
            .spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(pick(6.0, 4.0)),
                ..default()
            })
            .id();
        commands.entity(content).add_child(section);
        commands.entity(section).with_child((
            Text::new(*title),
            fonts.caption(pick(12.0, 10.0)),
            theme::CAPTION_SPACING,
            TextColor(theme::NEON),
        ));
        let grid = commands
            .spawn(Node {
                flex_wrap: FlexWrap::Wrap,
                column_gap: px(pick(8.0, 5.0)),
                row_gap: px(pick(8.0, 5.0)),
                ..default()
            })
            .id();
        commands.entity(section).add_child(grid);
        for value in 0..part.count() {
            let tile = Tile { part: *part, value };
            let entity = if part.is_palette() {
                commands
                    .spawn((
                        tile,
                        Button,
                        Hovered::default(),
                        AutoDirectionalNavigation::default(),
                        Node {
                            width: px(pick(40.0, 28.0)),
                            height: px(pick(40.0, 28.0)),
                            border: px(2).all(),
                            border_radius: BorderRadius::all(px(8)),
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                        BackgroundColor(part.color(value)),
                        BorderColor::all(Color::BLACK.with_alpha(0.35)),
                        BoxShadow(Vec::new()),
                        UiTransform::default(),
                    ))
                    .with_child((
                        LockMark,
                        Text::default(),
                        fonts.caption(pick(11.0, 9.0)),
                        TextColor(theme::TEXT),
                    ))
                    .id()
            } else {
                commands
                    .spawn((
                        tile,
                        Button,
                        Hovered::default(),
                        AutoDirectionalNavigation::default(),
                        Node {
                            width: px(pick(158.0, 96.0)),
                            height: px(pick(58.0, 40.0)),
                            flex_direction: FlexDirection::Column,
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            row_gap: px(2),
                            border: px(1.5).all(),
                            border_radius: BorderRadius::all(px(theme::RADIUS_SMALL)),
                            ..default()
                        },
                        BackgroundColor(theme::SURFACE_ROW),
                        BorderColor::all(theme::ROW_BORDER),
                        BoxShadow(Vec::new()),
                        UiTransform::default(),
                    ))
                    .with_children(|tile| {
                        tile.spawn((
                            Text::new(part.name(value)),
                            fonts.text(pick(15.0, 11.5), 700),
                            TextColor(theme::TEXT),
                        ));
                        tile.spawn((
                            LockMark,
                            Text::default(),
                            fonts.caption(pick(10.0, 8.5)),
                            theme::CAPTION_SPACING,
                            TextColor(theme::AMBER),
                        ));
                    })
                    .id()
            };
            commands.entity(grid).add_child(entity);
            if to_focus.is_none() && part.get(&chosen.0) == value {
                to_focus = Some(entity);
            }
        }
    }
    if lost && let Some(entity) = to_focus {
        focus.set(entity, FocusCause::Navigated);
    }
}

/// The level written on a tile not won yet.
#[derive(Component)]
struct LockMark;

/// A tile activated from the keyboard or a gamepad picks it.
#[allow(clippy::too_many_arguments)]
fn activate_tile(
    activate: On<Activate>,
    tiles: Query<&Tile>,
    mut chosen: ResMut<Chosen>,
    mut commands: Commands,
    sounds: Res<Sounds>,
    time: Res<Time>,
    mut turbo: ResMut<crate::turbo_fx::TurboPreview>,
) {
    if let Ok(tile) = tiles.get(activate.entity) {
        pick(
            *tile,
            &mut chosen,
            &mut commands,
            &sounds,
            &time,
            &mut turbo,
        );
    }
}

/// A click of the mouse, or a tap, picks a tile on the press itself, and gives it the focus, so the
/// keyboard carries on from there.
#[allow(clippy::too_many_arguments)]
fn press_tile(
    press: On<Pointer<Press>>,
    tiles: Query<&Tile>,
    mut chosen: ResMut<Chosen>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
    sounds: Res<Sounds>,
    time: Res<Time>,
    mut turbo: ResMut<crate::turbo_fx::TurboPreview>,
) {
    if let Ok(tile) = tiles.get(press.entity) {
        pick(
            *tile,
            &mut chosen,
            &mut commands,
            &sounds,
            &time,
            &mut turbo,
        );
        focus.set(press.entity, FocusCause::Pressed);
    }
}

/// Picks `tile`: the car shows it at once, a horn sounds and a turbo fires (since v0.1.10: never
/// as the garage opens, the user's word "pas de klaxon à l'ouverture du garage").
fn pick(
    tile: Tile,
    chosen: &mut Chosen,
    commands: &mut Commands,
    sounds: &Sounds,
    time: &Time,
    turbo: &mut crate::turbo_fx::TurboPreview,
) {
    if tile.part.get(&chosen.0) == tile.value {
        return;
    }
    tile.part.set(&mut chosen.0, tile.value);
    match tile.part {
        Part::Horn => {
            if let Some(horn) = sounds.horns.get(usize::from(tile.value)) {
                sounds.play(commands, horn, 0.7);
            }
        }
        Part::Turbo => turbo.until = time.elapsed_secs() + 2.2,
        _ => {}
    }
}

/// The open tab's button lit, the others quiet.
fn style_tabs(tab: Res<OpenTab>, mut buttons: Query<(&TabButton, &mut ButtonKind)>) {
    for (button, mut kind) in &mut buttons {
        let wanted = if button.0 == tab.0 {
            ButtonKind::Secondary
        } else {
            ButtonKind::Quiet
        };
        if *kind != wanted {
            *kind = wanted;
        }
    }
}

/// Every tile as it stands: chosen, focused, hovered, or not won yet.
#[allow(clippy::type_complexity)]
fn style_tiles(
    chosen: Res<Chosen>,
    progress: Res<PlayerProgress>,
    focus: Res<InputFocus>,
    pointer: Res<PointerLeads>,
    mut tiles: Query<(
        Entity,
        &Tile,
        &Hovered,
        &Children,
        &mut BackgroundColor,
        &mut BorderColor,
        &mut BoxShadow,
        &mut UiTransform,
    )>,
    mut marks: Query<&mut Text, With<LockMark>>,
) {
    let xp = xp_of(&progress);
    for (entity, tile, hovered, children, mut background, mut border, mut shadow, mut transform) in
        &mut tiles
    {
        let picked = tile.part.get(&chosen.0) == tile.value;
        let focused = focus.get() == Some(entity);
        let hover = hovered.get() && pointer.0;
        let locked = locked_until(tile.part, tile.value, xp);
        let lock_text = locked.map_or(String::new(), |level| {
            if tile.part.is_palette() {
                format!("{level}")
            } else {
                format!("LEVEL {level}")
            }
        });
        for child in children {
            if let Ok(mut text) = marks.get_mut(*child)
                && text.0 != lock_text
            {
                text.0.clone_from(&lock_text);
            }
        }
        let mut glows = Vec::new();
        if tile.part.is_palette() {
            let color = tile.part.color(tile.value);
            let shown = if locked.is_some() {
                color.darker(0.25).with_alpha(0.45)
            } else if hover {
                color.lighter(0.1)
            } else {
                color
            };
            background.set_if_neq(BackgroundColor(shown));
            *border = BorderColor::all(if picked {
                theme::TEXT
            } else {
                Color::BLACK.with_alpha(0.35)
            });
            if picked {
                glows.push(glow(color.with_alpha(0.8), 1.0, 12.0));
            }
        } else {
            let fill = if picked {
                theme::NEON_FAINT.with_alpha(0.22)
            } else if hover {
                theme::SURFACE_ROW_HOVER
            } else {
                theme::SURFACE_ROW
            };
            background.set_if_neq(BackgroundColor(fill));
            *border = BorderColor::all(if picked {
                theme::NEON
            } else {
                theme::ROW_BORDER
            });
            if picked {
                glows.push(glow(theme::NEON.with_alpha(0.35), 0.0, 14.0));
            }
        }
        if focused {
            glows.push(glow(theme::TEXT.with_alpha(0.55), 2.0, 6.0));
        }
        if shadow.0 != glows {
            shadow.0 = glows;
        }
        let scale = Vec2::splat(if picked && tile.part.is_palette() {
            1.12
        } else if focused {
            1.04
        } else {
            1.0
        });
        if transform.scale != scale {
            transform.scale = scale;
        }
    }
}

fn glow(color: Color, spread: f32, blur: f32) -> ShadowStyle {
    ShadowStyle {
        color,
        x_offset: px(0),
        y_offset: px(0),
        spread_radius: px(spread),
        blur_radius: px(blur),
    }
}

/// Over the tiles: what the open tab has chosen, and the car's line, or the level a choice not won
/// yet needs.
fn show_info(
    tab: Res<OpenTab>,
    chosen: Res<Chosen>,
    progress: Res<PlayerProgress>,
    mut names: Query<&mut Text, (With<InfoName>, Without<InfoLine>)>,
    mut lines: Query<(&mut Text, &mut TextColor), (With<InfoLine>, Without<InfoName>)>,
) {
    let xp = xp_of(&progress);
    let look = &chosen.0;
    let name = tab
        .0
        .sections()
        .iter()
        .map(|(_, part)| part.name(part.get(look)))
        .collect::<Vec<_>>()
        .join("  ·  ");
    let locked = tab
        .0
        .sections()
        .iter()
        .find_map(|(_, part)| locked_until(*part, part.get(look), xp));
    let (line, color) = match locked {
        Some(level) => (format!("REACH LEVEL {level} TO RACE WITH IT"), theme::AMBER),
        None => match tab.0 {
            Tab::Car => (CarModel::of(look.model).blurb().to_owned(), theme::TEXT_DIM),
            Tab::Marks => (
                "Left on the road by every drift, all race long.".to_owned(),
                theme::TEXT_DIM,
            ),
            Tab::Trail => (
                "Drawn behind the car while it drifts.".to_owned(),
                theme::TEXT_DIM,
            ),
            Tab::Turbo => ("How a turbo charge burns.".to_owned(), theme::TEXT_DIM),
            Tab::Horn => (
                "H, or X on a gamepad, in a race.".to_owned(),
                theme::TEXT_DIM,
            ),
            Tab::Paint => (String::new(), theme::TEXT_DIM),
        },
    };
    for mut text in &mut names {
        if text.0 != name {
            text.0.clone_from(&name);
        }
    }
    for (mut text, mut text_color) in &mut lines {
        if text.0 != line {
            text.0.clone_from(&line);
        }
        text_color.set_if_neq(TextColor(color));
    }
}

/// Keeps the choice and tells the server, then goes back to the first screen.
fn done(
    _: On<Activate>,
    chosen: Res<Chosen>,
    progress: Res<PlayerProgress>,
    mut preferences: ResMut<StoredPreferences>,
    mut network: ResMut<Network>,
    mut next: ResMut<NextState<Screen>>,
) {
    keep(chosen.0, &progress, &mut preferences, &mut network);
    next.set(Screen::Login);
}

/// Keeps what is chosen of what is unlocked: anything still locked goes back to what it was, or to
/// the first if that is locked too.
fn keep(
    chosen: CarLook,
    progress: &PlayerProgress,
    preferences: &mut StoredPreferences,
    network: &mut Network,
) {
    let look = kept(chosen, preferences.get().car_look(), xp_of(progress));
    if preferences.get().car_look() != look {
        preferences.update(|stored| stored.look = Some(LookPreference::of(look)));
    }
    network.set_look(look);
}

/// `chosen`, with whatever `xp` has not unlocked put back to what it was `before`.
fn kept(chosen: CarLook, before: CarLook, xp: u32) -> CarLook {
    let before = rewards::allowed(before, xp);
    let mut look = chosen.checked();
    for part in [
        Part::Model,
        Part::Trail,
        Part::Horn,
        Part::Turbo,
        Part::MarkColor,
    ] {
        if locked_until(part, part.get(&look), xp).is_some() {
            part.set(&mut look, part.get(&before));
        }
    }
    look
}

/// Back, from the keyboard or a gamepad, is DONE: what is chosen is kept.
fn leave(
    input: MenuInput,
    chosen: Res<Chosen>,
    progress: Res<PlayerProgress>,
    mut preferences: ResMut<StoredPreferences>,
    mut network: ResMut<Network>,
    mut next: ResMut<NextState<Screen>>,
) {
    if input.back() {
        keep(chosen.0, &progress, &mut preferences, &mut network);
        next.set(Screen::Login);
    }
}

/// The player's level and how far into it they are, under the title.
fn show_level(progress: Res<PlayerProgress>, mut lines: Query<&mut Text, With<LevelLine>>) {
    let xp = xp_of(&progress);
    let wanted = format!(
        "LEVEL {}  ·  {}%",
        rewards::level(xp),
        (rewards::level_share(xp) * 100.0) as u32
    );
    for mut text in &mut lines {
        if text.0 != wanted {
            text.0.clone_from(&wanted);
        }
    }
}

/// Draws the car in the look chosen, again whenever it changes, keeping its turn.
#[allow(clippy::too_many_arguments)]
fn show_preview(
    mut commands: Commands,
    chosen: Res<Chosen>,
    touchscreen: Res<Touchscreen>,
    previews: Query<(Entity, &Preview, &Transform)>,
    mut assets: ResMut<CarAssets>,
    mut meshes: ResMut<Assets<Mesh>>,
    trail_material: Res<TrailMaterial>,
    mark_material: Res<SkidMaterial>,
) {
    let look = chosen.0.checked();
    let mut rotation = Quat::from_rotation_y(-0.6);
    for (entity, preview, transform) in &previews {
        if preview.0 == look {
            return;
        }
        rotation = transform.rotation;
        meshes.remove(&preview.1);
        meshes.remove(&preview.2);
        commands.entity(entity).despawn();
    }
    // The trail and the drift marks under it, swept out behind its tail as if it had just drifted
    // through a bend.
    let trail = meshes.add(
        trail::trail_geometry(
            Effect::of(look.trail),
            TRAIL_COLORS[usize::from(look.trail_color)].1,
            &trail::preview_points(),
            trail::PREVIEW_NOW,
            &trail::flat,
        )
        .into_mesh(),
    );
    let marks = meshes.add(
        skid_marks::geometry(
            &skid_marks::preview_quads(),
            skid_marks::mark_color(look.mark_color).1,
        )
        .into_mesh(),
    );
    let car = spawn_car(
        &mut commands,
        &mut assets,
        &mut meshes,
        look,
        None,
        false,
        (
            Preview(look, trail.clone(), marks.clone()),
            DespawnOnExit(Screen::Garage),
            Transform::from_translation(preview_at(&touchscreen)).with_rotation(rotation),
            Visibility::default(),
        ),
    );
    commands.entity(car).with_children(|car| {
        car.spawn((
            Mesh3d(marks),
            MeshMaterial3d(mark_material.0.clone()),
            NotShadowCaster,
        ));
        car.spawn((
            Mesh3d(trail),
            MeshMaterial3d(trail_material.0.clone()),
            NotShadowCaster,
        ));
    });
}

/// The car turned by hand (since v1.0.0-rc13, the user's word on 2026-11-25: "Fais qu'on puisse
/// faire rotationner la voiture avec clique gauche et glisser, dans le garage"): the left button
/// pressed off the panel and dragged, or a finger, turns it; it turns by itself again a moment
/// after it is let go.
#[derive(Resource, Default)]
struct Drag {
    /// Whether the left button, pressed off the panel and off any button, is still held.
    mouse: bool,
    /// When it may turn by itself again, in seconds since the start.
    rest_until: f32,
}

#[allow(clippy::too_many_arguments)]
fn drag_preview(
    mut drag: ResMut<Drag>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    touches: Res<Touches>,
    cards: Query<&RelativeCursorPosition, With<Card>>,
    interactions: Query<&Interaction>,
    time: Res<Time>,
    mut previews: Query<&mut Transform, With<Preview>>,
) {
    let on_ui = cards.iter().any(RelativeCursorPosition::cursor_over)
        || interactions
            .iter()
            .any(|interaction| *interaction != Interaction::None);
    if buttons.just_pressed(MouseButton::Left) {
        drag.mouse = !on_ui;
    }
    if !buttons.pressed(MouseButton::Left) {
        drag.mouse = false;
    }
    let mut across = if drag.mouse { motion.delta.x } else { 0.0 };
    // One finger on no button: a phone has no cursor to miss the panel with, and its tiles are
    // buttons.
    if touches.iter().count() == 1
        && !interactions
            .iter()
            .any(|interaction| *interaction == Interaction::Pressed)
    {
        across += touches.iter().map(|touch| touch.delta().x).sum::<f32>();
    }
    if drag.mouse || touches.iter().next().is_some() {
        drag.rest_until = time.elapsed_secs() + DRAG_REST;
    }
    if across != 0.0 {
        for mut transform in &mut previews {
            transform.rotate_y(across * DRAG_RATE);
        }
    }
}

fn turn_preview(
    drag: Res<Drag>,
    time: Res<Time>,
    mut previews: Query<&mut Transform, With<Preview>>,
) {
    if time.elapsed_secs() < drag.rest_until {
        return;
    }
    for mut transform in &mut previews {
        transform.rotate_y(TURN_RATE * time.delta_secs());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A press off the panel dragged across turns the car, and it rests from turning by itself; a
    /// press on the panel turns nothing.
    #[test]
    fn dragging_turns_the_car() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Drag>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<Touches>()
            .add_systems(Update, (drag_preview, turn_preview).chain());
        let card = app
            .world_mut()
            .spawn((Card, RelativeCursorPosition::default()))
            .id();
        let car = app
            .world_mut()
            .spawn((
                Preview(CarLook::default(), Handle::default(), Handle::default()),
                Transform::default(),
            ))
            .id();
        let turned = |app: &App| {
            let (axis, angle) = app
                .world()
                .get::<Transform>(car)
                .unwrap()
                .rotation
                .to_axis_angle();
            axis.y.signum() * angle
        };
        let press = |app: &mut App, across: f32| {
            let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            buttons.clear();
            buttons.press(MouseButton::Left);
            app.world_mut()
                .resource_mut::<AccumulatedMouseMotion>()
                .delta = Vec2::X * across;
            app.update();
        };
        press(&mut app, 30.0);
        let dragged = turned(&app);
        assert!((dragged - 30.0 * DRAG_RATE).abs() < 0.05, "{dragged}");
        assert!(app.world().resource::<Drag>().rest_until > 0.0);

        // Let go, then pressed on the panel: no turn.
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Left);
        app.update();
        app.world_mut()
            .get_mut::<RelativeCursorPosition>(card)
            .unwrap()
            .cursor_over = true;
        let before = turned(&app);
        press(&mut app, 30.0);
        assert!((turned(&app) - before).abs() < 1e-3);
    }

    /// Every part offers as many as the wire allows, each with a name, and every swatch has a
    /// color.
    #[test]
    fn every_part_offers_all_there_is() {
        for tab in Tab::ALL {
            for (_, part) in tab.sections() {
                for value in 0..part.count() {
                    assert!(!part.name(value).is_empty(), "{part:?} {value}");
                    if part.is_palette() {
                        assert_ne!(part.color(value), Color::NONE, "{part:?} {value}");
                    }
                    let mut look = CarLook::default();
                    part.set(&mut look, value);
                    assert_eq!(part.get(&look), value);
                }
            }
        }
        // Every part is in a tab.
        let parts: Vec<Part> = Tab::ALL
            .iter()
            .flat_map(|tab| tab.sections().iter().map(|(_, part)| *part))
            .collect();
        assert_eq!(parts.len(), 8);
    }

    /// Leaving keeps what is won, and puts back what is not to what it was.
    #[test]
    fn a_locked_choice_goes_back_on_leaving() {
        let before = CarLook {
            model: 1,
            mark_color: 2,
            ..CarLook::default()
        };
        let chosen = CarLook {
            model: 5,
            paint: 7,
            mark_color: 12,
            ..CarLook::default()
        };
        let look = kept(chosen, before, 0);
        assert_eq!((look.model, look.paint, look.mark_color), (1, 7, 2));
        assert_eq!(kept(chosen, before, 1_000_000), chosen);
    }
}
