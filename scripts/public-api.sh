#!/usr/bin/env bash
# Check (or with --bless, rewrite) the public-API snapshots in api/.
#
# Needs the pinned nightly and tool:
#   rustup toolchain install nightly-2026-10-13 --profile minimal
#   cargo install cargo-public-api --version 0.52.0 --locked
set -euo pipefail

TOOLCHAIN=nightly-2026-10-13
CRATES=(wxsl-core wxsl-lang wxsl-frame wxsl-stdlib wxsl-gltf wxsl-prt wxsl-render wxsl-editor wxsl-mcp wxsl-ffi wxsl)

cd "$(dirname "$0")/.."
bless=false
[[ "${1:-}" == "--bless" ]] && bless=true

failed=()
for crate in "${CRATES[@]}"; do
    # Rustdoc exposes glam's target-specific SIMD paths for these re-exports.
    current=$(cargo "+$TOOLCHAIN" public-api -p "$crate" -s --all-features 2>/dev/null |
        sed -E 's/glam::f32::(coresimd|neon|scalar|sse2|wasm)::(mat4|vec4)::(Mat4|Vec4)/glam::\3/g')
    snapshot="api/$crate.txt"
    if $bless; then
        printf '%s\n' "$current" > "$snapshot"
    elif ! diff -u "$snapshot" <(printf '%s\n' "$current") > /dev/null; then
        diff -u "$snapshot" <(printf '%s\n' "$current") || true
        failed+=("$crate")
    fi
done

if (( ${#failed[@]} )); then
    echo "public API changed: ${failed[*]}" >&2
    echo "if intended, run: bash scripts/public-api.sh --bless" >&2
    exit 1
fi
