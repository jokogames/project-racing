//! The Android app's native library: the game, started by the activity (docs/android.md).

#[cfg(target_os = "android")]
#[bevy::prelude::bevy_main]
fn main() {
    project_racing_client::main();
}
