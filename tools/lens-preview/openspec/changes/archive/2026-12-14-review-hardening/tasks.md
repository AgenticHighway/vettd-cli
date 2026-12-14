# Tasks

## 1. Review fixes

- [x] 1.1 Pace needs 5 minutes between readings. Verify: `pace_uses_unrounded_readings`, `pace_uses_unrounded_relay_readings` (src/local/tests.rs).
- [x] 1.2 Codex reader streams. Verify: all Codex reader tests.
- [x] 1.3 Links to folders aren't followed. Verify: `folder_links_are_not_followed`.
- [x] 1.4 Unlisted variants stay unpriced. Verify: `unlisted_variants_stay_unpriced` (src/pricing.rs).
- [x] 1.5 Relay passes bytes, always chains, ignores implausible values. Verify: `non_utf8_passes_through_to_the_wrapped_command`, `implausible_readings_are_not_stored` (src/relay.rs).
- [x] 1.6 Absurd counts and dates. Verify: `absurd_numbers_and_dates_are_clamped_or_dropped`.
