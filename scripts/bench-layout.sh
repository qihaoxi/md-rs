#!/usr/bin/env bash
# Compare full-document print layout with a range-limited lazy layout.
# Usage: scripts/bench-layout.sh [path-to-md-rs]
set -euo pipefail

cd "$(dirname "$0")/.."
BIN=${1:-target/release/md-rs}
if [[ ! -x "$BIN" ]]; then
    echo "binary not found: $BIN (run cargo build --release first)" >&2
    exit 1
fi
TMP=$(mktemp -d "${TMPDIR:-/tmp}/md-rs-bench.XXXXXX")
trap 'rm -rf "$TMP"' EXIT

for blocks in 1000 5000 20000; do
    INPUT="$TMP/doc-$blocks.md"
    awk -v n="$blocks" 'BEGIN {
        print "# Benchmark";
        for (i = 1; i <= n; i++) {
            printf "\nParagraph %d with **bold**, `code`, and a [link](https://example.com/%d).\n", i, i;
            if (i % 50 == 0) {
                print "\n```rust";
                print "fn main() { println!(\"bench\"); }";
                print "```";
            }
        }
    }' > "$INPUT"
    echo "blocks=$blocks lines=$(wc -l < "$INPUT")"
    /usr/bin/time -f "  full layout:  %e s, %M KiB" \
        "$BIN" --print --no-images --no-color --width 100 "$INPUT" > /dev/null
    /usr/bin/time -f "  first 40:     %e s, %M KiB" \
        "$BIN" --print --no-images --no-color --width 100 --range 1:40 "$INPUT" > /dev/null
done
