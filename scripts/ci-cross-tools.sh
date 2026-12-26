#!/usr/bin/env bash
# Install verified Linux x64 build tools in a private CI directory.
set -euo pipefail
dest=${1:?expected an empty tool directory}
mkdir -p "$dest/bin"
cd "$dest"

extract() {
    local checksum=$2
    if ! curl -fsSL --retry 2 --max-time 300 --proto '=https' --proto-redir '=https' "$1" -o download; then
        [[ -n "${3:-}" ]] || exit 1
        curl -fsSL --retry 2 --max-time 300 --proto '=https' --proto-redir '=https' "$3" -o download
    fi
    echo "$checksum  download" | sha256sum --check
    tar -xf download --no-same-owner
    rm download
}

extract https://github.com/SunDoge/anvix/releases/download/v0.5.0/anvix-x86_64-unknown-linux-gnu.tar.gz \
    4643a8cfe32f487c2ce287c3776b76d8d379b88b700dfbe1b990c72f79710bd1
extract https://zig.linus.dev/zig/zig-x86_64-linux-0.17.1.tar.xz \
    3581863e3cbcfd0fce0efc682ce7e9e93da96668a977791d356a26d2a7e9b17a \
    https://ziglang.org/download/0.17.1/zig-x86_64-linux-0.17.1.tar.xz
extract https://github.com/rust-cross/cargo-zigbuild/releases/download/v0.24.1/cargo-zigbuild-x86_64-unknown-linux-gnu.tar.xz \
    32581c8e13f27a807bb244aaaac870522f5b51263c766cf77b1a99771ce9fa5c
ln -s ../anvix bin/anvix
ln -s ../zig-x86_64-linux-0.17.1/zig bin/zig
ln -s ../cargo-zigbuild-x86_64-unknown-linux-gnu/cargo-zigbuild bin/cargo-zigbuild
bin/anvix --version
bin/zig version
bin/cargo-zigbuild --version

echo "$PWD/bin" >> "${GITHUB_PATH:?}"
if [[ ${2:?expected target} != aarch64-apple-darwin ]]; then exit 0; fi
if [[ -z "${SDKROOT:-}" ]]; then
    extract https://github.com/joseluisq/macosx-sdks/releases/download/15.4/MacOSX15.4.sdk.tar.xz \
        a0b7b66912ac0da0e45b304a332bacdbe58ca172220820d425edb28213962f81
    SDKROOT="$PWD/MacOSX15.4.sdk"
fi
test -f "$SDKROOT/usr/lib/libobjc.tbd"
test -f "$SDKROOT/System/Library/Frameworks/AppKit.framework/AppKit.tbd"
echo "SDKROOT=$SDKROOT" >> "${GITHUB_ENV:?}"
