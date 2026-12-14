#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
for tool in git npm cargo python3; do
  command -v "$tool" >/dev/null || { echo "Install $tool using the README prerequisites." >&2; exit 1; }
done
if [[ -z ${AFTERTONE_NICOTINE_SOURCE:-} ]]; then
  runtime="$PWD/.runtime/nicotine-plus"
  revision=f5a32aba1b85920ef3e9eaaf8b2b54aeee173f35
  if [[ ! -f "$runtime/pynicotine/__init__.py" ]] || [[ "$(git -C "$runtime" rev-parse HEAD)" != "$revision" ]]; then
    mkdir -p "$runtime"
    git -C "$runtime" init -q
    git -C "$runtime" fetch --depth 1 https://github.com/nicotine-plus/nicotine-plus.git "$revision"
    git -C "$runtime" checkout --detach FETCH_HEAD
  fi
  export AFTERTONE_NICOTINE_SOURCE="$runtime"
fi
npm ci
npm run build
exec cargo run --locked --features custom-protocol --manifest-path src-tauri/Cargo.toml
