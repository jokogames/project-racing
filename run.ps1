# Project Racing: builds and runs it, in release unless told otherwise. Linux and macOS: run.sh.
#
#   ./run.ps1                                        build, start a local server, play
#   ./run.ps1 --guest --lobby Test --min-players 1   straight into a race, alone
#   ./run.ps1 -Clients 2 --guest --lobby Test        two players on one machine
#   ./run.ps1 --autopilot-drift --track hippodrome   let it drive the circuit
#   ./run.ps1 -Online                                play on jokogames.com
#   ./run.ps1 -Web                                   play in the browser
#   ./run.ps1 -Test -Jobs 1                          the tests, one at a time
#
# Options, the same in every Joko Games project:
#   -Release       the release build (the default)
#   -Debug         the debug build: quicker to rebuild, and it keeps its console
#   -Test          run the tests and stop (debug build unless -Release is given); the rest of the
#                  line goes to cargo test: ./run.ps1 -Test some_name
#   -Check         run the checks of the CI, format and clippy, and stop
#   -Build         build and stop
#   -SkipBuild     use what is already built
#   -ServerOnly    only the server, in this window; the rest of the line goes to it
#   -Online        the game alone, on the jokogames.com server
#   -Clients N     N windows of the game at once
#   -Web           the browser version, served on http://localhost:8000/
#   -NoOpen        with -Web: do not open the browser
#   -GameHelp      the options of the program itself
#   -Jobs N        build and test with N jobs at most, to spare the machine
#   -Help          this text
#
# Anything else goes to the program.
# The server logs to target/server.log and target/server.err.log; one already listening is reused.

# No param() block on purpose: PowerShell would try to bind options such as `--lang` as its own
# parameters and fail. Everything arrives in $args, and the script's own options are picked out.
$ErrorActionPreference = 'Stop'

$release = $true
$profileGiven = $false
$test = $false
$check = $false
$buildOnly = $false
$skipBuild = $false
$serverOnly = $false
$online = $false
$clients = 1
$web = $false
$open = $true
$jobs = 0
$rest = @()

function Read-Number($name, $value) {
    if ("$value" -notmatch '^[1-9][0-9]*$') { throw "$name needs a number" }
    return [int]$value
}

for ($i = 0; $i -lt $args.Count; $i++) {
    $arg = $args[$i]
    # -SkipBuild and --skip-build are the same option.
    $name = if ("$arg" -match '^--?([A-Za-z][A-Za-z-]*)$') { $Matches[1].Replace('-', '').ToLower() } else { '' }
    switch -Exact ($name) {
        'release'    { $release = $true; $profileGiven = $true }
        'debug'      { $release = $false; $profileGiven = $true }
        'test'       { $test = $true }
        'check'      { $check = $true }
        'build'      { $buildOnly = $true }
        'skipbuild'  { $skipBuild = $true }
        'serveronly' { $serverOnly = $true }
        'online'     { $online = $true }
        'clients'    { $i++; $clients = Read-Number $arg $args[$i] }
        'web'        { $web = $true }
        'noopen'     { $open = $false }
        'gamehelp'   { $rest += '--help' }
        'jobs'       { $i++; $jobs = Read-Number $arg $args[$i] }
        { $_ -in 'help', 'h' } {
            foreach ($line in Get-Content $PSCommandPath) {
                if ($line -notmatch '^#') { break }
                $line -replace '^# ?', ''
            }
            exit 0
        }
        default {
            # The programs take --options: a lone dash is a mistyped option of this script.
            if ("$arg" -match '^-[A-Za-z]{2}') { throw "unknown option $arg (-Help lists them)" }
            $rest += $arg
        }
    }
}

function Say($text) { Write-Host "==> $text" -ForegroundColor Cyan }

function Invoke-Cargo {
    Say "cargo $args"
    & cargo @args
    if ($LASTEXITCODE -ne 0) { throw "cargo $($args[0]) failed" }
}

$started = @()

# Start-Process joins its arguments with spaces and quotes nothing.
function Start-Background($exe, $arguments, $options = @{}) {
    $line = @($arguments | ForEach-Object { if ("$_" -match '\s|^$') { "`"$_`"" } else { "$_" } })
    if ($line.Count) { $options.ArgumentList = $line }
    $process = Start-Process -FilePath $exe -PassThru @options
    $script:started += $process
    return $process
}

function Test-Listening($port) {
    return [bool](Get-NetTCPConnection -State Listen -LocalPort $port -ErrorAction SilentlyContinue)
}

function Wait-Listening($process, $port, $what) {
    $deadline = (Get-Date).AddSeconds(20)
    while (-not (Test-Listening $port)) {
        if ($process.HasExited) { throw "$what stopped at once" }
        if ((Get-Date) -gt $deadline) { throw "$what never listened on port $port" }
        Start-Sleep -Milliseconds 150
    }
}

# The game's own server, in the background until this script ends.
function Start-Server {
    if (Test-Listening $port) {
        Say "a server already listens on port $port, using it"
        return
    }
    if (-not (Test-Path $serverExe)) { throw "$serverExe is missing: run without -SkipBuild" }
    Say 'starting the server, logging to target/server.log'
    $server = Start-Background $serverExe @() @{
        NoNewWindow            = $true
        RedirectStandardOutput = 'target/server.log'
        RedirectStandardError  = 'target/server.err.log'
    }
    Wait-Listening $server $port 'the server (see target/server.log and target/server.err.log)'
}

$profileDir = if ($release) { 'release' } else { 'debug' }
$releaseArg = @(if ($release) { '--release' })
$exe = "target/$profileDir/project-racing-client.exe"
$serverExe = "target/$profileDir/project-racing-server.exe"
$port = 8080

$oldJobs = $env:CARGO_BUILD_JOBS
$oldThreads = $env:RUST_TEST_THREADS
Push-Location $PSScriptRoot
try {
    if ($jobs) {
        $env:CARGO_BUILD_JOBS = $jobs
        $env:RUST_TEST_THREADS = $jobs
    }

    if ($check -or $test) {
        if ($check) {
            Invoke-Cargo fmt --check
            Invoke-Cargo clippy --workspace --all-targets
        }
        if ($test) {
            $testRelease = @(if ($profileGiven) { $releaseArg })
            Invoke-Cargo test --workspace @testRelease @rest
        }
        return
    }

    if ($web) {
        $webProfile = if ($release) { 'web' } else { 'dev' }
        $webDir = if ($release) { 'web' } else { 'debug' }
        $site = Join-Path $PSScriptRoot 'target/run-web'
        if (-not $skipBuild) {
            # wasm-bindgen must be the exact version of the crate.
            $version = [regex]::Match([IO.File]::ReadAllText("$PSScriptRoot/Cargo.lock"),
                'name = "wasm-bindgen"\r?\nversion = "([^"]+)"').Groups[1].Value
            $installed = if (Get-Command wasm-bindgen -ErrorAction SilentlyContinue) { (wasm-bindgen --version).Split(' ')[1] }
            if ($installed -ne $version) {
                throw "wasm-bindgen $version is needed: cargo install wasm-bindgen-cli --version $version --locked"
            }
            Invoke-Cargo build --profile $webProfile --target wasm32-unknown-unknown -p project-racing-client
            if (Test-Path $site) { Remove-Item -Recurse -Force $site }
            New-Item -ItemType Directory $site | Out-Null
            Copy-Item -Recurse 'client/web/*' $site
            # The site's shared script only exists on jokogames.com.
            $page = [IO.File]::ReadAllText("$site/index.html").Replace('"/shared/', '"https://jokogames.com/shared/')
            [IO.File]::WriteAllText("$site/index.html", $page)
            wasm-bindgen --target web --no-typescript --out-dir $site --out-name project-racing-client `
                "target/wasm32-unknown-unknown/$webDir/project-racing-client.wasm"
            if ($LASTEXITCODE -ne 0) { throw 'wasm-bindgen failed' }
        }
        if (-not ($skipBuild -or $online)) { Invoke-Cargo build @releaseArg --workspace }
        if ($buildOnly) { return }
        if (-not (Test-Path "$site/index.html")) { throw 'target/run-web is missing: run without -SkipBuild' }
        if (Test-Listening 8000) { throw 'port 8000 is already taken' }
        $python = Get-Command python3, python, py -ErrorAction SilentlyContinue | Select-Object -First 1
        if (-not $python) { throw 'Python is needed to serve the page' }

        $url = 'http://localhost:8000/?server=127.0.0.1'
        if ($online) { $url = 'http://localhost:8000/?server=jokogames.com/racing' } else { Start-Server }
        $pages = Start-Background $python.Source @('-m', 'http.server', '8000', '--bind', '127.0.0.1', '--directory', $site) @{ NoNewWindow = $true }
        Wait-Listening $pages 8000 'the web server'
        Say "$url (Ctrl+C to stop)"
        if ($open) { Start-Process $url }
        # In short waits, so that Ctrl+C is heard.
        while (-not $pages.WaitForExit(300)) { }
        return
    }

    if (-not $skipBuild) {
        # The whole workspace at once: naming one crate changes the unified features and rebuilds Bevy.
        Invoke-Cargo build @releaseArg --workspace
    }
    if ($buildOnly) { return }

    if ($serverOnly) {
        if (-not (Test-Path $serverExe)) { throw "$serverExe is missing: run without -SkipBuild" }
        Say 'running the server (Ctrl+C to stop)'
        & $serverExe @rest
        exit $LASTEXITCODE
    }
    if (-not (Test-Path $exe)) { throw "$exe is missing: run without -SkipBuild" }

    if ($online) { $rest = @('--server', 'jokogames.com/racing') + $rest }
    elseif ($rest -notcontains '--server') {
        Start-Server
        $rest = @('--server', '127.0.0.1') + $rest
    }

    for ($n = 2; $n -le $clients; $n++) {
        Say "starting window $n"
        # An identity of its own, or the server refuses the second connection: a player is their key.
        Start-Background $exe (@('--identity', "target/identity-$n") + $rest) | Out-Null
    }

    Say "running $exe"
    # Piped, so PowerShell waits: a release build can be a Windows program without a console, which
    # `&` alone starts and leaves at once.
    & $exe @rest | Out-Default
    exit $LASTEXITCODE
}
finally {
    foreach ($process in $started) {
        # With what it started itself: `python` may be a launcher.
        if (-not $process.HasExited) { try { taskkill /PID $process.Id /T /F 2>&1 | Out-Null } catch { } }
    }
    $env:CARGO_BUILD_JOBS = $oldJobs
    $env:RUST_TEST_THREADS = $oldThreads
    Pop-Location
}
