# Spec Delta

## MODIFIED Requirements

### Requirement: Straight-line pace
The projected share at reset SHALL be a straight line through the window's
first and last readings, extended to the reset. With fewer than 2 readings,
or with first and last readings under 5 minutes apart, the projection SHALL
show "—" and no fill time, never a guessed number.

Covered by: `pace_needs_two_readings` and
`pace_extrapolates_to_reset_and_names_when_it_fills` (src/tests/render.rs), `pace_uses_unrounded_readings` (src/local/tests.rs).

#### Scenario: Two or more readings
- **WHEN** Claude's 5-hour window goes from 9% to 62% between its first and last readings
- **THEN** its projection is 115% and it fills at 13:22

#### Scenario: One reading
- **WHEN** Codex's 5-hour window has a single reading
- **THEN** its row shows "—" for the projection, and it has no fill time

#### Scenario: Readings seconds apart
- **WHEN** a window's only readings are 10% and 12%, 5 seconds apart
- **THEN** its row shows "—" for the projection, and it has no fill time
