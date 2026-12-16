//! The car's gauges: a small cluster under the car, where the eye already is, around its speed.
//!
//! Made again in v1.0.0-rc.64, at the user's word "Repense l'ésthetique des barres de drift/etc";
//! until then they were three arcs of neon stacked round the car, their names beside them. Now
//! slanted bars of light over dark plates ([`BarMaterial`], `bar.wgsl`), centered under the speed
//! and as symmetric as the car above them:
//!
//! - **The drift**, the widest, opens from its middle out both ways as it charges, cut where it
//!   starts to pay and at each tier, in the tier's color, the boost on offer written under it; it
//!   closes back, amber, as that boost runs out.
//! - **The turbo**, three cells under it, one a charge.
//! - **The thruster's tank**, a thin line under them, only while it is not full.
//!
//! Nothing is named: what fills while drifting is the drift, and the three cells are what the turbo
//! button spends.
//!
//! [`ArcMaterial`] (`arc.wgsl`), what the arcs were drawn with, still draws the loading ring and
//! giving up's.

use std::f32::consts::TAU;

use bevy::asset::embedded_asset;
use bevy::color::Mix;
use bevy::prelude::*;
use bevy::reflect::TypePath;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use bevy::ui_render::UiMaterialPlugin;
use bevy::ui_render::ui_material::{MaterialNode, UiMaterial};
use racing_sim::car::{DRIFT_TIERS, TURBO_CHARGES};

use super::theme::{self, Fonts};

/// The three gauges.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gauge {
    Drift,
    Turbo,
    Thrust,
}

/// What the cluster is centered on, as a share of the screen's width and height: a little under
/// the middle, where the chase camera holds the car.
const CENTER: (f32, f32) = (50.0, 58.0);
/// The unlit part of an [`ArcMaterial`].
const UNLIT: Color = Color::srgba(0.55, 0.65, 0.85, 0.22);
/// The plate a bar lies on.
const PLATE: Color = Color::srgba(0.02, 0.03, 0.06, 0.62);
/// How far the bars' ends slant, in pixels across for each pixel down.
const SLANT: f32 = 0.6;
/// The thruster's tank below this share of itself turns red.
const THRUST_LOW: f32 = 0.25;
/// How fast a full drift pulses, in pulses per second.
const PULSE: f32 = 3.0;

/// Where a drift stands, for its bar.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Drift {
    /// No drift and no boost.
    #[default]
    Idle,
    /// Charging, not yet enough to pay a boost.
    Charging,
    /// Charged enough: ending it now pays this many seconds of boost, at this tier (0 before the
    /// first; see `racing_sim::car::DRIFT_TIERS`).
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
    /// The drift: where it stands, how full its bar is from 0 to 1, and where on the bar the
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
        "embedded://racing_client/ui/arc.wgsl".into()
    }
}

/// What the bar shader reads (see `bar.wgsl`).
#[derive(AsBindGroup, Asset, TypePath, Debug, Clone)]
pub struct BarMaterial {
    #[uniform(0)]
    bar: BarUniform,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, ShaderType)]
struct BarUniform {
    shape: Vec4,
    fill: Vec4,
    cuts: Vec4,
    color: Vec4,
    plate: Vec4,
}

impl BarMaterial {
    /// An unlit bar with `glow` pixels of room around it, filling from its middle out or from its
    /// left, of `cells` equal cells.
    pub fn new(glow: f32, mirrored: bool, cells: f32) -> Self {
        Self {
            bar: BarUniform {
                shape: Vec4::new(glow, SLANT, f32::from(u8::from(mirrored)), cells),
                fill: Vec4::ZERO,
                cuts: Vec4::splat(-1.0),
                color: color_vec(theme::NEON),
                plate: color_vec(PLATE),
            },
        }
    }
}

impl UiMaterial for BarMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://racing_client/ui/bar.wgsl".into()
    }
}

pub struct GaugesPlugin;

impl Plugin for GaugesPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "arc.wgsl");
        embedded_asset!(app, "bar.wgsl");
        app.add_plugins((
            UiMaterialPlugin::<ArcMaterial>::default(),
            UiMaterialPlugin::<BarMaterial>::default(),
        ));
    }
}

/// What the drift pays, written under the bars.
#[derive(Component)]
pub struct Reading;

/// The node holding every gauge, shown while there is a car.
#[derive(Component)]
pub struct Cluster;

/// The cluster's sizes, in pixels.
struct Sizes {
    /// Where the speed's line ends and the bars start, below [`CENTER`].
    top: f32,
    /// How wide and how high each bar is.
    drift: Vec2,
    turbo: Vec2,
    thrust: Vec2,
    gap: f32,
    /// The room a bar's glow is given around it.
    glow: f32,
    label: f32,
}

/// The cluster's sizes on a desk and on a phone.
fn sizes(phone: bool) -> Sizes {
    if phone {
        Sizes {
            top: 78.0,
            drift: Vec2::new(210.0, 8.0),
            turbo: Vec2::new(120.0, 5.0),
            thrust: Vec2::new(120.0, 3.0),
            gap: 4.0,
            glow: 8.0,
            label: 11.0,
        }
    } else {
        Sizes {
            top: 136.0,
            drift: Vec2::new(340.0, 12.0),
            turbo: Vec2::new(190.0, 7.0),
            thrust: Vec2::new(190.0, 4.0),
            gap: 6.0,
            glow: 12.0,
            label: 15.0,
        }
    }
}

impl Sizes {
    /// Each gauge's bar, its top below [`CENTER`] and its size, one under the other.
    fn bars(&self) -> [(Gauge, f32, Vec2); 3] {
        let turbo = self.top + self.drift.y + self.gap;
        let thrust = turbo + self.turbo.y + self.gap;
        [
            (Gauge::Drift, self.top, self.drift),
            (Gauge::Turbo, turbo, self.turbo),
            (Gauge::Thrust, thrust, self.thrust),
        ]
    }

    /// Where the drift's reading starts, under every bar.
    fn reading(&self) -> f32 {
        let (_, top, size) = self.bars()[2];
        top + size.y + self.gap
    }
}

/// Where the speed stands, right over the bars: what it is centered on, as a share of the screen,
/// and the top of its line below that, in pixels. `line` is the height of the speed's line.
pub fn speed_place(phone: bool, line: f32) -> ((f32, f32), f32) {
    (CENTER, sizes(phone).top - line)
}

/// Spawns the cluster under `root`, the HUD's full-screen node.
pub fn spawn_gauges(
    root: &mut ChildSpawnerCommands,
    fonts: &Fonts,
    materials: &mut Assets<BarMaterial>,
    phone: bool,
) {
    let sizes = sizes(phone);
    root.spawn((
        Cluster,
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
    .with_children(|cluster| {
        for (gauge, top, size) in sizes.bars() {
            let cells = if gauge == Gauge::Turbo {
                TURBO_CHARGES
            } else {
                1.0
            };
            let material = BarMaterial::new(sizes.glow, gauge == Gauge::Drift, cells);
            cluster.spawn((
                gauge,
                Pickable::IGNORE,
                MaterialNode(materials.add(material)),
                Node {
                    position_type: PositionType::Absolute,
                    left: px(-size.x / 2.0 - sizes.glow),
                    top: px(top - sizes.glow),
                    width: px(size.x + sizes.glow * 2.0),
                    height: px(size.y + sizes.glow * 2.0),
                    ..default()
                },
            ));
        }
        cluster.spawn((
            Reading,
            Text::default(),
            fonts.caption(sizes.label),
            theme::CAPTION_SPACING,
            TextColor(theme::TEXT),
            theme::TEXT_SHADOW,
            TextLayout::justify(Justify::Center),
            Node {
                position_type: PositionType::Absolute,
                left: px(-120),
                top: px(sizes.reading()),
                width: px(240),
                ..default()
            },
        ));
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

/// The drift bar's color, whether it burns bright, and what is written under it.
fn drift_look(drift: Drift, pulse: f32) -> (Color, bool, String) {
    match drift {
        Drift::Idle | Drift::Charging => (theme::GREEN, false, String::new()),
        Drift::Ready(boost, tier) => (tier_color(tier), true, format!("+{boost:.1}s")),
        Drift::Full(boost) => {
            let color = Color::from(Srgba::from(tier_color(3)).mix(&Srgba::WHITE, 0.5 * pulse));
            (color, true, format!("MAX  +{boost:.1}s"))
        }
        Drift::Boost(left) => (theme::AMBER, true, format!("BOOST  {left:.1}s")),
    }
}

/// Where the drift's bar is cut: where the charge starts to pay, at `pays` of it, and at each tier
/// but the last, which is its end.
fn drift_cuts(pays: f32) -> Vec4 {
    let tier = |index: usize| pays + (1.0 - pays) * DRIFT_TIERS[index].0;
    Vec4::new(pays, tier(0), tier(1), -1.0)
}

/// Draws the bars from the HUD's reading.
#[allow(clippy::too_many_arguments)]
pub fn update_gauges(
    gauges: Res<Gauges>,
    time: Res<Time>,
    mut materials: ResMut<Assets<BarMaterial>>,
    mut clusters: Query<&mut Node, With<Cluster>>,
    mut bars: Query<(&Gauge, &MaterialNode<BarMaterial>, &mut Visibility)>,
    mut readings: Query<(&mut Text, &mut TextColor), With<Reading>>,
) {
    let display = if gauges.shown {
        Display::Flex
    } else {
        Display::None
    };
    for mut node in &mut clusters {
        if node.display != display {
            node.display = display;
        }
    }
    if !gauges.shown {
        return;
    }
    // From 0 to 1 and back, for what pulses.
    let pulse = 0.5 - 0.5 * (time.elapsed_secs() * PULSE * TAU).cos();
    let (drift, charge, pays) = gauges.drift;
    let (drift_color, paying, reading) = drift_look(drift, pulse);
    let (turbo, firing) = gauges.turbo;
    let (thrust, active, burning) = gauges.thrust;

    for (gauge, handle, mut visibility) in &mut bars {
        let Some(current) = materials.get(&handle.0).map(|material| material.bar) else {
            continue;
        };
        // How much of it is lit, in what color; and how bright it burns, how white its tip is and
        // how strongly it glows.
        let (share, color, (bright, tip, glow)) = match gauge {
            Gauge::Drift => {
                let light = if paying {
                    (1.15, 0.9, 0.35)
                } else {
                    (0.7, 0.4, 0.0)
                };
                (charge, drift_color, light)
            }
            Gauge::Turbo => {
                let color = if firing { theme::TEXT } else { theme::MAGENTA };
                let light = if turbo >= 1.0 || firing {
                    (1.1, 0.0, 0.25)
                } else {
                    (0.6, 0.0, 0.0)
                };
                (turbo / TURBO_CHARGES, color, light)
            }
            Gauge::Thrust => {
                let color = if burning {
                    Color::from(Srgba::from(theme::NEON).mix(&Srgba::WHITE, 0.35))
                } else if thrust < THRUST_LOW && active {
                    theme::RED
                } else {
                    theme::NEON
                };
                (thrust, color, (1.0, if burning { 0.9 } else { 0.0 }, 0.2))
            }
        };
        // The tank only while it is not full (since v1.0.0-rc.54, the user's word "n'affiche que
        // quand elle n'est pas pleine").
        let shown = *gauge != Gauge::Thrust || burning || thrust < 0.999;
        visibility.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        let wanted = BarUniform {
            fill: Vec4::new(share.clamp(0.0, 1.0), bright, tip, glow),
            color: color_vec(color),
            // The cuts stay where they are between two drifts.
            cuts: if *gauge == Gauge::Drift && pays > 0.0 {
                drift_cuts(pays)
            } else {
                current.cuts
            },
            ..current
        };
        // Only a change marks the material for upload again.
        if wanted != current
            && let Some(mut material) = materials.get_mut(&handle.0)
        {
            material.bar = wanted;
        }
    }

    for (mut text, mut color) in &mut readings {
        if text.0 != reading {
            text.0.clone_from(&reading);
        }
        color.set_if_neq(TextColor(drift_color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The drift burns once it pays, says what it pays, and turns amber as a boost.
    #[test]
    fn a_drift_glows_once_it_pays() {
        assert!(!drift_look(Drift::Charging, 0.0).1);
        assert!(drift_look(Drift::Ready(0.4, 0), 0.0).1);
        assert_eq!(drift_look(Drift::Ready(0.4, 0), 0.0).2, "+0.4s");
        assert_ne!(
            drift_look(Drift::Ready(0.8, 1), 0.0).0,
            drift_look(Drift::Ready(1.3, 2), 0.0).0,
            "each tier its own color"
        );
        assert!(drift_look(Drift::Full(1.7), 0.0).2.starts_with("MAX"));
        assert_eq!(drift_look(Drift::Boost(1.0), 0.0).0, theme::AMBER);
        assert!(drift_look(Drift::Idle, 0.0).2.is_empty());
    }

    /// The speed, the three bars and the reading stand one under the other without touching, the
    /// drift widest and highest, and the cuts of its bar go up along it.
    #[test]
    fn the_cluster_is_stacked() {
        for phone in [false, true] {
            let sizes = sizes(phone);
            let bars = sizes.bars();
            for pair in bars.windows(2) {
                assert!(pair[1].1 >= pair[0].1 + pair[0].2.y + 3.0);
                assert!(pair[0].2.x >= pair[1].2.x && pair[0].2.y > pair[1].2.y);
            }
            assert!(sizes.reading() > bars[2].1 + bars[2].2.y);
            let (_, top) = speed_place(phone, 40.0);
            assert_eq!(top + 40.0, bars[0].1);
        }
        let cuts = drift_cuts(0.1);
        assert!(0.0 < cuts.x && cuts.x < cuts.y && cuts.y < cuts.z && cuts.z < 1.0);
    }
}
