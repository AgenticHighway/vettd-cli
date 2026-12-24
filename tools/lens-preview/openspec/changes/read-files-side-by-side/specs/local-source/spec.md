# Spec Delta

## ADDED Requirements

### Requirement: Log files are read side by side
The local readers MAY read several log files at once. What the files hold
SHALL be joined in one fixed file order, so that every figure is the same
as when the files are read one after another. A failure while reading a
file SHALL end the read with that failure's own message.

Covered by: `files_read_at_once_come_back_in_order` and
`tool_results_find_calls_in_earlier_files` (src/local/tests.rs). Speed is
measured by hand, not tested.

#### Scenario: Tool result in a later file
- **WHEN** a file holds a result for a tool call that only an earlier file holds
- **THEN** the result counts under that call's tool, as it did when files were read in turn

#### Scenario: Later file finishes first
- **WHEN** two files hold the same request and the later one is read sooner
- **THEN** the request still counts once, in the session it would have if they were read in turn
