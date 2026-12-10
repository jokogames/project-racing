#!/usr/bin/env bash
# The game server for whoever wants their own, packed with what it needs beside it: its data (the
# circuits and the car's tuning), its README and the license. Replaces the bare server binary
# deploy/collect.sh put in the dist directory by project-racing-server-<os>-<arch>.zip (Windows) or
# .tar.gz (Linux, macOS), the names the site's download table reads (jokogames-com/app/shared/joko.js).
#
#   deploy/package-server.sh <windows|linux|macos> <x64|arm64> <dist dir>
set -euo pipefail
os=$1 arch=$2 dist=$3
name=project-racing-server
exe=$name; [[ $os == windows ]] && exe=$name.exe
package=target/package/$name
rm -rf target/package && mkdir -p "$package"
cp "target/release/$exe" "$package/"
cp -r server/data "$package/data"
cp LICENSE "$package/"
cp deploy/server-readme.txt "$package/README.txt"
rm -f "$dist/$name-$os-$arch" "$dist/$name-$os-$arch.exe"
if [[ $os == windows ]]; then
    (cd target/package && 7z a -bd "../../$dist/$name-$os-$arch.zip" "$name" >/dev/null)
else
    chmod 755 "$package/$exe"
    tar -czf "$dist/$name-$os-$arch.tar.gz" -C target/package "$name"
fi
ls -l "$dist"
