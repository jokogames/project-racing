//! The editor's panels (since v1.0.0-rc.56, laid out as a classic editor at the user's word:
//! "Vraiment un editeur classique et ergonomique [...] On pioche des bouts de décors ou de route
//! préfaits qu'on peut configurer"): a toolbar across the top, the library of road pieces and
//! scenery ready to lay down the left, the inspector of what is selected and the outline of the
//! whole circuit down the right, and a status bar along the bottom; the view is what is left in
//! the middle ([`super::map`]).
//!
//! Each panel is drawn again whole whenever something it shows changes ([`refresh`]): a few dozen
//! rows, nothing a frame notices. Every button carries the [`Action`] it does, done by one
//! observer.

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::ui::InteractionDisabled;
use bevy::ui_widgets::Activate;
use bevy::window::PrimaryWindow;
use project_racing_sim::track::scenery::Side;

use super::model::{Draft, Field, Kind, RoadPrefab};
use super::props::{self, DecorPrefab, PropField};
use super::{Editor, Library, Pick, try_draft};
use crate::lobby::Tracks;
use crate::net::Network;
use crate::screen::{AfterLobby, Screen};
use crate::ui::theme::{self, Fonts};
use crate::ui::widgets::{ButtonKind, button_of_size, panel};

/// The toolbar's height, the library's and the inspector's widths and the status bar's height, in
/// pixels: the view is the rest of the window.
pub const TOP: f32 = 52.0;
pub const LEFT: f32 = 270.0;
pub const RIGHT: f32 = 330.0;
pub const BOTTOM: f32 = 30.0;

/// What a button of the panels does.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub(super) enum Action {
    Select(Pick),
    Tab(Library),
    Road(RoadPrefab),
    Decor(DecorPrefab),
    Delete,
    Duplicate,
    Step(Field, f32),
    StepProp(PropField, f32),
    Side(Side),
    Flip,
    MoveEarlier,
    MoveLater,
    ClosingRadius(f32),
    Undo,
    Redo,
    Frame,
    Try,
    New,
    Back,
}

/// The panels' roots, each drawn again whole when something it shows changes.
#[derive(Component)]
pub(super) struct Toolbar;
#[derive(Component)]
pub(super) struct LibraryPanel;
#[derive(Component)]
pub(super) struct Inspector;
#[derive(Component)]
pub(super) struct StatusBar;

/// The lists the wheel scrolls: the library's tiles and the outline.
#[derive(Component)]
pub(super) struct Scrolled;

pub(super) fn observe(app: &mut App) {
    app.add_observer(act)
        .add_systems(Update, scroll_lists.run_if(in_state(Screen::Editor)));
}

/// On entering: the four panels' roots, filled by [`refresh`].
pub(super) fn spawn(mut commands: Commands, mut editor: ResMut<Editor>) {
    let edge = |node: Node| {
        (
            DespawnOnExit(Screen::Editor),
            Node {
                position_type: PositionType::Absolute,
                ..node
            },
            panel(),
        )
    };
    commands.spawn((
        Toolbar,
        edge(Node {
            left: px(0),
            right: px(0),
            top: px(0),
            height: px(TOP),
            align_items: AlignItems::Center,
            column_gap: px(6),
            padding: UiRect::axes(px(14), px(8)),
            border: UiRect::bottom(px(1)),
            ..default()
        }),
    ));
    commands.spawn((
        LibraryPanel,
        edge(Node {
            left: px(0),
            top: px(TOP),
            bottom: px(BOTTOM),
            width: px(LEFT),
            flex_direction: FlexDirection::Column,
            padding: UiRect::new(px(12), px(12), px(10), px(10)),
            row_gap: px(6),
            border: UiRect::right(px(1)),
            ..default()
        }),
    ));
    commands.spawn((
        Inspector,
        edge(Node {
            right: px(0),
            top: px(TOP),
            bottom: px(BOTTOM),
            width: px(RIGHT),
            flex_direction: FlexDirection::Column,
            padding: UiRect::new(px(12), px(12), px(10), px(10)),
            row_gap: px(5),
            border: UiRect::left(px(1)),
            ..default()
        }),
    ));
    commands.spawn((
        StatusBar,
        edge(Node {
            left: px(0),
            right: px(0),
            bottom: px(0),
            height: px(BOTTOM),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            padding: UiRect::axes(px(14), px(4)),
            border: UiRect::top(px(1)),
            ..default()
        }),
    ));
    editor.panel_dirty = true;
}

/// Draws the panels again when the editor has something new to show.
#[allow(clippy::type_complexity)]
pub(super) fn refresh(
    mut commands: Commands,
    mut editor: ResMut<Editor>,
    toolbar: Query<Entity, With<Toolbar>>,
    library: Query<Entity, With<LibraryPanel>>,
    inspector: Query<Entity, With<Inspector>>,
    status: Query<Entity, With<StatusBar>>,
    fonts: Res<Fonts>,
) {
    if !editor.panel_dirty {
        return;
    }
    let (Ok(toolbar), Ok(library), Ok(inspector), Ok(status)) = (
        toolbar.single(),
        library.single(),
        inspector.single(),
        status.single(),
    ) else {
        return;
    };
    editor.panel_dirty = false;
    let editor = &*editor;
    for root in [toolbar, library, inspector, status] {
        commands.entity(root).despawn_children();
    }
    commands
        .entity(toolbar)
        .with_children(|bar| fill_toolbar(bar, editor, &fonts));
    commands
        .entity(library)
        .with_children(|panel| fill_library(panel, editor, &fonts));
    commands
        .entity(inspector)
        .with_children(|panel| fill_inspector(panel, editor, &fonts));
    commands
        .entity(status)
        .with_children(|bar| fill_status(bar, editor, &fonts));
}

fn fill_toolbar(bar: &mut ChildSpawnerCommands, editor: &Editor, fonts: &Fonts) {
    bar.spawn((
        Text::new("EDITOR"),
        fonts.display(24.0),
        TextColor(theme::TEXT),
        TextShadow {
            offset: Vec2::new(2.0, 2.0),
            color: theme::NEON.with_alpha(0.8),
        },
        Node {
            margin: UiRect::right(px(14)),
            ..default()
        },
    ));
    small(bar, fonts, Action::New, "NEW", ButtonKind::Quiet, None);
    separator(bar);
    small(
        bar,
        fonts,
        Action::Undo,
        "UNDO",
        ButtonKind::Quiet,
        Some(!editor.can_undo()),
    );
    small(
        bar,
        fonts,
        Action::Redo,
        "REDO",
        ButtonKind::Quiet,
        Some(!editor.can_redo()),
    );
    separator(bar);
    let nothing = editor.selection().is_none();
    small(
        bar,
        fonts,
        Action::Duplicate,
        "DUPLICATE",
        ButtonKind::Quiet,
        Some(nothing),
    );
    small(
        bar,
        fonts,
        Action::Delete,
        "DELETE",
        ButtonKind::Quiet,
        Some(nothing),
    );
    separator(bar);
    small(
        bar,
        fonts,
        Action::Frame,
        "FRAME ALL",
        ButtonKind::Quiet,
        None,
    );
    bar.spawn(Node {
        flex_grow: 1.0,
        ..default()
    });
    // What it comes to, or that it does not build.
    let (status, color) = match &editor.built {
        Ok(built) => (
            format!(
                "{}  ·  {:.2} km  ·  {} pieces  ·  {} scenery",
                editor.draft.name.to_uppercase(),
                built.track.length() / 1000.0,
                editor.draft.pieces.len(),
                editor.draft.scenery.len()
            ),
            theme::TEXT_DIM,
        ),
        Err(_) => ("DOES NOT BUILD".to_owned(), theme::RED),
    };
    bar.spawn((
        Text::new(status),
        fonts.caption(12.0),
        theme::CAPTION_SPACING,
        TextColor(color),
        Node {
            margin: UiRect::right(px(12)),
            ..default()
        },
    ));
    let mut try_button = bar.spawn((
        Action::Try,
        button_of_size(fonts, ButtonKind::Primary, "TRY", 15.0),
    ));
    try_button.insert(Node {
        padding: UiRect::axes(px(22), px(6)),
        ..row_node()
    });
    if editor.built.is_err() {
        try_button.insert(InteractionDisabled);
    }
    small(bar, fonts, Action::Back, "BACK", ButtonKind::Quiet, None);
}

fn fill_library(panel: &mut ChildSpawnerCommands, editor: &Editor, fonts: &Fonts) {
    caption(panel, fonts, "LIBRARY");
    panel
        .spawn(Node {
            column_gap: px(6),
            ..default()
        })
        .with_children(|row| {
            for (tab, label) in [(Library::Road, "ROAD"), (Library::Decor, "SCENERY")] {
                let kind = if editor.library == tab {
                    ButtonKind::Secondary
                } else {
                    ButtonKind::Quiet
                };
                let mut button =
                    row.spawn((Action::Tab(tab), button_of_size(fonts, kind, label, 13.0)));
                button.insert(Node {
                    flex_grow: 1.0,
                    ..row_node()
                });
            }
        });
    let hint = match editor.library {
        Library::Road => {
            "Laid after the piece selected. The editor closes the road back to the line."
        }
        Library::Decor => "Placed beside the piece selected. Drag it in the view to move it.",
    };
    panel.spawn((
        Text::new(hint),
        fonts.text(11.5, 400),
        TextColor(theme::TEXT_FAINT),
    ));
    panel
        .spawn((
            Scrolled,
            ScrollPosition::default(),
            Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                align_content: AlignContent::FlexStart,
                column_gap: px(6),
                row_gap: px(6),
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_height: px(80),
                overflow: Overflow::scroll_y(),
                ..default()
            },
        ))
        .with_children(|grid| match editor.library {
            Library::Road => {
                for prefab in RoadPrefab::ALL {
                    tile(
                        grid,
                        fonts,
                        Action::Road(prefab),
                        prefab.name(),
                        prefab.description(),
                    );
                }
            }
            Library::Decor => {
                for prefab in DecorPrefab::ALL {
                    tile(
                        grid,
                        fonts,
                        Action::Decor(prefab),
                        prefab.name(),
                        prefab.description(),
                    );
                }
            }
        });
    if editor.library == Library::Road {
        caption(panel, fonts, "THE WAY BACK");
        stepper_row(
            panel,
            fonts,
            "RADIUS",
            &format!("{:.0} m", editor.draft.closing_radius),
            Action::ClosingRadius,
        );
    }
}

/// A tile of the library: its name, and under it what it is.
fn tile(grid: &mut ChildSpawnerCommands, fonts: &Fonts, action: Action, name: &str, what: &str) {
    grid.spawn((
        action,
        button_of_size(fonts, ButtonKind::Secondary, name, 12.0),
    ))
    .insert(Node {
        width: px((LEFT - 24.0 - 6.0) / 2.0 - 1.0),
        min_height: px(50),
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        align_items: AlignItems::FlexStart,
        padding: UiRect::axes(px(8), px(5)),
        border: px(1.5).all(),
        border_radius: BorderRadius::all(px(theme::RADIUS_SMALL)),
        ..default()
    })
    .with_children(|tile| {
        tile.spawn((
            Text::new(what),
            fonts.text(10.5, 400),
            TextColor(theme::TEXT_DIM),
        ));
    });
}

fn fill_inspector(panel: &mut ChildSpawnerCommands, editor: &Editor, fonts: &Fonts) {
    caption(panel, fonts, "INSPECTOR");
    let length = editor.length();
    match editor.selection() {
        Some(Pick::Prop(index)) if index < editor.draft.scenery.len() => {
            let prop = &editor.draft.scenery[index];
            let prefab = DecorPrefab::of(prop);
            title(panel, fonts, prefab.name(), prefab.description());
            if let Some(side) = prop.side() {
                panel
                    .spawn(Node {
                        align_items: AlignItems::Center,
                        column_gap: px(6),
                        ..default()
                    })
                    .with_children(|row| {
                        label(row, fonts, "SIDE");
                        for (choice, text) in [(Side::Left, "LEFT"), (Side::Right, "RIGHT")] {
                            let kind = if side == choice {
                                ButtonKind::Secondary
                            } else {
                                ButtonKind::Quiet
                            };
                            small(row, fonts, Action::Side(choice), text, kind, None);
                        }
                    });
            }
            for (field, value) in props::fields(prop) {
                let shown = match field {
                    PropField::At => format!("{value:.0} m / {length:.0}"),
                    _ => format!("{value:.0}{}", field.unit()),
                };
                stepper_row(panel, fonts, field.name(), &shown, |steps| {
                    Action::StepProp(field, steps)
                });
            }
            if let Err(why) = prop.validate(length) {
                panel.spawn((
                    Text::new(format!("The server would refuse it: {why}.")),
                    fonts.text(11.5, 500),
                    TextColor(theme::RED),
                ));
            }
        }
        Some(Pick::Piece(index)) if index < editor.draft.pieces.len() => {
            let piece = &editor.draft.pieces[index];
            let name = match piece.kind {
                Kind::Straight => "STRAIGHT",
                Kind::Turn if piece.angle >= 0.0 => "TURN LEFT",
                Kind::Turn => "TURN RIGHT",
            };
            title(
                panel,
                fonts,
                &format!("PIECE {} · {name}", index + 1),
                "Its numbers, and where it lies in the road.",
            );
            for &field in Field::of(piece.kind) {
                stepper_row(
                    panel,
                    fonts,
                    field.name(),
                    &value_text(piece.get(field), field),
                    |delta| Action::Step(field, delta),
                );
            }
            panel
                .spawn(Node {
                    column_gap: px(6),
                    ..default()
                })
                .with_children(|row| {
                    small(
                        row,
                        fonts,
                        Action::Flip,
                        "MIRROR",
                        ButtonKind::Quiet,
                        Some(piece.kind == Kind::Straight),
                    );
                    small(
                        row,
                        fonts,
                        Action::MoveEarlier,
                        "‹ EARLIER",
                        ButtonKind::Quiet,
                        Some(index == 0),
                    );
                    small(
                        row,
                        fonts,
                        Action::MoveLater,
                        "LATER ›",
                        ButtonKind::Quiet,
                        Some(index + 1 >= editor.draft.pieces.len()),
                    );
                });
        }
        _ => {
            panel.spawn((
                Text::new(
                    "Nothing selected. Click a piece of road or a marker of scenery in the \
                     view, or a line of the outline below.",
                ),
                fonts.text(12.0, 400),
                TextColor(theme::TEXT_DIM),
            ));
        }
    }

    caption(panel, fonts, "OUTLINE");
    panel
        .spawn((
            Scrolled,
            ScrollPosition::default(),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(2),
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_height: px(60),
                overflow: Overflow::scroll_y(),
                ..default()
            },
        ))
        .with_children(|list| {
            let selection = editor.selection();
            for (index, piece) in editor.draft.pieces.iter().enumerate() {
                outline_row(
                    list,
                    fonts,
                    Pick::Piece(index),
                    format!("{:>2}  {}", index + 1, summary(piece)),
                    selection == Some(Pick::Piece(index)),
                );
            }
            for (index, prop) in editor.draft.scenery.iter().enumerate() {
                let side = match prop.side() {
                    Some(Side::Left) => " · L",
                    Some(Side::Right) => " · R",
                    None => "",
                };
                outline_row(
                    list,
                    fonts,
                    Pick::Prop(index),
                    format!(
                        "{} at {:.0} m{side}",
                        DecorPrefab::of(prop).name(),
                        prop.at()
                    ),
                    selection == Some(Pick::Prop(index)),
                );
            }
        });
}

fn outline_row(
    list: &mut ChildSpawnerCommands,
    fonts: &Fonts,
    pick: Pick,
    text: String,
    selected: bool,
) {
    let kind = if selected {
        ButtonKind::Secondary
    } else {
        ButtonKind::Quiet
    };
    list.spawn((
        Action::Select(pick),
        button_of_size(fonts, kind, text, 12.0),
    ))
    .insert(Node {
        padding: UiRect::axes(px(8), px(3)),
        flex_shrink: 0.0,
        ..row_node()
    });
}

fn fill_status(bar: &mut ChildSpawnerCommands, editor: &Editor, fonts: &Fonts) {
    let (text, color) = match (&editor.message, &editor.built) {
        (Some((message, bad)), _) => (
            message.clone(),
            if *bad { theme::RED } else { theme::GREEN },
        ),
        (None, Err(why)) => (format!("Does not build: {why}."), theme::RED),
        (None, Ok(built)) => (
            format!(
                "Builds: {:.2} km round, {} piece{} added to close it.",
                built.track.length() / 1000.0,
                built.closed.closing,
                if built.closed.closing == 1 { "" } else { "s" }
            ),
            theme::TEXT_DIM,
        ),
    };
    bar.spawn((Text::new(text), fonts.text(12.0, 500), TextColor(color)));
    bar.spawn((
        Text::new(
            "Click select · drag scenery · right drag orbit · middle drag pan · wheel zoom · \
             WASD move · F frame · X side · Del · Ctrl+D · Ctrl+Z",
        ),
        fonts.text(11.0, 400),
        TextColor(theme::TEXT_FAINT),
    ));
}

/// How a piece reads in the outline.
fn summary(piece: &super::model::Piece) -> String {
    let shape = match piece.kind {
        Kind::Straight => format!("STRAIGHT {:.0} m", piece.length),
        Kind::Turn => format!(
            "{} {:.0}° r{:.0}",
            if piece.angle >= 0.0 { "LEFT" } else { "RIGHT" },
            piece.angle.abs(),
            piece.radius
        ),
    };
    let mut extra = format!(" · {:.0} m", piece.width);
    if piece.height != 0.0 {
        extra += &format!(" · {:+.0} m up", piece.height);
    }
    shape + &extra
}

fn value_text(value: f32, field: Field) -> String {
    match field {
        Field::Angle if value >= 0.0 => format!("{value:.0}{} left", field.unit()),
        Field::Angle => format!("{:.0}{} right", -value, field.unit()),
        _ => format!("{value:.0}{}", field.unit()),
    }
}

fn caption(panel: &mut ChildSpawnerCommands, fonts: &Fonts, text: &str) {
    panel.spawn((
        Text::new(text),
        fonts.caption(12.5),
        theme::CAPTION_SPACING,
        TextColor(theme::NEON),
        Node {
            margin: UiRect::top(px(4)),
            ..default()
        },
    ));
}

/// What is selected, large, and a line on it.
fn title(panel: &mut ChildSpawnerCommands, fonts: &Fonts, name: &str, line: &str) {
    panel.spawn((
        Text::new(name),
        fonts.text(17.0, 700),
        TextColor(theme::TEXT),
    ));
    panel.spawn((
        Text::new(line),
        fonts.text(11.5, 400),
        TextColor(theme::TEXT_DIM),
    ));
}

fn label(row: &mut ChildSpawnerCommands, fonts: &Fonts, name: &str) {
    row.spawn((
        Text::new(name),
        fonts.caption(11.5),
        theme::CAPTION_SPACING,
        TextColor(theme::TEXT_DIM),
        Node {
            width: px(78),
            flex_shrink: 0.0,
            ..default()
        },
    ));
}

fn separator(bar: &mut ChildSpawnerCommands) {
    bar.spawn((
        Node {
            width: px(1),
            height: px(24),
            margin: UiRect::axes(px(4), px(0)),
            ..default()
        },
        BackgroundColor(theme::PANEL_BORDER),
    ));
}

/// A name, then «, ‹, the value, › and »: ten steps and one either way.
fn stepper_row(
    panel: &mut ChildSpawnerCommands,
    fonts: &Fonts,
    name: &str,
    value: &str,
    action: impl Fn(f32) -> Action,
) {
    panel
        .spawn(Node {
            align_items: AlignItems::Center,
            column_gap: px(4),
            ..default()
        })
        .with_children(|row| {
            label(row, fonts, name);
            small(row, fonts, action(-10.0), "«", ButtonKind::Quiet, None);
            small(row, fonts, action(-1.0), "‹", ButtonKind::Quiet, None);
            row.spawn((
                Text::new(value),
                fonts.text(13.5, 700),
                TextColor(theme::TEXT),
                TextLayout::new(Justify::Center, LineBreak::NoWrap),
                Node {
                    flex_grow: 1.0,
                    min_width: px(44),
                    ..default()
                },
            ));
            small(row, fonts, action(1.0), "›", ButtonKind::Quiet, None);
            small(row, fonts, action(10.0), "»", ButtonKind::Quiet, None);
        });
}

/// A small button doing `action`, greyed when `disabled` says so.
fn small(
    row: &mut ChildSpawnerCommands,
    fonts: &Fonts,
    action: Action,
    label: &str,
    kind: ButtonKind,
    disabled: Option<bool>,
) {
    let mut button = row.spawn((action, button_of_size(fonts, kind, label, 12.5)));
    button.insert(Node {
        padding: UiRect::axes(px(9), px(5)),
        ..row_node()
    });
    if disabled == Some(true) {
        button.insert(InteractionDisabled);
    }
}

fn row_node() -> Node {
    Node {
        padding: UiRect::axes(px(10), px(5)),
        justify_content: JustifyContent::FlexStart,
        align_items: AlignItems::Center,
        border: px(1.5).all(),
        border_radius: BorderRadius::all(px(theme::RADIUS_SMALL)),
        ..default()
    }
}

/// Does what the button pressed says.
#[allow(clippy::too_many_arguments)]
fn act(
    activate: On<Activate>,
    actions: Query<&Action>,
    editor: Option<ResMut<Editor>>,
    network: Res<Network>,
    mut tracks: ResMut<Tracks>,
    mut images: ResMut<Assets<Image>>,
    mut after: ResMut<AfterLobby>,
    mut next: ResMut<NextState<Screen>>,
) {
    let (Ok(&action), Some(mut editor)) = (actions.get(activate.entity), editor) else {
        return;
    };
    let length = editor.length();
    match action {
        Action::Select(pick) => editor.select(Some(pick)),
        Action::Tab(tab) => {
            editor.library = tab;
            editor.panel_dirty = true;
        }
        Action::Road(prefab) => {
            let after_piece = editor.selected;
            let (_, last) = editor.draft.insert(prefab, after_piece);
            editor.select(Some(Pick::Piece(last)));
            editor.changed();
            editor.say(format!("{} laid.", prefab.name()), false);
        }
        Action::Decor(prefab) => editor.place(prefab),
        Action::Delete => editor.delete_selected(),
        Action::Duplicate => editor.duplicate_selected(),
        Action::Step(field, steps) => {
            if let Some(index) = editor.selected
                && let Some(piece) = editor.draft.pieces.get_mut(index)
            {
                piece.step(field, steps);
                editor.changed();
            }
        }
        Action::StepProp(field, steps) => {
            if let Some(index) = editor.prop
                && let Some(prop) = editor.draft.scenery.get_mut(index)
            {
                props::step(prop, field, steps, length);
                editor.changed();
            }
        }
        Action::Side(side) => {
            if let Some(index) = editor.prop
                && let Some(prop) = editor.draft.scenery.get_mut(index)
            {
                props::set_side(prop, side);
                editor.changed();
            }
        }
        Action::Flip => {
            if let Some(index) = editor.selected
                && let Some(piece) = editor.draft.pieces.get_mut(index)
            {
                piece.angle = -piece.angle;
                editor.changed();
            }
        }
        Action::MoveEarlier | Action::MoveLater => {
            if let Some(index) = editor.selected {
                let other = if action == Action::MoveEarlier {
                    index.checked_sub(1)
                } else {
                    Some(index + 1).filter(|other| *other < editor.draft.pieces.len())
                };
                if let Some(other) = other {
                    editor.draft.pieces.swap(index, other);
                    editor.selected = Some(other);
                    editor.changed();
                }
            }
        }
        Action::ClosingRadius(steps) => {
            editor.draft.closing_radius =
                (editor.draft.closing_radius + 5.0 * steps).clamp(30.0, 500.0);
            editor.changed();
        }
        Action::Undo => editor.undo(),
        Action::Redo => editor.redo(),
        Action::Frame => editor.reframe = true,
        Action::Try => try_draft(&mut editor, &network, &mut tracks, &mut images, &mut after),
        Action::New => {
            editor.draft = Draft::starter();
            let last = editor.draft.pieces.len() - 1;
            editor.select(Some(Pick::Piece(last)));
            editor.reframe = true;
            editor.changed();
        }
        Action::Back => next.set(Screen::Login),
    }
}

/// The wheel over a panel scrolls its list.
fn scroll_lists(
    scroll: Res<AccumulatedMouseScroll>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut lists: Query<(&mut ScrollPosition, &ComputedNode, &UiGlobalTransform), With<Scrolled>>,
) {
    let Some(cursor) = windows.single().ok().and_then(Window::cursor_position) else {
        return;
    };
    if scroll.delta.y == 0.0 {
        return;
    }
    let pixels = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y * 30.0,
        MouseScrollUnit::Pixel => scroll.delta.y,
    };
    for (mut position, node, transform) in &mut lists {
        if node.contains_point(*transform, cursor * node.inverse_scale_factor().recip()) {
            position.y = (position.y - pixels).max(0.0);
        }
    }
}
