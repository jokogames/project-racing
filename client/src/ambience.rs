//! The light of the place the camera is in: the night of the city and the menus, or the bright test
//! hall of a circuit whose theme is `Theme::Lab` (since v1.0.0-rc.59).
//!
//! Tone mapping is off, so a surface's color is its own times the light on it, and past 1 it burns
//! out: the night lights dark surfaces hard, the hall lights pale ones softly, and only what is
//! brighter than white glows there.

use bevy::light::GlobalAmbientLight;
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use project_racing_sim::track::Theme;

use crate::camera::{self, CameraPlaced, MainCamera};
use crate::sky::Sky;
use crate::track::CurrentTheme;

/// The air of the hall, and how fast it closes in: a straight is seen down most of a kilometer, and
/// fades out before the camera stops drawing, at a kilometer.
const AIR: Color = Color::srgb(0.82, 0.845, 0.87);
const AIR_DENSITY: f32 = 0.0019;
const LAMPS: Color = Color::srgb(1.0, 0.985, 0.96);
const LAMPS_ILLUMINANCE: f32 = 1200.0;
const HALL_AMBIENT: Color = Color::srgb(0.9, 0.95, 1.0);
const HALL_BRIGHTNESS: f32 = 1100.0;
/// Only neon and lights pass it: the hall's white must not glow.
const HALL_BLOOM_THRESHOLD: f32 = 1.15;
/// Over this height the camera is at the results' stage, in the night whatever the circuit.
const STAGE_FROM: f32 = 2000.0;

pub struct AmbiencePlugin;

impl Plugin for AmbiencePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            light_the_place
                .after(CameraPlaced)
                .before(bevy::transform::TransformSystems::Propagate),
        );
    }
}

type Seen = (
    &'static Transform,
    Option<&'static mut DistanceFog>,
    Option<&'static mut Bloom>,
);

#[allow(clippy::too_many_arguments)]
fn light_the_place(
    theme: Option<Res<CurrentTheme>>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut clear: ResMut<ClearColor>,
    mut lights: Query<&mut DirectionalLight>,
    mut cameras: Query<Seen, With<MainCamera>>,
    mut skies: Query<&mut Visibility, With<Sky>>,
    mut was: Local<bool>,
) {
    let Ok((camera, fog, bloom)) = cameras.single_mut() else {
        return;
    };
    let hall =
        theme.is_some_and(|theme| theme.0 == Theme::Lab) && camera.translation.y < STAGE_FROM;
    // The quality settings put a fresh bloom on the camera now and then: looked at every frame.
    if let Some(mut bloom) = bloom {
        let threshold = if hall {
            HALL_BLOOM_THRESHOLD
        } else {
            camera::BLOOM.prefilter.threshold
        };
        if bloom.prefilter.threshold != threshold {
            bloom.prefilter.threshold = threshold;
        }
    }
    // So is the sky, built again when the graphics level changes.
    let sky_seen = if hall {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for mut sky in &mut skies {
        sky.set_if_neq(sky_seen);
    }
    if *was == hall {
        return;
    }
    *was = hall;
    let night = GlobalAmbientLight::default().brightness;
    (ambient.color, ambient.brightness) = if hall {
        (HALL_AMBIENT, HALL_BRIGHTNESS)
    } else {
        (camera::NIGHT_AMBIENT, night)
    };
    clear.0 = if hall { AIR } else { crate::BACKGROUND };
    for mut light in &mut lights {
        (light.color, light.illuminance) = if hall {
            (LAMPS, LAMPS_ILLUMINANCE)
        } else {
            (camera::MOONLIGHT, DirectionalLight::default().illuminance)
        };
    }
    // Left for the menus, the hall's fog has already made way for theirs, which is not touched.
    if let Some(mut fog) = fog
        && (hall || fog.color == AIR)
    {
        let (color, density) = if hall {
            (AIR, AIR_DENSITY)
        } else {
            (camera::HAZE, camera::HAZE_DENSITY)
        };
        fog.color = color;
        fog.falloff = FogFalloff::ExponentialSquared { density };
    }
}
