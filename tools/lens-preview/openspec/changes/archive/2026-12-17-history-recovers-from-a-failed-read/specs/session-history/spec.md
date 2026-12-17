## ADDED Requirements

### Requirement: History says when its read stopped
If History's read stops without its sessions, because it crashed or
couldn't start, History SHALL say that reading stopped and why, SHALL list
no rows, and SHALL NOT go on saying it is still reading. The dashboard
SHALL be unaffected.

#### Scenario: Read that stops
- **WHEN** History's read crashes before sending its sessions
- **THEN** History says "Reading stopped" with the reason, lists no rows, and the dashboard still shows its sessions
