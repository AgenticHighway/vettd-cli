## ADDED Requirements

### Requirement: Codex readings must be plausible
A Codex `rate_limits` side whose `used_percent` is outside 0 to 1000, or
whose `window_minutes` is too large for a window, SHALL be skipped and
counted like a null side, never shown as a share or used to place a
window.

#### Scenario: Share out of range
- **WHEN** a `token_count` event's 300-minute side reports `used_percent` 5000 or -3
- **THEN** the Codex 5-hour row shows neither, and the side counts as skipped

#### Scenario: Window length too large
- **WHEN** a side reports `window_minutes` 4294967596
- **THEN** it is skipped, not read as a 300-minute window
