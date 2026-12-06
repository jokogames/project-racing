#!/usr/bin/env bash
# Builds Project Racing and puts it online, in one run: the game server for Linux, the web client for
# the browser, then the upload and the install. deploy.ps1 for Linux and macOS (since
# v1.0.0-rc.29), doing the same in the same order. The machine must already be set up -- the
# project-racing user, the service, the Apache wiring (docs/deploy.md). This only replaces the build.
#
#   ./deploy/deploy.sh --server root@host                  the usual run: the machine is always
#                                                          named, never written here
#   ./deploy/deploy.sh --server root@host --game-only --web-path /project-racing
#                                                          the game alone, its page at /project-racing/
#   ./deploy/deploy.sh --server root@host --skip-build     upload what was built last time
#   ./deploy/deploy.sh --server root@host --upload-only    stop once the archive is on the machine
#   ./deploy/deploy.sh --build-only [--game-only]          build and pack, upload nothing
#
# Without --game-only the site goes at the root with the game inside it at play/, and the Linux
# game server is offered for download; the Windows one is not built here (it needs a Windows
# toolchain), so it is left out with a warning.
set -euo pipefail
cd "$(dirname "$0")/.."

server=
key="$HOME/.ssh/id_ed25519"
# Only used to fetch the page back at the end: where the game is served is the machine's Apache
# configuration to decide, not this script's.
web_path=
skip_build=false
upload_only=false
build_only=false
game_only=false
while (($#)); do
    case "$1" in
        --server) shift; server="$1" ;;
        --key) shift; key="$1" ;;
        --web-path) shift; web_path="$1" ;;
        --skip-build) skip_build=true ;;
        --upload-only) upload_only=true ;;
        --build-only) build_only=true ;;
        --game-only) game_only=true ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done
if [[ -z "$server" ]] && ! $build_only; then
    echo "the machine is needed: --server user@host (asked for every time, never stored)" >&2
    exit 2
fi

stage=target/deploy
archive=target/deploy.tar.gz

say() { printf '\033[36m==> %s\033[0m\n' "$*"; }
warn() { printf '\033[33mwarning: %s\033[0m\n' "$*" >&2; }
die() { echo "error: $*" >&2; exit 1; }
have() { command -v "$1" >/dev/null; }

# The wasm-bindgen CLI must match the crate exactly, so the version is read from the lock file
# rather than written down here, where it would drift.
wasm_bindgen_version=$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | sed -n 's/^version = "\(.*\)"$/\1/p')
[[ -n "$wasm_bindgen_version" ]] || die "no wasm-bindgen in Cargo.lock"

# What it takes to build and upload. The Rust targets are added when missing, since that costs
# seconds; wasm-bindgen is a build of its own, so it is only reported.
if ! $skip_build; then
    for target in x86_64-unknown-linux-musl wasm32-unknown-unknown; do
        if ! rustup target list --installed | grep -qx "$target"; then
            say "adding the Rust target $target"
            rustup target add "$target"
        fi
    done
    have wasm-bindgen || die "wasm-bindgen is missing: cargo install wasm-bindgen-cli --version $wasm_bindgen_version --locked"
    installed=$(wasm-bindgen --version | awk '{print $NF}')
    [[ "$installed" == "$wasm_bindgen_version" ]] \
        || die "wasm-bindgen $installed does not match the $wasm_bindgen_version in Cargo.lock: cargo install wasm-bindgen-cli --version $wasm_bindgen_version --locked"
fi
for tool in tar curl; do have "$tool" || die "$tool is missing from the PATH"; done
if ! $build_only; then
    for tool in ssh scp; do have "$tool" || die "$tool is missing from the PATH"; done
    [[ -f "$key" ]] || die "no SSH key at $key (pass --key)"
fi

if ! $skip_build; then
    # Both builds name a single crate, which is what the project otherwise avoids: each one has a
    # target of its own, with a cache of its own, so neither disturbs the native build.
    say "building the game server for Linux"
    cargo build --locked --release -p project-racing-server --target x86_64-unknown-linux-musl
    say "building the web client"
    # The `web` profile: built for size, since the module is downloaded before the first frame.
    cargo build --locked --profile web -p project-racing-client --target wasm32-unknown-unknown
fi

say "staging what goes to the machine"
rm -rf "$stage"
# The site at the root (site/, docs/deploy.md#the-site), the game inside it at play/; or the game
# alone at the root of the web directory.
if $game_only; then game="$stage/web"; else game="$stage/web/play"; fi
mkdir -p "$stage/web" "$game"
cp deploy/install.sh "$stage/"
cp target/x86_64-unknown-linux-musl/release/project-racing-server "$stage/"
cp -r server/data "$stage/data"
if ! $game_only; then
    mkdir -p "$stage/web/downloads"
    cp -r site/. "$stage/web/"
fi
cp -r client/web/. "$game/"
# The game server for whoever wants their own (download.html#server): the program, its data
# folder beside it, its README and the license. The Linux one is the static binary the machine
# runs; the Windows one needs a Windows build, made by deploy.ps1 only.
if ! $game_only; then
    package="$stage/package/project-racing-server"
    mkdir -p "$package"
    install -m 755 target/x86_64-unknown-linux-musl/release/project-racing-server "$package/"
    cp -r server/data "$package/data"
    cp LICENSE "$package/"
    cp deploy/server-readme.txt "$package/README.txt"
    say "packing the Linux server"
    tar -czf "$stage/web/downloads/project-racing-server-linux-x86_64.tar.gz" -C "$stage/package" \
        --owner=0 --group=0 project-racing-server
    rm -rf "$stage/package"
    warn "the Windows game server is not built here: download.html's link to it will answer 404"
fi

say "generating the JavaScript bindings"
wasm-bindgen --target web --no-typescript --out-dir "$game" --out-name project-racing-client \
    target/wasm32-unknown-unknown/web/project-racing-client.wasm
# Shrinks the module further. Not having it is no reason to stop, but the download is longer.
module="$game/project-racing-client_bg.wasm"
if have wasm-opt; then
    before=$(stat -c %s "$module")
    # The profile strips the section that says which WebAssembly features the module uses, so they
    # are named here: the ones Rust turns on for this target. Without them wasm-opt refuses the
    # module's own instructions.
    say "shrinking the module"
    wasm-opt -Oz --enable-bulk-memory --enable-sign-ext --enable-nontrapping-float-to-int \
        --enable-mutable-globals --enable-reference-types --enable-multivalue \
        "$module" -o "$module.opt"
    mv -f "$module.opt" "$module"
    after=$(stat -c %s "$module")
    awk -v a="$after" -v b="$before" 'BEGIN { printf "    %.1f MB, down from %.1f MB\n", a / 1048576, b / 1048576 }'
else
    warn "wasm-opt is missing: the module ships unshrunk (cargo install wasm-opt)"
fi

say "packing"
tar -czf "$archive" -C "$stage" .
if $build_only; then
    say "built and packed, nothing uploaded: $archive"
    exit 0
fi

say "uploading to $server"
scp -i "$key" -o BatchMode=yes "$archive" "$server:/tmp/project-racing-deploy.tar.gz"
if $upload_only; then
    say "uploaded, not installed"
    echo "    /tmp/project-racing-deploy.tar.gz is on $server: unpack it and run install.sh from inside it"
    exit 0
fi

say "installing"
ssh -i "$key" -o BatchMode=yes "$server" 'set -e
rm -rf /tmp/project-racing-deploy
mkdir -p /tmp/project-racing-deploy
tar -xzf /tmp/project-racing-deploy.tar.gz -C /tmp/project-racing-deploy
cd /tmp/project-racing-deploy
sh install.sh
rm -rf /tmp/project-racing-deploy /tmp/project-racing-deploy.tar.gz'

# The page is fetched back, so a deployment that cannot be played does not pass for a good one.
host="${server##*@}"
url="https://$host$web_path/"
say "checking $url"
if $game_only; then module_url="${url}project-racing-client_bg.wasm"; else module_url="${url}play/project-racing-client_bg.wasm"; fi
page=$(curl -s -o /dev/null -w '%{http_code}' "$url")
served=$(curl -s -I -o /dev/null -w '%{http_code} (%{content_type})' "$module_url")
echo "    page $page, game module $served"
[[ "$page" == 200 && "$served" == 200* ]] || die "the page or its module did not answer 200"
printf '\033[32mProject Racing is live at %s\033[0m\n' "$url"
