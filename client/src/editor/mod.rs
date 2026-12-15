//! The level editor, made again from nothing (since v1.0.0-rc11, the user's word on 2026-11-25:
//! "Faire le début de l'éditeur"; asked, they chose it in the game, a first version that lays a
//! circuit, tries it and keeps it locally, publishing waiting for the accounts on the site).
//!
//! A screen of its own, EDITOR on the first screen (not on a phone): the circuit as it will be
//! raced, built by the race's own code and seen from above ([`map`]), and a panel to lay its road
//! piece by piece ([`panel`]): straights and turns, each with its own width, banking and the height
//! the road reaches at its end, so the road may climb over itself. The editor closes the road back
//! to the line by itself (`editing::closing`). TRY races it alone in a lobby nobody else sees, and
//! leaving that lobby comes back here. The draft is kept beside the player's other choices, so it
//! survives a restart. See docs/editor.md.

mod map;
pub mod model;
mod panel;
pub mod props;

use std::sync::Arc;

use bevy::prelude::*;
use project_racing_protocol::ClientMessage;
use project_racing_sim::track::Track;

use self::model::{Closed, Draft};
use crate::lobby::{Tracks, join_error_text};
use crate::net::{NetEvent, Network};
use crate::preferences::StoredPreferences;
use crate::screen::{AfterLobby, Screen};

/// Where the draft is kept, beside the player's other choices.
const SLOT: &str = "editor.ron";

/// How many drafts back an undo can go.
const HISTORY: usize = 100;

pub struct EditorPlugin;

impl Plugin for EditorPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Screen::Editor), (open, panel::spawn).chain())
            .add_systems(OnExit(Screen::Editor), close)
            // The circuit tried is nobody's to pick anywhere else.
            .add_systems(OnEnter(Screen::Login), forget_try)
            .add_systems(OnEnter(Screen::Lobbies), forget_try)
            .add_systems(
                Update,
                (
                    hear_server,
                    shortcuts,
                    leave_on_back,
                    scripted_try,
                    panel::refresh,
                    map::steer_camera,
                    map::hover,
                    map::pick_and_drag,
                    map::rebuild,
                )
                    .chain()
                    .run_if(in_state(Screen::Editor)),
            );
        panel::observe(app);
    }
}

/// The editor's state: the draft, what it builds into, and how it is being looked at.
#[derive(Resource)]
pub struct Editor {
    pub draft: Draft,
    /// The piece selected: what the panel shows the numbers of, and where a new piece goes after.
    pub selected: Option<usize>,
    /// The piece of scenery selected, instead of a piece of road (since v1.0.0-rc.56).
    pub prop: Option<usize>,
    /// What is under the mouse in the view, lit for the player to see what a click would pick.
    pub hover: Option<Pick>,
    /// The circuit closed and built as the server will build it, or why it cannot be.
    pub built: Result<Built, String>,
    /// What the editor last has to say, and whether it is bad news.
    pub message: Option<(String, bool)>,
    /// Something changed that the panel shows, or that the map shows.
    pub panel_dirty: bool,
    pub scene_dirty: bool,
    /// Only what is drawn over the circuit changed: the selection, the hover, a drag.
    pub overlay_dirty: bool,
    /// The library's tab open.
    pub library: Library,
    /// The camera should frame the whole circuit again.
    pub reframe: bool,
    /// The view is to frame what is selected.
    pub frame_selected: bool,
    history: Vec<Draft>,
    future: Vec<Draft>,
    /// The draft as it stood after the last change, what an undo goes back past.
    last: Draft,
}

/// What a click in the view picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Piece(usize),
    Prop(usize),
}

/// The library's two tabs: road pieces, and scenery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Library {
    #[default]
    Road,
    Decor,
}

/// A draft closed into a circuit that builds.
pub struct Built {
    pub closed: Closed,
    pub track: Arc<Track>,
}

impl Editor {
    fn new(draft: Draft) -> Self {
        let mut editor = Self {
            last: draft.clone(),
            history: Vec::new(),
            future: Vec::new(),
            selected: draft.pieces.len().checked_sub(1),
            prop: None,
            hover: None,
            overlay_dirty: true,
            library: Library::Road,
            draft,
            built: Err(String::new()),
            message: None,
            panel_dirty: true,
            scene_dirty: true,
            reframe: true,
            frame_selected: false,
        };
        editor.build();
        editor
    }

    /// Closes the draft and builds it, as the server will.
    fn build(&mut self) {
        self.built = self.draft.description().and_then(|closed| {
            Track::build(&closed.description)
                .map(|track| Built {
                    closed,
                    track: Arc::new(track),
                })
                .map_err(|error| error.to_string())
        });
    }

    /// The draft changed: it is built again, the panel and the map redrawn, and what it was kept
    /// for an undo.
    pub fn changed(&mut self) {
        if self.draft != self.last {
            let before = std::mem::replace(&mut self.last, self.draft.clone());
            self.history.push(before);
            if self.history.len() > HISTORY {
                self.history.remove(0);
            }
            self.future.clear();
        }
        self.selected = self
            .selected
            .map(|index| index.min(self.draft.pieces.len().saturating_sub(1)))
            .filter(|_| !self.draft.pieces.is_empty());
        self.prop = self.prop.filter(|index| *index < self.draft.scenery.len());
        self.hover = None;
        self.build();
        self.message = None;
        self.panel_dirty = true;
        self.scene_dirty = true;
        self.overlay_dirty = true;
    }

    /// Selects a piece of road, or a piece of scenery, or nothing. A piece of road selected stays
    /// where scenery is placed from while a piece of scenery is.
    pub fn select(&mut self, pick: Option<Pick>) {
        match pick {
            Some(Pick::Piece(index)) => {
                self.selected = Some(index);
                self.prop = None;
            }
            Some(Pick::Prop(index)) => self.prop = Some(index),
            None => {
                self.selected = None;
                self.prop = None;
            }
        }
        self.panel_dirty = true;
        self.overlay_dirty = true;
    }

    /// What is selected, the scenery first.
    pub fn selection(&self) -> Option<Pick> {
        self.prop.map(Pick::Prop).or(self.selected.map(Pick::Piece))
    }

    /// How long the circuit is round, or what is laid of it when it does not build.
    pub fn length(&self) -> f32 {
        match &self.built {
            Ok(built) => built.track.length(),
            Err(_) => *self.draft.starts().last().unwrap_or(&0.0),
        }
    }

    /// Deletes what is selected: a piece of scenery, or a piece of road, keeping one at least.
    pub fn delete_selected(&mut self) {
        if let Some(index) = self.prop {
            if index < self.draft.scenery.len() {
                self.draft.scenery.remove(index);
            }
            self.prop = None;
            self.changed();
            return;
        }
        let Some(index) = self.selected else {
            return;
        };
        if self.draft.pieces.len() <= 1 {
            self.say("A circuit needs one piece of road at least.", true);
            return;
        }
        self.draft.pieces.remove(index);
        self.selected = Some(index.saturating_sub(1).min(self.draft.pieces.len() - 1));
        self.changed();
    }

    /// Duplicates what is selected: a piece of scenery a little further along, a piece of road
    /// right after itself. The copy is selected.
    pub fn duplicate_selected(&mut self) {
        let length = self.length();
        if let Some(index) = self.prop
            && let Some(prop) = self.draft.scenery.get(index).cloned()
        {
            let mut copy = prop;
            let at = (copy.at() + 40.0) % length.max(1.0);
            props::set(&mut copy, props::PropField::At, at, length);
            self.draft.scenery.push(copy);
            self.prop = Some(self.draft.scenery.len() - 1);
            self.changed();
            self.say("Duplicated: the copy stands 40 m further on.", false);
        } else if let Some(index) = self.selected
            && let Some(&piece) = self.draft.pieces.get(index)
        {
            self.draft.pieces.insert(index + 1, piece);
            self.selected = Some(index + 1);
            self.changed();
            self.say("Duplicated: the copy follows it.", false);
        }
    }

    /// Places a piece of scenery from the library beside the piece of road selected, or at the
    /// start of the lap, on its left. It is selected.
    pub fn place(&mut self, prefab: props::DecorPrefab) {
        let starts = self.draft.starts();
        let at = self
            .selected
            .filter(|index| index + 1 < starts.len())
            .map_or(30.0, |index| (starts[index] + starts[index + 1]) / 2.0);
        let length = self.length();
        // Every other one on the right, so a few in a row do not stack up on one side.
        let side = if self.draft.scenery.len() % 2 == 0 {
            project_racing_sim::track::scenery::Side::Left
        } else {
            project_racing_sim::track::scenery::Side::Right
        };
        self.draft
            .scenery
            .push(prefab.place(at.min(length.max(1.0) - 1.0), side));
        self.prop = Some(self.draft.scenery.len() - 1);
        self.changed();
        self.say(
            format!(
                "{} placed: drag it in the view, or set it in the inspector.",
                prefab.name()
            ),
            false,
        );
    }

    pub fn undo(&mut self) {
        if let Some(before) = self.history.pop() {
            self.future.push(std::mem::replace(&mut self.draft, before));
            self.after_undo("Undone.");
        }
    }

    pub fn redo(&mut self) {
        if let Some(after) = self.future.pop() {
            self.history.push(std::mem::replace(&mut self.draft, after));
            self.after_undo("Redone.");
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    fn after_undo(&mut self, said: &str) {
        self.last = self.draft.clone();
        self.selected = self
            .selected
            .filter(|index| *index < self.draft.pieces.len())
            .or(self.draft.pieces.len().checked_sub(1));
        self.prop = self.prop.filter(|index| *index < self.draft.scenery.len());
        self.hover = None;
        self.build();
        self.say(said, false);
        self.scene_dirty = true;
        self.overlay_dirty = true;
    }

    pub fn say(&mut self, text: impl Into<String>, bad: bool) {
        self.message = Some((text.into(), bad));
        self.panel_dirty = true;
    }

    fn keep(&self, preferences: &StoredPreferences) {
        match ron::ser::to_string_pretty(&self.draft, ron::ser::PrettyConfig::default()) {
            Ok(text) => {
                if let Err(error) = preferences.store().write(SLOT, &text) {
                    warn!("cannot keep the editor's draft: {error:#}");
                }
            }
            Err(error) => warn!("cannot write down the editor's draft: {error}"),
        }
    }
}

/// On entering: the editor as it was left this run (coming back from a try), else the draft kept
/// from the last run, else a first circuit.
fn open(
    mut commands: Commands,
    existing: Option<ResMut<Editor>>,
    preferences: Res<StoredPreferences>,
) {
    if let Some(mut editor) = existing {
        editor.panel_dirty = true;
        editor.scene_dirty = true;
        editor.overlay_dirty = true;
        return;
    }
    let kept = preferences
        .store()
        .read(SLOT)
        .and_then(|text| ron::from_str::<Draft>(&text).ok());
    commands.insert_resource(Editor::new(kept.unwrap_or_else(Draft::starter)));
}

fn close(
    mut commands: Commands,
    editor: Option<Res<Editor>>,
    preferences: Res<StoredPreferences>,
    scenes: Query<Entity, With<map::EditorScene>>,
) {
    if let Some(editor) = editor {
        editor.keep(&preferences);
    }
    for scene in &scenes {
        commands.entity(scene).despawn();
    }
}

/// What the server answers the editor: a try it refused.
fn hear_server(mut events: MessageReader<NetEvent>, mut editor: ResMut<Editor>) {
    for event in events.read() {
        if let NetEvent::JoinFailed(error) = event {
            editor.say(join_error_text(*error), true);
        }
    }
}

/// Escape, or B, lets go of what is selected, as in any editor; with nothing selected, it goes
/// back to the first screen, the draft kept.
fn leave_on_back(
    input: crate::ui::navigation::MenuInput,
    mut editor: ResMut<Editor>,
    mut next: ResMut<NextState<Screen>>,
) {
    if input.back() {
        if editor.selection().is_some() {
            editor.select(None);
        } else {
            next.set(Screen::Login);
        }
    }
}

/// TRY: the circuit is kept for the lobby to draw, and the server asked for a lobby racing it;
/// leaving that lobby comes back here.
pub fn try_draft(
    editor: &mut Editor,
    network: &Network,
    tracks: &mut Tracks,
    images: &mut Assets<Image>,
    after: &mut AfterLobby,
) {
    let Ok(built) = &editor.built else {
        editor.say("The circuit does not build yet: see why below.", true);
        return;
    };
    let description = built.closed.description.clone();
    tracks.store_try(&description, Track::clone(&built.track), images);
    after.0 = Screen::Editor;
    network.send(ClientMessage::TryTrack(description));
    editor.say("Opening a lobby to try it…", false);
}

fn forget_try(mut tracks: ResMut<Tracks>) {
    tracks.0.remove(project_racing_protocol::TRY_TRACK);
}

/// `--editor-prop N`: that piece of scenery selected and framed, over the SCENERY tab.
/// `--editor-try`: TRY pressed once, as soon as the draft builds.
fn scripted_try(
    mut script: ResMut<crate::settings::Script>,
    mut editor: ResMut<Editor>,
    network: Res<Network>,
    mut tracks: ResMut<Tracks>,
    mut images: ResMut<Assets<Image>>,
    mut after: ResMut<AfterLobby>,
) {
    if let Some(index) = script.editor_prop.take()
        && index < editor.draft.scenery.len()
    {
        editor.library = Library::Decor;
        editor.select(Some(Pick::Prop(index)));
        editor.frame_selected = true;
    }
    if script.editor_try && editor.built.is_ok() {
        script.editor_try = false;
        try_draft(&mut editor, &network, &mut tracks, &mut images, &mut after);
    }
}

/// The usual keys: Ctrl+Z undoes, Ctrl+Y or Ctrl+Shift+Z redoes, Delete or Backspace removes
/// what is selected, Ctrl+D duplicates it, X takes a piece of scenery to the other side of the road.
fn shortcuts(keys: Res<ButtonInput<KeyCode>>, mut editor: ResMut<Editor>) {
    let control = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if control && keys.just_pressed(KeyCode::KeyZ) {
        if shift {
            editor.redo();
        } else {
            editor.undo();
        }
    } else if control && keys.just_pressed(KeyCode::KeyY) {
        editor.redo();
    } else if control && keys.just_pressed(KeyCode::KeyD) {
        editor.duplicate_selected();
    } else if keys.any_just_pressed([KeyCode::Delete, KeyCode::Backspace]) {
        editor.delete_selected();
    } else if keys.just_pressed(KeyCode::KeyX)
        && let Some(index) = editor.prop
        && let Some(prop) = editor.draft.scenery.get_mut(index)
    {
        props::flip_side(prop);
        editor.changed();
    }
}

#[cfg(test)]
mod tests {
    use super::model::RoadPrefab;
    use super::*;

    /// A change can be undone and redone, and a new change forgets what was undone.
    #[test]
    fn changes_are_undone_and_redone() {
        let mut editor = Editor::new(Draft::starter());
        let start = editor.draft.clone();
        assert!(!editor.can_undo());
        editor.draft.insert(RoadPrefab::Long, None);
        editor.changed();
        let one = editor.draft.clone();
        assert!(editor.can_undo());
        editor.undo();
        assert_eq!(editor.draft, start);
        assert!(editor.can_redo());
        editor.redo();
        assert_eq!(editor.draft, one);
        editor.undo();
        editor.draft.pieces[0].width += 2.0;
        editor.changed();
        assert!(!editor.can_redo(), "a new change forgets what was undone");
        editor.undo();
        assert_eq!(editor.draft, start);
    }

    /// Scenery is placed beside the piece selected, duplicated, deleted, and goes with the circuit
    /// to the server.
    #[test]
    fn scenery_is_placed_duplicated_and_deleted() {
        let mut editor = Editor::new(Draft::starter());
        editor.select(Some(Pick::Piece(1)));
        editor.place(props::DecorPrefab::Tower);
        assert_eq!(editor.selection(), Some(Pick::Prop(0)));
        let starts = editor.draft.starts();
        let at = editor.draft.scenery[0].at();
        assert!(
            at > starts[1] && at < starts[2],
            "{at} beside the piece selected"
        );
        editor.duplicate_selected();
        assert_eq!(editor.draft.scenery.len(), 2);
        assert_eq!(editor.selection(), Some(Pick::Prop(1)));
        let built = editor.built.as_ref().expect("it builds");
        assert_eq!(built.closed.description.scenery.len(), 2);
        for prop in &built.closed.description.scenery {
            prop.validate(built.track.length())
                .expect("the server accepts it");
        }
        editor.delete_selected();
        assert_eq!(editor.draft.scenery.len(), 1);
        assert_eq!(editor.prop, None);
        editor.undo();
        assert_eq!(editor.draft.scenery.len(), 2);
    }
}
