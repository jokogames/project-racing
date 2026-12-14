//! Lamps along the walls: a slim post outside each wall every [`SPACING`] meters, its arm reaching
//! over the wall's top and ending in a bar of light in the neon of its zone (see `palette.rs`).
//!
//! Added in v1.0.0-rc.51, at the user's word "Repense les décors et fait vraiment fourni, avec plus
//! de lumières, de couleurs": the road had no light of its own but its walls' stripes, so a stretch
//! between two props was a dark corridor. Worked out from the road alone, every circuit has them.

use bevy::prelude::*;
use project_racing_sim::track::Track;

use super::{WALL_THICKNESS, beside};
use crate::geometry::{Frame, Geometry};
use crate::palette::zone_neon;
use crate::world;

/// A lamp every this many meters along each wall, the two walls' lamps staggered by half of it.
const SPACING: f32 = 32.0;
/// How high a lamp's arm stands over the wall's foot, how far out past the wall's outer face its
/// post stands, and how far over the wall toward the road its arm reaches, in meters.
const LAMP_HEIGHT: f32 = 6.5;
const POST_OUT: f32 = 0.5;
const ARM_IN: f32 = 0.6;
/// How thick the post is, and the light at the arm's end: its length along the road and thickness.
const POST: f32 = 0.22;
const LIGHT_LENGTH: f32 = 4.0;
const LIGHT: f32 = 0.5;
/// The post's dark gray, the walls'.
const POST_COLOR: Color = Color::srgb(0.14, 0.14, 0.17);

/// Builds every lamp of `track`: posts and arms in `lit`, their lights in `neon`.
pub(super) fn lamps(lit: &mut Geometry, neon: &mut Geometry, track: &Track) {
    let length = track.length();
    let world_frame = Frame::new(Vec3::ZERO, Vec3::X, Vec3::Z);
    for side in [1.0_f32, -1.0] {
        let first = if side > 0.0 { SPACING / 2.0 } else { SPACING };
        let mut distance = first;
        while distance < length - SPACING / 2.0 {
            let at = distance;
            distance += SPACING;
            if track.in_gap(at) || track.breached(at, side) {
                continue;
            }
            let point = track.point_at(at);
            let edge = side * point.half_width;
            let base = track.height_beside(&point, edge);
            let foot = world::position(
                beside(point, side * (point.half_width + WALL_THICKNESS + POST_OUT)),
                base - 0.5,
            );
            let top = foot + Vec3::Y * (LAMP_HEIGHT + 0.5);
            let tip = world::position(beside(point, side * (point.half_width - ARM_IN)), base)
                + Vec3::Y * LAMP_HEIGHT;
            lit.bar(&world_frame, foot, top, POST, POST_COLOR);
            lit.bar(&world_frame, top, tip, POST, POST_COLOR);
            let along = world::direction(point.direction) * (LIGHT_LENGTH / 2.0);
            let color = zone_neon(track, at);
            neon.bar(&world_frame, tip - along, tip + along, LIGHT, color);
        }
    }
}

