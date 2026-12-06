// A downloaded build is a game, not a command: on Windows it opens no console window beside its
// own. Debug builds keep theirs, which is where the logs of a run from the terminal go.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

//! The program: the game is the library (`lib.rs`), so that the Android app's native library
//! (`android/`) can start the very same one.

fn main() {
    project_racing_client::main();
}
