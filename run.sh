#!/usr/bin/env bash
# Builds Project Racing, starts the server in the background and runs the client against it, then stops
# the server when the client closes: run.ps1 for Linux and macOS. Anything this script does not
# recognise goes to the client, so every client option works here (`--help` lists them).
#
#   ./run.sh                                               build, then play
#   ./run.sh --skip-build                                  play what is already built
#   ./run.sh --release                                     the same in release (run-release.sh)
#   ./run.sh --guest --lobby Test --min-players 1          straight into a race, alone
#   ./run.sh --clients 2 --guest --lobby Test              two players on one machine
#   ./run.sh --autopilot-drift --track hippodrome          let it drive the circuit
#
# The server log goes to target/server.log, and anything it writes to standard error to
# target/server.err.log. A server already listening is left alone and reused.
set -euo pipefail
cd "$(dirname "$0")"

skip_build=false
release=false
clients=1
client_args=()
while (($#)); do
    case "$1" in
        --skip-build) skip_build=true ;;
        --release) release=true ;;
        --clients) shift; clients="$1" ;;
        *) client_args+=("$1") ;;
    esac
    shift
done

port=8080
# The client plays on the deployed server unless told otherwise: here it is told to play on the
# server this script starts, unless the caller names another.
if [[ " ${client_args[*]-} " != *" --server "* ]]; then
    client_args=(--server 127.0.0.1 "${client_args[@]}")
fi
log=target/server.log
err_log=target/server.err.log
profile=debug
$release && profile=release
server_exe="target/$profile/project-racing-server"
client_exe="target/$profile/project-racing-client"

say() { printf '\033[36m==> %s\033[0m\n' "$*"; }

listening() {
    if command -v ss >/dev/null; then
        [[ -n "$(ss -Hltn "sport = :$port" 2>/dev/null)" ]]
    else
        (exec 3<>"/dev/tcp/127.0.0.1/$port") 2>/dev/null
    fi
}

# Debug: the dev profile optimizes every dependency, so Bevy runs at full speed, and only our own
# code is lightly optimized, which keeps it quick to rebuild. --release builds the release profile
# instead, every crate fully optimized, in target/release. The whole workspace at once, since naming
# a single crate changes the unified features and recompiles Bevy (see CLAUDE.md).
if ! $skip_build; then
    say "building the workspace ($profile)"
    if $release; then cargo build --workspace --release; else cargo build --workspace; fi
fi
for exe in "$server_exe" "$client_exe"; do
    [[ -x "$exe" ]] || { echo "$exe is missing: run without --skip-build" >&2; exit 1; }
done

server_pid=
extra_pids=()
cleanup() {
    for pid in "${extra_pids[@]-}"; do
        [[ -n "$pid" ]] && kill "$pid" 2>/dev/null || true
    done
    if [[ -n "$server_pid" ]] && kill -0 "$server_pid" 2>/dev/null; then
        say "stopping the server"
        kill "$server_pid" 2>/dev/null || true
        wait "$server_pid" 2>/dev/null || true
    fi
    if [[ -s "$err_log" ]]; then
        printf '\033[33mwarning: the server wrote to standard error, see %s\033[0m\n' "$err_log" >&2
    fi
}
trap cleanup EXIT
trap 'exit 130' INT TERM

if listening; then
    printf '\033[33m==> a server is already listening on %s, using it\033[0m\n' "$port"
else
    say "starting the server, logging to $log"
    : >"$err_log"
    "$server_exe" >"$log" 2>"$err_log" &
    server_pid=$!
    # Wait for it to listen: a client started too early just shows a failed connection.
    deadline=$((SECONDS + 20))
    until listening; do
        kill -0 "$server_pid" 2>/dev/null || { echo "the server stopped at once, see $log" >&2; exit 1; }
        ((SECONDS < deadline)) || { echo "the server never listened on $port, see $log" >&2; exit 1; }
        sleep 0.15
    done
fi

# Every client past the first gets an identity of its own, or the server refuses the second
# connection: a player is their key (see docs/protocol.md).
for ((n = 2; n <= clients; n++)); do
    say "starting client $n"
    "$client_exe" --identity "target/identity-$n" "${client_args[@]}" &
    extra_pids+=($!)
done

say "running the client"
"$client_exe" "${client_args[@]}"
