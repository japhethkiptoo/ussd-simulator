#!/usr/bin/env bash
#
# Build the browser frontend into web/pkg.
#
# The result is a directory of static files — web/ — that can be copied straight
# to an nginx docroot. There is no application server to run.
#
#   ./scripts/build-web.sh            release build (default)
#   ./scripts/build-web.sh --dev      fast build, larger bundle, better panics
#
set -euo pipefail

cd "$(dirname "$0")/.."

PROFILE="--release"
if [[ "${1:-}" == "--dev" ]]; then
    PROFILE="--dev"
fi

if ! command -v wasm-pack >/dev/null 2>&1; then
    echo "error: wasm-pack not found." >&2
    echo "  cargo install wasm-pack" >&2
    exit 1
fi

if ! rustup target list --installed 2>/dev/null | grep -qx wasm32-unknown-unknown; then
    echo "error: the wasm32-unknown-unknown target is not installed." >&2
    echo "  rustup target add wasm32-unknown-unknown" >&2
    exit 1
fi

# --no-default-features drops the `native` feature, which is what excludes
# ratatui, crossterm, and reqwest. reqwest has no blocking client on wasm32 and
# would fail to compile; the browser reaches the same endpoints through `fetch`
# instead (src/adapter/web_http.rs), which needs no feature flag.
echo "Building $PROFILE for wasm32-unknown-unknown..."
wasm-pack build --target web "$PROFILE" --out-dir web/pkg -- --no-default-features

echo
echo "Bundle:"
for f in web/pkg/ussd_simulator_bg.wasm web/pkg/ussd_simulator.js web/app.js web/styles.css; do
    raw=$(wc -c <"$f")
    gz=$(gzip -9 -c "$f" | wc -c)
    printf "  %-34s %7.1f KB  (%6.1f KB gzipped)\n" \
        "${f#web/}" "$(echo "$raw" | awk '{print $1/1024}')" "$(echo "$gz" | awk '{print $1/1024}')"
done

echo
echo "Docroot is ./web — serve it with nginx (see deploy/nginx.conf), or locally:"
echo "  ./scripts/serve-web.py                              mock flows"
echo "  ./scripts/serve-web.py --proxy https://your-service  real service on /gw/"
