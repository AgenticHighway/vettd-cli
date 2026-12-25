## ADDED Requirements

### Requirement: Published prices are checked outside Lens
A check outside Lens SHALL compare Lens's prices with both makers' pricing
pages and name each price that changed, model that is new and model that is
gone. It SHALL fail when a page can't be downloaded or read, and SHALL NOT
change a price.

Covered by: `saved_pages_match_the_table`, `a_changed_new_or_removed_price_is_named`, `an_unreadable_page_never_passes` (src/pricing/published.rs).

#### Scenario: Price changed
- **WHEN** Anthropic's page prints $1.10 input for Claude Haiku 4.5 and Lens charges $1
- **THEN** the check fails and names `claude-haiku-4-5`, the input price, $1.1 and $1

#### Scenario: Page not readable
- **WHEN** OpenAI's page comes back as an error page, or without one of its price tables
- **THEN** the check fails and says no price was compared
