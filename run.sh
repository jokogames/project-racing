#!/usr/bin/env bash
# Project Racing: builds and runs it, in release unless told otherwise. Windows: run.ps1.
#
#   ./run.sh                                        build, start a local server, play
#   ./run.sh --guest --lobby Test --min-players 1   straight into a race, alone
#   ./run.sh --clients 2 --guest --lobby Test       two players on one machine
#   ./run.sh --autopilot-drift --track hippodrome   let it drive the circuit
#   ./run.sh --online                               play on jokogames.com
#   ./run.sh --web                                  play in the browser
#   ./run.sh --test --jobs 1                        the tests, one at a time
#
# Options, the same in every Joko Games project:
#   --release       the release build (the default)
#   --debug         the debug build: quicker to rebuild
#   --test run the tests and stop (debug build unless --release is given); the rest of the
#                   line goes to cargo test: ./run.sh --test some_name
#   --check         run the checks of the CI, format and clippy, and stop
#   --build         build and stop
#   --skip-build    use what is already built
#   --server-only   only the server, in this terminal; the rest of the line goes to it
#   --online        the game alone, on the jokogames.com server
#   --clients N     N windows of the game at once
#   --web           the browser version, served on http://localhost:8000/
#   --no-open       with --web: do not open the browser
#   --game-help     the options of the program itself
#   --jobs N        build and test with N jobs at most, to spare the machine
#   --help          this text
#
# Anything else goes to the program.
# The server logs to target/server.log and target/server.err.log; one already listening is reused.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

release=true
profile_given=false
test=false
check=false
build_only=false
skip_build=false
server_only=false
online=false
clients=1
web=false
open=true
jobs=
rest=()

die() { echo "error: $*" >&2; exit 1; }
say() { printf '\033[36m==> %s\033[0m\n' "$*"; }
number() { [[ "${2-}" =~ ^[1-9][0-9]*$ ]] || die "$1 needs a number"; }

while (($#)); do
    case "$1" in
        --release) release=true; profile_given=true ;;
        --debug) release=false; profile_given=true ;;
        --test) test=true ;;
        --check) check=true ;;
        --build) build_only=true ;;
        --skip-build) skip_build=true ;;
        --server-only) server_only=true ;;
        --online) online=true ;;
        --clients) number "$@"; clients=$2; shift ;;
        --web) web=true ;;
        --no-open) open=false ;;
        --game-help) rest+=(--help) ;;
        --jobs) number "$@"; jobs=$2; shift ;;
        -h | --help) awk 'NR > 1 { if (!/^#/) exit; sub(/^# ?/, ""); print }' "$(basename "${BASH_SOURCE[0]}")"; exit 0 ;;
        *) rest+=("$1") ;;
    esac
    shift
done

if [[ -n "$jobs" ]]; then export CARGO_BUILD_JOBS=$jobs RUST_TEST_THREADS=$jobs; fi

run_cargo() { say "cargo $*"; cargo "$@"; }

started=()
cleanup() {
    for pid in ${started[@]+"${started[@]}"}; do
        kill "$pid" 2>/dev/null || true
    done
}
trap cleanup EXIT
trap 'exit 130' INT TERM

# bash's own /dev/tcp: no ss or nc needed.
listening() { (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null; }

wait_listening() { # pid, port, what
    local deadline=$((SECONDS + 20))
    until listening "$2"; do
        kill -0 "$1" 2>/dev/null || die "$3 stopped at once"
        ((SECONDS < deadline)) || die "$3 never listened on port $2"
        sleep 0.15
    done
}

# The game's own server, in the background until this script ends.
start_server() {
    if listening "$port"; then
        say "a server already listens on port $port, using it"
        return
    fi
    [[ -x "$server_exe" ]] || die "$server_exe is missing: run without --skip-build"
    say 'starting the server, logging to target/server.log'
    "$server_exe" >target/server.log 2>target/server.err.log &
    started+=($!)
    wait_listening $! "$port" 'the server (see target/server.log and target/server.err.log)'
}

# The odd expansions, here and below, keep bash 3 (macOS) quiet about empty arrays under set -u.
profile=debug
release_arg=()
if $release; then profile=release; release_arg=(--release); fi
exe=target/$profile/project-racing-client
server_exe=target/$profile/project-racing-server
port=8080

if $check || $test; then
    if $check; then
        run_cargo fmt --check
        run_cargo clippy --workspace --all-targets
    fi
    if $test; then
        if ! $profile_given; then release_arg=(); fi
        run_cargo test --workspace ${release_arg[@]+"${release_arg[@]}"} ${rest[@]+"${rest[@]}"}
    fi
    exit 0
fi

if $web; then
    web_profile=dev
    web_dir=debug
    if $release; then web_profile=web; web_dir=web; fi
    site=target/run-web
    if ! $skip_build; then
        # wasm-bindgen must be the exact version of the crate.
        version=$(grep -A1 '^name = "wasm-bindgen"' Cargo.lock | sed -n 's/^version = "\([^"]*\)".*/\1/p')
        installed=$(wasm-bindgen --version 2>/dev/null | awk '{print $2}' || true)
        [[ "$installed" == "$version" ]] ||
            die "wasm-bindgen $version is needed: cargo install wasm-bindgen-cli --version $version --locked"
        run_cargo build --profile "$web_profile" --target wasm32-unknown-unknown -p project-racing-client
        rm -rf "$site"
        mkdir -p "$site"
        cp -r client/web/. "$site/"
        # The site's shared script only exists on jokogames.com.
        sed 's|"/shared/|"https://jokogames.com/shared/|g' client/web/index.html >"$site/index.html"
        wasm-bindgen --target web --no-typescript --out-dir "$site" --out-name project-racing-client \
            "target/wasm32-unknown-unknown/$web_dir/project-racing-client.wasm"
    fi
    if ! $skip_build && ! $online; then
        run_cargo build ${release_arg[@]+"${release_arg[@]}"} --workspace
    fi
    if $build_only; then exit 0; fi
    [[ -f "$site/index.html" ]] || die "$site is missing: run without --skip-build"
    if listening 8000; then die 'port 8000 is already taken'; fi
    python=$(command -v python3 || command -v python) || die 'Python is needed to serve the page'

    url='http://localhost:8000/?server=127.0.0.1'
    if $online; then url='http://localhost:8000/?server=jokogames.com/racing'; else start_server; fi
    "$python" -m http.server 8000 --bind 127.0.0.1 --directory "$site" &
    pages=$!
    started+=("$pages")
    wait_listening "$pages" 8000 'the web server'
    say "$url (Ctrl+C to stop)"
    if $open; then
        for opener in xdg-open open; do
            if command -v "$opener" >/dev/null; then "$opener" "$url" >/dev/null 2>&1 || true; break; fi
        done
    fi
    wait "$pages"
    exit 0
fi

if ! $skip_build; then
    # The whole workspace at once: naming one crate changes the unified features and rebuilds Bevy.
    run_cargo build ${release_arg[@]+"${release_arg[@]}"} --workspace
fi
if $build_only; then exit 0; fi

if $server_only; then
    [[ -x "$server_exe" ]] || die "$server_exe is missing: run without --skip-build"
    say 'running the server (Ctrl+C to stop)'
    exec "$server_exe" ${rest[@]+"${rest[@]}"}
fi
[[ -x "$exe" ]] || die "$exe is missing: run without --skip-build"

if $online; then
    rest=(--server jokogames.com/racing ${rest[@]+"${rest[@]}"})
elif [[ " ${rest[*]-} " != *" --server "* ]]; then
    start_server
    rest=(--server 127.0.0.1 ${rest[@]+"${rest[@]}"})
fi

for ((n = 2; n <= clients; n++)); do
    say "starting window $n"
    # An identity of its own, or the server refuses the second connection: a player is their key.
    "$exe" --identity "target/identity-$n" ${rest[@]+"${rest[@]}"} &
    started+=($!)
done

say "running $exe"
"$exe" ${rest[@]+"${rest[@]}"}
