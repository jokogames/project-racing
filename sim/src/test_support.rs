//! Fixtures for the simulation tests.

use super::car::CarTuning;
use super::track::{Elevation, Segment, TrackDescription};

/// A counter-clockwise oval of width 16 m. The start line is in the middle of a straight, so
/// `straight` is split around it.
pub fn oval(straight: f32, radius: f32, transition: f32) -> TrackDescription {
    banked_oval(straight, radius, transition, 0.0)
}

/// [`oval`] with turns banked by `banking` degrees.
pub fn banked_oval(straight: f32, radius: f32, transition: f32, banking: f32) -> TrackDescription {
    oval_of_width(16.0, straight, radius, transition, banking)
}

/// An oval 300 m wide with 4 km straights: a car can accelerate, drift and circle around the start
/// line without ever meeting a wall.
pub fn open_track() -> TrackDescription {
    oval_of_width(300.0, 4000.0, 200.0, 0.0, 0.0)
}

fn oval_of_width(
    width: f32,
    straight: f32,
    radius: f32,
    transition: f32,
    banking: f32,
) -> TrackDescription {
    let turn = Segment::Turn {
        angle: 180.0,
        radius,
        transition,
        banking,
    };
    TrackDescription {
        name: "Test oval".into(),
        width,
        segments: vec![
            Segment::Straight {
                length: straight / 2.0,
            },
            turn,
            Segment::Straight { length: straight },
            turn,
            Segment::Straight {
                length: straight / 2.0,
            },
        ],
        elevation: Vec::new(),
        widths: Vec::new(),
        narrows: Vec::new(),
        scenery: Vec::new(),
        pads: Vec::new(),
        gaps: Vec::new(),
        checkpoints: Vec::new(),
        breaches: Vec::new(),
        theme: Default::default(),
    }
}

pub fn tuning() -> CarTuning {
    CarTuning {
        top_speed: 35.0,
        acceleration: 20.0,
        coasting: 4.0,
        overspeed_drag: 0.5,
        turn_radius_slow: 6.0,
        turn_radius_fast: 30.0,
        min_steering_speed: 4.0,
        steering_rate: 14.0,
        yaw_acceleration: 300.0,
        grip: 12.0,
        gravity: 9.81,
        downforce: 0.0,
        drift_entry_angle: 9.0,
        grip_swing_angle: 14.0,
        drift_angle: 55.0,
        drift_swing_acceleration: 450.0,
        drift_swing_rate: 110.0,
        drift_radius_tight: 14.0,
        drift_button_tighten: 0.7,
        drift_button_drag: 3.0,
        drift_button_drag_ramp: 2.0,
        drift_button_charge: 1.0,
        drift_button_angle: 1.0,
        drift_press_buffer: 0.15,
        drift_min_charge: 0.3,
        drift_boost_rate: 0.4,
        drift_max_boost: 1.0,
        pad_boost: 0.6,
        boost_top_speed: 48.0,
        boost_acceleration: 30.0,
        start_boost: 1.5,
        turbo_fill: 0.2,
        turbo_seconds: 2.0,
        turbo_top_speed: 56.0,
        turbo_acceleration: 45.0,
        jump_speed: 10.0,
        air_gravity: 50.0,
        thrust_delay: 0.15,
        thrust_acceleration: 95.0,
        thrust_ceiling: 8.0,
        thrust_seconds: 1.5,
        thrust_recharge: 1.0,
        thrust_kick: 6.0,
        thrust_damping: 3.0,
        air_grip: 2.5,
        air_steering: 0.5,
        dash_speed: 30.0,
        dash_time: 0.6,
        dash_reach: 16.0,
        dash_press: 0.6,
        dash_nudge: 0.04,
        dash_wait: 1.0,
        roll_time: 0.6,
        air_roll_steering: 1.0,
        air_roll_grip: 10.0,
        air_roll_dive: 30.0,
        air_roll_lift: 35.0,
        air_roll_tilt: 35.0,
        air_roll_nose: 18.0,
        dodge_speed: 10.0,
        dodge_top_speed: 70.0,
        landing_loss: 0.5,
        wheel_time: 0.25,
        drift_exit_share: 0.35,
        drift_kick_time: 0.3,
        // No pivot unless a test asks for one: the swing's own gathering is tested without it.
        drift_kick_swing: 0.0,
        drift_tap_yaw: 30.0,
        drift_tap_swing: 60.0,
        collision_radius: 1.2,
        wall_bounce: 0.2,
        wall_impact_friction: 0.5,
        wall_friction: 1.5,
        wall_alignment: 60.0,
    }
}

/// A circuit that crosses itself (since v1.0.0-rc10, docs/tracks.md#crossings): 300 m east, a
/// left turn of 225 degrees, and 400 m south-west, which runs across the first straight about
/// 155 m from the line and 680 m round the lap; then the shortest way back to the line. The
/// diagonal stands `raised` meters over the straight where they cross.
pub fn crossing(raised: f32) -> TrackDescription {
    let mut description = TrackDescription {
        name: "Crossing".into(),
        segments: vec![
            Segment::Straight { length: 300.0 },
            Segment::Turn {
                angle: 225.0,
                radius: 60.0,
                transition: 0.0,
                banking: 0.0,
            },
            Segment::Straight { length: 400.0 },
        ],
        ..oval(100.0, 40.0, 0.0)
    };
    let closing = crate::track::editing::closing(&description, 60.0).expect("it closes");
    description.segments.extend(closing);
    description.elevation = vec![
        Elevation {
            at: 0.0,
            height: 0.0,
        },
        Elevation {
            at: 220.0,
            height: 0.0,
        },
        Elevation {
            at: 560.0,
            height: raised,
        },
        Elevation {
            at: 800.0,
            height: raised,
        },
        Elevation {
            at: 1150.0,
            height: 0.0,
        },
    ];
    description
}
