# Spec Delta

## ADDED Requirements

### Requirement: Log files are read side by side
The local readers MAY read several log files at once, 8 at most, and only
one of them a file of 8 MB or more. What the files hold SHALL be joined in
one fixed file order, so that every figure is the same as when the files are
read one after another. A failure while reading a file SHALL end the read
with that failure's own message.

Covered by: `files_read_at_once_come_back_in_order` and
`tool_results_find_calls_in_earlier_files` (src/local/tests.rs). Speed is
measured by hand, not tested.

#### Scenario: Tool result in a later file
- **WHEN** a file holds a result for a tool call that only an earlier file holds
- **THEN** the result counts under that call's tool, as it did when files were read in turn

#### Scenario: Later file finishes first
- **WHEN** two files hold the same request and the later one is read sooner
- **THEN** the request still counts once, in the session it would have if they were read in turn

### Requirement: Read files don't pile up in memory
Each file SHALL be joined once every file before it has been, not after the
last one is read. The limit of one parsed line, or one parsed batch, held at
once SHALL apply to each file being read.

Covered by: `files_are_joined_while_others_are_read` (src/local/tests.rs).
Peak memory is measured by hand, not tested.

#### Scenario: Sessions that repeat each other
- **WHEN** many files repeat the same requests
- **THEN** the repeats in the first files are dropped while later files are still being read
