#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
TARGET=x86_64-unknown-linux-musl
OUT=dist
mkdir -p "$OUT"

if ! rustup target list --installed | grep -qx "$TARGET"; then
    rustup target add "$TARGET"
fi

echo "building static musl md-rs..."
cargo build --release --target "$TARGET"
install -m 755 "target/$TARGET/release/md-rs" "$OUT/.md-rs-$TARGET.tmp"
mv -f "$OUT/.md-rs-$TARGET.tmp" "$OUT/md-rs-$TARGET"

if [[ -n "${PLANTUML_JAR:-}" ]]; then
    echo "building static musl md-rs with bundled PlantUML jar..."
    MD_RS_BUNDLED_PLANTUML="$PLANTUML_JAR" \
        cargo build --release --target "$TARGET" --features bundled-plantuml
    install -m 755 "target/$TARGET/release/md-rs" "$OUT/.md-rs-$TARGET-bundled-plantuml.tmp"
    mv -f "$OUT/.md-rs-$TARGET-bundled-plantuml.tmp" "$OUT/md-rs-$TARGET-bundled-plantuml"
fi

(
    cd "$OUT"
    sha256sum md-rs-* > SHA256SUMS
)
ls -lh "$OUT"
