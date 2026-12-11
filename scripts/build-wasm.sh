#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

cargo build --locked --release --target wasm32-unknown-unknown --lib

mkdir -p dist
cp target/wasm32-unknown-unknown/release/obj2gltf_rs.wasm dist/
(cd dist && sha256sum obj2gltf_rs.wasm > obj2gltf_rs.wasm.sha256)

size="$(wc -c < dist/obj2gltf_rs.wasm)"
echo "built dist/obj2gltf_rs.wasm (${size} bytes)"
echo "checksum: $(cut -d' ' -f1 dist/obj2gltf_rs.wasm.sha256)"
