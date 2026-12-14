//! The editor's view (since v1.0.0-rc.56, the user's word: "Vraiment un editeur classique et
//! ergonomique, vue 3d, fonctions habituels"): the circuit and its scenery built by the race's own
//! code, seen in 3D by a camera that orbits, pans and zooms as in any 3D editor; what is drawn over
//! it (the piece of road selected or under the mouse, the way back to the line the editor added, a
//! marker on every piece of scenery); and the mouse picking a piece of road or of scenery, and
//! dragging scenery along and away from the road.

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::light::NotShadowCaster;
use bevy::pbr::DistanceFog;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use project_racing_sim::track::Track;
use project_racing_sim::track::editing;
use project_racing_sim::track::scenery::{Prop, Side};

use super::{Editor, Pick, panel, props};
use crate::camera::MainCamera;
use crate::geometry::{Frame, Geometry};
use crate::quality::Quality;
use crate::world;

/// Everything the editor draws in the world, which goes when it closes.
#[derive(Component, Clone)]
pub struct EditorScene;

/// What is drawn over the circuit, rebuilt when the selection, the hover or a drag moves.
#[derive(Component)]
pub(super) struct Overlay;

/// Where the camera is: the point it orbits and looks at, which way round it stands, how far over
/// the horizon it looks down from, and how far off.
#[derive(Resource)]
pub(super) struct View {
    target: Vec3,
    yaw: f32,
    pitch: f32,
    distance: f32,
}

/// A piece of scenery being dragged: which, and whether the mouse has moved far enough yet to
/// call it a drag rather than a click.
#[derive(Resource, Default)]
pub(super) struct Drag {
    prop: Option<usize>,
    from: Vec2,
    moving: bool,
}

/// How high over the road what is drawn over it floats, in meters.
const OVER: f32 = 0.6;
/// The piece selected, the piece under the mouse, the way back to the line, and the line of a road
/// that does not close.
const SELECTED: Color = Color::srgb(4.0, 0.6, 3.0);
const HOVERED: Color = Color::srgb(1.2, 1.2, 1.6);
const CLOSING: Color = Color::srgb(0.5, 1.4, 2.4);
const BROKEN: Color = Color::srgb(3.0, 0.3, 0.4);
/// A piece of scenery's marker: at rest, under the mouse, and selected.
const MARKER: Color = Color::srgb(0.2, 1.2, 1.6);
const MARKER_HOVER: Color = Color::srgb(2.4, 2.4, 2.8);
const MARKER_SELECTED: Color = Color::srgb(4.0, 0.6, 3.0);
/// The view's vertical field of view.
const FIELD_OF_VIEW: f32 = 50.0 * std::f32::consts::PI / 180.0;
/// How near the mouse must come to a marker on the screen to pick it, in pixels.
const PICK_RADIUS: f32 = 26.0;
/// How tall a marker's mast stands, in meters.
const MAST: f32 = 30.0;

/// The part of the window the view takes: between the library and the inspector, under the
/// toolbar and over the status bar.
pub(super) fn viewport(window: Vec2) -> Rect {
    Rect::new(
        panel::LEFT,
        panel::TOP,
        (window.x - panel::RIGHT).max(panel::LEFT + 100.0),
        (window.y - panel::BOTTOM).max(panel::TOP + 100.0),
    )
}

/// The mouse, if it is over the view.
fn cursor_in_view(windows: &Query<&Window, With<PrimaryWindow>>) -> Option<Vec2> {
    let window = windows.single().ok()?;
    let cursor = window.cursor_position()?;
    viewport(window.size()).contains(cursor).then_some(cursor)
}

/// Builds the circuit's scene again when the draft changed: the race's road, walls, markings and
/// scenery when it builds, the line its road draws when it does not, in red; and what is drawn over
/// it.
pub(super) fn rebuild(
    mut commands: Commands,
    mut editor: ResMut<Editor>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    quality: Res<Quality>,
    scenes: Query<Entity, With<EditorScene>>,
    overlays: Query<Entity, With<Overlay>>,
    mut glow: Local<Option<Handle<StandardMaterial>>>,
) {
    if !editor.scene_dirty && !editor.overlay_dirty {
        return;
    }
    let glow = glow
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                unlit: true,
                ..default()
            })
        })
        .clone();
    if std::mem::take(&mut editor.scene_dirty) {
        for scene in &scenes {
            commands.entity(scene).despawn();
        }
        match &editor.built {
            Ok(built) => {
                crate::track::spawn_scene(
                    &mut commands,
                    &mut meshes,
                    &mut materials,
                    &built.track,
                    &built.closed.description.scenery,
                    quality.level.look().detail,
                    EditorScene,
                );
            }
            Err(_) => {
                // The road as far as it goes, so the player sees what does not close.
                if let Some(trace) = editor
                    .draft
                    .open()
                    .and_then(|open| editing::trace(&open, 4.0).ok())
                {
                    let mut lines = Geometry::default();
                    band(&mut lines, &trace.points, &|_| 0.0, 3.0, BROKEN);
                    commands.spawn((
                        EditorScene,
                        Mesh3d(meshes.add(lines.into_mesh())),
                        MeshMaterial3d(glow.clone()),
                        NotShadowCaster,
                    ));
                }
            }
        }
    } else {
        for overlay in &overlays {
            commands.entity(overlay).despawn();
        }
    }
    editor.overlay_dirty = false;
    let Ok(built) = &editor.built else {
        return;
    };
    let track = &built.track;
    let starts = editor.draft.starts();
    let laid = *starts.last().expect("there is a start");
    let mut over = Geometry::default();
    let along = |from: f32, to: f32| -> Vec<Vec2> {
        let steps = ((to - from) / 3.0).ceil().max(1.0) as usize;
        (0..=steps)
            .map(|step| {
                track
                    .point_at(from + (to - from) * step as f32 / steps as f32)
                    .position
            })
            .collect()
    };
    let height = |position: Vec2| track.surface(position).height + OVER;
    let piece = |index: usize| {
        (index + 1 < starts.len()).then(|| along(starts[index], starts[index + 1]))
    };
    if let Some(Pick::Piece(index)) = editor.hover
        && editor.selected != Some(index)
        && let Some(points) = piece(index)
    {
        band(&mut over, &points, &height, 2.5, HOVERED);
    }
    if editor.prop.is_none()
        && let Some(index) = editor.selected
        && let Some(points) = piece(index)
    {
        band(&mut over, &points, &height, 4.0, SELECTED);
    }
    if laid < track.length() - 1.0 {
        band(
            &mut over,
            &along(laid, track.length()),
            &height,
            2.0,
            CLOSING,
        );
    }
    for (index, prop) in editor.draft.scenery.iter().enumerate() {
        let (color, size) = if editor.prop == Some(index) {
            (MARKER_SELECTED, 1.6)
        } else if editor.hover == Some(Pick::Prop(index)) {
            (MARKER_HOVER, 1.3)
        } else {
            (MARKER, 1.0)
        };
        marker(&mut over, track, prop, color, size);
    }
    commands.spawn((
        EditorScene,
        Overlay,
        Mesh3d(meshes.add(over.into_mesh())),
        MeshMaterial3d(glow),
        NotShadowCaster,
    ));
}

/// A piece of scenery's marker: a ring on the ground where it stands and a mast of light over it,
/// taller for what is selected, so it is seen and picked over the buildings it stands among.
fn marker(geometry: &mut Geometry, track: &Track, prop: &Prop, color: Color, size: f32) {
    let at = props::anchor(track, prop);
    let frame = Frame::new(Vec3::ZERO, Vec3::X, Vec3::Z);
    let radius = 5.0 * size;
    let corner = |index: usize| {
        let angle = index as f32 / 12.0 * std::f32::consts::TAU;
        at + Vec3::new(angle.cos() * radius, 1.0, angle.sin() * radius)
    };
    for index in 0..12 {
        geometry.bar(&frame, corner(index), corner(index + 1), 0.9 * size, color);
    }
    let top = at + Vec3::Y * MAST * size;
    geometry.bar(&frame, at + Vec3::Y, top, 0.7 * size, color);
    geometry.block(
        &frame,
        top - Vec3::splat(2.0 * size),
        top + Vec3::splat(2.0 * size),
        color,
    );
}

/// A flat band `width` meters wide along `points`, each at the height `height` gives.
fn band(
    geometry: &mut Geometry,
    points: &[Vec2],
    height: &dyn Fn(Vec2) -> f32,
    width: f32,
    color: Color,
) {
    for pair in points.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let Some(direction) = (to - from).try_normalize() else {
            continue;
        };
        let side = direction.perp() * width / 2.0;
        let (low, high) = (height(from), height(to));
        geometry.quad_facing_up(
            [
                world::position(from - side, low),
                world::position(to - side, high),
                world::position(to + side, high),
                world::position(from + side, low),
            ],
            color,
        );
    }
}

/// The camera, as in any 3D editor: the right button held orbits round the point looked at, the
/// middle button (or Shift with the right) pans, the wheel zooms, WASD or the arrows move over the
/// ground and Q and E turn; F frames what is selected, Home the whole circuit.
#[allow(clippy::too_many_arguments)]
pub(super) fn steer_camera(
    mut commands: Commands,
    view: Option<ResMut<View>>,
    mut editor: ResMut<Editor>,
    windows: Query<&Window, With<PrimaryWindow>>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    time: Res<Time>,
    mut cameras: Query<(Entity, &mut Transform, &mut Projection), With<MainCamera>>,
) {
    let Some(mut view) = view else {
        commands.insert_resource(View {
            target: Vec3::ZERO,
            yaw: 0.6,
            pitch: 0.75,
            distance: 900.0,
        });
        return;
    };
    let control = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    if keys.just_pressed(KeyCode::Home) {
        editor.reframe = true;
    }
    let framed = editor
        .built
        .as_ref()
        .ok()
        .filter(|_| editor.reframe)
        .map(|built| bounds(&built.track));
    if let Some((low, high)) = framed {
        editor.reframe = false;
        let size = (high - low).length();
        view.target = world::position((low + high) / 2.0, 0.0);
        view.distance = (size * 1.25).clamp(150.0, 8000.0);
        view.pitch = 0.85;
    }
    if !control && keys.just_pressed(KeyCode::KeyF) {
        frame_selection(&mut view, &editor);
    }
    let in_view = cursor_in_view(&windows).is_some();
    if in_view && scroll.delta.y != 0.0 {
        let notches = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
        };
        view.distance = (view.distance * 0.87f32.powf(notches)).clamp(15.0, 9000.0);
    }
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let right = buttons.pressed(MouseButton::Right);
    let middle = buttons.pressed(MouseButton::Middle);
    // Across the screen and up it, on the ground: the way the camera pans.
    let across = Vec3::new(view.yaw.cos(), 0.0, -view.yaw.sin());
    let ahead = Vec3::new(-view.yaw.sin(), 0.0, -view.yaw.cos());
    let meters = view.distance / 700.0;
    if in_view || right || middle {
        if middle || (right && shift) {
            view.target += (-across * motion.delta.x + ahead * motion.delta.y) * meters;
        } else if right {
            view.yaw -= motion.delta.x * 0.006;
            view.pitch = (view.pitch + motion.delta.y * 0.005).clamp(0.08, 1.52);
        }
    }
    if !control {
        let axis = |plus: [KeyCode; 2], minus: [KeyCode; 2]| {
            f32::from(u8::from(keys.any_pressed(plus)))
                - f32::from(u8::from(keys.any_pressed(minus)))
        };
        let pan = across
            * axis(
                [KeyCode::KeyD, KeyCode::ArrowRight],
                [KeyCode::KeyA, KeyCode::ArrowLeft],
            )
            + ahead
                * axis(
                    [KeyCode::KeyW, KeyCode::ArrowUp],
                    [KeyCode::KeyS, KeyCode::ArrowDown],
                );
        let speed = view.distance * 0.8 * time.delta_secs();
        view.target += pan * speed;
        let turn = axis([KeyCode::KeyE, KeyCode::KeyE], [KeyCode::KeyQ, KeyCode::KeyQ]);
        view.yaw += turn * 1.4 * time.delta_secs();
    }

    let eye = view.target
        + view.distance
            * Vec3::new(
                view.pitch.cos() * view.yaw.sin(),
                view.pitch.sin(),
                view.pitch.cos() * view.yaw.cos(),
            );
    let window = windows
        .single()
        .map_or(Vec2::new(1366.0, 768.0), Window::size);
    let area = viewport(window);
    for (camera, mut transform, mut projection) in &mut cameras {
        // An editor sees the whole circuit: no distance to fade out.
        commands.entity(camera).remove::<DistanceFog>();
        let mut placed = Transform::from_translation(eye).looking_at(view.target, Vec3::Y);
        // The view's middle is between the panels, not the window's: the camera is turned a little
        // so what it looks at shows there.
        let half_height = (FIELD_OF_VIEW / 2.0).tan();
        let half_width = half_height * window.x / window.y.max(1.0);
        let across = (area.center().x - window.x / 2.0) / (window.x / 2.0);
        let down = (area.center().y - window.y / 2.0) / (window.y / 2.0);
        placed.rotate_local_y(-(across * half_width).atan());
        placed.rotate_local_x(-(down * half_height).atan());
        transform.set_if_neq(placed);
        if let Projection::Perspective(perspective) = projection.as_mut() {
            perspective.fov = FIELD_OF_VIEW;
            perspective.near = 0.5;
            perspective.far = (view.distance * 8.0).max(6000.0);
        }
    }
}

/// Frames what is selected: the piece of scenery, or the piece of road.
fn frame_selection(view: &mut View, editor: &Editor) {
    let Ok(built) = &editor.built else {
        return;
    };
    let track = &built.track;
    if let Some(index) = editor.prop
        && let Some(prop) = editor.draft.scenery.get(index)
    {
        view.target = props::anchor(track, prop);
        view.distance = 160.0;
        return;
    }
    let starts = editor.draft.starts();
    if let Some(index) = editor.selected
        && index + 1 < starts.len()
    {
        let (from, to) = (starts[index], starts[index + 1]);
        let middle = track.point_at((from + to) / 2.0);
        let ends = track.point_at(from).position - track.point_at(to).position;
        view.target = world::position(middle.position, middle.height);
        view.distance = (ends.length() * 1.4).clamp(120.0, 3000.0);
    }
}

/// The corners of the plane the circuit covers.
fn bounds(track: &Track) -> (Vec2, Vec2) {
    track.points().iter().fold(
        (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
        |(low, high), point| (low.min(point.position), high.max(point.position)),
    )
}

/// What is under `cursor`: the nearest marker of scenery near enough on the screen, else the piece
/// of road the ray from the eye first meets.
fn under(
    cursor: Vec2,
    editor: &Editor,
    camera: &Camera,
    transform: &GlobalTransform,
) -> Option<Pick> {
    let built = editor.built.as_ref().ok()?;
    let track = &built.track;
    let nearest_prop = editor
        .draft
        .scenery
        .iter()
        .enumerate()
        .filter_map(|(index, prop)| {
            let at = props::anchor(track, prop);
            // The ring on the ground or the mast's head, whichever is nearer the mouse.
            [at, at + Vec3::Y * MAST]
                .into_iter()
                .filter_map(|point| camera.world_to_viewport(transform, point).ok())
                .map(|screen| screen.distance(cursor))
                .min_by(f32::total_cmp)
                .map(|distance| (index, distance))
        })
        .filter(|(_, distance)| *distance < PICK_RADIUS)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((index, _)) = nearest_prop {
        return Some(Pick::Prop(index));
    }
    let ray = camera.viewport_to_world(transform, cursor).ok()?;
    let distance = road_hit(track, ray)?;
    let starts = editor.draft.starts();
    starts
        .windows(2)
        .position(|span| (span[0]..span[1]).contains(&distance))
        .map(Pick::Piece)
}

/// How far along the lap the ray first meets the road, marching down it from the eye.
fn road_hit(track: &Track, ray: Ray3d) -> Option<f32> {
    let reach = 20000.0;
    let mut travelled = 0.0;
    while travelled < reach {
        let point = ray.origin + *ray.direction * travelled;
        let plane = Vec2::new(point.x, -point.z);
        let projection = track.project(plane);
        let on_road = projection.lateral.abs() <= track.half_width_at(projection.distance) + 1.0;
        if on_road {
            let surface = track.surface(plane).height;
            if point.y <= surface + 0.5 {
                return Some(projection.distance);
            }
        }
        // Long steps high over the ground, short ones near it.
        let over = (point.y - track.point_at(projection.distance).height).abs();
        travelled += (over * 0.25).clamp(0.5, 40.0);
        if point.y < -200.0 {
            break;
        }
    }
    None
}

/// What is under the mouse, lit; the status bar says what a click would do.
pub(super) fn hover(
    mut editor: ResMut<Editor>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    buttons: Res<ButtonInput<MouseButton>>,
    drag: Option<Res<Drag>>,
) {
    if buttons.pressed(MouseButton::Right)
        || buttons.pressed(MouseButton::Middle)
        || drag.is_some_and(|drag| drag.moving)
    {
        return;
    }
    let found = cursor_in_view(&windows).and_then(|cursor| {
        let (camera, transform) = cameras.single().ok()?;
        under(cursor, &editor, camera, transform)
    });
    if found != editor.hover {
        editor.hover = found;
        editor.overlay_dirty = true;
    }
}

/// A left click picks what is under the mouse, or lets go of the selection over nothing; held on a
/// piece of scenery and moved, it drags it: along the road, out from it, and over to its other
/// side. Let go, the circuit is built again with it where it was dropped.
pub(super) fn pick_and_drag(
    mut commands: Commands,
    mut editor: ResMut<Editor>,
    drag: Option<ResMut<Drag>>,
    buttons: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
) {
    let Some(mut drag) = drag else {
        commands.insert_resource(Drag::default());
        return;
    };
    let cursor = windows.single().ok().and_then(Window::cursor_position);
    if buttons.just_pressed(MouseButton::Left)
        && let Some(cursor) = cursor_in_view(&windows)
    {
        let picked = editor.hover;
        editor.select(picked);
        *drag = Drag {
            prop: match picked {
                Some(Pick::Prop(index)) => Some(index),
                _ => None,
            },
            from: cursor,
            moving: false,
        };
        return;
    }
    if buttons.just_released(MouseButton::Left) {
        if drag.moving {
            editor.changed();
            editor.say("Moved. Ctrl+Z puts it back.", false);
        }
        *drag = Drag::default();
        return;
    }
    let (Some(index), Some(cursor)) = (drag.prop, cursor) else {
        return;
    };
    if !buttons.pressed(MouseButton::Left) {
        return;
    }
    if !drag.moving && cursor.distance(drag.from) < 5.0 {
        return;
    }
    drag.moving = true;
    let Ok(built) = &editor.built else {
        return;
    };
    let track = built.track.clone();
    let Ok((camera, transform)) = cameras.single() else {
        return;
    };
    let Ok(ray) = camera.viewport_to_world(transform, cursor) else {
        return;
    };
    let Some(prop) = editor.draft.scenery.get(index).cloned() else {
        return;
    };
    // Where the ray meets the level the piece of scenery stands at.
    let level = props::anchor(&track, &prop).y;
    if ray.direction.y.abs() < 1e-3 {
        return;
    }
    let travelled = (level - ray.origin.y) / ray.direction.y;
    if travelled <= 0.0 {
        return;
    }
    let ground = ray.origin + *ray.direction * travelled;
    let plane = Vec2::new(ground.x, -ground.z);
    let projection = track.project(plane);
    let mut moved = prop.clone();
    props::set(
        &mut moved,
        props::PropField::At,
        projection.distance,
        track.length(),
    );
    if moved.side().is_some() {
        let side = if projection.lateral >= 0.0 {
            Side::Left
        } else {
            Side::Right
        };
        props::set_side(&mut moved, side);
        // The mouse holds the middle of what is dragged: out from the wall by what is left once
        // half its depth is taken off.
        let anchor = props::anchor(&track, &moved);
        let middle_out = Vec2::new(anchor.x, -anchor.z).distance(track.point_at(moved.at()).position);
        let offset_now = moved.offset().unwrap_or(0.0);
        let out = projection.lateral.abs() - (middle_out - offset_now);
        props::set_offset(&mut moved, out.max(0.0));
    }
    if moved != prop {
        editor.draft.scenery[index] = moved;
        editor.overlay_dirty = true;
        editor.panel_dirty = true;
    }
}
