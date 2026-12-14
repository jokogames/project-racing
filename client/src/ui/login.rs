//! The first screen: the game's title, who the player comes in as, and the ways into a race.
//!
//! A player comes in one of three ways, picked on tabs at the top of the card: as a **guest**,
//! under a generated name the dice can roll again but nobody can type, playing everything but
//! ranked; by **signing in** to their account, with its name and password; or by creating a **new
//! account**. A device that signed in stays signed in, the server knowing it by its key: the card
//! then only says who the player is, with a way to sign out. Whichever it is, a race is one press
//! away: QUICK PLAY, or QUEUE FOR RANKED under it. Everything else waits under them.
//!
//! Since v1.0.0-rc.20 (the user's word on 2026-11-27, "Améliore/refonds l'accueil", and their
//! choice of a menu on the left with the car): the title and the menu down the left, one line each
//! as a racing game's menu reads, the player's car turning on the right, and who they play as on a
//! card under it.
//!
//! It is also the screen a player comes back to, still connected: pressing a button as someone
//! else connects again, and otherwise acts at once.

use bevy::ecs::system::SystemParam;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui::InteractionDisabled;
use bevy::ui_widgets::Activate;
use project_racing_protocol::ranked::{PLACEMENT_GAMES, Tier};
use project_racing_protocol::{
    ClientMessage, Login, MAX_NICKNAME_CHARS, MAX_PASSWORD_CHARS, MIN_PASSWORD_CHARS,
    PROTOCOL_VERSION, RejectReason, is_valid_nickname, is_valid_password,
};

use super::leaderboard::LeaderboardDialog;
use super::navigation::MenuInput;
use super::safe_area::SafePadding;
use super::settings::SettingsDialog;
use super::theme::{self, Fonts};
use super::touch::{FullScreenButton, Touchscreen, full_screen_wanted};
use super::widgets::{
    ButtonKind, ButtonLabel, button, button_of_size, hint, hint_row, panel, secret_field, set_text,
    text_field,
};
use crate::i18n::tr;
use crate::lobby::{Ladder, Notice};
use crate::net::{Connection, NetEvent, Network};
use crate::nickname;
use crate::preferences::StoredPreferences;
use crate::race::{CarAssets, spawn_car};
use crate::reconnect::Reconnect;
use crate::screen::{AfterLobby, Intent, Screen};
use crate::settings::{Script, ScriptedLogin};

pub struct LoginPlugin;

impl Plugin for LoginPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LoginMode>()
            .init_resource::<GuestName>()
            .add_systems(
                OnEnter(Screen::Login),
                (spawn_login, connect_scripted).chain(),
            )
            // Wherever the player is when the server says who they are.
            .add_systems(Update, remember_account)
            .add_systems(
                Update,
                (
                    carry_out_intent,
                    reroll_shortcut,
                    tab_shortcut,
                    update_login,
                    play_another_round,
                    spawn_menu_car,
                    turn_menu_car,
                )
                    .run_if(in_state(Screen::Login)),
            );
    }
}

/// How a player who is not signed in comes in.
#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LoginMode {
    /// Not chosen yet: the first screen picks guest, or signing in for a player who once typed an
    /// account name.
    #[default]
    Unset,
    Guest,
    SignIn,
    Create,
}

/// The name a guest plays under this run, rolled by the dice.
#[derive(Resource, Default)]
struct GuestName(String);

/// A tab choosing how to come in.
#[derive(Component)]
struct ModeTab(LoginMode);

#[derive(Component)]
struct Tabs;

#[derive(Component)]
struct SignedInPanel;

#[derive(Component)]
struct SignedInName;

#[derive(Component)]
struct GuestPanel;

#[derive(Component)]
struct GuestNameText;

#[derive(Component)]
struct AccountPanel;

#[derive(Component)]
struct NameField;

#[derive(Component)]
struct PasswordField;

#[derive(Component)]
struct PasswordCaption;

/// A button that needs someone to come in as, and not to be connecting already.
#[derive(Component)]
struct ActionButton;

/// Signs in, or creates the account, without going anywhere (since v1.0.0-rc3, the user's word
/// "Sépare le sign in du fait de rentrer dans une partie").
#[derive(Component)]
struct SignInButton;

/// Greyed once the server has said nobody is on the ladder yet (since v1.0.0-rc4, the user's
/// word "grise le bouton leaderboard quand il n'y a rien a afficher").
#[derive(Component)]
struct LeaderboardButton;

#[derive(Component)]
struct QuickPlayButton;

#[derive(Component)]
struct RankedButton;

/// Where the player stands on the ladder, or how the queue is going.
#[derive(Component)]
struct RankLine;

#[derive(Component)]
struct RerollButton;

#[derive(Component)]
struct CharCount;

#[derive(Component)]
struct FieldHelp;

#[derive(Component)]
struct Status;

/// The server the game plays on, which the settings can change while this screen is up.
#[derive(Component)]
struct ServerLine;

/// The server and protocol, for whoever is testing the game against another server; nothing on
/// the default one, where a player has no use for it.
fn server_line(network: &Network) -> String {
    let default = crate::settings::server_url(&crate::settings::default_host());
    if default.as_deref() == Some(network.server()) {
        return String::new();
    }
    format!("{}  ·  protocol {PROTOCOL_VERSION}", network.server())
}

/// A caption over a field or a panel.
fn caption(fonts: &Fonts, text: &str) -> impl Bundle {
    (
        Text::new(text),
        fonts.caption(13.0),
        theme::CAPTION_SPACING,
        TextColor(theme::TEXT_FAINT),
    )
}

#[allow(clippy::too_many_arguments)]
fn spawn_login(
    mut commands: Commands,
    fonts: Res<Fonts>,
    network: Res<Network>,
    connection: Res<Connection>,
    preferences: Res<StoredPreferences>,
    touchscreen: Res<Touchscreen>,
    mut mode: ResMut<LoginMode>,
    mut guest_name: ResMut<GuestName>,
    mut focus: ResMut<InputFocus>,
    mut after: ResMut<AfterLobby>,
) {
    after.0 = Screen::Login;
    // A phone screen is short: the title and the card give up the room they can spare, and the
    // card lays out its two halves side by side.
    let pick = |desk: f32, phone: f32| touchscreen.pick(desk, phone);
    // Signing in and creating an account are the site's now: a player not signed in on this
    // device always comes in as a guest, whatever name they once typed (the hidden sign-in tab,
    // with no password to send, left QUICK PLAY doing nothing).
    *mode = LoginMode::Guest;
    // The guest name of the run being played, or one the dice roll now.
    if let Connection::Online {
        nickname,
        guest: true,
    } = &*connection
    {
        guest_name.0.clone_from(nickname);
    }
    if guest_name.0.is_empty() {
        guest_name.0 = nickname::generate(None);
    }
    let typed = preferences.get().nickname.clone().unwrap_or_default();

    let name_field = commands
        .spawn((
            NameField,
            text_field(&fonts, "Account name", &typed, MAX_NICKNAME_CHARS),
        ))
        .id();
    let (password_box, password_field) =
        secret_field(&mut commands, &fonts, "Password", MAX_PASSWORD_CHARS);
    commands.entity(password_field).insert(PasswordField);

    let tabs = commands
        .spawn((
            Tabs,
            Node {
                column_gap: px(6),
                ..default()
            },
        ))
        .with_children(|row| {
            for (tab, label) in [
                (LoginMode::Guest, "GUEST"),
                (LoginMode::SignIn, "SIGN IN"),
                (LoginMode::Create, "NEW ACCOUNT"),
            ] {
                row.spawn((ModeTab(tab), button(&fonts, ButtonKind::Quiet, label)))
                    .insert(Node {
                        flex_grow: 1.0,
                        padding: UiRect::axes(px(8), px(pick(7.0, 5.0))),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        border: px(1.5).all(),
                        border_radius: BorderRadius::all(px(theme::RADIUS_SMALL)),
                        ..default()
                    })
                    .observe(select_mode);
            }
        })
        .id();

    let signed_in = commands
        .spawn((
            SignedInPanel,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(pick(8.0, 5.0)),
                ..default()
            },
        ))
        .with_children(|panel| {
            panel.spawn(caption(&fonts, "SIGNED IN AS"));
            panel
                .spawn(Node {
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    column_gap: px(10),
                    ..default()
                })
                .with_children(|row| {
                    row.spawn((
                        SignedInName,
                        Text::default(),
                        fonts.text(26.0, 700),
                        TextColor(theme::TEXT),
                        TextLayout::no_wrap(),
                    ));
                    row.spawn(button(&fonts, ButtonKind::Secondary, "SIGN OUT"))
                        .observe(sign_out);
                });
        })
        .id();

    let guest = commands
        .spawn((
            GuestPanel,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(pick(8.0, 5.0)),
                ..default()
            },
        ))
        .with_children(|panel| {
            panel.spawn(caption(&fonts, "GUEST NAME"));
            panel
                .spawn(Node {
                    column_gap: px(10),
                    align_items: AlignItems::Stretch,
                    ..default()
                })
                .with_children(|row| {
                    // Not a field: a guest's name is rolled, never typed.
                    row.spawn((
                        Node {
                            flex_grow: 1.0,
                            padding: UiRect::axes(px(14), px(9)),
                            border: px(1.5).all(),
                            border_radius: BorderRadius::all(px(theme::RADIUS_SMALL)),
                            ..default()
                        },
                        BackgroundColor(theme::SURFACE),
                        BorderColor::all(theme::PANEL_BORDER),
                    ))
                    .with_child((
                        GuestNameText,
                        Text::default(),
                        fonts.text(21.0, 500),
                        TextColor(theme::TEXT_DIM),
                    ));
                    row.spawn((RerollButton, button(&fonts, ButtonKind::Secondary, "")))
                        .insert(Node {
                            width: px(48),
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            border: px(1.5).all(),
                            border_radius: BorderRadius::all(px(theme::RADIUS_SMALL)),
                            ..default()
                        })
                        .with_child(die())
                        .observe(reroll);
                });
        })
        .id();

    let account = commands
        .spawn((
            AccountPanel,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(pick(6.0, 4.0)),
                ..default()
            },
        ))
        .with_children(|panel| {
            panel
                .spawn(Node {
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::End,
                    ..default()
                })
                .with_children(|row| {
                    row.spawn(caption(&fonts, "ACCOUNT NAME"));
                    row.spawn((CharCount, caption(&fonts, "")));
                });
        })
        .add_child(name_field)
        .with_children(|panel| {
            panel.spawn((
                PasswordCaption,
                caption(&fonts, "PASSWORD"),
                Node {
                    margin: UiRect::top(px(pick(4.0, 2.0))),
                    ..default()
                },
            ));
        })
        .with_children(|panel| {
            // The password and the way in on one line, so the card is no taller than before.
            panel
                .spawn(Node {
                    column_gap: px(8),
                    align_items: AlignItems::Stretch,
                    ..default()
                })
                .add_child(password_box)
                .with_children(|row| {
                    row.spawn((
                        SignInButton,
                        button_of_size(&fonts, ButtonKind::Secondary, "SIGN IN", pick(15.0, 13.0)),
                    ))
                    .insert(Node {
                        flex_shrink: 0.0,
                        padding: UiRect::axes(px(14), px(6)),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        border: px(1.5).all(),
                        border_radius: BorderRadius::all(px(theme::RADIUS_SMALL)),
                        ..default()
                    })
                    .observe(sign_in);
                });
        })
        .id();

    // Who the player comes in as: a card in the bottom right corner, under their car (since
    // v1.0.0-rc.20, the user's choice on 2026-11-27 for a new first screen, "Menu à gauche,
    // voiture"). The sign-in parts stay for a device signed in before and for the tests.
    let identity = commands
        .spawn((
            Node {
                // In the menu, under QUICK PLAY and as wide as it, on a desk (since v1.0.0-rc.54,
                // the user's word "Mets la partie nom du joueur sous partie rapide, aligné avec le
                // reste"; beside the menu in rc.53); top right on a phone's short screen.
                position_type: touchscreen.pick(PositionType::Relative, PositionType::Absolute),
                right: touchscreen.pick(Val::Auto, px(18.0)),
                top: touchscreen.pick(Val::Auto, px(14.0)),
                width: touchscreen.pick(percent(100), px(300.0)),
                margin: UiRect::bottom(px(pick(12.0, 0.0))),
                flex_direction: FlexDirection::Column,
                padding: px(pick(18.0, 10.0)).all(),
                row_gap: px(pick(8.0, 5.0)),
                border: px(1).all(),
                border_radius: BorderRadius::all(px(theme::RADIUS)),
                ..default()
            },
            panel(),
        ))
        // Edged in the neon and glowing, as the buttons beside it, rather than a faint panel.
        .insert((
            BorderColor::all(theme::BUTTON_BORDER),
            BoxShadow::new(theme::NEON.with_alpha(0.25), px(0), px(0), px(0), px(18)),
        ))
        .add_children(&[tabs, signed_in, guest, account])
        .with_children(|card| {
            card.spawn((
                FieldHelp,
                Text::default(),
                fonts.text(13.0, 400),
                TextColor(theme::TEXT_DIM),
            ));
        })
        .id();

    // The menu, down the left: the title, the two ways into a race as big as the column allows,
    // then everything else, one line each, as a racing game's menu reads.
    let mut quick_play_button = None;
    let menu = commands
        .spawn(Node {
            width: px(pick(420.0, 330.0)),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            padding: UiRect::new(px(pick(72.0, 22.0)), px(0), px(pick(52.0, 12.0)), px(0)),
            row_gap: px(pick(10.0, 5.0)),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|menu| {
            menu.spawn((
                Text::new("PROJECT RACING"),
                fonts.display(pick(64.0, 34.0)),
                TextColor(theme::TEXT),
                TextShadow {
                    offset: Vec2::new(4.0, 4.0),
                    color: theme::NEON.with_alpha(0.8),
                },
                TextLayout::no_wrap(),
            ));
            // Under the title, quietly, who made it. The version and the studio stood there from
            // v0.1.78 and v1.0.0-rc13; hidden for now since v1.0.0-rc.54 (the user's word "Tu
            // cacheras la version et joko games pour l'instant. Par contre ajoute un simple
            // crafted by Claude Opus").
            menu.spawn((
                Text::new("CRAFTED BY CLAUDE OPUS"),
                fonts.caption(pick(13.0, 10.0)),
                theme::CAPTION_SPACING,
                TextColor(theme::TEXT_FAINT),
                theme::TEXT_SHADOW,
                Node {
                    margin: UiRect::bottom(px(pick(34.0, 8.0))),
                    ..default()
                },
            ));

            // Every way on is a big button, as QUICK PLAY is, but in a color of their own so
            // QUICK PLAY stands out (since v1.0.0-rc.44, the user's word: "agrandir et stylisé ce
            // qui reste [...] au même style que le bouton quick play, mais avec une couleur à
            // part").
            let big = |height: f32| Node {
                width: percent(100),
                height: px(height),
                padding: UiRect::horizontal(px(pick(24.0, 14.0))),
                justify_content: JustifyContent::FlexStart,
                align_items: AlignItems::Center,
                border: px(1.5).all(),
                border_radius: BorderRadius::all(px(theme::RADIUS_SMALL)),
                // Never squeezed by the column (v1.0.0-rc.54, the name card now in it).
                flex_shrink: 0.0,
                ..default()
            };
            quick_play_button = Some(
                menu.spawn((
                    ActionButton,
                    QuickPlayButton,
                    button_of_size(
                        &fonts,
                        ButtonKind::Primary,
                        tr("QUICK PLAY"),
                        pick(32.0, 22.0),
                    ),
                ))
                .insert(Node {
                    margin: UiRect::bottom(px(pick(12.0, 4.0))),
                    ..big(pick(74.0, 48.0))
                })
                .observe(quick_play)
                .id(),
            );
            // Ranked, the leaderboard and the editor wait for players (the same word: "on verra
            // quand on aura des joueurs"); their code stays, behind `COMPETITION`.
            if COMPETITION {
                menu.spawn((
                    ActionButton,
                    RankedButton,
                    button_of_size(&fonts, ButtonKind::Ranked, RANKED_LABEL, pick(19.0, 15.0)),
                ))
                .insert(big(pick(50.0, 38.0)))
                .observe(toggle_ranked);
                menu.spawn((
                    RankLine,
                    Text::default(),
                    fonts.caption(pick(12.0, 10.0)),
                    theme::CAPTION_SPACING,
                    TextColor(theme::TEXT_DIM),
                ));
            }

            // Everything else, the same buttons a size down: in a column on a desk, two by two
            // on a phone's short screen.
            menu.spawn(Node {
                width: percent(100),
                flex_direction: touchscreen.pick(FlexDirection::Column, FlexDirection::Row),
                flex_wrap: touchscreen.pick(FlexWrap::NoWrap, FlexWrap::Wrap),
                row_gap: px(pick(10.0, 5.0)),
                column_gap: px(6),
                ..default()
            })
            .with_children(|list| {
                let line = || Node {
                    width: touchscreen.pick(percent(100), px(140)),
                    ..big(pick(54.0, 38.0))
                };
                let size = pick(21.0, 15.0);
                let item =
                    |label: &'static str| button_of_size(&fonts, ButtonKind::Menu, tr(label), size);
                list.spawn((ActionButton, item("LOBBIES")))
                    .insert(line())
                    .observe(browse);
                // Needs nobody to come in as and no server: always there, as the settings are.
                list.spawn(item("GARAGE"))
                    .insert(line())
                    .observe(open_garage);
                // The level editor (since v1.0.0-rc11; docs/editor.md). Not on a phone: it is
                // laid out for a mouse.
                if COMPETITION && !touchscreen.0 {
                    list.spawn((ActionButton, item("EDITOR")))
                        .insert(line())
                        .observe(open_editor);
                }
                if COMPETITION {
                    list.spawn((ActionButton, LeaderboardButton, item("LEADERBOARD")))
                        .insert(line())
                        .observe(ask_for_leaderboard);
                }
                list.spawn(item("SETTINGS"))
                    .insert(line())
                    .observe(open_settings);
                // A page cannot close the tab it is in, so only the native game has a way out.
                if cfg!(not(target_arch = "wasm32")) {
                    // Apart from the rest, a step down and quieter, so it is never pressed for
                    // the button above it (since v1.0.0-rc.53, the user's word "Sépare un peu le
                    // bouton quitter du reste").
                    list.spawn(button_of_size(
                        &fonts,
                        ButtonKind::Secondary,
                        tr("QUIT"),
                        pick(17.0, 13.0),
                    ))
                    .insert(Node {
                        margin: UiRect::top(px(pick(18.0, 0.0))),
                        ..line()
                    })
                    .observe(quit);
                }
                // In its place on a phone's browser, the way to the whole screen.
                if full_screen_wanted(*touchscreen) {
                    list.spawn((FullScreenButton, item("FULL SCREEN")))
                        .insert(line());
                }
            });
            // What the connection is doing, under the menu.
            menu.spawn(Node {
                min_height: px(pick(22.0, 16.0)),
                margin: UiRect::top(px(pick(8.0, 3.0))),
                ..default()
            })
            .with_child((
                Status,
                Text::default(),
                fonts.text(pick(15.0, 12.0), 500),
                TextColor(theme::TEXT_DIM),
            ));
        })
        .id();

    // Under QUICK PLAY, after the title, the credit and the button itself.
    let identity_parent = if touchscreen.0 {
        None
    } else {
        commands.entity(menu).insert_children(3, &[identity]);
        Some(menu)
    };

    // Enter in a field signs in: it never starts a race (since v1.0.0-rc3).
    commands.entity(name_field).observe(sign_in);
    commands.entity(password_field).observe(sign_in);

    commands
        .spawn((
            DespawnOnExit(Screen::Login),
            SafePadding::default(),
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Row,
                ..default()
            },
            // Dark behind the menu, clear over the car.
            BackgroundGradient::from(LinearGradient::to_right(vec![
                ColorStop::new(Color::srgba(0.0, 0.0, 0.0, 0.82), percent(0)),
                ColorStop::new(Color::srgba(0.0, 0.0, 0.0, 0.55), percent(30)),
                ColorStop::new(Color::srgba(0.0, 0.0, 0.0, 0.0), percent(58)),
            ])),
        ))
        .add_children(&[menu])
        .add_children(if identity_parent.is_some() {
            &[]
        } else {
            std::slice::from_ref(&identity)
        })
        .with_children(|root| {
            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: px(28),
                    right: px(64),
                    bottom: px(22),
                    // On the right: the beta panel holds the bottom left corner.
                    justify_content: JustifyContent::FlexEnd,
                    column_gap: px(28),
                    align_items: AlignItems::Center,
                    // The address is for whoever is testing the game; the hints are for keys.
                    display: touchscreen.pick(Display::Flex, Display::None),
                    ..default()
                },
                children![
                    (
                        ServerLine,
                        Text::new(server_line(&network)),
                        fonts.text(13.0, 400),
                        TextColor(theme::TEXT_FAINT),
                    ),
                    (
                        hint_row(),
                        children![
                            hint(&fonts, "Enter", "A", "Quick play"),
                            hint(&fonts, "F2", "Y", "Other guest name"),
                        ],
                    ),
                ],
            ));
        });

    // Typing first for a player who has to sign in; otherwise, the race.
    let signed_in_already = preferences.get().account.is_some();
    let target = match *mode {
        LoginMode::SignIn | LoginMode::Create if !signed_in_already => name_field,
        _ => quick_play_button.expect("spawned above"),
    };
    focus.set(target, FocusCause::Navigated);
}

/// The player's car on the first screen, right of the menu, turning slowly under a light of its
/// own as in the garage (since v1.0.0-rc.20).
#[derive(Component)]
struct MenuCar;

/// Where the car stands in front of the menu camera: right of the menu. Nearer and larger since
/// v1.0.0-rc.44 (the user's word: "Agrandis la voiture"), on a stage of its own in the dark.
const MENU_CAR_AT: Vec3 = Vec3::new(2.6, 0.0, -8.8);
/// How much larger than in a race the car is drawn there.
const MENU_CAR_SCALE: f32 = 1.3;
/// The stage under it: a dark disc lined with a faint ring of light, in meters.
const STAGE_RADIUS: f32 = 3.7;
/// How fast it turns, in radians per second.
const MENU_CAR_TURN: f32 = 0.3;

fn spawn_menu_car(
    mut commands: Commands,
    assets: Option<ResMut<CarAssets>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    preferences: Res<StoredPreferences>,
    cars: Query<(), With<MenuCar>>,
) {
    // Once on each visit, and not before the cars' meshes exist: the first screen is entered
    // before the startup that makes them.
    let Some(mut assets) = assets.filter(|_| cars.is_empty()) else {
        return;
    };
    let look = preferences.get().car_look();
    spawn_car(
        &mut commands,
        &mut assets,
        &mut meshes,
        look,
        None,
        false,
        (
            MenuCar,
            DespawnOnExit(Screen::Login),
            Transform::from_translation(MENU_CAR_AT)
                .with_rotation(Quat::from_rotation_y(-0.7))
                .with_scale(Vec3::splat(MENU_CAR_SCALE)),
            Visibility::default(),
        ),
    );
    // The stage: nothing else stands in the dark around it (the grid behind the other menus is not
    // here), so the screen is quiet and the car is what it shows.
    commands.spawn((
        DespawnOnExit(Screen::Login),
        Mesh3d(meshes.add(Cylinder::new(STAGE_RADIUS, 0.12))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.015, 0.015, 0.03),
            perceptual_roughness: 0.55,
            reflectance: 0.3,
            ..default()
        })),
        Transform::from_translation(MENU_CAR_AT - Vec3::Y * 0.06),
    ));
    commands.spawn((
        DespawnOnExit(Screen::Login),
        Mesh3d(meshes.add(Torus::new(STAGE_RADIUS - 0.04, STAGE_RADIUS + 0.04))),
        MeshMaterial3d(materials.add(StandardMaterial {
            // Unlit, so its own color is what shows, made brighter than white to glow.
            base_color: Color::LinearRgba(LinearRgba::from(theme::NEON) * 2.5),
            unlit: true,
            ..default()
        })),
        Transform::from_translation(MENU_CAR_AT + Vec3::Y * 0.02),
        NotShadowCaster,
    ));
    // A light over the car's shoulder, and a violet one behind it to draw its outline.
    commands.spawn((
        DespawnOnExit(Screen::Login),
        PointLight {
            intensity: 300_000.0,
            range: 30.0,
            color: Color::srgb(0.85, 0.9, 1.0),
            ..default()
        },
        Transform::from_translation(MENU_CAR_AT + Vec3::new(-2.0, 5.0, 4.0)),
    ));
    commands.spawn((
        DespawnOnExit(Screen::Login),
        PointLight {
            intensity: 120_000.0,
            range: 20.0,
            color: Color::srgb(0.55, 0.35, 1.0),
            ..default()
        },
        Transform::from_translation(MENU_CAR_AT + Vec3::new(3.0, 2.0, -4.0)),
    ));
}

fn turn_menu_car(time: Res<Time>, mut cars: Query<&mut Transform, With<MenuCar>>) {
    for mut transform in &mut cars {
        transform.rotate_y(MENU_CAR_TURN * time.delta_secs());
    }
}

/// A die, drawn with nodes, for the button that rolls a new guest name.
fn die() -> impl Bundle {
    let pip = |offset: f32| {
        (
            Node {
                position_type: PositionType::Absolute,
                left: px(offset),
                top: px(offset),
                width: px(4),
                height: px(4),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(theme::TEXT),
        )
    };
    (
        Node {
            width: px(21),
            height: px(21),
            border: px(1.5).all(),
            border_radius: BorderRadius::all(px(4)),
            ..default()
        },
        BorderColor::all(theme::TEXT),
        children![pip(2.5), pip(7.0), pip(11.5)],
    )
}

fn connect_scripted(
    mut script: ResMut<Script>,
    mut network: ResMut<Network>,
    mut connection: ResMut<Connection>,
    mut intent: ResMut<Intent>,
    mut guest_name: ResMut<GuestName>,
    mut mode: ResMut<LoginMode>,
) {
    let Some(login) = script.login.take() else {
        return;
    };
    // Should it fail, the card shows the way it was tried.
    *mode = match &login {
        ScriptedLogin::Guest => LoginMode::Guest,
        ScriptedLogin::Account { create: true, .. } => LoginMode::Create,
        ScriptedLogin::Account { .. } => LoginMode::SignIn,
    };
    *intent = if script.editor {
        Intent::Editor
    } else if script.quick_play {
        Intent::QuickPlay
    } else if script.ranked {
        Intent::Ranked
    } else {
        Intent::Browse
    };
    let (nickname, login) = match login {
        ScriptedLogin::Guest => {
            let name = guest_name.0.clone();
            (name.clone(), Login::Guest { name })
        }
        ScriptedLogin::Account {
            name,
            password,
            create,
        } => (
            name.clone(),
            Login::Password {
                name,
                password,
                create,
            },
        ),
    };
    if guest_name.0.is_empty() {
        guest_name.0 = nickname::generate(None);
    }
    network.connect(nickname, login, &mut connection);
}

/// Keeps what the server says about who the player is: the account this device is signed in
/// to once welcomed to one, nothing once the server no longer knows the device.
fn remember_account(
    mut events: MessageReader<NetEvent>,
    mut preferences: ResMut<StoredPreferences>,
    mut network: ResMut<Network>,
    mut passwords: Query<&mut EditableText, With<PasswordField>>,
) {
    for event in events.read() {
        match event {
            NetEvent::Welcome { identity, .. } if !identity.guest => {
                let name = identity.name.clone();
                if preferences.get().account.as_ref() != Some(&name) {
                    preferences.update(|preferences| {
                        preferences.account = Some(name.clone());
                        preferences.nickname = Some(name);
                    });
                }
                // Signed in: the password has done its work.
                for mut field in &mut passwords {
                    set_text(&mut field, "");
                }
            }
            NetEvent::Rejected(RejectReason::NotSignedIn) => {
                preferences.update(|preferences| preferences.account = None);
                network.forget();
            }
            _ => {}
        }
    }
}

/// With `--rounds`, back on the first screen after a round: presses QUICK PLAY, the button
/// itself, a moment after the screen is up, as a player would.
fn play_another_round(
    mut commands: Commands,
    mut script: ResMut<Script>,
    connection: Res<Connection>,
    buttons: Query<Entity, With<QuickPlayButton>>,
    time: Res<Time<Real>>,
    mut since: Local<Option<f64>>,
) {
    // `--press-quick-play`: the first press, from the first screen, before anything is connected.
    let first_press = script.press_quick_play;
    if first_press.is_none()
        && (script.rounds_left == 0 || !matches!(*connection, Connection::Online { .. }))
    {
        *since = None;
        return;
    }
    let now = time.elapsed_secs_f64();
    let first = *since.get_or_insert(now);
    let pause = first_press.map_or(ROUND_PAUSE, f64::from);
    if now - first < pause {
        return;
    }
    if let Ok(button) = buttons.single() {
        if first_press.is_some() {
            script.press_quick_play = None;
        } else {
            script.rounds_left -= 1;
        }
        *since = None;
        info!(
            left = script.rounds_left,
            "quick play again, as --rounds asks"
        );
        commands.trigger(Activate { entity: button });
    }
}

/// How long the first screen shows between two `--rounds`, in seconds.
const ROUND_PAUSE: f64 = 2.5;

/// Does what the player asked for, as soon as they are connected: at once if they already were.
/// A connection that failed leaves nothing to do; the screen says why.
fn carry_out_intent(
    mut intent: ResMut<Intent>,
    connection: Res<Connection>,
    network: Res<Network>,
    mut leaderboard: ResMut<LeaderboardDialog>,
    mut next_screen: ResMut<NextState<Screen>>,
    ladder: Res<Ladder>,
    mut notice: ResMut<Notice>,
    time: Res<Time<Real>>,
) {
    match *connection {
        Connection::Online { .. } => {}
        Connection::Connecting { .. } => return,
        _ => {
            *intent = Intent::None;
            return;
        }
    }
    if *intent == Intent::Leaderboard {
        // The leaderboard comes just after the welcome: until it has, there is no telling whether
        // there is anything to show. An empty one opens no dialog: the button greys out and the
        // screen says why, where a dialog used to open over nothing, the button greying under the
        // focus (the user's report of 2026-11-23).
        if !ladder.leaderboard_known {
            return;
        }
        *intent = Intent::None;
        if ladder.leaderboard.is_empty() {
            notice.show(EMPTY_LADDER, time.elapsed_secs_f64());
        } else {
            leaderboard.open = true;
        }
        return;
    }
    match std::mem::take(&mut *intent) {
        Intent::None => {}
        Intent::Browse => next_screen.set(Screen::Lobbies),
        Intent::QuickPlay => network.send(ClientMessage::QuickPlay),
        Intent::Ranked => network.send(ClientMessage::QueueRanked),
        Intent::Editor => next_screen.set(Screen::Editor),
        // Taken care of above.
        Intent::Leaderboard => {}
    }
}

/// What the first screen says when LEADERBOARD finds nobody on the ladder.
const EMPTY_LADDER: &str = "No ranked race has been played yet.";

/// How the card would have the player come in, if it can: the name to show while connecting, the
/// login, and whether it is as a guest.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Request {
    nickname: String,
    login: Login,
    guest: bool,
}

/// What the card asks for, if it is enough to come in with.
fn request(
    account: Option<&str>,
    mode: LoginMode,
    guest_name: &str,
    name: &str,
    password: &str,
) -> Option<Request> {
    if let Some(account) = account {
        return Some(Request {
            nickname: account.to_owned(),
            login: Login::Device,
            guest: false,
        });
    }
    match mode {
        LoginMode::Unset | LoginMode::Guest => Some(Request {
            nickname: guest_name.to_owned(),
            login: Login::Guest {
                name: guest_name.to_owned(),
            },
            guest: true,
        }),
        LoginMode::SignIn | LoginMode::Create => {
            let create = mode == LoginMode::Create;
            let password_ok = if create {
                is_valid_password(password)
            } else {
                !password.is_empty()
            };
            (is_valid_nickname(name) && password_ok).then(|| Request {
                nickname: name.to_owned(),
                login: Login::Password {
                    name: name.to_owned(),
                    password: password.to_owned(),
                    create,
                },
                guest: false,
            })
        }
    }
}

/// Whether the player is online already the way `request` would bring them in.
fn online_as(connection: &Connection, request: &Request) -> bool {
    let Connection::Online { nickname, guest } = connection else {
        return false;
    };
    *guest == request.guest && nickname.to_lowercase() == request.nickname.to_lowercase()
}

/// What a button on this screen does first: makes sure the player is connected, the way the card
/// says.
#[derive(SystemParam)]
struct Start<'w, 's> {
    names: Query<'w, 's, &'static EditableText, With<NameField>>,
    passwords: Query<'w, 's, &'static EditableText, With<PasswordField>>,
    mode: Res<'w, LoginMode>,
    guest_name: Res<'w, GuestName>,
    preferences: ResMut<'w, StoredPreferences>,
    network: ResMut<'w, Network>,
    connection: ResMut<'w, Connection>,
    intent: ResMut<'w, Intent>,
}

impl Start<'_, '_> {
    /// What the card asks for now, if it is enough to come in with.
    fn request(&self) -> Option<Request> {
        let name = self
            .names
            .single()
            .map(|field| field.value().to_string())
            .unwrap_or_default();
        let password = self
            .passwords
            .single()
            .map(|field| field.value().to_string())
            .unwrap_or_default();
        request(
            self.preferences.get().account.as_deref(),
            *self.mode,
            &self.guest_name.0,
            &name,
            &password,
        )
    }

    /// Connects if need be, and asks for `wanted` once connected.
    fn go(&mut self, wanted: Intent) {
        if matches!(*self.connection, Connection::Connecting { .. }) {
            return;
        }
        let Some(request) = self.request() else {
            return;
        };
        if let Login::Password { name, .. } = &request.login {
            // The name typed is offered again next time; the password never is.
            let name = name.clone();
            self.preferences
                .update(|preferences| preferences.nickname = Some(name));
        }
        *self.intent = wanted;
        if !online_as(&self.connection, &request) {
            self.network
                .connect(request.nickname, request.login, &mut self.connection);
        }
    }
}

/// Signs in, or creates the account, and stays on this screen: entering a race is another press.
fn sign_in(_: On<Activate>, mut start: Start) {
    start.go(Intent::None);
}

fn quick_play(_: On<Activate>, mut start: Start) {
    start.go(Intent::QuickPlay);
}

/// Enters the ranked queue, or leaves it for a player already in it.
fn toggle_ranked(_: On<Activate>, mut start: Start, ladder: Res<Ladder>) {
    if ladder.queue.is_some() {
        start.network.send(ClientMessage::LeaveQueue);
    } else {
        start.go(Intent::Ranked);
    }
}

fn open_editor(_: On<Activate>, mut start: Start) {
    start.go(Intent::Editor);
}

fn browse(_: On<Activate>, mut start: Start, ladder: Res<Ladder>) {
    // The queue is for this screen: a match would pull the player out of the lobby list.
    if ladder.queue.is_some() {
        start.network.send(ClientMessage::LeaveQueue);
    }
    start.go(Intent::Browse);
}

fn ask_for_leaderboard(_: On<Activate>, mut start: Start) {
    start.go(Intent::Leaderboard);
}

fn select_mode(
    activate: On<Activate>,
    tabs: Query<&ModeTab>,
    connection: Res<Connection>,
    mut mode: ResMut<LoginMode>,
    names: Query<Entity, With<NameField>>,
    mut focus: ResMut<InputFocus>,
) {
    if matches!(*connection, Connection::Connecting { .. }) {
        return;
    }
    let Ok(tab) = tabs.get(activate.entity) else {
        return;
    };
    *mode = tab.0;
    // Choosing to sign in is choosing to type.
    if matches!(tab.0, LoginMode::SignIn | LoginMode::Create)
        && let Ok(field) = names.single()
    {
        focus.set(field, FocusCause::Navigated);
    }
}

/// Signs this device out: the server forgets it, if it can be told, and otherwise the device
/// becomes a new one it never knew.
fn sign_out(
    _: On<Activate>,
    mut network: ResMut<Network>,
    mut connection: ResMut<Connection>,
    mut preferences: ResMut<StoredPreferences>,
    mut mode: ResMut<LoginMode>,
    ladder: Res<Ladder>,
) {
    if ladder.queue.is_some() {
        network.send(ClientMessage::LeaveQueue);
    }
    if matches!(*connection, Connection::Online { guest: false, .. }) {
        network.sign_out(&mut connection);
    } else {
        network.disconnect(&mut connection);
        network.forget();
        network.new_device();
    }
    preferences.update(|preferences| preferences.account = None);
    *mode = LoginMode::Guest;
}

fn reroll(
    _: On<Activate>,
    connection: Res<Connection>,
    mode: Res<LoginMode>,
    preferences: Res<StoredPreferences>,
    mut guest_name: ResMut<GuestName>,
) {
    if matches!(*connection, Connection::Connecting { .. })
        || *mode != LoginMode::Guest
        || preferences.get().account.is_some()
    {
        return;
    }
    guest_name.0 = nickname::generate(Some(&guest_name.0));
}

fn open_garage(_: On<Activate>, mut next: ResMut<NextState<Screen>>) {
    next.set(Screen::Garage);
}

fn open_settings(_: On<Activate>, mut settings: ResMut<SettingsDialog>) {
    settings.open = true;
}

fn reroll_shortcut(
    input: MenuInput,
    buttons: Query<Entity, With<RerollButton>>,
    settings: Res<SettingsDialog>,
    mut commands: Commands,
) {
    // Not behind the settings, where Y may be on its way to being bound.
    if settings.open {
        return;
    }
    if input.key(KeyCode::F2) || input.gamepad(GamepadButton::North) {
        for entity in &buttons {
            commands.trigger(Activate { entity });
        }
    }
}

/// The gamepad's shoulders step through the tabs, GUEST, SIGN IN, NEW ACCOUNT: L1 or L2 to the
/// left, R1 or R2 to the right, without wrapping (since v0.1.15, the user's word on 2026-11-23:
/// "Sur l'accueil, R1 et L2 doit servir à changer d'onglet"). It presses the tab, as a click does.
fn tab_shortcut(
    input: MenuInput,
    tabs: Query<(Entity, &ModeTab, &ButtonKind, &InheritedVisibility)>,
    settings: Res<SettingsDialog>,
    leaderboard: Res<LeaderboardDialog>,
    mut commands: Commands,
) {
    if settings.open || leaderboard.open {
        return;
    }
    let left =
        input.gamepad(GamepadButton::LeftTrigger) || input.gamepad(GamepadButton::LeftTrigger2);
    let right =
        input.gamepad(GamepadButton::RightTrigger) || input.gamepad(GamepadButton::RightTrigger2);
    let step = match (left, right) {
        (true, false) => -1,
        (false, true) => 1,
        _ => return,
    };
    let mut order: Vec<(Entity, LoginMode, bool)> = tabs
        .iter()
        .filter(|(_, _, _, visible)| visible.get())
        .map(|(entity, tab, kind, _)| (entity, tab.0, *kind == ButtonKind::Secondary))
        .collect();
    let rank = |mode: LoginMode| match mode {
        LoginMode::Unset | LoginMode::Guest => 0,
        LoginMode::SignIn => 1,
        LoginMode::Create => 2,
    };
    order.sort_by_key(|(_, mode, _)| rank(*mode));
    let Some(current) = order.iter().position(|(_, _, lit)| *lit) else {
        return;
    };
    if let Some(&(entity, _, _)) = current
        .checked_add_signed(step)
        .and_then(|next| order.get(next))
    {
        commands.trigger(Activate { entity });
    }
}

/// Closes the game. The window's own close button does the same, but a gamepad cannot reach it.
fn quit(_: On<Activate>, mut exit: MessageWriter<AppExit>) {
    exit.write(AppExit::Success);
}

/// Which part of the card shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    SignedIn,
    Guest,
    Account,
}

fn shown(account: Option<&str>, _mode: LoginMode) -> Shown {
    // Signing in and creating an account left the game on 2026-11-24, at the user's word ("tu peux
    // préparer de enlever login/register du jeu", then, asked, to take the tabs out now): they will
    // be the site's, by a mailed code (docs/todo.md). Until then a player not signed in plays as a
    // guest; a device signed in before stays signed in, and `--account` still signs in for tests.
    match account {
        Some(_) => Shown::SignedIn,
        None => Shown::Guest,
    }
}

/// What the line under the fields says, and in which color.
fn help(shown: Shown, mode: LoginMode, name: &str, password: &str) -> (String, Color) {
    match shown {
        Shown::SignedIn => ("Signed in on this device.".into(), theme::TEXT_FAINT),
        Shown::Guest => (
            // Nothing: the ranked button already says a guest must sign in for it.
            String::new(),
            theme::TEXT_FAINT,
        ),
        Shown::Account => {
            let chars = name.chars().count();
            if chars == 0 {
                let text = if mode == LoginMode::Create {
                    "Pick the name other players will see, then CREATE ACCOUNT."
                } else {
                    "Your account name and password, then SIGN IN."
                };
                (text.into(), theme::TEXT_DIM)
            } else if name.trim() != name {
                (
                    "A name can't start or end with a space.".into(),
                    theme::AMBER,
                )
            } else if !is_valid_nickname(name) {
                (
                    "A name can't contain control characters.".into(),
                    theme::AMBER,
                )
            } else if mode == LoginMode::Create
                && !password.is_empty()
                && password.chars().count() < MIN_PASSWORD_CHARS
            {
                (
                    format!("A password needs at least {MIN_PASSWORD_CHARS} characters."),
                    theme::AMBER,
                )
            } else if mode == LoginMode::Create {
                (
                    "This is how other players will see you.".into(),
                    theme::TEXT_FAINT,
                )
            } else {
                (String::new(), theme::TEXT_DIM)
            }
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_login(
    mut commands: Commands,
    fields: Query<(&EditableText, Has<PasswordField>), Or<(With<NameField>, With<PasswordField>)>>,
    connection: Res<Connection>,
    network: Res<Network>,
    reconnect: Res<Reconnect>,
    ladder: Res<Ladder>,
    notice: Res<Notice>,
    mode: Res<LoginMode>,
    guest_name: Res<GuestName>,
    preferences: Res<StoredPreferences>,
    time: Res<Time<Real>>,
    action_buttons: Query<
        (
            Entity,
            Has<InteractionDisabled>,
            Has<RankedButton>,
            Has<SignInButton>,
            &Children,
            Has<LeaderboardButton>,
        ),
        Or<(With<ActionButton>, With<SignInButton>)>,
    >,
    mut tabs: Query<(&ModeTab, &mut ButtonKind)>,
    mut panels: Query<(
        &mut Node,
        Has<Tabs>,
        Has<SignedInPanel>,
        Has<GuestPanel>,
        Has<AccountPanel>,
    )>,
    mut texts: ParamSet<(
        Query<&mut Text, With<CharCount>>,
        Query<(&mut Text, &mut TextColor), With<FieldHelp>>,
        Query<(&mut Text, &mut TextColor), With<Status>>,
        Query<&mut Text, With<ButtonLabel>>,
        Query<(&mut Text, &mut TextColor), With<RankLine>>,
        Query<&mut Text, With<ServerLine>>,
        Query<&mut Text, With<SignedInName>>,
        Query<&mut Text, With<GuestNameText>>,
    )>,
) {
    for mut text in &mut texts.p5() {
        set(&mut text, server_line(&network));
    }
    let (mut name, mut password) = (String::new(), String::new());
    for (field, secret) in &fields {
        if secret {
            password = field.value().to_string();
        } else {
            name = field.value().to_string();
        }
    }
    let account = preferences.get().account.clone();
    let shown = shown(account.as_deref(), *mode);
    let connecting = matches!(*connection, Connection::Connecting { .. });

    for (mut node, tabs_row, signed_in, guest, account_panel) in &mut panels {
        let visible = if tabs_row {
            // GUEST alone: no tabs to choose between (see `shown`).
            false
        } else if signed_in {
            shown == Shown::SignedIn
        } else if guest {
            shown == Shown::Guest
        } else if account_panel {
            shown == Shown::Account
        } else {
            continue;
        };
        let display = if visible {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
    for (tab, mut kind) in &mut tabs {
        let wanted = if tab.0 == *mode {
            ButtonKind::Secondary
        } else {
            ButtonKind::Quiet
        };
        if *kind != wanted {
            *kind = wanted;
        }
    }
    for mut text in &mut texts.p6() {
        set(&mut text, account.clone().unwrap_or_default());
    }
    for mut text in &mut texts.p7() {
        set(&mut text, guest_name.0.clone());
    }
    for mut text in &mut texts.p0() {
        set(
            &mut text,
            format!("{} / {MAX_NICKNAME_CHARS}", name.chars().count()),
        );
    }
    let (help_text, help_color) = help(shown, *mode, &name, &password);
    for (mut text, mut color) in &mut texts.p1() {
        set(&mut text, help_text.clone());
        color.0 = help_color;
    }

    // A guest, or a player about to come in as one, has no ranked: the line says why.
    let as_guest = match &*connection {
        Connection::Online { guest, .. } if !connecting => *guest && shown == Shown::Guest,
        _ => shown == Shown::Guest,
    };
    let now = time.elapsed_secs_f64();
    let label = ladder.queue.map_or_else(
        || RANKED_LABEL.to_owned(),
        |queue| searching_label(now - queue.since),
    );
    for (_, _, _, _, children, _) in action_buttons.iter().filter(|button| button.2) {
        for child in children {
            if let Ok(mut text) = texts.p3().get_mut(*child) {
                set(&mut text, label.clone());
            }
        }
    }
    let (line, line_color) = if as_guest {
        (
            "RANKED NEEDS AN ACCOUNT: SOON ON THE SITE".to_owned(),
            theme::TEXT_FAINT,
        )
    } else {
        rank_line(&ladder)
    };
    for (mut text, mut color) in &mut texts.p4() {
        set(&mut text, line.clone());
        color.0 = line_color;
    }

    // Lost, and being tried again: the screen says so rather than why it was lost.
    let reconnecting = reconnect
        .status(&connection, now)
        .map(|status| (status, theme::AMBER))
        .or_else(|| {
            notice
                .current(now)
                .map(|notice| (notice.to_owned(), theme::AMBER))
        });
    let (status, status_color) = reconnecting.unwrap_or_else(|| match &*connection {
        Connection::Offline | Connection::Online { .. } => (String::new(), theme::TEXT_DIM),
        Connection::Connecting { .. } => {
            let dots = ".".repeat(1 + (time.elapsed_secs() * 3.0) as usize % 3);
            (format!("Connecting{dots}"), theme::NEON)
        }
        Connection::Rejected(reason) => (rejection_text(reason), theme::RED),
        Connection::Disconnected {
            reason,
            was_online: true,
        } => (
            format!("Disconnected from the server: {reason}"),
            theme::RED,
        ),
        Connection::Disconnected {
            was_online: false, ..
        } => (
            format!("Can't reach the server at {}.", network.server()),
            theme::RED,
        ),
    });
    for (mut text, mut color) in &mut texts.p2() {
        set(&mut text, status.clone());
        color.0 = status_color;
    }

    let ready = request(account.as_deref(), *mode, &guest_name.0, &name, &password).is_some();
    // Signing in is its own press: until it is done, nothing takes an account anywhere.
    let signing_in = shown == Shown::Account;
    let sign_in_label = if *mode == LoginMode::Create {
        "CREATE ACCOUNT"
    } else {
        "SIGN IN"
    };
    for (button, disabled, _, _, children, _) in action_buttons.iter().filter(|button| button.3) {
        for child in children {
            if let Ok(mut text) = texts.p3().get_mut(*child) {
                set(&mut text, sign_in_label.to_owned());
            }
        }
        let enabled = ready && !connecting && signing_in;
        if enabled && disabled {
            commands.entity(button).remove::<InteractionDisabled>();
        } else if !enabled && !disabled {
            commands.entity(button).insert(InteractionDisabled);
        }
    }
    // Nothing on the ladder, as the server last said: nothing to show.
    // Known from the leaderboard itself, which guests receive too (the profile is an account's).
    let empty_ladder = ladder.leaderboard_known && ladder.leaderboard.is_empty();
    for (button, disabled, ranked, _, _, leaderboard) in
        action_buttons.iter().filter(|button| !button.3)
    {
        // Leaving the queue is always possible.
        let enabled = (ready
            && !connecting
            && !signing_in
            && !(ranked && as_guest)
            && !(leaderboard && empty_ladder))
            || (ranked && ladder.queue.is_some());
        if enabled && disabled {
            commands.entity(button).remove::<InteractionDisabled>();
        } else if !enabled && !disabled {
            commands.entity(button).insert(InteractionDisabled);
        }
    }
}

const RANKED_LABEL: &str = "QUEUE FOR RANKED";

/// Whether the first screen offers ranked, the leaderboard and the editor: not until the game has
/// players (since v1.0.0-rc.44); nor does the player card show a rank (since v1.0.0-rc.55).
pub(crate) const COMPETITION: bool = false;

/// What the ranked button says to a player who has been in the queue for `seconds`.
fn searching_label(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    format!("SEARCHING  {}:{:02}  ·  CANCEL", seconds / 60, seconds % 60)
}

/// The line under the ranked button: how the queue is going, or where the player stands.
fn rank_line(ladder: &Ladder) -> (String, Color) {
    if let Some(queue) = ladder.queue {
        let players = match queue.players {
            0 | 1 => "1 PLAYER".to_owned(),
            players => format!("{players} PLAYERS"),
        };
        return (format!("{players} IN THE QUEUE"), theme::MAGENTA);
    }
    let Some(profile) = ladder.profile else {
        return (String::new(), theme::TEXT_DIM);
    };
    let standing = if profile.placed() {
        format!("{}  {}", Tier::of(profile.rating).name(), profile.rating)
    } else {
        format!("PLACEMENT  {} / {PLACEMENT_GAMES}", profile.games)
    };
    let place = profile
        .place
        .map_or(String::new(), |place| format!("  ·  #{place}"));
    match ladder.last_change {
        Some(change) => {
            let gained = change.after - change.before;
            let color = if gained >= 0 {
                theme::GREEN
            } else {
                theme::RED
            };
            (format!("{standing}{place}  ·  {gained:+}"), color)
        }
        None => (format!("{standing}{place}"), theme::TEXT_DIM),
    }
}

/// Changes a text only when it differs, so its layout is not recomputed every frame.
fn set(text: &mut Text, value: String) {
    if text.0 != value {
        text.0 = value;
    }
}

fn rejection_text(reason: &RejectReason) -> String {
    match reason {
        RejectReason::ProtocolMismatch { server_version } if *server_version > PROTOCOL_VERSION => {
            "The server runs a newer version of the game: update yours.".into()
        }
        RejectReason::ProtocolMismatch { .. } => {
            "The server runs an older version of the game.".into()
        }
        RejectReason::InvalidNickname => "The server refused this name.".into(),
        RejectReason::AuthenticationFailed => "The server could not verify your identity.".into(),
        // Said to the connection that was replaced: the newest one of a player wins.
        RejectReason::AlreadyConnected => {
            "You connected again from another window, which took over from this one.".into()
        }
        RejectReason::NotSignedIn => "This device is signed out: sign in again.".into(),
        RejectReason::WrongPassword => "Wrong account name or password.".into(),
        RejectReason::NameTaken => "This name is taken: pick another, or sign in.".into(),
        RejectReason::InvalidPassword => {
            format!("A password needs {MIN_PASSWORD_CHARS} to {MAX_PASSWORD_CHARS} characters.")
        }
    }
}

#[cfg(test)]
mod tests {
    use project_racing_protocol::ranked::RankedProfile;
    use project_racing_protocol::{CarId, RatingChange};

    use super::*;
    use crate::lobby::Queueing;

    fn profile(rating: i32, games: u32, place: Option<u32>) -> RankedProfile {
        RankedProfile {
            rating,
            games,
            wins: 0,
            place,
        }
    }

    #[test]
    fn the_ranked_button_counts_the_wait() {
        assert_eq!(searching_label(0.0), "SEARCHING  0:00  ·  CANCEL");
        assert_eq!(searching_label(72.9), "SEARCHING  1:12  ·  CANCEL");
    }

    #[test]
    fn nothing_is_said_before_the_server_has() {
        assert_eq!(rank_line(&Ladder::default()).0, "");
    }

    #[test]
    fn a_new_player_is_being_placed() {
        let ladder = Ladder {
            profile: Some(profile(1024, 2, Some(7))),
            ..default()
        };
        assert_eq!(rank_line(&ladder).0, "PLACEMENT  2 / 5  ·  #7");
    }

    #[test]
    fn a_placed_player_sees_their_tier_and_what_the_last_race_did() {
        let mut ladder = Ladder {
            profile: Some(profile(1130, 12, Some(3))),
            ..default()
        };
        assert_eq!(rank_line(&ladder).0, "GOLD  1130  ·  #3");

        ladder.last_change = Some(RatingChange {
            car: CarId(1),
            before: 1142,
            after: 1130,
        });
        let (line, color) = rank_line(&ladder);
        assert_eq!(line, "GOLD  1130  ·  #3  ·  -12");
        assert_eq!(color, theme::RED);
    }

    /// In the queue, the queue is what matters.
    #[test]
    fn a_queueing_player_sees_the_queue() {
        let mut ladder = Ladder {
            profile: Some(profile(1130, 12, Some(3))),
            queue: Some(Queueing {
                players: 1,
                since: 0.0,
            }),
            ..default()
        };
        assert_eq!(rank_line(&ladder).0, "1 PLAYER IN THE QUEUE");
        ladder.queue = Some(Queueing {
            players: 3,
            since: 0.0,
        });
        assert_eq!(rank_line(&ladder).0, "3 PLAYERS IN THE QUEUE");
    }

    /// A device signed in to an account comes back as it, whatever the tabs say.
    #[test]
    fn a_signed_in_device_comes_back_as_its_account() {
        let request = request(Some("Ada"), LoginMode::Guest, "Neon Falcon", "", "").unwrap();
        assert_eq!(request.login, Login::Device);
        assert_eq!(request.nickname, "Ada");
        assert!(!request.guest);
        assert_eq!(shown(Some("Ada"), LoginMode::Create), Shown::SignedIn);
    }

    /// A guest comes in under the name the dice rolled, and only that.
    #[test]
    fn a_guest_comes_in_under_the_rolled_name() {
        let request = request(None, LoginMode::Guest, "Neon Falcon", "Typed", "secret").unwrap();
        assert_eq!(
            request.login,
            Login::Guest {
                name: "Neon Falcon".into()
            }
        );
        assert!(request.guest);
        assert_eq!(shown(None, LoginMode::Guest), Shown::Guest);
    }

    /// Signing in needs a name and a password; creating an account, a password long enough.
    #[test]
    fn signing_in_needs_a_name_and_a_password() {
        // In order: the guest name, which signing in ignores, the account name, the password.
        assert_eq!(request(None, LoginMode::SignIn, "x", "", "secret"), None);
        assert_eq!(request(None, LoginMode::SignIn, "x", "Ada", ""), None);
        assert_eq!(
            request(None, LoginMode::SignIn, "x", " Ada", "secret"),
            None
        );
        let request_in = request(None, LoginMode::SignIn, "x", "Ada", "short").unwrap();
        assert_eq!(
            request_in.login,
            Login::Password {
                name: "Ada".into(),
                password: "short".into(),
                create: false
            }
        );

        assert_eq!(request(None, LoginMode::Create, "x", "Ada", "short"), None);
        let created = request(None, LoginMode::Create, "x", "Ada", "long enough").unwrap();
        assert!(matches!(
            created.login,
            Login::Password { create: true, .. }
        ));
    }

    /// Already online the way the card asks: nothing to connect again for.
    #[test]
    fn online_as_the_same_player_needs_no_new_connection() {
        let online = Connection::Online {
            nickname: "Ada".into(),
            guest: false,
        };
        let device = request(Some("ada"), LoginMode::Guest, "Neon Falcon", "", "").unwrap();
        assert!(online_as(&online, &device));
        let as_guest = request(None, LoginMode::Guest, "Ada", "", "").unwrap();
        assert!(!online_as(&online, &as_guest), "a guest is someone else");
    }

    #[test]
    fn the_help_line_says_what_is_missing() {
        assert_eq!(
            help(Shown::Account, LoginMode::Create, "Ada", "short").0,
            format!("A password needs at least {MIN_PASSWORD_CHARS} characters.")
        );
        assert_eq!(
            help(Shown::Account, LoginMode::SignIn, " Ada", "").1,
            theme::AMBER
        );
    }
}
