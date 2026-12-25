#!/bin/sh
# Compares Lens's price table with the prices Anthropic and OpenAI publish.
# This script does the downloading: Lens itself never opens a connection.
#
# Usage, from tools/lens-preview:
#   sh scripts/check-prices.sh [report-file]
# Needs curl and cargo. Prints what it found for each maker: a price that
# changed, a model that is new or gone, or a page it couldn't read. Writes the
# same to report-file. Exits 0 only when both pages were read and every price
# on them matches.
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

# A page that can't be downloaded leaves no file. The test then says so, and
# still compares the other page.
fetch() {
    curl --fail --silent --show-error --location \
        --proto '=https' --proto-redir '=https' \
        --max-time 60 --retry 3 --output "$pages/$1" "$2" || {
        echo "couldn't download $2" >&2
        rm -f "$pages/$1"
    }
}
# Both makers offer their documentation as Markdown at the page's address
# with .md added.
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
