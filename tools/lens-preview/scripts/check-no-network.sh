#!/bin/sh
# Lens must never open a network socket. This runs the built binary under
# strace in every mode (fixture and local JSON, History, the page printed and
# opened, the relay, and the terminal journeys) and fails if any process
# opens, connects, binds or accepts a socket. socketpair is allowed: it makes an unnamed in-process
# pair (the terminal library's wake-up channel) that can't reach anything.
#
# Usage, from tools/lens-preview with the debug binary built:
#   sh scripts/check-no-network.sh [path/to/vettd-lens-preview]
# Linux only; needs strace, and Node for the journeys.
set -eu

here=$(cd "$(dirname "$0")/.." && pwd)
bin=${1:-${CARGO_TARGET_DIR:-$here/target}/debug/vettd-lens-preview}
bin=$(cd "$(dirname "$bin")" && pwd)/$(basename "$bin")
[ -x "$bin" ] || { echo "no binary at $bin; build it first" >&2; exit 2; }
command -v strace >/dev/null || { echo "strace not found" >&2; exit 2; }

calls=socket,connect,bind,listen,accept,accept4
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/logs"

# The tracer must see a socket when one is opened, or a clean run proves
# nothing.
strace -f -qq -e trace="$calls" -o "$work/selftest" \
    python3 -c 'import socket; socket.socket().close()'
grep -q 'socket(' "$work/selftest" || {
    echo "strace did not record a test socket; check can't run here" >&2
    exit 2
}

export CLAUDE_CONFIG_DIR="$here/tests/data/claude"
export CODEX_HOME="$here/tests/data/codex"

run() {
    name=$1
    shift
    # signal=none: --open starts a program, and its exit is a signal.
    strace -f -qq -e trace="$calls" -e signal=none -o "$work/logs/$name" "$bin" "$@" >/dev/null
}
run fixture --source fixture --json
run stress --corpus stress --json
run local --json
run history --json --history
run html --html
# --open saves its page under a throwaway home; `true` stands in for the
# browser, which is not Lens.
mkdir "$work/home"
HOME="$work/home" BROWSER=true run open --open
echo '{"rate_limits":{"five_hour":{"used_percentage":12,"resets_at":1765400000}}}' |
    strace -f -qq -e trace="$calls" -o "$work/logs/relay" "$bin" --relay \
        --relay-file "$work/relay.jsonl" >/dev/null

# The terminal screens, driven by the journeys through a traced wrapper.
cat >"$work/lens" <<WRAP
#!/bin/sh
exec strace -f -qq -e trace=$calls -e signal=none -o "$work/logs/tui.\$\$" "$bin" "\$@"
WRAP
chmod +x "$work/lens"
(cd "$here/tui-tests" && LENS_BIN="$work/lens" npm test >"$work/journeys.out" 2>&1) || {
    cat "$work/journeys.out" >&2
    echo "journeys failed under strace" >&2
    exit 1
}

runs=$(ls "$work/logs" | wc -l)
if cat "$work/logs"/* | grep -q .; then
    echo "Lens made a network call:" >&2
    for f in "$work/logs"/*; do
        [ -s "$f" ] && sed "s|^|$(basename "$f"): |" "$f" >&2
    done
    exit 1
fi
echo "No socket opened in $runs traced runs."
