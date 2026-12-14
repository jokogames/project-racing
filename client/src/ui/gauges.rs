//! The car's gauges, drawn as arcs of one circle around it, near the middle of the screen where
//! the eye already is: the thruster's tank on the left, the turbo meter underneath, and the drift on
//! a ring around both (see below for how they moved).
//!
//! The drift arc is where a drift's charge is read (since v0.1.78, when the arc of segments drawn
//! on the road under the car was folded into it, at the user's word "intègre y le chargement du
//! drift"): it fills with the charge itself, dim until the charge pays a boost, past a notch
//! where it starts to, bright with the boost on offer written beside it, white and pulsing once
//! full; then amber while the boost it paid runs out. The thruster's arc is always shown (it was
//! hidden while full from v1.0.0-rc1 to v0.1.4; the user's word since: "le barre de thrust reste
//! toujours active").
//!
//! Since v1.0.0-rc3 (the user's word: "Je veux des lignes beaucoup plus jolies pour les jauges,
//! des courbes neon en gros") each arc is a real curve: one node with a material of its own,
//! [`ArcMaterial`], whose shader (`arc.wgsl`) draws a round-ended line of neon, white-hot along its
//! middle and at its lit end, in a glow that fades out around it, over a quiet line where it is
//! not lit; the turbo's is cut into its three charges. Until then each arc was a row of short
//! rectangles laid end to end, which no glow could make into a curve.
//!
//! Since v1.0.0-rc7 (the user's word: "Améliore le visuel des jauges, je les veux plus fine,
//! l'effet moins \"cheap\", et fais épouser la barre de thrust a l'exterieur contre les deux
//! autres barres"), the lines are less than half as thick, crisp, brighter toward their lit end,
//! in a tight glow, over a hairline where they are not lit; and the thruster's arc runs on a ring
//! of its own just outside the other two, along the whole of them, from under the car's right to
//! the top of the drift. Since v0.1.5 the drift and the thruster swapped places: the drift runs
//! on that outer ring, the thruster on the left.
//!
//! Since v0.1.20 the three are stacked, one ring inside the next on a shorter stretch under the car,
//! thicker (see `STACK_ARC`): a first iteration the user is to judge.

use std::f32::consts::TAU;

use bevy::asset::embedded_asset;
use bevy::color::Mix;
use bevy::prelude::*;
use bevy::reflect::TypePath;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use bevy::ui_render::UiMaterialPlugin;
use bevy::ui_render::ui_material::{MaterialNode, UiMaterial};

use super::theme::{self, Fonts};

/// The three arcs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Arc {
    Drift,
    Turbo,
    Thrust,
}

/// Where each arc runs, in degrees clockwise from the right (the screen's y points down, so 90 is
/// straight down), from the end it fills from to the other.
/// Since v0.1.20 the three are stacked: one ring inside the next on the same stretch under the car,
/// shorter and thicker than before, each filling from left to right (the user's word on 2026-11-23:
/// "Les trois jauges deviennent un peu plus court, un peu plus épaisses aussi, et s'empilent plutot
/// que de s'agencer", to be worked over several iterations). The turbo innermost, over the speed,
/// the thruster's tank in the middle, the drift outside. Until then the drift ran on an outer ring
/// from under the car's right round to the left (62 to 178), the thruster on the left (128 to 178)
/// and the turbo under the car (118 to 62).
const STACK_ARC: (f32, f32) = (125.0, 55.0);
const DRIFT_ARC: (f32, f32) = STACK_ARC;
const THRUST_ARC: (f32, f32) = STACK_ARC;
const TURBO_ARC: (f32, f32) = STACK_ARC;
/// Between two charges of the turbo meter, as a share of a charge.
const TURBO_GAP: f32 = 0.12;
const TURBO_CHARGES: f32 = project_racing_sim::car::TURBO_CHARGES as f32;

/// The circle's center, as a share of the screen's width and height: a little under the middle,
/// where the chase camera holds the car.
const CENTER: (f32, f32) = (50.0, 58.0);

/// An unlit line.
const UNLIT: Color = Color::srgba(0.55, 0.65, 0.85, 0.22);
/// The thruster's tank below this share of itself turns red.
const THRUST_LOW: f32 = 0.25;
/// How fast a full drift pulses, in pulses per second.
const PULSE: f32 = 3.0;

/// Where a drift stands, for its arc.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Drift {
    /// No drift and no boost.
    #[default]
    Idle,
    /// Charging, not yet enough to pay a boost.
    Charging,
    /// Charged enough: ending it now pays this many seconds of boost, at this tier (0 before the
    /// first; see `project_racing_sim::car::DRIFT_TIERS`).
    Ready(f32, u8),
    /// Charged as far as it goes.
    Full(f32),
    /// The boost it paid, running out: seconds left.
    Boost(f32),
}

/// What the gauges read this frame, written by the HUD.
#[derive(Resource, Default)]
pub struct Gauges {
    /// Whether there is a car to read them from.
    pub shown: bool,
    /// The drift: where it stands, how full its arc is from 0 to 1, and where on the arc the
    /// charge starts to pay a boost.
    pub drift: (Drift, f32, f32),
    /// The turbo meter, in charges, and whether one is being fired.
    pub turbo: (f32, bool),
    /// The thruster's tank, from 0 to 1; whether the car is in the air or the tank filling; and
    /// whether it burns.
    pub thrust: (f32, bool, bool),
}

/// What the arc shader reads (see `arc.wgsl`).
#[derive(AsBindGroup, Asset, TypePath, Debug, Clone)]
pub struct ArcMaterial {
    #[uniform(0)]
    arc: ArcUniform,
}

#[derive(Debug, Clone, Copy, Default, ShaderType)]
struct ArcUniform {
    shape: Vec4,
    fill: Vec4,
    color: Vec4,
    dim: Vec4,
    cut: Vec4,
}

impl ArcMaterial {
    /// A whole ring of neon starting at the top, `radius` and `thickness` in pixels, lit clockwise
    /// over [`ArcMaterial::set_share`] of itself: a loading ring (since v0.1.18, around giving
    /// up's warning sign).
    pub fn ring(radius: f32, thickness: f32, glow: f32, color: Color) -> Self {
        Self {
            arc: ArcUniform {
                shape: Vec4::new(-TAU / 4.0, TAU, radius, thickness),
                fill: Vec4::new(0.0, 0.0, glow, 1.2),
                color: color_vec(color),
                dim: color_vec(UNLIT),
                cut: Vec4::new(1.0, 0.0, -1.0, 0.6),
            },
        }
    }

    /// The share of the ring lit, from 0 to 1.
    pub fn set_share(&mut self, share: f32) {
        self.arc.fill.y = share.clamp(0.0, 1.0);
    }

    /// The share of the ring lit.
    pub fn share(&self) -> f32 {
        self.arc.fill.y
    }
}

impl UiMaterial for ArcMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://project_racing_client/ui/arc.wgsl".into()
    }
}

pub struct GaugesPlugin;

impl Plugin for GaugesPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "arc.wgsl");
        app.add_plugins(UiMaterialPlugin::<ArcMaterial>::default());
    }
}

/// Part of an arc, its line or its label, and which arc it is.
#[derive(Component)]
pub struct ArcNode(Arc);

/// An arc's name and reading, beside its far end.
#[derive(Component)]
pub struct Label(Arc);

/// The node holding every arc, shown while there is a car.
#[derive(Component)]
pub struct GaugeRing;

/// Sizes on a desk and on a phone: the circle's radius, the line's thickness, how far its glow
/// reaches, and the labels' size.
fn sizes(phone: bool) -> (f32, f32, f32, f32) {
    // Thicker since v0.1.20: 6 and 4 before.
    if phone {
        (114.0, 6.0, 4.0, 10.5)
    } else {
        (190.0, 9.0, 6.0, 13.0)
    }
}

/// The order of the rings from the inside, the highest on screen (the stack runs under the car)
/// to the lowest: the drift first and thicker, the turbo, then the thruster (since v1.0.0-rc.54,
/// the user's word "La barre de drift doit être plus grosse et au dessus des autres. La barre de
/// thrust passe en dessous"; the turbo inside and the drift outside before).
const ORDER: [Arc; 3] = [Arc::Drift, Arc::Turbo, Arc::Thrust];

/// How much thicker the drift's line is than the others'.
const DRIFT_THICKER: f32 = 1.8;

/// An arc's line thickness.
fn thickness_of(arc: Arc, thickness: f32) -> f32 {
    if arc == Arc::Drift {
        thickness * DRIFT_THICKER
    } else {
        thickness
    }
}

/// The radius an arc runs at: stacked in [`ORDER`], each ring's line a gap of
/// `RING_STEP - 1` lines out from the one inside it, so the three read as one band.
fn radius_of(arc: Arc, radius: f32, thickness: f32) -> f32 {
    let gap = thickness * (RING_STEP - 1.0);
    let mut at = radius;
    let mut previous: Option<Arc> = None;
    for each in ORDER {
        if let Some(inner) = previous {
            at += thickness_of(inner, thickness) / 2.0 + gap + thickness_of(each, thickness) / 2.0;
        }
        if each == arc {
            break;
        }
        previous = Some(each);
    }
    at
}

/// How far apart two stacked rings are, in lines: a little more than one, so a gap shows.
const RING_STEP: f32 = 2.2;

/// How far past a ring's left end its name stands, in degrees.
const LABEL_PAST: f32 = 3.0;

/// Where an arc's name ends on the right and its line's middle stands, from the ring's center: just
/// past its ring's left end, moved apart from the others where the ends are closer than a line
/// of text (the rings' ends run nearly along a diagonal, so their names would overlap).
fn label_place(arc: Arc, radius: f32, thickness: f32, label_size: f32) -> Vec2 {
    let order = ORDER;
    let angle = (STACK_ARC.0 + LABEL_PAST).to_radians();
    let ends = order.map(|arc| Vec2::from_angle(angle) * radius_of(arc, radius, thickness));
    // Each one at least a line under the one inside it; the three kept centered on where they
    // would stand.
    let line = label_size * 1.25;
    let mut ys = ends.map(|end| end.y);
    for i in 1..ys.len() {
        ys[i] = ys[i].max(ys[i - 1] + line);
    }
    let shift = ends.iter().map(|end| end.y).sum::<f32>() / 3.0 - ys.iter().sum::<f32>() / 3.0;
    let index = order.iter().position(|each| *each == arc).unwrap_or(0);
    Vec2::new(ends[index].x, ys[index] + shift)
}

/// Where the speed stands, centered on the ring (since v0.1.2, the user's word "tu me centreras la
/// vitesse proche des jauges"): the ring's center as a share of the screen, and the top of the
/// speed's line below that center, in pixels: inside the ring, just over the turbo's arc, under
/// the car (under the ring the key hints run along the bottom of a desk's screen, and a phone's
/// screen ends). `line` is the height of the speed's line.
pub fn speed_place(phone: bool, line: f32) -> ((f32, f32), f32) {
    let (radius, thickness, _, _) = sizes(phone);
    // Over the stack's ends, which rise higher than its middle (since v0.1.20).
    let lowest_end = STACK_ARC
        .0
        .min(180.0 - STACK_ARC.0)
        .min(STACK_ARC.1)
        .to_radians()
        .sin();
    (
        CENTER,
        radius * lowest_end - thickness_of(Arc::Drift, thickness) - 6.0 - line,
    )
}

/// Where an arc runs: its start and signed sweep, in radians.
fn span(arc: Arc) -> (f32, f32) {
    let (from, to) = match arc {
        Arc::Drift => DRIFT_ARC,
        Arc::Turbo => TURBO_ARC,
        Arc::Thrust => THRUST_ARC,
    };
    (from.to_radians(), (to - from).to_radians())
}

/// Spawns the ring of gauges under `root`, the HUD's full-screen node.
pub fn spawn_gauges(
    root: &mut ChildSpawnerCommands,
    fonts: &Fonts,
    materials: &mut Assets<ArcMaterial>,
    phone: bool,
) {
    let (radius, thickness, glow, label_size) = sizes(phone);
    let outer = radius_of(Arc::Thrust, radius, thickness);
    let box_half = outer + thickness + glow * 2.5;
    root.spawn((
        GaugeRing,
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            left: percent(CENTER.0),
            top: percent(CENTER.1),
            width: px(0),
            height: px(0),
            display: Display::None,
            ..default()
        },
    ))
    .with_children(|ring| {
        for arc in [Arc::Drift, Arc::Turbo, Arc::Thrust] {
            let (start, sweep) = span(arc);
            let pieces = if arc == Arc::Turbo {
                TURBO_CHARGES
            } else {
                1.0
            };
            let material = materials.add(ArcMaterial {
                arc: ArcUniform {
                    shape: Vec4::new(
                        start,
                        sweep,
                        radius_of(arc, radius, thickness),
                        thickness_of(arc, thickness),
                    ),
                    fill: Vec4::new(0.0, 0.0, glow, 1.0),
                    color: color_vec(theme::NEON),
                    dim: color_vec(UNLIT),
                    cut: Vec4::new(pieces, TURBO_GAP, -1.0, 0.0),
                },
            });
            ring.spawn((
                ArcNode(arc),
                Pickable::IGNORE,
                MaterialNode(material),
                Node {
                    position_type: PositionType::Absolute,
                    left: px(-box_half),
                    top: px(-box_half),
                    width: px(box_half * 2.0),
                    height: px(box_half * 2.0),
                    ..default()
                },
            ));
            // The name and its reading, stacked as the rings are: each just past its own ring's left
            // end, where it fills from, level with it, a line of text apart (since v0.1.20).
            let (width, justify) = (160.0, Justify::Right);
            let at = label_place(arc, radius, thickness, label_size);
            let left = match justify {
                Justify::Right => at.x - width,
                Justify::Left => at.x,
                _ => at.x - width / 2.0,
            };
            ring.spawn((
                ArcNode(arc),
                Label(arc),
                Text::default(),
                fonts.caption(label_size),
                theme::CAPTION_SPACING,
                TextColor(theme::TEXT_FAINT),
                theme::TEXT_SHADOW,
                TextLayout::justify(justify),
                Node {
                    position_type: PositionType::Absolute,
                    left: px(left),
                    top: px(at.y - label_size * 0.7),
                    width: px(width),
                    ..default()
                },
            ));
        }
    });
}

/// A color as the shader takes it: linear, straight alpha.
fn color_vec(color: Color) -> Vec4 {
    Vec4::from_array(color.to_linear().to_f32_array())
}

/// The color of a drift's tier, as its sparks show it on the car: green before the first, then
/// blue, orange and violet.
pub fn tier_color(tier: u8) -> Color {
    match tier {
        0 => theme::GREEN,
        1 => theme::NEON,
        2 => theme::OWN,
        _ => theme::VIOLET,
    }
}

/// The drift arc's color, how bright it is, and its label, for a drift standing at `drift`.
fn drift_look(drift: Drift, pulse: f32) -> (Color, bool, String, Color) {
    match drift {
        Drift::Idle => (theme::GREEN, false, "DRIFT".into(), theme::TEXT_FAINT),
        Drift::Charging => (theme::GREEN, false, "DRIFT".into(), theme::GREEN),
        Drift::Ready(boost, tier) => {
            let color = tier_color(tier);
            let label = match tier {
                0 => format!("DRIFT  +{boost:.1}s"),
                1 => format!("DRIFT I  +{boost:.1}s"),
                _ => format!("DRIFT II  +{boost:.1}s"),
            };
            (color, true, label, color)
        }
        Drift::Full(boost) => {
            let color = Color::from(Srgba::from(tier_color(3)).mix(&Srgba::WHITE, 0.5 * pulse));
            (color, true, format!("MAX III  +{boost:.1}s"), theme::TEXT)
        }
        Drift::Boost(left) => (
            theme::AMBER,
            true,
            format!("BOOST  {left:.1}s"),
            theme::AMBER,
        ),
    }
}

/// What an arc is lit with: how far, its color, how bright and how white its lit end burns, and
/// where its notch is (negative for none).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Lit {
    fill: f32,
    color: Color,
    bright: f32,
    head: f32,
    notch: f32,
}

/// Draws the arcs from the HUD's reading.
pub fn update_gauges(
    gauges: Res<Gauges>,
    time: Res<Time>,
    mut materials: ResMut<Assets<ArcMaterial>>,
    mut rings: Query<&mut Node, With<GaugeRing>>,
    arcs: Query<(&ArcNode, &MaterialNode<ArcMaterial>)>,
    mut labels: Query<(&Label, &mut Text, &mut TextColor)>,
    mut shown: Query<(&ArcNode, &mut Visibility)>,
) {
    let display = if gauges.shown {
        Display::Flex
    } else {
        Display::None
    };
    for mut node in &mut rings {
        if node.display != display {
            node.display = display;
        }
    }
    if !gauges.shown {
        return;
    }
    // From 0 to 1 and back, for what pulses.
    let pulse = 0.5 - 0.5 * (time.elapsed_secs() * PULSE * TAU).cos();
    let (drift, drift_fill, threshold) = gauges.drift;
    let (drift_color, drift_bright, drift_label, drift_label_color) = drift_look(drift, pulse);
    let (turbo, firing) = gauges.turbo;
    let (thrust, thrust_active, burning) = gauges.thrust;
    // The thruster's ring and name only while its tank is not full (since v1.0.0-rc.54, the
    // user's word "n'affiche que quand elle n'est pas pleine").
    let thrust_shown = burning || thrust < 0.999;
    for (arc, mut visibility) in &mut shown {
        let wanted = if arc.0 != Arc::Thrust || thrust_shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        visibility.set_if_neq(wanted);
    }
    let thrust_color = if burning {
        Color::from(Srgba::from(theme::NEON).mix(&Srgba::WHITE, 0.35))
    } else if thrust < THRUST_LOW && thrust_active {
        theme::RED
    } else {
        theme::NEON
    };

    for (arc, handle) in &arcs {
        let lit = match arc.0 {
            Arc::Drift => Lit {
                fill: drift_fill,
                // Charging, it fills in the dim and lights up past the notch.
                color: if drift_bright {
                    drift_color
                } else {
                    drift_color.with_alpha(0.55)
                },
                bright: if drift_bright { 1.5 } else { 0.8 },
                head: if drift_bright { 0.8 } else { 0.0 },
                notch: if matches!(drift, Drift::Charging | Drift::Ready(..) | Drift::Full(_)) {
                    threshold.clamp(0.0, 1.0)
                } else {
                    -1.0
                },
            },
            Arc::Turbo => Lit {
                fill: (turbo / TURBO_CHARGES).clamp(0.0, 1.0),
                color: if firing { theme::TEXT } else { theme::MAGENTA },
                bright: if turbo >= 1.0 { 1.5 } else { 0.9 },
                head: 0.0,
                notch: -1.0,
            },
            Arc::Thrust => Lit {
                fill: thrust.clamp(0.0, 1.0),
                color: thrust_color,
                bright: if thrust_active { 1.5 } else { 0.9 },
                head: if burning { 0.9 } else { 0.0 },
                notch: -1.0,
            },
        };
        let current = match materials.get(&handle.0) {
            Some(material) => material.arc,
            None => continue,
        };
        let wanted = ArcUniform {
            fill: Vec4::new(0.0, lit.fill, current.fill.z, lit.bright),
            color: color_vec(lit.color),
            cut: Vec4::new(current.cut.x, current.cut.y, lit.notch, lit.head),
            ..current
        };
        // Only a change marks the material for upload again.
        if (wanted.fill, wanted.color, wanted.cut) != (current.fill, current.color, current.cut)
            && let Some(mut material) = materials.get_mut(&handle.0)
        {
            material.arc = wanted;
        }
    }

    for (label, mut text, mut color) in &mut labels {
        let (name, name_color) = match label.0 {
            Arc::Drift => (drift_label.clone(), drift_label_color),
            Arc::Turbo => {
                let ready = turbo.floor() as usize;
                let color = if firing {
                    theme::TEXT
                } else if ready > 0 {
                    theme::MAGENTA
                } else {
                    theme::TEXT_FAINT
                };
                let name = if ready > 0 {
                    format!("TURBO  ×{ready}")
                } else {
                    "TURBO".to_owned()
                };
                (name, color)
            }
            Arc::Thrust => {
                let color = if burning {
                    theme::TEXT
                } else if thrust_active {
                    thrust_color
                } else {
                    theme::TEXT_FAINT
                };
                ("THRUST".to_owned(), color)
            }
        };
        if text.0 != name {
            text.0 = name;
        }
        color.set_if_neq(TextColor(name_color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The drift glows once it pays, says what it pays, and turns amber as a boost.
    #[test]
    fn a_drift_glows_once_it_pays() {
        assert!(!drift_look(Drift::Charging, 0.0).1);
        assert!(drift_look(Drift::Ready(0.4, 0), 0.0).1);
        assert!(drift_look(Drift::Ready(0.4, 0), 0.0).2.contains("+0.4s"));
        assert!(
            drift_look(Drift::Ready(0.8, 1), 0.0)
                .2
                .starts_with("DRIFT I ")
        );
        assert_ne!(
            drift_look(Drift::Ready(0.8, 1), 0.0).0,
            drift_look(Drift::Ready(1.3, 2), 0.0).0,
            "each tier its own color"
        );
        assert!(drift_look(Drift::Full(1.7), 0.0).2.starts_with("MAX"));
        assert_eq!(drift_look(Drift::Boost(1.0), 0.0).0, theme::AMBER);
    }

    /// Stacked (since v0.1.20): the three on one stretch under the car, each filling from the left,
    /// the drift inside and thicker, the turbo next, the thruster outside (since v1.0.0-rc.54),
    /// apart without touching and close enough to read as one band.
    #[test]
    fn the_arcs_are_stacked() {
        for arc in [Arc::Drift, Arc::Turbo, Arc::Thrust] {
            assert_eq!(span(arc), span(Arc::Turbo), "{arc:?} off the stack");
        }
        assert!(span(Arc::Turbo).1 < 0.0, "the arcs fill from the left");
        let (start, sweep) = span(Arc::Turbo);
        let middle = (start + sweep / 2.0).to_degrees();
        assert!(
            (middle - 90.0).abs() < 1.0,
            "the stack is not under the car: {middle}"
        );
        for phone in [false, true] {
            let (radius, thickness, _, _) = sizes(phone);
            let rings = ORDER.map(|arc| radius_of(arc, radius, thickness));
            for (index, pair) in rings.windows(2).enumerate() {
                let gap = pair[1]
                    - pair[0]
                    - thickness_of(ORDER[index], thickness) / 2.0
                    - thickness_of(ORDER[index + 1], thickness) / 2.0;
                assert!(
                    gap > 0.0 && gap <= 1.5 * thickness,
                    "the rings touch or drift apart: {gap}"
                );
            }
            let (_, _, _, label_size) = sizes(phone);
            let ys = ORDER.map(|arc| label_place(arc, radius, thickness, label_size).y);
            for pair in ys.windows(2) {
                assert!(pair[1] - pair[0] >= label_size, "two names overlap: {ys:?}");
            }
        }
    }
}
