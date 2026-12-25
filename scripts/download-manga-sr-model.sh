#!/usr/bin/env bash
# Download the recommended MangaJaNai V1 2x ONNX model (black-and-white manga).
#
# The model is CC-BY-NC-4.0 and is not part of this repository. The default
# proxy matches the development environment; set PROXY= to use a direct
# connection or PROXY=http://host:port for another proxy.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
output="${1:-$root/models/mangajanai_2x_1920.onnx}"
url="https://huggingface.co/haesslerian/MangaJaNai_V1_ONNX/resolve/main/2x_MangaJaNai_1920p_V1_ESRGAN_70k.onnx"
expected="1d4becf9357b7f80568f48cd96d63aa120e5ca43964d8132820ae198ba725656"
proxy="${PROXY-http://127.0.0.1:7890}"

mkdir -p "$(dirname "$output")"
tmp="$output.part"
trap 'rm -f "$tmp"' EXIT

args=(-L --fail --retry 3 --retry-delay 2 -o "$tmp" "$url")
if [[ -n "$proxy" ]]; then
  args=(--proxy "$proxy" "${args[@]}")
fi

echo "Downloading MangaJaNai V1 2x 1920p ONNX (65 MiB)..."
echo "  -> $output"
curl "${args[@]}"

if command -v sha256sum >/dev/null 2>&1; then
  actual="$(sha256sum "$tmp" | cut -d' ' -f1)"
else
  actual="$(shasum -a 256 "$tmp" | cut -d' ' -f1)"
fi
if [[ "$actual" != "$expected" ]]; then
  echo "Checksum mismatch: expected $expected, got $actual" >&2
  exit 1
fi
mv "$tmp" "$output"
trap - EXIT
echo "OK: $output"
echo "The model is CC-BY-NC-4.0; use it according to its license."
