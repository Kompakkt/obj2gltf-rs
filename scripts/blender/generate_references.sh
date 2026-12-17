#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
obj2gltf="${OBJ2GLTF:-$repo_root/.references/obj2gltf/bin/obj2gltf.js}"
if [[ ! -f "$obj2gltf" || ! -d "$(dirname "$obj2gltf")/../node_modules" ]]; then
  echo "Set OBJ2GLTF to a patched obj2gltf 3.2.0 bin/obj2gltf.js with node_modules installed" >&2
  exit 1
fi

run_case() {
  local name="$1"
  local dir="$repo_root/tests/fixtures/$name"
  if [[ "$name" == "blender-malformed-out-of-range" ]]; then
    echo "skip $name: obj2gltf rejects the out-of-range index (no reference GLB)"
    return 0
  fi
  if [[ ! -f "$dir/$name.obj" ]]; then
    echo "missing fixture $dir/$name.obj" >&2
    return 1
  fi
  local args=()
  case "$name" in
    blender-axis) args+=(--inputUpAxis Z --outputUpAxis Y) ;;
    blender-transparency-check) args+=(--checkTransparency) ;;
  esac
  node "$obj2gltf" -i "$dir/$name.obj" -o "$dir/reference.glb" -b "${args[@]}"
}

if (($#)); then
  for name in "$@"; do
    run_case "$name"
  done
else
  shopt -s nullglob
  for dir in "$repo_root"/tests/fixtures/blender-*; do
    name="$(basename "$dir")"
    if [[ "$name" == "blender-large-u32" && "${INCLUDE_LARGE:-0}" != "1" ]]; then
      continue
    fi
    run_case "$name"
  done
fi
