//! The scenery the editor places (since v1.0.0-rc.56, the user's word: "On pioche des bouts de
//! décors ou de route préfaits qu'on peut configurer"): what the library offers, every number a
//! prop has as the inspector steps it, and where a prop stands in the world, to pick and mark it.

use bevy::prelude::*;
use project_racing_sim::track::Track;
use project_racing_sim::track::scenery::{Prop, Side};

use crate::track::WALL_THICKNESS;
use crate::world;

/// A kind of scenery ready to place, at its usual size: what the library offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecorPrefab {
    Tower,
    District,
    Facade,
    Grove,
    Crystals,
    Cliff,
    Grandstand,
    Billboard,
    Pylon,
    Chevrons,
    Monolith,
    Gantry,
    Tunnel,
    Ring,
}

impl DecorPrefab {
    pub const ALL: [DecorPrefab; 14] = [
        Self::Tower,
        Self::District,
        Self::Facade,
        Self::Grove,
        Self::Crystals,
        Self::Cliff,
        Self::Grandstand,
        Self::Billboard,
        Self::Pylon,
        Self::Chevrons,
        Self::Monolith,
        Self::Gantry,
        Self::Tunnel,
        Self::Ring,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Tower => "TOWER",
            Self::District => "CITY BLOCK",
            Self::Facade => "FACADE",
            Self::Grove => "GROVE",
            Self::Crystals => "CRYSTALS",
            Self::Cliff => "CLIFF",
            Self::Grandstand => "GRANDSTAND",
            Self::Billboard => "BILLBOARD",
            Self::Pylon => "PYLON",
            Self::Chevrons => "CHEVRONS",
            Self::Monolith => "MONOLITH",
            Self::Gantry => "GANTRY",
            Self::Tunnel => "TUNNEL",
            Self::Ring => "RING",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Tower => "one lit building",
            Self::District => "towers fill the ground",
            Self::Facade => "a wall of floors",
            Self::Grove => "a wood of light",
            Self::Crystals => "glowing shards",
            Self::Cliff => "a wall of rock",
            Self::Grandstand => "rows of seats",
            Self::Billboard => "a panel on posts",
            Self::Pylon => "a mast ringed in neon",
            Self::Chevrons => "arrows into the bend",
            Self::Monolith => "a slab far out",
            Self::Gantry => "an arch over the road",
            Self::Tunnel => "a roof over the road",
            Self::Ring => "a hoop to thread",
        }
    }

    /// The prop at `at` meters along the lap on `side`, at its usual size.
    pub fn place(self, at: f32, side: Side) -> Prop {
        match self {
            Self::Tower => Prop::Tower {
                at,
                side,
                offset: 10.0,
                height: 50.0,
                width: 18.0,
                depth: 18.0,
            },
            Self::District => Prop::Skyline {
                at,
                side,
                offset: 12.0,
                length: 160.0,
                depth: 80.0,
                height: 60.0,
            },
            Self::Facade => Prop::Facade {
                at,
                side,
                offset: 6.0,
                length: 80.0,
                height: 24.0,
                depth: 12.0,
            },
            Self::Grove => Prop::Grove {
                at,
                side,
                offset: 6.0,
                length: 100.0,
                depth: 40.0,
                height: 20.0,
            },
            Self::Crystals => Prop::Crystals {
                at,
                side,
                offset: 10.0,
                height: 26.0,
                spread: 30.0,
            },
            Self::Cliff => Prop::Cliff {
                at,
                side,
                offset: 4.0,
                length: 120.0,
                height: 30.0,
                depth: 20.0,
            },
            Self::Grandstand => Prop::Grandstand {
                at,
                side,
                offset: 5.0,
                length: 40.0,
                rows: 6,
            },
            Self::Billboard => Prop::Billboard {
                at,
                side,
                offset: 4.0,
                width: 10.0,
                height: 5.0,
            },
            Self::Pylon => Prop::Pylon {
                at,
                side,
                offset: 3.0,
                height: 16.0,
            },
            Self::Chevrons => Prop::Chevrons {
                at,
                side,
                offset: 1.5,
                count: 3,
            },
            Self::Monolith => Prop::Monolith {
                at,
                side,
                offset: 70.0,
                height: 32.0,
                width: 8.0,
            },
            Self::Gantry => Prop::Gantry {
                at,
                clearance: 7.0,
                depth: 2.0,
            },
            Self::Tunnel => Prop::Tunnel {
                at,
                length: 60.0,
                clearance: 9.0,
            },
            Self::Ring => Prop::Ring {
                at,
                clearance: 8.0,
                tilt: 0.0,
            },
        }
    }

    /// The prefab a prop is, for its name in the inspector.
    pub fn of(prop: &Prop) -> Self {
        match prop {
            Prop::Tower { .. } => Self::Tower,
            Prop::Skyline { .. } => Self::District,
            Prop::Facade { .. } => Self::Facade,
            Prop::Grove { .. } => Self::Grove,
            Prop::Crystals { .. } => Self::Crystals,
            Prop::Cliff { .. } => Self::Cliff,
            Prop::Grandstand { .. } => Self::Grandstand,
            Prop::Billboard { .. } => Self::Billboard,
            Prop::Pylon { .. } => Self::Pylon,
            Prop::Chevrons { .. } => Self::Chevrons,
            Prop::Monolith { .. } => Self::Monolith,
            Prop::Gantry { .. } => Self::Gantry,
            Prop::Tunnel { .. } => Self::Tunnel,
            Prop::Ring { .. } => Self::Ring,
        }
    }
}

/// A number of a prop the inspector shows and steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropField {
    At,
    Offset,
    Height,
    Width,
    Depth,
    Length,
    Clearance,
    Tilt,
    Spread,
    Rows,
    Count,
}

impl PropField {
    pub fn name(self) -> &'static str {
        match self {
            Self::At => "ALONG",
            Self::Offset => "OUT",
            Self::Height => "HEIGHT",
            Self::Width => "WIDTH",
            Self::Depth => "DEPTH",
            Self::Length => "LENGTH",
            Self::Clearance => "CLEARANCE",
            Self::Tilt => "TILT",
            Self::Spread => "SPREAD",
            Self::Rows => "ROWS",
            Self::Count => "ARROWS",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Self::Tilt => "°",
            Self::Rows | Self::Count => "",
            _ => " m",
        }
    }

    /// One step, and the lowest and highest it goes: within what the server accepts.
    pub fn bounds(self) -> (f32, f32, f32) {
        match self {
            Self::At => (5.0, 0.0, f32::MAX),
            Self::Offset => (1.0, 0.0, 500.0),
            Self::Height | Self::Width | Self::Depth | Self::Length | Self::Spread => {
                (2.0, 2.0, 250.0)
            }
            Self::Clearance => (1.0, 7.0, 60.0),
            Self::Tilt => (5.0, -45.0, 45.0),
            Self::Rows => (1.0, 1.0, 24.0),
            Self::Count => (1.0, 1.0, 8.0),
        }
    }
}

/// Where a number of a prop is, whatever its kind.
enum Slot<'a> {
    Real(&'a mut f32),
    Whole(&'a mut u8),
}

/// Every number of `prop`, in the order the inspector shows them.
fn slots(prop: &mut Prop) -> Vec<(PropField, Slot<'_>)> {
    use PropField as F;
    use Slot::{Real as R, Whole as W};
    match prop {
        Prop::Gantry {
            at,
            clearance,
            depth,
        } => vec![
            (F::At, R(at)),
            (F::Clearance, R(clearance)),
            (F::Depth, R(depth)),
        ],
        Prop::Pylon {
            at, offset, height, ..
        } => vec![
            (F::At, R(at)),
            (F::Offset, R(offset)),
            (F::Height, R(height)),
        ],
        Prop::Grandstand {
            at,
            offset,
            length,
            rows,
            ..
        } => vec![
            (F::At, R(at)),
            (F::Offset, R(offset)),
            (F::Length, R(length)),
            (F::Rows, W(rows)),
        ],
        Prop::Billboard {
            at,
            offset,
            width,
            height,
            ..
        } => vec![
            (F::At, R(at)),
            (F::Offset, R(offset)),
            (F::Width, R(width)),
            (F::Height, R(height)),
        ],
        Prop::Chevrons {
            at, offset, count, ..
        } => vec![(F::At, R(at)), (F::Offset, R(offset)), (F::Count, W(count))],
        Prop::Monolith {
            at,
            offset,
            height,
            width,
            ..
        } => vec![
            (F::At, R(at)),
            (F::Offset, R(offset)),
            (F::Height, R(height)),
            (F::Width, R(width)),
        ],
        Prop::Tower {
            at,
            offset,
            height,
            width,
            depth,
            ..
        } => vec![
            (F::At, R(at)),
            (F::Offset, R(offset)),
            (F::Height, R(height)),
            (F::Width, R(width)),
            (F::Depth, R(depth)),
        ],
        Prop::Skyline {
            at,
            offset,
            length,
            depth,
            height,
            ..
        }
        | Prop::Grove {
            at,
            offset,
            length,
            depth,
            height,
            ..
        } => vec![
            (F::At, R(at)),
            (F::Offset, R(offset)),
            (F::Length, R(length)),
            (F::Depth, R(depth)),
            (F::Height, R(height)),
        ],
        Prop::Facade {
            at,
            offset,
            length,
            height,
            depth,
            ..
        }
        | Prop::Cliff {
            at,
            offset,
            length,
            height,
            depth,
            ..
        } => vec![
            (F::At, R(at)),
            (F::Offset, R(offset)),
            (F::Length, R(length)),
            (F::Height, R(height)),
            (F::Depth, R(depth)),
        ],
        Prop::Tunnel {
            at,
            length,
            clearance,
        } => vec![
            (F::At, R(at)),
            (F::Length, R(length)),
            (F::Clearance, R(clearance)),
        ],
        Prop::Ring {
            at,
            clearance,
            tilt,
        } => vec![
            (F::At, R(at)),
            (F::Clearance, R(clearance)),
            (F::Tilt, R(tilt)),
        ],
        Prop::Crystals {
            at,
            offset,
            height,
            spread,
            ..
        } => vec![
            (F::At, R(at)),
            (F::Offset, R(offset)),
            (F::Height, R(height)),
            (F::Spread, R(spread)),
        ],
    }
}

/// The numbers of `prop` and their values, in the order the inspector shows them.
pub fn fields(prop: &Prop) -> Vec<(PropField, f32)> {
    let mut copy = prop.clone();
    slots(&mut copy)
        .into_iter()
        .map(|(field, slot)| {
            let value = match slot {
                Slot::Real(value) => *value,
                Slot::Whole(value) => f32::from(*value),
            };
            (field, value)
        })
        .collect()
}

/// Sets `field` of `prop` to `value`, kept within its bounds and, for the distance along the lap,
/// within `length`.
pub fn set(prop: &mut Prop, field: PropField, value: f32, length: f32) {
    let (_, low, high) = field.bounds();
    let high = if field == PropField::At { length } else { high };
    let value = value.clamp(low, high);
    // A tunnel's roof stands higher than a gantry's or a ring's least clearance.
    for (slot_field, slot) in slots(prop) {
        if slot_field == field {
            match slot {
                Slot::Real(slot) => *slot = value,
                Slot::Whole(slot) => *slot = value.round() as u8,
            }
        }
    }
}

/// Steps `field` of `prop` by `steps` of its step.
pub fn step(prop: &mut Prop, field: PropField, steps: f32, length: f32) {
    let current = fields(prop)
        .into_iter()
        .find(|(found, _)| *found == field)
        .map_or(0.0, |(_, value)| value);
    let (step, ..) = field.bounds();
    set(prop, field, current + step * steps, length);
}

/// Moves `prop` to `at` meters along the lap.
pub fn set_at(prop: &mut Prop, at: f32) {
    set(prop, PropField::At, at, f32::MAX);
}

/// Turns `prop` to the other side of the road, if it stands on one.
pub fn flip_side(prop: &mut Prop) {
    let side = match prop {
        Prop::Pylon { side, .. }
        | Prop::Grandstand { side, .. }
        | Prop::Billboard { side, .. }
        | Prop::Chevrons { side, .. }
        | Prop::Monolith { side, .. }
        | Prop::Tower { side, .. }
        | Prop::Skyline { side, .. }
        | Prop::Facade { side, .. }
        | Prop::Grove { side, .. }
        | Prop::Crystals { side, .. }
        | Prop::Cliff { side, .. } => side,
        Prop::Gantry { .. } | Prop::Tunnel { .. } | Prop::Ring { .. } => return,
    };
    *side = match side {
        Side::Left => Side::Right,
        Side::Right => Side::Left,
    };
}

/// Sets which side `prop` stands on, if it stands on one.
pub fn set_side(prop: &mut Prop, wanted: Side) {
    if prop.side().is_some_and(|side| side != wanted) {
        flip_side(prop);
    }
}

/// Sets how far out from the wall `prop` stands, if it stands beside the road.
pub fn set_offset(prop: &mut Prop, offset: f32) {
    set(prop, PropField::Offset, offset, f32::MAX);
}

/// How tall `prop` is, 0 for what has no height of its own.
pub fn height(prop: &Prop) -> f32 {
    fields(prop)
        .into_iter()
        .find(|(field, _)| *field == PropField::Height)
        .map_or(0.0, |(_, value)| value)
}

/// Where `prop` stands in the world, on the road's level: the middle of its ground beside the road,
/// or the road's middle for what spans it. What the editor picks it by and marks.
pub fn anchor(track: &Track, prop: &Prop) -> Vec3 {
    let at = prop.at().clamp(0.0, track.length());
    let point = track.point_at(at);
    let Some(side) = prop.side() else {
        return world::position(point.position, point.height);
    };
    let half = track.half_width_at(at);
    let offset = prop.offset().unwrap_or(0.0);
    // Out to the middle of what it stands on: a few meters for a mast, half its depth for a block.
    let depth = match *prop {
        Prop::Tower { depth, .. }
        | Prop::Skyline { depth, .. }
        | Prop::Facade { depth, .. }
        | Prop::Grove { depth, .. }
        | Prop::Cliff { depth, .. } => depth,
        Prop::Crystals { spread, .. } => spread,
        Prop::Grandstand { rows, .. } => f32::from(rows) * 1.7,
        _ => 2.0,
    };
    let across = half + WALL_THICKNESS + offset + depth / 2.0;
    let normal = point.direction.perp();
    let plane = point.position + normal * across * side.sign();
    world::position(plane, track.height_beside(&point, side.sign() * half))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every prefab places a prop the server accepts, and every number the inspector steps stays
    /// one it accepts too.
    #[test]
    fn every_decor_places_and_steps_within_bounds() {
        for prefab in DecorPrefab::ALL {
            let mut prop = prefab.place(100.0, Side::Left);
            assert_eq!(DecorPrefab::of(&prop), prefab);
            prop.validate(1000.0).expect("placed as the server accepts");
            for (field, _) in fields(&prop) {
                step(&mut prop, field, 1000.0, 1000.0);
                prop.validate(1000.0)
                    .unwrap_or_else(|why| panic!("{prefab:?} {field:?} up: {why}"));
                step(&mut prop, field, -1000.0, 1000.0);
                prop.validate(1000.0)
                    .unwrap_or_else(|why| panic!("{prefab:?} {field:?} down: {why}"));
            }
            flip_side(&mut prop);
            if prop.side().is_some() {
                assert_eq!(prop.side(), Some(Side::Right), "{prefab:?}");
            }
        }
    }
}
