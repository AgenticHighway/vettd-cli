#!/usr/bin/env python3
"""Compare Lens with Charlie's session-scanner on the same session logs.

Runs both tools on one folder of Claude Code and Codex logs (session-scanner's
own `demo/` folder by default) and prints requests, tokens and cost per model
side by side. Exits 1 if any model differs by more than a cent or by a token.

    scripts/compare-session-scanner.py SCANNER_BIN LENS_BIN LOGS_DIR

LOGS_DIR holds `claude/projects/...` and `codex/sessions/...`, laid out as
`~/.claude` and `~/.codex` are, as session-scanner's `demo/` folder is.
Copy your logs in rather than linking them: session-scanner doesn't follow
symlinks, so a linked folder gives it no files. Nothing is read from your own
home folder.
"""

import json
import os
import re
import subprocess
import sys
import tempfile
from collections import defaultdict


def base(model):
    """session-scanner keeps the dated model name, Lens the family."""
    return re.sub(r"-\d{8}$", "", model)


def scanner(bin_path, logs):
    out = subprocess.run(
        [bin_path, "--no-tui", logs], capture_output=True, text=True, check=True
    ).stdout
    rows = {}
    for u in json.loads(out)["usage"]:
        rows[base(u["model"])] = (
            u["messages"],
            [u["input"], u["cache_read"], u["cache_write_5m"] + u["cache_write_1h"], u["output"]],
            u["cost_usd"] if u["priced"] else None,
        )
    return rows


def lens(bin_path, logs):
    with tempfile.TemporaryDirectory() as tmp:
        env = {
            "PATH": os.environ.get("PATH", ""),
            "HOME": tmp,
            "CLAUDE_CONFIG_DIR": os.path.join(logs, "claude"),
            "CODEX_HOME": os.path.join(logs, "codex"),
        }
        out = subprocess.run(
            [bin_path, "--json", "--history"],
            capture_output=True, text=True, check=True, env=env,
        ).stdout
    count = defaultdict(int)
    tokens = defaultdict(lambda: [0, 0, 0, 0])
    cost = defaultdict(float)
    unpriced = set()
    for day in json.loads(out)["history"]:
        for r in day["requests"]:
            m = base(r["model"])
            count[m] += 1
            tokens[m] = [a + b for a, b in zip(tokens[m], r["tokens"])]
            if r.get("api_equivalent_cents") is None:
                unpriced.add(m)
            else:
                cost[m] += sum(r["api_equivalent_cents"]) / 100
    return {
        m: (count[m], tokens[m], None if m in unpriced else cost[m]) for m in count
    }


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    theirs, ours = scanner(sys.argv[1], sys.argv[3]), lens(sys.argv[2], sys.argv[3])
    differ = False
    print(f"{'model':28} {'requests':>17} {'cost (USD)':>23}  tokens")
    for m in sorted(set(theirs) | set(ours)):
        a = theirs.get(m, (0, [0] * 4, 0.0))
        b = ours.get(m, (0, [0] * 4, 0.0))
        same_cost = (a[2] is None) == (b[2] is None) and (
            a[2] is None or abs(a[2] - b[2]) < 0.01
        )
        same = a[0] == b[0] and a[1] == b[1] and same_cost
        differ |= not same
        fmt = lambda c: "unpriced" if c is None else f"{c:.4f}"
        print(
            f"{m:28} {a[0]:>8} {b[0]:>8} {fmt(a[2]):>11} {fmt(b[2]):>11}  "
            f"{'same' if same else f'{a[1]} vs {b[1]}'}"
        )
    print("columns: session-scanner, then Lens")
    sys.exit(1 if differ else 0)


if __name__ == "__main__":
    main()
