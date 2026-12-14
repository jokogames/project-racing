//! The colors of a circuit's neon, which change from one stretch of the lap to the next.
//!
//! Every circuit used to wear the one neon blue, walls, dashes and scenery alike. Since
//! v1.0.0-rc.51 (the user's word: "Repense les décors et fait vraiment fourni, avec plus de
//! lumières, de couleurs"), the lap is cut into zones at its checkpoints, and each zone wears a neon
//! of its own from [`NEONS`], fading into the next over [`BLEND`] meters: the walls, the dashes,
//! the light they throw on the road and every prop standing in the zone. A driver reads where they
//! are on the lap from its color, and no stretch looks like the one before.
//!
//! Nothing in the track file says it: the zones follow from the checkpoints the file already
//! places, so every circuit, the published ones included, takes its colors at once.

use std::cell::Cell;

use bevy::prelude::*;
use project_racing_sim::track::Track;

use crate::track::NEON_BLUE;

/// The neons the zones wear, in order from the start line: the road's blue first, then colors as
/// far from each other as the night allows.
pub const NEONS: [Color; 6] = [
    NEON_BLUE,
    Color::srgb(1.0, 0.18, 0.62),
    Color::srgb(0.1, 1.0, 0.72),
    Color::srgb(0.62, 0.28, 1.0),
    Color::srgb(1.0, 0.55, 0.08),
    Color::srgb(0.35, 1.0, 0.2),
];

/// How far, in meters, one zone's neon takes to fade into the next, centered on the checkpoint.
const BLEND: f32 = 90.0;

thread_local! {
    /// The neon of the zone the prop being built stands in (see [`with_zone`]).
    static ZONE: Cell<Color> = const { Cell::new(NEON_BLUE) };
}

/// The neon of the zone `distance` meters along `track`'s lap stands in.
pub fn zone_neon(track: &Track, distance: f32) -> Color {
    zone_color(track.gates(), track.length(), distance)
}

/// The neon at `distance` along a lap `length` meters round cut at `gates`.
fn zone_color(gates: &[f32], length: f32, distance: f32) -> Color {
    let bounds: Vec<f32> = gates
        .iter()
        .copied()
        .filter(|gate| *gate > 0.0 && *gate < length)
        .collect();
    if bounds.is_empty() || length <= 0.0 {
        return NEONS[0];
    }
    let distance = distance.rem_euclid(length);
    let zone = |distance: f32| {
        let distance = distance.rem_euclid(length);
        NEONS[bounds.iter().filter(|gate| **gate <= distance).count() % NEONS.len()]
    };
    // The nearest place where one zone gives way to another: a gate, or the line, where the last
    // zone meets the first.
    let nearest = bounds
        .iter()
        .copied()
        .chain([0.0, length])
        .map(|bound| distance - bound)
        .min_by(|a, b| a.abs().total_cmp(&b.abs()))
        .unwrap_or(f32::INFINITY);
    if nearest.abs() >= BLEND / 2.0 {
        return zone(distance);
    }
    let bound = distance - nearest;
    let before = zone(bound - 1.0).to_linear();
    let after = zone(bound + 1.0).to_linear();
    let t = (nearest + BLEND / 2.0) / BLEND;
    let t = t * t * (3.0 - 2.0 * t);
    Color::LinearRgba(before * (1.0 - t) + after * t)
}

/// Runs `build` with the zone neon of `distance` along `track` as the one [`zone`] gives.
pub fn with_zone<T>(track: &Track, distance: f32, build: impl FnOnce() -> T) -> T {
    let before = ZONE.with(|zone| zone.replace(zone_neon(track, distance)));
    let built = build();
    ZONE.with(|zone| zone.set(before));
    built
}

/// The neon of the zone the prop being built stands in: the road's blue outside [`with_zone`].
pub fn zone() -> Color {
    ZONE.with(Cell::get)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each stretch between gates wears its own neon, the first the road's blue, and they fade into
    /// each other at the gates rather than cutting.
    #[test]
    fn each_zone_wears_its_own_neon_and_fades_into_the_next() {
        let gates = [700.0, 1400.0];
        let at = |distance| zone_color(&gates, 2000.0, distance).to_linear();
        assert_eq!(at(300.0), NEONS[0].to_linear());
        assert_eq!(at(1000.0), NEONS[1].to_linear());
        assert_eq!(at(1700.0), NEONS[2].to_linear());
        let middle = at(700.0);
        assert_ne!(middle, NEONS[0].to_linear());
        assert_ne!(middle, NEONS[1].to_linear());
        // Across the line the last zone fades into the first too.
        assert_ne!(at(1995.0), NEONS[2].to_linear());
        assert_eq!(zone_color(&[], 900.0, 450.0), NEONS[0]);
    }
}
