mod ambience;
mod bindings;
mod burst;
mod camera;
#[cfg(not(target_arch = "wasm32"))]
mod capture;
mod car_model;
mod city;
mod controls;
mod dice;
mod display;
mod drift_sparks;
mod editor;
mod geometry;
mod i18n;
mod latency;
mod lobby;
mod net;
mod nickname;
mod palette;
mod prediction;
mod preferences;
mod quality;
mod race;
mod reconnect;
#[cfg(not(target_arch = "wasm32"))]
mod record;
mod scenery;
mod screen;
mod settings;
mod skid_marks;
mod sky;
mod sound;
mod spectator;
mod track;
mod turbo_fx;
mod ui;
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
mod update;
mod warm_up;
mod weight;
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
mod window_icon;
mod world;

use bevy::prelude::*;

/// Behind everything: the track floats in the dark.
const BACKGROUND: Color = Color::BLACK;

/// How often the app updates. Continuous on the web, where Bevy paces a continuous app with the
/// browser's animation frames; the default elsewhere, where an unfocused window can slow down
/// without harm since the connection lives on a thread of its own.
fn web_frame_pacing() -> bevy::winit::WinitSettings {
    if cfg!(target_arch = "wasm32") {
        bevy::winit::WinitSettings::continuous()
    } else {
        bevy::winit::WinitSettings::default()
    }
}

/// The game: the desktop program's `main` (`main.rs`), the web module's, and on Android the one the
/// app's native library calls once the activity has started (`android/`, docs/android.md).
pub fn main() {
    // The installer's and the updater's own runs end here; an update downloaded last time goes in.
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    update::on_launch();
    let settings = settings::read();
    // Before anything is drawn: every text is chosen in this language.
    i18n::init(settings.lang.as_deref());

    let mut window = Window {
        title: "Project Racing".into(),
        // On the web, fill the page. No effect on native.
        fit_canvas_to_parent: true,
        ..default()
    };
    // A window the shape of a phone's screen, to look at the touch interface on a desktop. The
    // scale factor goes with it, so the size asked for is the size the interface is laid out in.
    if let Some((width, height)) = settings.window_size {
        window.resolution =
            bevy::window::WindowResolution::new(width, height).with_scale_factor_override(1.0);
    }
    // An unattended capture or recording opens out of sight and without the focus, so it never
    // pops up over whatever the user is doing, a game of their own included (since v0.1.17, the
    // user's word on 2026-11-23). It is not minimized: a minimized window draws nothing.
    #[cfg(not(target_arch = "wasm32"))]
    if settings.capture.is_some() || settings.record.is_some() {
        window.focused = false;
        window.position = bevy::window::WindowPosition::At(IVec2::new(-20_000, -20_000));
    }

    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(window),
                ..default()
            })
            // Quiet, and quiet means quiet: with the game running well, a browser console opened
            // on it shows nothing at all. `--log info`, or `?log=info` on the web, brings back
            // what the game has to say.
            //
            // The rendering crates are held at error whatever the level is, because their
            // warnings are about the machine and not about this game. On WebGL2 they are
            // guaranteed and they are four: order-independent transparency, background motion
            // vectors, screen space ambient occlusion and the atmosphere, each announcing it
            // cannot load. The game uses none of them, so the only thing a player could do with
            // those lines is mistake them for something being wrong.
            .set(bevy::log::LogPlugin {
                level: settings.log,
                filter: "wgpu=error,naga=error,bevy_core_pipeline=error,bevy_pbr=error".into(),
                ..default()
            }),
    )
    .insert_resource(ClearColor(BACKGROUND))
    // On the web, a frame on every animation frame, focused or not. Bevy's default slows an
    // unfocused window to a 60 Hz timer, and a frame that overruns that timer makes the next one
    // start at once: on a page that is a loop of back-to-back tasks, and the page's other tasks --
    // the WebSocket's among them -- barely get a turn. The canvas only counts as focused once it
    // has been clicked, so that was every page load: the Hello went out, the page never finished
    // handing it to the network, and the server gave up on the handshake. See docs/web.md.
    .insert_resource(web_frame_pacing())
    .insert_resource(settings.script)
    .insert_resource(ui::touch::Touchscreen(settings.touch))
    .insert_resource(latency::LatencyOverlay(settings.latency))
    .add_plugins(latency::PipelineWatchPlugin)
    .add_plugins((
        preferences::PreferencesPlugin {
            store: settings.identity.clone(),
        },
        net::NetPlugin {
            server: settings.server,
            identity: settings.identity,
        },
        screen::ScreenPlugin,
        display::DisplayPlugin {
            fixed: settings.window_size.is_some(),
        },
        lobby::LobbyPlugin,
        track::TrackPlugin,
        city::CityPlugin,
        race::RacePlugin,
        weight::WeightPlugin,
        controls::ControlsPlugin,
        latency::LatencyPlugin,
        camera::CameraPlugin,
        sky::SkyPlugin,
        ui::UiPlugin,
        sound::SoundPlugin {
            volume: settings.volume,
        },
    ))
    .add_plugins((
        reconnect::ReconnectPlugin,
        burst::BurstPlugin,
        quality::QualityPlugin,
        spectator::SpectatorPlugin,
        ui::safe_area::SafeAreaPlugin {
            fixed: settings.safe_area,
        },
    ));
    app.add_plugins(ambience::AmbiencePlugin);
    app.add_plugins(turbo_fx::TurboFxPlugin);
    app.add_plugins(drift_sparks::DriftSparksPlugin);
    app.add_plugins(warm_up::WarmUpPlugin);
    app.add_plugins(skid_marks::SkidMarksPlugin);
    app.add_plugins(editor::EditorPlugin);
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    app.add_plugins(window_icon::WindowIconPlugin);
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    app.add_plugins(update::UpdatePlugin);

    #[cfg(not(target_arch = "wasm32"))]
    if let Some((path, delay)) = settings.capture {
        app.add_plugins(capture::CapturePlugin {
            path,
            delay,
            results: settings.capture_results,
        });
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some((dir, fps, seconds)) = settings.record {
        app.add_plugins(record::RecordPlugin { dir, fps, seconds });
    }

    app.run();
}
