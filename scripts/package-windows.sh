#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
version="${1:-0.1.0}"
runtime="${ORT_WINDOWS_DLL:-${2:-$root/models/onnxruntime.dll}}"
target=x86_64-pc-windows-gnu

cargo zigbuild --locked --manifest-path "$root/Cargo.toml" -p mangarita --target "$target" --release
python3 "$root/scripts/package-release.py" windows "$version" \
    --executable "$root/target/$target/release/mangarita.exe" --runtime "$runtime"
