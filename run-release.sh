#!/usr/bin/env bash
# Runs Project Racing as run.sh does, built in release: every crate fully optimized, as players get it,
# for measuring frame times or playing at full speed: run-release.ps1 for Linux and macOS. The
# release build lives in target/release, apart from the debug one, and takes about as long as the
# first debug build the first time; after that it rebuilds only what changed. Every option of
# run.sh and of the client works here.
#
#   ./run-release.sh                                        build in release, then play
#   ./run-release.sh --skip-build                           play the release build already made
#   ./run-release.sh --guest --lobby Test --min-players 1   straight into a race, alone
exec "$(dirname "$0")/run.sh" --release "$@"
