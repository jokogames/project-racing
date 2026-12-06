//! Everything drawn over the race: the lobby's phase, the start lights and how well the player
//! started, the lap and time, the standings, the speed, the drift, turbo and thrust gauges
//! (drawn by `gauges`), the results, the other players' names above their cars, and the dialog to
//! leave the lobby.
//!
//! Each frame builds a [`HudModel`], what the HUD should say, from the lobby state and the race as
//! displayed; a single pass then writes it into the text entities. The start lights and race times
//! follow the player's own timeline while their car is predicted, ahead of the server, so the
//! lights turn green on the tick their car can go; and the displayed server tick otherwise.

use std::collections::{HashMap, HashSet};

use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use project_racing_protocol::ranked::Tier;
use project_racing_protocol::{CarId, LobbyPhase, PlayerStatus};
use project_racing_sim::TICK_RATE;
use project_racing_sim::car::ASTRAY_SECONDS;
use project_racing_sim::race::{self, RaceStanding, StartGrade};

use super::gauges::{Drift, Gauges, update_gauges};
use super::navigation::MenuInput;
use super::safe_area::SafeInset;
use super::theme::{self, Fonts};
use super::touch::Touchscreen;
use super::widgets::{ButtonKind, button, panel, small_hint, small_hint_row};
use crate::bindings::{Action, Input};
use crate::camera::MainCamera;
use crate::car_model::CarModel;
use crate::latency::{Latency, LatencyOverlay};
use crate::lobby::PlayerProgress;
use crate::lobby::{CurrentLobby, Membership, Tracks, leave_lobby};
use crate::net::Network;
use crate::preferences::StoredPreferences;
use crate::race::{RaceUpdate, RaceView};
use crate::screen::{AfterLobby, Screen};
use crate::sound::horn::HORNS;
use crate::track::CurrentTrack;
use crate::trail::TRAILS;
use crate::world;
use project_racing_protocol::rewards::{self, Reward};

/// Rows of the standings and of the results: the most players a lobby holds.
const ROWS: usize = project_racing_protocol::MAX_LOBBY_PLAYERS as usize;
/// How long the start lights stay after the start, in seconds.
const GO_SECONDS: f64 = 1.0;
/// How long a start light pops when it lights up, in seconds.
const LIGHT_POP_SECONDS: f32 = 0.25;
/// How long the last start light blazes when it lights up at the start, in seconds.
const START_FLASH_SECONDS: f32 = 0.4;
const LIGHT_SIZE: f32 = 54.0;
/// How long the start grade stays after the start, in seconds.
const START_GRADE_SECONDS: f64 = 3.0;

/// How long before the start the circuit's name, in the middle of the screen on the grid, fades
/// out, in seconds, leaving the place to the start grade.
const INTRO_OUT_SECONDS: f64 = 0.6;

/// Seconds a checkpoint passed, or a car brought back to one, is announced for.
const GATE_FLASH_SECONDS: f32 = 1.4;

/// What the player's own car last told about the gates: the last one it passed, how many times it
/// was brought back, and when either last changed, so the HUD can announce it.
#[derive(Default)]
struct GateFlash {
    seen: Option<(u8, u16)>,
    /// When it changed, in seconds of the app's clock, and whether the car was brought back.
    since: Option<(f32, bool)>,
}
/// Names are shown above cars closer than this, in meters.
const NAMEPLATE_DISTANCE: f32 = 120.0;
const NAMEPLATE_WIDTH: f32 = 220.0;
/// The size of a name above a car, and of a bot's, smaller: the players are who matters. Since
/// v0.1.5 both smaller (15 and 11.5 before; the user's word "Tu diminueras la taille des pseudos au
/// dessus des voitures").
const NAMEPLATE_SIZE: f32 = 12.0;
const BOT_NAMEPLATE_SIZE: f32 = 9.5;

fn nameplate_size(kind: Kind) -> f32 {
    if kind == Kind::Bot {
        BOT_NAMEPLATE_SIZE
    } else {
        NAMEPLATE_SIZE
    }
}

/// The color a player's name is written in: the player's own stands out, and a guest's is
/// dimmer than an account's, which is how a guest is told apart in a race.
/// Who a player in the list is, for the color of their name.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Account,
    Guest,
    /// A car the server drives (since v0.1.71), its name in a pale violet of its own.
    Bot,
}

impl Kind {
    fn of(player: &project_racing_protocol::LobbyPlayer) -> Self {
        if player.bot {
            Self::Bot
        } else if player.guest {
            Self::Guest
        } else {
            Self::Account
        }
    }
}

/// The pale violet of the bots' names.
const BOT_NAME: Color = Color::srgb(0.62, 0.58, 0.95);

fn name_color(own: bool, kind: Kind) -> Color {
    if own {
        theme::OWN
    } else {
        match kind {
            Kind::Account => theme::TEXT,
            Kind::Guest => theme::TEXT_DIM,
            Kind::Bot => BOT_NAME,
        }
    }
}

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FrameTimeDiagnosticsPlugin::default())
            .init_resource::<LeaveDialog>()
            .init_resource::<Gauges>()
            .add_systems(OnEnter(Screen::Lobby), spawn_hud)
            .add_systems(OnExit(Screen::Lobby), close_leave_dialog)
            .add_systems(
                Update,
                (
                    update_hud,
                    update_give_up_ring,
                    update_gauges,
                    update_nameplates,
                    leave_shortcuts,
                    show_leave_dialog,
                )
                    .chain()
                    .after(RaceUpdate)
                    .run_if(in_state(Screen::Lobby)),
            );
    }
}

/// Fills giving up's ring with how long it has been held (`update_hud` shows or hides it).
fn update_give_up_ring(
    held: Res<crate::controls::HeldActions>,
    rings: Query<&MaterialNode<super::gauges::ArcMaterial>, With<GiveUpRing>>,
    mut materials: ResMut<Assets<super::gauges::ArcMaterial>>,
) {
    let share = match held.filling() {
        Some((crate::bindings::Action::GiveUp, share)) => share,
        _ => 0.0,
    };
    for ring in &rings {
        // Only when it moved: touching a material sends it to the GPU again.
        if materials.get(&ring.0).is_some_and(|material| material.share() != share)
            && let Some(mut material) = materials.get_mut(&ring.0)
        {
            material.set_share(share);
        }
    }
}

/// Whether the player is being asked to confirm leaving the lobby. Their car lets go meanwhile.
#[derive(Resource, Default)]
pub struct LeaveDialog {
    pub open: bool,
}

/// A text of the HUD.
#[derive(Component, Clone, Copy, PartialEq, Eq, Hash)]
enum Slot {
    LobbyName,
    LobbyTrack,
    /// The circuit's name in the middle of the screen, while the grid lines up, and under it its
    /// laps and length.
    IntroTrack,
    IntroDetails,
    Title,
    Subtitle,
    /// The lap and the race's time, top right during a race (since v0.1.17).
    Lap,
    Clock,
    /// A checkpoint passed, or the car brought back to one: a quiet line under the lap.
    GateNotice,
    StartGrade,
    StartLabel,
    Speed,
    StandingsTitle,
    StandingPosition(usize),
    StandingName(usize),
    StandingInfo(usize),
    ResultPosition(usize),
    ResultName(usize),
    ResultTime(usize),
    /// What a ranked race did to the player's rating.
    ResultRating(usize),
    ResultsFooter,
    /// What the race paid in experience, and what it unlocked.
    ResultsReward,
    FrameRate,
    /// The latency figures, one per line, beside their names.
    Latency,
}

/// One of the start lights, counted from the left.
#[derive(Component)]
struct StartLight(u32);

/// The ring that bursts out of the last start light, at the start.
#[derive(Component)]
struct StartRing;

/// The loading ring around giving up's warning sign (since v0.1.18).
#[derive(Component)]
struct GiveUpRing;

/// The give-up ring's radius, line and glow, in pixels: on a desk, on a phone.
const GIVE_UP_RING: [(f32, f32, f32); 2] = [(24.0, 4.0, 6.0), (18.0, 3.0, 5.0)];

/// A part of the HUD shown only at times.
#[derive(Component, Clone, Copy, PartialEq, Eq, Hash)]
enum Block {
    /// The circuit and the lobby, top right: outside races only (since v0.1.5, to leave the race
    /// the screen; top left until v0.1.17).
    Corner,
    /// The lap, the time and the checkpoint line, top right during a race (since v0.1.17).
    LapClock,
    /// The circuit's name, large in the middle of the screen at the start of a race.
    Intro,
    StartLights,
    StartGrade,
    /// Giving up, held: a warning sign in a loading ring, and GIVING UP (since v0.1.18).
    GiveUp,
    Speed,
    Standings,
    StandingRow(usize),
    Results,
    ResultRow(usize),
    /// The beta panel (since v1.0.0-rc17, the user's word: "N'affiche pas le menu de beta pendant
    /// qu'on joue, que quand on fait menu"): only while the menu is open, or to someone watching,
    /// whose keys (other car, camera) it holds.
    BetaPanel,
    DrivingHints,
    /// Between the finish line and the next grid, when the car drives itself.
    WatchingHints,
    SpectatingHints,
    Latency,
}

/// What the HUD says this frame.
#[derive(Default)]
struct HudModel {
    texts: HashMap<Slot, (String, Color)>,
    shown: HashSet<Block>,
    /// How many start lights are lit, and seconds since the last of them lit up.
    lights: (u32, f32),
    /// What the arcs around the car read.
    gauges: Gauges,
}

impl HudModel {
    fn text(&mut self, slot: Slot, text: impl Into<String>, color: Color) {
        self.texts.insert(slot, (text.into(), color));
    }
}

fn spawn_hud(
    mut commands: Commands,
    fonts: Res<Fonts>,
    touchscreen: Res<Touchscreen>,
    preferences: Res<StoredPreferences>,
    script: Res<crate::settings::Script>,
    mut arc_materials: ResMut<Assets<super::gauges::ArcMaterial>>,
) {
    let controls = preferences.get().controls;
    // A phone is a short screen held close, with a thumb over each bottom corner: everything is
    // drawn smaller, and what lives in those corners on a desk moves up out of the way.
    let pick = |desk: f32, phone: f32| touchscreen.pick(desk, phone);
    let text = |slot: Slot, font: TextFont, color: Color| {
        (
            slot,
            Text::default(),
            font,
            TextColor(color),
            theme::TEXT_SHADOW,
        )
    };

    commands
        .spawn((
            DespawnOnExit(Screen::Lobby),
            // Every corner of the HUD keeps clear of a phone's notch, rounded corners and home bar.
            SafeInset,
            // It covers the whole screen and shows nothing itself, so it must not stand in front
            // of the buttons a spectator's thumbs press, which are drawn in a root of their own.
            Pickable::IGNORE,
            // None at all in a film (`--clean`).
            if script.clean {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            },
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
        ))
        .with_children(|root| {
            // Top right, under the button that leaves on a touchscreen: where the player is, the
            // circuit first and large, then the lobby and its laps. Not during a race. The left
            // is the standings' since v0.1.17 (the user's word on 2026-11-23: "Le classement de
            // course passe à gauche, les laps et le temps à droite").
            root.spawn((
                Block::Corner,
                Node {
                    position_type: PositionType::Absolute,
                    right: px(26),
                    top: px(pick(18.0, 54.0)),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::FlexEnd,
                    ..default()
                },
            ))
            .with_children(|corner| {
                corner.spawn((
                    Slot::LobbyTrack,
                    Text::default(),
                    fonts.display(pick(30.0, 22.0)),
                    TextColor(theme::NEON),
                    TextShadow {
                        offset: Vec2::new(2.0, 2.0),
                        color: theme::NEON.with_alpha(0.35),
                    },
                ));
                corner.spawn(text(
                    Slot::LobbyName,
                    fonts.text(pick(14.0, 12.0), 600),
                    theme::TEXT_DIM,
                ));
            });

            // Top center: the phase, the lap or who is watched.
            root.spawn(Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(0),
                top: px(pick(16.0, 10.0)),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|banner| {
                banner.spawn(text(
                    Slot::Title,
                    fonts.display(pick(38.0, 28.0)),
                    theme::TEXT,
                ));
                banner.spawn(text(
                    Slot::Subtitle,
                    fonts.text(pick(17.0, 14.0), 500),
                    theme::TEXT_DIM,
                ));
            });

            // Top right during a race: the lap, the time under it, and a checkpoint passed.
            root.spawn((
                Block::LapClock,
                Node {
                    position_type: PositionType::Absolute,
                    right: px(26),
                    top: px(pick(14.0, 54.0)),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::FlexEnd,
                    ..default()
                },
            ))
            .with_children(|corner| {
                corner.spawn(text(Slot::Lap, fonts.display(pick(38.0, 26.0)), theme::TEXT));
                corner.spawn(text(
                    Slot::Clock,
                    fonts.display(pick(24.0, 18.0)),
                    theme::TEXT_DIM,
                ));
                corner.spawn((
                    // No shadow: it would linger as the words fade.
                    Slot::GateNotice,
                    Text::default(),
                    fonts.caption(pick(13.0, 11.0)),
                    TextColor(theme::GREEN),
                    theme::CAPTION_SPACING,
                    Node {
                        margin: UiRect::top(px(4)),
                        ..default()
                    },
                ));
            });

            // Over the start lights, where the start grade comes after: the circuit's name as the
            // grid lines up, fading out just before the start. No shadow: it would linger as it
            // fades.
            root.spawn((
                Block::Intro,
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    right: px(0),
                    top: px(pick(86.0, 62.0)),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    ..default()
                },
            ))
            .with_children(|intro| {
                intro.spawn((
                    Slot::IntroTrack,
                    Text::default(),
                    fonts.display(pick(54.0, 28.0)),
                    TextColor(theme::NEON),
                ));
                intro.spawn((
                    Slot::IntroDetails,
                    Text::default(),
                    fonts.caption(pick(18.0, 13.0)),
                    TextColor(theme::TEXT),
                    theme::CAPTION_SPACING,
                ));
            });

            // Center: the start lights, in a row on a dark pill.
            root.spawn((
                Block::StartLights,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    right: px(0),
                    // Below the start grade, which shows while they are still green.
                    top: px(pick(210.0, 128.0)),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
            ))
            .with_children(|center| {
                center
                    .spawn((
                        Node {
                            padding: UiRect::axes(px(pick(26.0, 16.0)), px(pick(18.0, 12.0))),
                            column_gap: px(pick(24.0, 14.0)),
                            border: px(1).all(),
                            border_radius: BorderRadius::MAX,
                            ..default()
                        },
                        panel(),
                    ))
                    .with_children(|row| {
                        let light_size = pick(LIGHT_SIZE, 36.0);
                        for light in 0..race::START_LIGHTS {
                            let mut spawned = row.spawn((
                                StartLight(light),
                                Node {
                                    width: px(light_size),
                                    height: px(light_size),
                                    border: px(2).all(),
                                    border_radius: BorderRadius::MAX,
                                    ..default()
                                },
                                BackgroundColor(theme::SURFACE),
                                BorderColor::all(theme::PANEL_BORDER),
                                BoxShadow(Vec::new()),
                            ));
                            if light + 1 == race::START_LIGHTS {
                                spawned.with_child((
                                    StartRing,
                                    Node {
                                        position_type: PositionType::Absolute,
                                        left: px(-2),
                                        top: px(-2),
                                        width: px(light_size),
                                        height: px(light_size),
                                        border: px(3).all(),
                                        border_radius: BorderRadius::MAX,
                                        ..default()
                                    },
                                    BorderColor::all(Color::NONE),
                                ));
                            }
                        }
                    });
            });

            // Under the lap and time, over the start lights: how well the player started.
            root.spawn((
                Block::StartGrade,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    right: px(0),
                    top: px(pick(92.0, 54.0)),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    ..default()
                },
            ))
            .with_children(|start| {
                start.spawn(text(
                    Slot::StartGrade,
                    fonts.display(pick(60.0, 42.0)),
                    theme::AMBER,
                ));
                start.spawn((
                    text(
                        Slot::StartLabel,
                        fonts.caption(pick(17.0, 13.0)),
                        theme::AMBER,
                    ),
                    theme::CAPTION_SPACING,
                ));
            });

            // Where the start grade shows: giving up, held, as a warning sign in a ring that loads
            // until the race is given up, and GIVING UP under it. No percentage, and nothing for
            // the resets, which take less than a second (since v0.1.18, the user's word on
            // 2026-11-23: "n'affiche plus de pourcentage, simplement pour le giveup, un petit
            // warning et un cercle de chargement autour du warning").
            let (ring_radius, ring_line, ring_glow) = GIVE_UP_RING[usize::from(touchscreen.0)];
            let ring_box = (ring_radius + ring_line + ring_glow * 2.5) * 2.0;
            let ring_material = arc_materials.add(super::gauges::ArcMaterial::ring(
                ring_radius,
                ring_line,
                ring_glow,
                theme::AMBER,
            ));
            root.spawn((
                Block::GiveUp,
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    right: px(0),
                    top: px(pick(92.0, 54.0)),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    row_gap: px(2),
                    ..default()
                },
            ))
            .with_children(|give_up| {
                give_up
                    .spawn((
                        GiveUpRing,
                        MaterialNode(ring_material),
                        Node {
                            width: px(ring_box),
                            height: px(ring_box),
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                    ))
                    .with_child((
                        Text::new("!"),
                        fonts.display(pick(30.0, 22.0)),
                        TextColor(theme::AMBER),
                    ));
                give_up.spawn((
                    Text::new("GIVING UP…"),
                    fonts.caption(pick(15.0, 12.0)),
                    theme::CAPTION_SPACING,
                    TextColor(theme::AMBER),
                    theme::TEXT_SHADOW,
                ));
            });

            // Top left: standings, or who is in the lobby (top right until v0.1.17).
            root.spawn((
                Block::Standings,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(22),
                    top: px(pick(18.0, 10.0)),
                    width: px(pick(270.0, 220.0)),
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::axes(px(14), px(10)),
                    row_gap: px(2),
                    border: px(1).all(),
                    border_radius: BorderRadius::all(px(theme::RADIUS)),
                    ..default()
                },
                panel(),
            ))
            .with_children(|standings| {
                standings.spawn((
                    Slot::StandingsTitle,
                    Text::default(),
                    fonts.caption(12.5),
                    theme::CAPTION_SPACING,
                    TextColor(theme::TEXT_FAINT),
                    Node {
                        margin: UiRect::bottom(px(4)),
                        ..default()
                    },
                ));
                for row in 0..ROWS {
                    standings
                        .spawn((
                            Block::StandingRow(row),
                            Node {
                                align_items: AlignItems::Center,
                                column_gap: px(8),
                                ..default()
                            },
                        ))
                        .with_children(|line| {
                            line.spawn((
                                Slot::StandingPosition(row),
                                Text::default(),
                                fonts.display(19.0),
                                TextColor(theme::TEXT_DIM),
                                Node {
                                    width: px(26),
                                    ..default()
                                },
                            ));
                            // A long name is cut off rather than wrapped onto a second line, by
                            // the box around it: a node clips its children, not its own text.
                            line.spawn(Node {
                                flex_grow: 1.0,
                                flex_basis: px(0),
                                min_width: px(0),
                                overflow: Overflow::clip(),
                                ..default()
                            })
                            .with_child((
                                Slot::StandingName(row),
                                Text::default(),
                                fonts.text(15.5, 600),
                                TextColor(theme::TEXT),
                                TextLayout::no_wrap(),
                            ));
                            line.spawn((
                                Slot::StandingInfo(row),
                                Text::default(),
                                fonts.text(13.5, 600),
                                TextColor(theme::TEXT_DIM),
                            ));
                        });
                }
            });

            // Around the car, near the middle: the drift, turbo and thrust gauges as arcs.
            super::gauges::spawn_gauges(root, &fonts, &mut arc_materials, touchscreen.0);

            // The speed, centered inside the gauges' ring, just over the turbo's arc
            // (gauges::speed_place). Its node is the ring's center; the line hangs from it.
            let speed_size = pick(44.0, 30.0);
            let line = speed_size * 1.2;
            let ((center_x, center_y), top) = super::gauges::speed_place(touchscreen.0, line);
            let speed = Node {
                position_type: PositionType::Absolute,
                left: percent(center_x),
                top: percent(center_y),
                width: px(0),
                height: px(0),
                ..default()
            };
            root.spawn((Block::Speed, Pickable::IGNORE, speed))
                .with_children(|speed| {
                    speed
                        .spawn((
                            Pickable::IGNORE,
                            Node {
                                position_type: PositionType::Absolute,
                                left: px(-150),
                                top: px(top),
                                width: px(300),
                                height: px(line),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Baseline,
                                column_gap: px(pick(7.0, 5.0)),
                                ..default()
                            },
                        ))
                        .with_children(|row| {
                            row.spawn(text(
                                Slot::Speed,
                                fonts.display(speed_size),
                                theme::TEXT,
                            ));
                            row.spawn((
                                Text::new("KM/H"),
                                fonts.caption(pick(13.0, 10.0)),
                                theme::CAPTION_SPACING,
                                TextColor(theme::TEXT_DIM),
                                theme::TEXT_SHADOW,
                            ));
                        });
                });

            // The beta panel (`beta.rs`): bottom right on a desk, the keys to press, the version
            // and frame rate, and FEEDBACK. On a touchscreen there are no keys to press, the bottom
            // is the thumbs' and the gauges', so the panel goes on the left under the standings (top left until
            // v0.1.17, when the standings came there), above the steering buttons.
            let mut corner = Node {
                position_type: PositionType::Absolute,
                ..default()
            };
            if touchscreen.0 {
                (corner.left, corner.top) = (px(18), px(190));
            } else {
                (corner.right, corner.bottom) = (px(18), px(14));
            }
            root.spawn((corner, Pickable::IGNORE)).with_children(|corner| {
                corner.spawn((super::beta::frame(), Block::BetaPanel)).with_children(|panel| {
                    panel.spawn(super::beta::tag(&fonts));
                    panel.spawn((
                        Block::DrivingHints,
                        small_hint_row(),
                        children![
                            // What the player bound, which the settings screen changes.
                            small_hint(
                                &fonts,
                                controls.key_label(Action::Accelerate),
                                controls.accelerate.label(Input::Gamepad),
                                "Accelerate"
                            ),
                            small_hint(
                                &fonts,
                                format!(
                                    "{} {}",
                                    controls.key_label(Action::SteerLeft),
                                    controls.key_label(Action::SteerRight)
                                ),
                                "L-stick",
                                "Steer"
                            ),
                            small_hint(
                                &fonts,
                                controls.key_label(Action::Drift),
                                controls.drift.label(Input::Gamepad),
                                "Star Drift"
                            ),
                            small_hint(
                                &fonts,
                                controls.key_label(Action::Turbo),
                                controls.turbo.label(Input::Gamepad),
                                "Star Turbo"
                            ),
                            small_hint(
                                &fonts,
                                controls.key_label(Action::Jump),
                                controls.jump.label(Input::Gamepad),
                                "Star Jump"
                            ),
                            small_hint(
                                &fonts,
                                controls.key_label(Action::Thrust),
                                controls.thrust.label(Input::Gamepad),
                                "Star Fly"
                            ),
                            small_hint(&fonts, "Esc", "Start", "Menu"),
                        ],
                    ));
                    panel.spawn((
                        Block::WatchingHints,
                        small_hint_row(),
                        children![small_hint(&fonts, "Esc", "Start", "Menu")],
                    ));
                    panel.spawn((
                        Block::SpectatingHints,
                        small_hint_row(),
                        children![
                            small_hint(&fonts, "← →", "D-pad", "Other car"),
                            small_hint(&fonts, "V", "Y", "Camera"),
                            small_hint(&fonts, "Esc", "Start", "Menu"),
                        ],
                    ));
                    super::beta::footer(
                        panel,
                        &fonts,
                        (
                            Slot::FrameRate,
                            Text::default(),
                            fonts.caption(10.5),
                            theme::CAPTION_SPACING,
                            TextColor(theme::TEXT_DIM),
                        ),
                    );
                });
            });

            // Top right, out of the standings' way: the one way off a touchscreen, which has no
            // Escape key and no Start button.
            if touchscreen.0 {
                root.spawn((LeaveButton, button(&fonts, ButtonKind::Secondary, "LEAVE")))
                    .insert(Node {
                        position_type: PositionType::Absolute,
                        right: px(22),
                        top: px(12),
                        padding: UiRect::axes(px(16), px(6)),
                        border: px(1.5).all(),
                        border_radius: BorderRadius::all(px(theme::RADIUS_SMALL)),
                        ..default()
                    })
                    .observe(ask_to_leave);
            }

            // Right, under whatever the top right corner holds: the latency figures, when asked
            // for (F3). Two columns of the same number of lines, so names and values line up
            // without a monospaced font.
            root.spawn((
                Block::Latency,
                Node {
                    position_type: PositionType::Absolute,
                    right: px(24),
                    top: px(pick(150.0, 170.0)),
                    column_gap: px(14),
                    padding: UiRect::axes(px(12), px(8)),
                    border: px(1).all(),
                    border_radius: BorderRadius::all(px(theme::RADIUS_SMALL)),
                    ..default()
                },
                panel(),
            ))
            .with_children(|figures| {
                let names: Vec<&str> = Latency::default()
                    .lines()
                    .iter()
                    .map(|(name, _)| *name)
                    .collect();
                figures.spawn((
                    Text::new(names.join("\n")),
                    fonts.caption(12.0),
                    theme::CAPTION_SPACING,
                    TextColor(theme::TEXT_FAINT),
                ));
                figures.spawn((
                    Slot::Latency,
                    Text::default(),
                    fonts.caption(12.0),
                    TextColor(theme::TEXT),
                ));
            });

            // Top center, above the car that keeps driving: the results between races.
            root.spawn((
                Block::Results,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    right: px(0),
                    top: px(pick(84.0, 44.0)),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
            ))
            .with_children(|center| {
                center
                    .spawn((
                        Node {
                            width: px(pick(470.0, 400.0)),
                            flex_direction: FlexDirection::Column,
                            padding: UiRect::axes(px(pick(26.0, 20.0)), px(pick(20.0, 14.0))),
                            row_gap: px(4),
                            border: px(1).all(),
                            border_radius: BorderRadius::all(px(theme::RADIUS)),
                            ..default()
                        },
                        panel(),
                    ))
                    .with_children(|card| {
                        card.spawn((
                            Text::new("RESULTS"),
                            fonts.display(pick(44.0, 32.0)),
                            TextColor(theme::TEXT),
                            TextShadow {
                                offset: Vec2::new(3.0, 3.0),
                                color: theme::GREEN.with_alpha(0.6),
                            },
                            Node {
                                margin: UiRect::bottom(px(8)),
                                ..default()
                            },
                        ));
                        for row in 0..ROWS {
                            card.spawn((
                                Block::ResultRow(row),
                                Node {
                                    align_items: AlignItems::Center,
                                    column_gap: px(12),
                                    padding: UiRect::axes(px(6), px(3)),
                                    ..default()
                                },
                            ))
                            .with_children(|line| {
                                line.spawn((
                                    Slot::ResultPosition(row),
                                    Text::default(),
                                    fonts.display(24.0),
                                    TextColor(theme::TEXT),
                                    Node {
                                        width: px(52),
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
                                    Slot::ResultName(row),
                                    Text::default(),
                                    fonts.text(18.0, 600),
                                    TextColor(theme::TEXT),
                                    TextLayout::no_wrap(),
                                ));
                                line.spawn((
                                    Slot::ResultTime(row),
                                    Text::default(),
                                    fonts.text(17.0, 600),
                                    TextColor(theme::TEXT_DIM),
                                ));
                                line.spawn((
                                    Slot::ResultRating(row),
                                    Text::default(),
                                    fonts.text(17.0, 700),
                                    TextColor(theme::TEXT_DIM),
                                ));
                            });
                        }
                        card.spawn((
                            Slot::ResultsFooter,
                            Text::default(),
                            fonts.caption(13.0),
                            theme::CAPTION_SPACING,
                            TextColor(theme::TEXT_DIM),
                            Node {
                                margin: UiRect::top(px(10)),
                                ..default()
                            },
                        ));
                        card.spawn((
                            Slot::ResultsReward,
                            Text::default(),
                            fonts.caption(13.0),
                            theme::CAPTION_SPACING,
                            TextColor(theme::AMBER),
                            Node {
                                margin: UiRect::top(px(6)),
                                ..default()
                            },
                        ));
                    });
            });
        });
}

fn update_hud(
    current: Res<CurrentLobby>,
    view: Res<RaceView>,
    tracks: Res<Tracks>,
    track: Option<Res<CurrentTrack>>,
    touchscreen: Res<Touchscreen>,
    diagnostics: Res<DiagnosticsStore>,
    latency: Res<Latency>,
    overlay: Res<LatencyOverlay>,
    mut texts: Query<(&Slot, &mut Text, &mut TextColor)>,
    mut lights: Query<
        (
            &StartLight,
            &mut BackgroundColor,
            &mut BorderColor,
            &mut BoxShadow,
            &mut UiTransform,
        ),
        Without<Block>,
    >,
    mut rings: Query<(&mut UiTransform, &mut BorderColor), (With<StartRing>, Without<StartLight>)>,
    mut blocks: Query<(&Block, &mut Node)>,
    (time, mut flash, progress, held, spectator, mut gauges): (
        Res<Time>,
        Local<GateFlash>,
        Res<PlayerProgress>,
        Res<crate::controls::HeldActions>,
        Res<crate::spectator::SpectatorCamera>,
        ResMut<Gauges>,
    ),
    leave_dialog: Res<LeaveDialog>,
) {
    let Some(membership) = &current.0 else {
        return;
    };
    let track_length = track.as_ref().map_or(1.0, |track| track.0.length());
    let mut model = build_model(membership, &view, &tracks, track_length, *touchscreen);
    if leave_dialog.open {
        model.shown.insert(Block::BetaPanel);
    }
    *gauges = std::mem::take(&mut model.gauges);
    reward_line(&mut model, membership, &progress);
    // Watching: which camera, under whom.
    if membership.own_status() == Some(PlayerStatus::Spectating) {
        model.text(
            Slot::Subtitle,
            format!("CAMERA {}  ·  V TO CHANGE", spectator.mode.name()),
            theme::TEXT_DIM,
        );
    }
    // The standings, shown or hidden with their button.
    if !held.standings {
        model.shown.retain(|block| {
            !matches!(block, Block::Standings | Block::StandingRow(_))
                || matches!(
                    membership.state.as_ref().map(|state| &state.phase),
                    Some(LobbyPhase::Results { .. })
                )
        });
    }
    // Giving up, held: its ring, filled by `update_give_up_ring`. The resets show nothing.
    if matches!(held.filling(), Some((crate::bindings::Action::GiveUp, _))) {
        model.shown.insert(Block::GiveUp);
        model.shown.remove(&Block::StartGrade);
    }
    // A checkpoint passed, or the car brought back to one after a fall, is announced under the lap;
    // off its course, the count before it is brought back is shown where the start grade is.
    if let (Some(car), Some(track)) = (view.own_car, track.as_ref()) {
        let now = time.elapsed_secs();
        let state = (car.checkpoint, car.respawns);
        match flash.seen {
            Some((_, respawns)) if respawns != car.respawns => {
                flash.since = Some((now, true));
            }
            Some((checkpoint, _)) if checkpoint != car.checkpoint && car.checkpoint != 0 => {
                flash.since = Some((now, false));
            }
            _ => {}
        }
        flash.seen = Some(state);
        let checkpoints = track.0.gates().len().saturating_sub(1);
        if car.is_astray() {
            // Off its course: the seconds left before the car is brought back, counted down
            // from three, and why. On the road, it is on a part of it its lap does not have it
            // on yet: it flew past a checkpoint.
            let left = (ASTRAY_SECONDS - car.astray).max(0.0);
            let count = (left / (ASTRAY_SECONDS / 3.0)).ceil().clamp(1.0, 3.0);
            let label = if car.is_airborne() {
                "OFF TRACK"
            } else {
                "MISSED CHECKPOINT"
            };
            model.shown.insert(Block::StartGrade);
            model.text(Slot::StartGrade, format!("{count:.0}"), theme::MAGENTA);
            model.text(Slot::StartLabel, label, theme::MAGENTA);
        } else if let Some((since, fell)) = flash.since
            && now - since < GATE_FLASH_SECONDS
            && checkpoints > 0
        {
            // Quietly, under the lap, and fading out: the gate's number is not said.
            let (label, color) = if fell {
                ("BACK ON TRACK", theme::MAGENTA)
            } else {
                ("CHECKPOINT", theme::GREEN)
            };
            let fade = (1.0 - ((now - since) / GATE_FLASH_SECONDS).powi(2)).clamp(0.0, 1.0);
            model.text(Slot::GateNotice, label, color.with_alpha(0.85 * fade));
        }
    } else {
        *flash = GateFlash::default();
    }
    if let Some(fps) = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|fps| fps.smoothed())
    {
        model.text(
            Slot::FrameRate,
            format!("{}  ·  {fps:.0} fps", super::version()),
            theme::TEXT_FAINT,
        );
    }
    if overlay.0 {
        model.shown.insert(Block::Latency);
        let values: Vec<String> = latency
            .lines()
            .into_iter()
            .map(|(_, value)| value)
            .collect();
        model.text(Slot::Latency, values.join("\n"), theme::TEXT);
    }

    for (slot, mut text, mut color) in &mut texts {
        let (value, value_color) = model
            .texts
            .get(slot)
            .map_or(("", color.0), |(value, color)| (value.as_str(), *color));
        if text.0 != value {
            text.0 = value.to_owned();
        }
        if color.0 != value_color {
            color.0 = value_color;
        }
    }
    let (lit, since) = model.lights;
    // From 1 as a light comes on down to 0 once its effect is over.
    let fade = |seconds: f32| (1.0 - since / seconds).clamp(0.0, 1.0);
    for (light, mut background, mut border, mut shadow, mut transform) in &mut lights {
        let on = light.0 < lit;
        let start = light.0 + 1 == race::START_LIGHTS;
        let newest = on && light.0 + 1 == lit;
        let color = if start { theme::GREEN } else { theme::AMBER };
        let (fill, edge) = if on {
            (color, color)
        } else {
            (theme::SURFACE, theme::PANEL_BORDER)
        };
        background.set_if_neq(BackgroundColor(fill));
        border.set_if_neq(BorderColor::all(edge));
        let glow = match (on, start) {
            (false, _) => BoxShadow(Vec::new()),
            (true, false) => BoxShadow::new(color.with_alpha(0.75), px(0), px(0), px(4), px(22)),
            // The start blazes, then settles to a strong glow.
            (true, true) => {
                let blaze = fade(START_FLASH_SECONDS);
                BoxShadow::new(
                    color.with_alpha(0.9),
                    px(0),
                    px(0),
                    px(8.0 + 14.0 * blaze),
                    px(34.0 + 40.0 * blaze),
                )
            }
        };
        shadow.set_if_neq(glow);
        let pop = match (newest, start) {
            (false, _) => 0.0,
            (true, false) => 0.3 * fade(LIGHT_POP_SECONDS),
            (true, true) => 0.6 * fade(START_FLASH_SECONDS),
        };
        let scale = Vec2::splat(1.0 + pop);
        if transform.scale != scale {
            transform.scale = scale;
        }
    }
    // A ring bursting out of the start light.
    let burst = if lit == race::START_LIGHTS {
        (since / GO_SECONDS as f32).min(1.0)
    } else {
        1.0
    };
    for (mut transform, mut border) in &mut rings {
        let scale = Vec2::splat(1.0 + 2.5 * (1.0 - (1.0 - burst).powi(3)));
        if transform.scale != scale {
            transform.scale = scale;
        }
        border.set_if_neq(BorderColor::all(theme::GREEN.with_alpha(1.0 - burst)));
    }
    for (block, mut node) in &mut blocks {
        let display = if model.shown.contains(block) {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
}

fn build_model(
    membership: &Membership,
    view: &RaceView,
    tracks: &Tracks,
    track_length: f32,
    touchscreen: Touchscreen,
) -> HudModel {
    let mut model = HudModel::default();
    let settings = &membership.settings;
    model.text(
        Slot::LobbyTrack,
        tracks.name(&settings.track).to_uppercase(),
        theme::NEON,
    );
    let lobby = format!(
        "{}  ·  {} {}",
        settings.name,
        settings.laps,
        if settings.laps == 1 { "lap" } else { "laps" }
    );
    model.text(Slot::LobbyName, lobby.clone(), theme::TEXT_DIM);
    model.shown.insert(Block::Corner);

    if let Some(car) = view.own_car {
        model.shown.insert(Block::Speed);
        model.text(
            Slot::Speed,
            format!("{:.0}", car.velocity.length() * 3.6),
            theme::TEXT,
        );
        // Nothing answers the wheel between the finish line and the next grid: the only key left
        // is the one that leaves. A touchscreen has no keys at all, and says so by showing none.
        if !touchscreen.0 {
            let watching = matches!(membership.own_status(), Some(PlayerStatus::Finished { .. }));
            model.shown.insert(if watching {
                Block::WatchingHints
            } else {
                Block::DrivingHints
            });
        }
        if let Some(snapshot) = view.own_snapshot {
            let car = &snapshot.car;
            let gauges = &mut model.gauges;
            gauges.shown = true;
            gauges.turbo = (car.turbo, car.turbo_boost > 0.0);
            let tuning = membership.state.as_ref().map(|state| &state.tuning);
            // The drift arc holds the charge itself while drifting, from nothing to the most a
            // drift pays, with where it starts to pay; then the boost it paid out.
            gauges.drift = match tuning {
                Some(tuning) if car.is_drifting() => {
                    let full = tuning.drift_min_charge
                        + tuning.drift_max_boost / tuning.drift_boost_rate.max(1e-3);
                    let boost = car.pending_boost(tuning);
                    let drift = if boost >= tuning.drift_max_boost - 1e-3 {
                        Drift::Full(boost)
                    } else if boost > 0.0 {
                        Drift::Ready(boost)
                    } else {
                        Drift::Charging
                    };
                    (drift, car.drift_charge / full, tuning.drift_min_charge / full)
                }
                _ if car.boost > 0.0 => (Drift::Boost(car.boost), snapshot.boost_gauge, 0.0),
                _ => (Drift::Idle, 0.0, 0.0),
            };
            if let Some(tuning) = tuning.filter(|tuning| tuning.thrust_seconds > 0.0) {
                // Lit in the air, or while the tank fills after a flight.
                let active = car.is_airborne() || car.thrust < tuning.thrust_seconds - 1e-3;
                gauges.thrust = (car.thrust / tuning.thrust_seconds, active, car.thrusting);
            }
        }
    } else {
        model.shown.insert(Block::BetaPanel);
        if !touchscreen.0 {
            model.shown.insert(Block::SpectatingHints);
        }
    }

    let Some(state) = &membership.state else {
        model.text(Slot::Title, "JOINING…", theme::TEXT);
        return model;
    };
    // The player's own timeline while their car is predicted, so the lights turn green when their
    // car can go and the race time runs with it; the displayed race otherwise.
    let tick = view.own_tick.or(view.tick).unwrap_or(0.0);
    let seconds_until = |target: u32| (f64::from(target) - tick) / f64::from(TICK_RATE);
    let own_status = membership.own_status();
    if state.ranked {
        model.text(Slot::LobbyName, lobby, theme::MAGENTA);
    }

    match &state.phase {
        LobbyPhase::Waiting { solo_tick } => {
            match solo_tick {
                // Opened by quick play: the race comes whether or not anyone else does.
                Some(tick) => {
                    let seconds = seconds_until(*tick).ceil().max(0.0);
                    model.text(Slot::Title, format!("RACE IN {seconds}"), theme::TEXT);
                    model.text(Slot::Subtitle, "Looking for other players", theme::TEXT_DIM);
                }
                None => {
                    model.text(Slot::Title, "WAITING FOR PLAYERS", theme::TEXT);
                    let (players, needed) = (state.players.len(), settings.min_players);
                    let count = format!("{players} of {needed} players");
                    model.text(Slot::Subtitle, count, theme::TEXT_DIM);
                }
            }
            player_list(&mut model, membership);
        }
        LobbyPhase::Racing { start_tick } => {
            // The race has the screen: the circuit is named in the middle as the grid lines up.
            model.shown.remove(&Block::Corner);
            let until_start = seconds_until(*start_tick);
            // Nothing for the first seconds on the grid, then one more light every second, the
            // last one at the start, and all of them for a moment after it.
            let (lit, since) = race::start_lights(until_start as f32);
            if lit > 0 && (until_start > 0.0 || -until_start < GO_SECONDS) {
                model.shown.insert(Block::StartLights);
                model.lights = (lit, since);
            }

            // The circuit's name in the middle while the grid lines up, gone by the start.
            if own_status != Some(PlayerStatus::Spectating) && until_start > 0.0 {
                let alpha = (until_start / INTRO_OUT_SECONDS).min(1.0) as f32;
                if alpha > 0.0 {
                    model.shown.insert(Block::Intro);
                    model.text(
                        Slot::IntroTrack,
                        tracks.name(&settings.track).to_uppercase(),
                        theme::NEON.with_alpha(alpha),
                    );
                    let laps = settings.laps;
                    let details = format!(
                        "{laps} {}  ·  {:.2} KM",
                        if laps == 1 { "LAP" } else { "LAPS" },
                        track_length / 1000.0
                    );
                    model.text(Slot::IntroDetails, details, theme::TEXT.with_alpha(0.85 * alpha));
                }
            }

            let race_seconds = (-until_start).max(0.0);
            let start = membership
                .player(membership.car)
                .and_then(|player| player.start);
            if let Some(grade) = start
                && until_start <= 0.0
                && race_seconds < START_GRADE_SECONDS
            {
                let (label, color) = start_grade_label(grade);
                model.shown.insert(Block::StartGrade);
                model.text(Slot::StartGrade, format!("{grade:?}"), color);
                model.text(Slot::StartLabel, label, color);
            }
            match own_status {
                Some(PlayerStatus::Spectating) => {
                    let watched = view
                        .followed
                        .and_then(|(car, _)| membership.player(car))
                        .map_or(String::new(), |player| player.nickname.to_uppercase());
                    model.text(Slot::Title, format!("WATCHING {watched}"), theme::MAGENTA);
                    model.text(Slot::Subtitle, "You race in the next one", theme::TEXT_DIM);
                }
                Some(PlayerStatus::Finished { time_ms }) => {
                    let position = standings(membership, view)
                        .iter()
                        .position(|(car, _)| *car == membership.car)
                        .map_or(String::new(), |index| ordinal(index + 1).to_uppercase());
                    model.text(Slot::Title, format!("FINISHED {position}"), theme::GREEN);
                    model.text(Slot::Subtitle, race_time(time_ms), theme::TEXT);
                }
                _ => {
                    let lap = view
                        .cars
                        .iter()
                        .find(|car| car.id == membership.car)
                        .map_or(0, |car| race::lap(car.progress, track_length))
                        .clamp(1, u32::from(settings.laps));
                    model.shown.insert(Block::LapClock);
                    model.text(Slot::Lap, format!("LAP {lap}/{}", settings.laps), theme::TEXT);
                    model.text(
                        Slot::Clock,
                        race_time((race_seconds * 1000.0) as u32),
                        theme::TEXT_DIM,
                    );
                }
            }
            race_standings(&mut model, membership, view);
        }
        LobbyPhase::Results {
            results,
            end_tick,
            ratings,
            ..
        } => {
            model.shown.insert(Block::Results);
            for (row, result) in results.iter().take(ROWS).enumerate() {
                model.shown.insert(Block::ResultRow(row));
                let own = result.car == membership.car;
                let position_color = if row == 0 { theme::AMBER } else { theme::TEXT };
                let guest = membership
                    .player(result.car)
                    .map_or(Kind::Account, Kind::of);
                let name_color = name_color(own, guest);
                model.text(
                    Slot::ResultPosition(row),
                    ordinal(row + 1).to_uppercase(),
                    position_color,
                );
                model.text(Slot::ResultName(row), result.nickname.clone(), name_color);
                match result.time_ms {
                    Some(time_ms) => {
                        model.text(Slot::ResultTime(row), race_time(time_ms), theme::TEXT)
                    }
                    None => model.text(Slot::ResultTime(row), "DID NOT FINISH", theme::TEXT_FAINT),
                }
                if let Some(change) = ratings.iter().find(|change| change.car == result.car) {
                    let gained = change.after - change.before;
                    let color = if gained >= 0 {
                        theme::GREEN
                    } else {
                        theme::RED
                    };
                    model.text(Slot::ResultRating(row), format!("{gained:+}"), color);
                }
            }
            let seconds = seconds_until(*end_tick).ceil().max(0.0);
            let footer = match ratings.iter().find(|change| change.car == membership.car) {
                Some(change) => format!(
                    "{} {}  ·  BACK TO THE MENU IN {seconds}",
                    Tier::of(change.after).name(),
                    change.after
                ),
                None if state.ranked => format!("BACK TO THE MENU IN {seconds}"),
                None => format!("NEXT RACE IN {seconds}"),
            };
            model.text(Slot::ResultsFooter, footer, theme::TEXT_DIM);
        }
    }
    model
}

/// Under the results, small: what the race paid, the level it leaves the player at, and anything
/// it unlocked, named, for the garage.
fn reward_line(model: &mut HudModel, membership: &Membership, progress: &PlayerProgress) {
    let Some(LobbyPhase::Results { xp, .. }) = membership.state.as_ref().map(|state| &state.phase)
    else {
        return;
    };
    let Some(gain) = xp.iter().find(|gain| gain.car == membership.car) else {
        return;
    };
    let level = rewards::level(progress.xp.unwrap_or(0));
    let mut line = format!("+{} XP  ·  LEVEL {level}", gain.gained);
    for reward in &progress.unlocked {
        let (kind, name) = match *reward {
            Reward::Car(index) => ("CAR", CarModel::of(index).name()),
            Reward::Trail(index) => ("TRAIL", TRAILS[usize::from(index)].0),
            Reward::Horn(index) => ("HORN", HORNS[usize::from(index)]),
            Reward::Turbo(index) => ("TURBO", crate::turbo_fx::TURBOS[usize::from(index)].name),
            Reward::MarkColor(index) => ("MARKS", crate::skid_marks::mark_color(index).0),
        };
        line.push_str(&format!("  ·  NEW {kind}: {name}"));
    }
    model.text(Slot::ResultsReward, line, theme::AMBER);
}

/// The players of the lobby, outside races.
fn player_list(model: &mut HudModel, membership: &Membership) {
    let Some(state) = &membership.state else {
        return;
    };
    model.shown.insert(Block::Standings);
    model.text(
        Slot::StandingsTitle,
        format!(
            "PLAYERS  {}/{}",
            state.players.len(),
            membership.settings.max_players
        ),
        theme::TEXT_FAINT,
    );
    for (row, player) in state.players.iter().take(ROWS).enumerate() {
        model.shown.insert(Block::StandingRow(row));
        let own = player.car == membership.car;
        model.text(Slot::StandingPosition(row), "·", theme::TEXT_FAINT);
        model.text(
            Slot::StandingName(row),
            player.nickname.clone(),
            name_color(own, Kind::of(player)),
        );
        if own {
            model.text(Slot::StandingInfo(row), "YOU", theme::TEXT_FAINT);
        }
    }
}

/// Every racer, best first.
fn standings(membership: &Membership, view: &RaceView) -> Vec<(CarId, RaceStanding)> {
    let Some(state) = &membership.state else {
        return Vec::new();
    };
    let mut standings: Vec<_> = state
        .players
        .iter()
        .filter_map(|player| {
            let standing = match player.status {
                PlayerStatus::Finished { time_ms } => RaceStanding::Finished { time_ms },
                PlayerStatus::Racing => RaceStanding::Racing {
                    progress: view
                        .cars
                        .iter()
                        .find(|car| car.id == player.car)
                        .map_or(f32::MIN, |car| car.progress),
                },
                // Given up: last, whatever it had driven.
                PlayerStatus::Retired => RaceStanding::Racing { progress: f32::MIN },
                PlayerStatus::Driving | PlayerStatus::Spectating => return None,
            };
            Some((player.car, standing))
        })
        .collect();
    standings.sort_by(|(_, a), (_, b)| a.rank(b));
    standings
}

/// During a race the standings show this many rows at most (since v0.1.5, the user's word "Enlève
/// des élements superflus à l'écran, on doit épurer, fournir le max de vision de la race au
/// joueur"; a field of sixteen took the whole right of the screen).
const RACE_ROWS: usize = 5;

/// Which places of `count` to show during a race, `own` being the player's (if racing): every one
/// when they fit, else the leader and the places around the player's, as many as fit.
fn race_rows(count: usize, own: Option<usize>) -> Vec<usize> {
    if count <= RACE_ROWS {
        return (0..count).collect();
    }
    let own = own.unwrap_or(0);
    // The leader, then a window around the player: one ahead, the player, then behind.
    let mut start = own.saturating_sub(1).max(1);
    let end = (start + RACE_ROWS - 1).min(count);
    start = end.saturating_sub(RACE_ROWS - 1).max(1);
    std::iter::once(0).chain(start..end).collect()
}

fn race_standings(model: &mut HudModel, membership: &Membership, view: &RaceView) {
    model.shown.insert(Block::Standings);
    model.text(Slot::StandingsTitle, "STANDINGS", theme::TEXT_FAINT);
    let standings = standings(membership, view);
    let own = standings.iter().position(|(car, _)| *car == membership.car);
    for (row, place) in race_rows(standings.len(), own).into_iter().enumerate() {
        let (car, standing) = &standings[place];
        model.shown.insert(Block::StandingRow(row));
        let own = *car == membership.car;
        let (nickname, guest) = membership
            .player(*car)
            .map_or((String::new(), Kind::Account), |player| {
                (player.nickname.clone(), Kind::of(player))
            });
        model.text(
            Slot::StandingPosition(row),
            (place + 1).to_string(),
            if place == 0 {
                theme::AMBER
            } else {
                theme::TEXT_DIM
            },
        );
        model.text(Slot::StandingName(row), nickname, name_color(own, guest));
        let retired = membership
            .player(*car)
            .is_some_and(|player| player.status == PlayerStatus::Retired);
        // Only what changes something: a time once finished, OUT once given up. The lap is at the
        // top of the screen.
        let (info, color) = match standing {
            _ if retired => ("OUT".to_owned(), theme::TEXT_FAINT),
            RaceStanding::Finished { time_ms } => (race_time(*time_ms), theme::GREEN),
            RaceStanding::Racing { .. } => (String::new(), theme::TEXT_DIM),
        };
        model.text(Slot::StandingInfo(row), info, color);
    }
}

/// What a start grade says, and its color.
fn start_grade_label(grade: StartGrade) -> (&'static str, Color) {
    match grade {
        StartGrade::S => ("PERFECT START", theme::AMBER),
        StartGrade::A => ("GREAT START", theme::GREEN),
        StartGrade::B => ("GOOD START", theme::NEON),
        StartGrade::C => ("FAIR START", theme::TEXT),
        StartGrade::D => ("SLOW START", theme::TEXT_DIM),
        StartGrade::E => ("NO START BOOST", theme::TEXT_FAINT),
    }
}

/// `m:ss.mmm`.
/// A race time to the hundredth of a second, cut rather than rounded so a time never shows
/// ahead of itself (thousandths until v0.1.17, the user asking for no more than hundredths).
fn race_time(time_ms: u32) -> String {
    let minutes = time_ms / 60_000;
    let seconds = time_ms / 1000 % 60;
    let hundredths = time_ms % 1000 / 10;
    format!("{minutes}:{seconds:02}.{hundredths:02}")
}

/// "1st", "2nd", "3rd", "4th"... for a position counted from 1.
fn ordinal(position: usize) -> String {
    let suffix = match (position % 10, position % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{position}{suffix}")
}

#[derive(Component)]
struct Nameplate(CarId);

/// The nickname floating above every car but the followed one.
fn update_nameplates(
    mut commands: Commands,
    fonts: Res<Fonts>,
    current: Res<CurrentLobby>,
    view: Res<RaceView>,
    track: Option<Res<CurrentTrack>>,
    ui_scale: Res<UiScale>,
    cameras: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    mut plates: Query<(
        Entity,
        &Nameplate,
        &mut Node,
        &mut Text,
        &mut TextColor,
        &mut TextFont,
    )>,
) {
    let (Some(membership), Ok((camera, camera_transform)), Some(track)) =
        (&current.0, cameras.single(), track)
    else {
        return;
    };
    let followed = view.followed.map(|(car, _)| car);
    let mut wanted: HashMap<CarId, (Vec2, String, Kind)> = HashMap::new();
    for snapshot in &view.cars {
        if Some(snapshot.id) == followed {
            continue;
        }
        let height = track.0.surface_near(snapshot.car.position, snapshot.car.road).height;
        let above = world::position(snapshot.car.position, height + 2.3);
        if camera_transform.translation().distance(above) > NAMEPLATE_DISTANCE {
            continue;
        }
        let Ok(on_screen) = camera.world_to_viewport(camera_transform, above) else {
            continue;
        };
        let (nickname, guest) = membership
            .player(snapshot.id)
            .map_or((String::new(), Kind::Account), |player| {
                (player.nickname.clone(), Kind::of(player))
            });
        wanted.insert(snapshot.id, (on_screen / ui_scale.0, nickname, guest));
    }

    for (entity, plate, mut node, mut text, mut color, mut font) in &mut plates {
        match wanted.remove(&plate.0) {
            Some((position, nickname, guest)) => {
                node.left = px(position.x - NAMEPLATE_WIDTH / 2.0);
                node.top = px(position.y - 22.0);
                if text.0 != nickname {
                    text.0 = nickname;
                }
                color.0 = name_color(false, guest);
                let size = FontSize::Px(nameplate_size(guest));
                if font.font_size != size {
                    font.font_size = size;
                }
            }
            None => commands.entity(entity).despawn(),
        }
    }
    for (car, (position, nickname, guest)) in wanted {
        commands.spawn((
            Nameplate(car),
            DespawnOnExit(Screen::Lobby),
            Text::new(nickname),
            fonts.text(nameplate_size(guest), 600),
            TextColor(name_color(false, guest)),
            theme::TEXT_SHADOW,
            TextLayout::justify(Justify::Center),
            Node {
                position_type: PositionType::Absolute,
                left: px(position.x - NAMEPLATE_WIDTH / 2.0),
                top: px(position.y - 22.0),
                width: px(NAMEPLATE_WIDTH),
                ..default()
            },
        ));
    }
}

fn leave_shortcuts(
    input: MenuInput,
    mut dialog: ResMut<LeaveDialog>,
    settings: Res<super::settings::SettingsDialog>,
    sub: Res<super::sound_graphics::SoundGraphicsDialog>,
    mut busy_before: Local<bool>,
) {
    // The settings opened from the menu answer back themselves, and closing them comes back to
    // the menu: neither on the frame they close, nor while they are up, does back reach the menu.
    let busy = settings.open || sub.open;
    let was_busy = std::mem::replace(&mut *busy_before, busy);
    if busy || was_busy {
        return;
    }
    if input.key(KeyCode::Escape) || input.gamepad(GamepadButton::Start) {
        dialog.open = !dialog.open;
    } else if dialog.open && input.gamepad(GamepadButton::East) {
        dialog.open = false;
    }
}

fn close_leave_dialog(mut dialog: ResMut<LeaveDialog>) {
    dialog.open = false;
}

/// The button a touchscreen leaves with, in place of Escape and Start.
#[derive(Component)]
struct LeaveButton;

fn ask_to_leave(_: On<Activate>, mut dialog: ResMut<LeaveDialog>) {
    dialog.open = true;
}

#[derive(Component)]
struct LeaveDialogRoot;

#[derive(Component)]
struct StayButton;

fn show_leave_dialog(
    mut commands: Commands,
    dialog: Res<LeaveDialog>,
    roots: Query<Entity, With<LeaveDialogRoot>>,
    stay: Query<Entity, With<StayButton>>,
    fonts: Res<Fonts>,
    current: Res<CurrentLobby>,
    after: Res<AfterLobby>,
    mut focus: ResMut<InputFocus>,
    settings: Res<super::settings::SettingsDialog>,
) {
    // The menu stands aside while the settings it opened are up (the car still lets go: the
    // menu is still open), and comes back when they close.
    match (dialog.open && !settings.open, roots.single()) {
        (true, Err(_)) => {
            let racing_for_rating = current
                .0
                .as_ref()
                .and_then(|membership| membership.state.as_ref())
                .is_some_and(|state| {
                    state.ranked && matches!(state.phase, LobbyPhase::Racing { .. })
                });
            let warning = match (racing_for_rating, after.0) {
                (true, _) => "This is a ranked race: leaving counts as coming last.",
                (false, Screen::Lobbies) => "You will go back to the lobby list.",
                (false, _) => "You will go back to the main menu.",
            };
            let stay_button = commands
                .spawn((StayButton, button(&fonts, ButtonKind::Secondary, "STAY")))
                .observe(stay_in_lobby)
                .id();
            let leave_button = commands
                .spawn(button(&fonts, ButtonKind::Primary, "LEAVE"))
                .observe(leave)
                .id();
            // The settings, over the race (since v0.1.21).
            let settings_button = commands
                .spawn(button(&fonts, ButtonKind::Quiet, "SETTINGS"))
                .observe(open_settings)
                .id();
            commands
                .spawn((
                    LeaveDialogRoot,
                    DespawnOnExit(Screen::Lobby),
                    super::navigation::Modal,
                    GlobalZIndex(10),
                    Node {
                        position_type: PositionType::Absolute,
                        width: percent(100),
                        height: percent(100),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    BackgroundColor(theme::BACKDROP),
                ))
                .with_children(|root| {
                    root.spawn((
                        Node {
                            width: px(500),
                            flex_direction: FlexDirection::Column,
                            padding: px(26).all(),
                            row_gap: px(10),
                            border: px(1).all(),
                            border_radius: BorderRadius::all(px(theme::RADIUS)),
                            ..default()
                        },
                        panel(),
                    ))
                    .with_children(|card| {
                        card.spawn((
                            Text::new("LEAVE THE LOBBY?"),
                            fonts.display(34.0),
                            TextColor(theme::TEXT),
                        ));
                        card.spawn((
                            Text::new(warning),
                            fonts.text(15.5, 400),
                            TextColor(theme::TEXT_DIM),
                        ));
                        card.spawn(Node {
                            justify_content: JustifyContent::FlexEnd,
                            column_gap: px(12),
                            margin: UiRect::top(px(12)),
                            ..default()
                        })
                        .add_children(&[settings_button, stay_button, leave_button]);
                    });
                });
            focus.set(stay_button, FocusCause::Navigated);
        }
        (false, Ok(root)) => {
            commands.entity(root).despawn();
            if focus.get().is_some_and(|entity| stay.contains(entity)) {
                focus.clear();
            }
        }
        _ => {}
    }
}

/// Opens the settings over the race, the menu staying open behind them.
fn open_settings(_: On<Activate>, mut settings: ResMut<super::settings::SettingsDialog>) {
    settings.open = true;
}

fn stay_in_lobby(_: On<Activate>, mut dialog: ResMut<LeaveDialog>) {
    dialog.open = false;
}

fn leave(
    _: On<Activate>,
    network: Res<Network>,
    mut current: ResMut<CurrentLobby>,
    after: Res<AfterLobby>,
    mut next_screen: ResMut<NextState<Screen>>,
) {
    leave_lobby(&network, &mut current, &after, &mut next_screen);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A field that fits is shown whole; a larger one shows the leader and the places around the
    /// player's, never more than `RACE_ROWS`.
    #[test]
    fn the_race_standings_keep_to_a_few_rows() {
        assert_eq!(race_rows(4, Some(3)), vec![0, 1, 2, 3]);
        assert_eq!(race_rows(16, Some(0)), vec![0, 1, 2, 3, 4]);
        assert_eq!(race_rows(16, Some(9)), vec![0, 8, 9, 10, 11]);
        assert_eq!(race_rows(16, Some(15)), vec![0, 12, 13, 14, 15]);
        assert_eq!(race_rows(16, None), vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn race_times() {
        assert_eq!(race_time(0), "0:00.00");
        assert_eq!(race_time(61_250), "1:01.25");
        assert_eq!(race_time(754_007), "12:34.00");
        assert_eq!(race_time(59_999), "0:59.99");
    }

    #[test]
    fn ordinals() {
        let names: Vec<_> = [1, 2, 3, 4, 11, 12, 13, 21, 22, 101, 111]
            .map(ordinal)
            .into();
        assert_eq!(
            names,
            [
                "1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "101st",
                "111th"
            ]
        );
    }
}
