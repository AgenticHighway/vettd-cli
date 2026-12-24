## Why

Microsoft Foundry sells Claude's fast mode as separate models whose names
end in `-fast`, and its requests leave `speed` out. Lens matched
`claude-opus-5-5-fast` to `claude-opus-5-5` and charged the standard rate,
half the real price.

## What Changes

- `claude-opus-5-5-fast`: $8 input, $0.40 cache read, $10 5-minute write,
  $16 1-hour write, $40 output per million tokens.
- `claude-fable-5-2-fast`: $16 input, $0.40 cache read, $20 5-minute write,
  $32 1-hour write, $80 output.
- A `speed: "fast"` marker on either name adds nothing more.
- Any other name with a `fast` word after a listed model is unpriced.
- `[` ends a word in a model name. So a newer version the table doesn't list
  stays unpriced with `[1m]` after it too: `claude-opus-5-7[1m]` took Opus
  5's rate.

Input and output are the fast-mode prices on Claude's pricing page; the
page's caching multipliers apply on top. It says Anthropic rates Foundry
usage at its standard per-model, per-feature rates, and Microsoft's billing
page points back to it. Names and prices checked 2026-12-24.

Still unpriced: `claude-mythos-5-2-fast`, because Lens has no entry for
Claude Mythos 5.2.

## Impact

- `src/pricing.rs`: two table entries, two multipliers of 1, one variant
  word, `[` as a word end. No other listed model's price changes.
- `local-source` spec; README.
