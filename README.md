# Project Racing

[![Build server](https://github.com/jokogames/project-racing/actions/workflows/build-server.yml/badge.svg)](https://github.com/jokogames/project-racing/actions/workflows/build-server.yml)
[![Test server](https://github.com/jokogames/project-racing/actions/workflows/test-server.yml/badge.svg)](https://github.com/jokogames/project-racing/actions/workflows/test-server.yml)
[![Build client (native)](https://github.com/jokogames/project-racing/actions/workflows/build-client-native.yml/badge.svg)](https://github.com/jokogames/project-racing/actions/workflows/build-client-native.yml)
[![Build client (wasm)](https://github.com/jokogames/project-racing/actions/workflows/build-client-wasm.yml/badge.svg)](https://github.com/jokogames/project-racing/actions/workflows/build-client-wasm.yml)
[![Deploy](https://github.com/jokogames/project-racing/actions/workflows/deploy.yml/badge.svg)](https://github.com/jokogames/project-racing/actions/workflows/deploy.yml)
[![Release](https://github.com/jokogames/project-racing/actions/workflows/release.yml/badge.svg)](https://github.com/jokogames/project-racing/actions/workflows/release.yml)

An online multiplayer racing game written in Rust with [Bevy](https://bevy.org). A game by **Joko Games**.
The graphics are deliberately geometric.

> **All the code is written by an AI.** Claude (Anthropic), through Claude Code, writes the code and the documentation, and makes the technical choices.
> The human maintainer sets the direction, reviews and approves.

## Playing it

The game is online on its site, in the browser, where the client for Windows (an installer that
keeps it up to date), Linux and macOS is also offered, from the
[releases](https://github.com/jokogames/project-racing/releases) (see [docs/releases.md](docs/releases.md)).
Or build it and play it against a local server (below).

## Running locally

```sh
cargo build --workspace
target/debug/project-racing-server
target/debug/project-racing-client --server 127.0.0.1
```

Without `--server`, the client plays on the deployed server, `<domain>`.

A debug build is enough to play: the dev profile optimizes every dependency, Bevy included.

Building the whole workspace at once keeps a single set of dependency features: building the crates one by one recompiles part of Bevy each time.

On Windows, `./run.ps1` (on Linux and macOS, `./run.sh`) builds everything, starts the server in the background (its log goes to `target/server.log`), runs the client, and stops the server when the client closes. The build is a release one (every crate fully optimized), long the first time; `-Debug` (`--debug`) makes it a debug one, `-Test` runs the tests, `-Web` plays in the browser, and `-Help` lists the other options. Arguments the script does not know go to the client. It points the client at that server; run on its own, the client plays on `<domain>`, the deployed server, unless told `--server 127.0.0.1` (or another host, also in SETTINGS on the first screen; see [docs/protocol.md](docs/protocol.md#the-servers-address)).

Run both from the repository root: the server loads its tracks and car tuning from `server/data` (see [Game data](docs/architecture.md#game-data)). It listens in plain text on `127.0.0.1:8080`; in production, a reverse proxy terminates TLS and forwards WebSocket connections to it.

## Playing

Pick a nickname (or keep the one offered), then create a lobby or join one. A lobby chooses its track, its number of laps and how many players it takes to start a race. Races follow one another: the grid and its start lights once enough players are in, the race, the results. Joining after the start lets you watch the race, and you race in the next one.

| | Gamepad | Keyboard |
| --- | --- | --- |
| Accelerate | R (right bumper) | W |
| Steer | Left stick or D-pad | A / D |
| Drift (tap), tighten it (hold) | RT (right trigger) | Shift |
| Turbo | Y (top face button) | E |
| Leave the lobby | Start | Escape |
| Menus | D-pad or left stick, A, B | arrows, Enter, Escape |

These are the defaults: SETTINGS, on the first screen, rebinds every key and gamepad button, and on a phone moves, resizes and tunes the touch controls ([docs/ui.md](docs/ui.md#settings)).

There is no brake: the game is full speed all the time. **Tap the drift button with the stick turned and you are drifting**, as in Rocket Racing -- turning hard enough breaks the car away too. The body swings far across the road while the car keeps its line and its speed, and the stick steers the curve. Straighten the stick and the body comes back into line: the drift ends and pays a boost, the longer the drift the bigger it is. Holding the drift button tightens the turn further and slows you more, the longer the more; held as you straighten it keeps the drift alive, and held with the stick against the drift it swings the car over to the other side without losing the charge. The green arc around the back of the car shows the charge building up. **Drifting also fills the turbo meter**, three charges shown over the speed: once one is full, the turbo button spends it on a boost stronger and longer than any drift pays. Press accelerate right as the race starts for a start boost, graded from S to E.

The car handling is tuned in `server/data/car.ron`. The server reloads it within a second of every save, so you can keep driving while adjusting it.

Useful client options (`./run.ps1 -GameHelp` for all of them): `--guest` (or `--account <name> --password <password>`, with `--create` the first time) to skip the first screen, `--lobby <name>` to enter a lobby (created with `--track`, `--laps` and `--min-players` if it does not exist), `--identity <dir>` to run several clients on one machine, `--autopilot` (or `--autopilot-drift`) to let the car drive itself (`--jump <seconds>` has it jump every four seconds too), and `--capture <file.png>` with `--capture-delay <seconds>` to take a screenshot and exit. The game is quiet by default: `--log info` (or `?log=info` in the browser) makes it say what it is doing. For example, a race alone: `--guest --lobby Test --min-players 1`.

## In a browser

The client also runs in the browser (WebGL2). `./run.ps1 -Web` (`./run.sh --web`) builds it, starts the server and opens <http://localhost:8000/>; it needs Python and `wasm-bindgen` at the version of `Cargo.lock`. Settings go in the page address, for example `?guest`. Tools, deployment builds and `wasm-opt` are described in [docs/web.md](docs/web.md).

## Documentation

[`docs/`](docs/README.md) explains the technical decisions: the [architecture](docs/architecture.md),
the [protocol](docs/protocol.md), the [simulation](docs/simulation.md), the [track format and its scenery](docs/tracks.md), [lobbies and races](docs/lobbies.md), the [interface](docs/ui.md), the [web build](docs/web.md),
the [continuous integration](docs/ci.md) that checks it and the [deployment](docs/deploy.md) that puts it online.

## License

[The Unlicense](LICENSE): the project is in the public domain.
Since the code is AI-generated, it may not be covered by copyright at all. The Unlicense removes any doubt: you can reuse, modify and redistribute it freely, with no conditions.

The one exception is the Saira font in `client/assets/fonts/`, by the Saira Project Authors, under the [SIL Open Font License](client/assets/fonts/OFL.txt).
