#!/bin/sh
# Compares Lens's price table with the prices Anthropic and OpenAI publish.
# This script does the downloading: Lens itself never opens a connection.
#
# Usage, from tools/lens-preview:
#   sh scripts/check-prices.sh [report-file]
# Needs curl and cargo. Prints one line for each price that changed, model
# that is new and model that is gone, and writes the same to report-file.
# Exits 0 only when both pages were read and every price on them matches.
# It changes nothing: a person checks each line and edits src/pricing.rs.
set -eu

out=${1:-}
case $out in "" | /*) ;; *) out=$PWD/$out ;; esac
here=$(cd "$(dirname "$0")/.." && pwd)
pages=$(mktemp -d)
trap 'rm -rf "$pages"' EXIT

finish() {
    cat "$pages/report.txt"
    [ -z "$out" ] || cp "$pages/report.txt" "$out"
    exit "$1"
}

fetch() {
    curl --fail --silent --show-error --location \
        --proto '=https' --proto-redir '=https' \
        --max-time 60 --retry 3 --output "$pages/$1" "$2" || {
        echo "Couldn't download $2, so no price was compared." >"$pages/report.txt"
        finish 1
    }
}
fetch claude.md https://platform.claude.com/docs/en/about-claude/pricing.md
fetch openai.md https://developers.openai.com/api/docs/pricing.md

# The test writes report.txt. Without one nothing was compared, whatever
# cargo says: a renamed test would match nothing and still exit 0.
status=0
(cd "$here" && LENS_PRICE_PAGES="$pages" cargo test --locked --quiet \
    lens_matches_the_published_prices -- --ignored) >"$pages/cargo.out" 2>&1 || status=1
if [ ! -s "$pages/report.txt" ]; then
    cat "$pages/cargo.out" >&2
    echo "The check didn't run to its end, so no price was compared." >"$pages/report.txt"
    status=1
fi
finish "$status"
