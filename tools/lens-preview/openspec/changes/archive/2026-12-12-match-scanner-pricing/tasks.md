# Tasks

## 1. Pricing

- [x] 1.1 Service tiers multiply the price; unknown multiplier stays unpriced. Verify: `tiers_multiply_only_where_known` (src/pricing.rs), `claude_fast_mode_and_unsplit_writes_are_priced`, `codex_service_tier_multiplies_the_price` (src/local/tests.rs).
- [x] 1.2 Unsplit Claude cache write is a 5-minute write. Verify: `claude_fast_mode_and_unsplit_writes_are_priced`.
- [x] 1.3 Sonnet 4.5 long-context rates. Verify: `claude_fast_mode_and_unsplit_writes_are_priced`.

## 2. Codex tokens

- [x] 2.1 Fresh input leaves out written tokens. Verify: `codex_cache_write_marks_the_session_partial` (src/local/tests.rs).

## 3. Check

- [x] 3.1 `scripts/compare-session-scanner.py` on `demo/` and every fixture folder; differences left are the ones the proposal keeps.
