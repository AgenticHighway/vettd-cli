## ADDED Requirements

### Requirement: Published prices are checked outside Lens
A check outside Lens SHALL compare Lens's prices with both makers' pricing
pages and name each price that changed, model that is new or gone, and price
table, name note, footnote or promotion it doesn't know. It SHALL NOT change
a price.

Covered by: `saved_pages_match_the_table`, `a_changed_new_or_removed_price_is_named`, `a_price_outside_the_known_tables_is_named`, `prompt_limits_are_the_pages` (src/pricing/published.rs).

#### Scenario: Price changed
- **WHEN** Anthropic's page prints $1.10 input for Claude Haiku 4.5 and Lens charges $1
- **THEN** the check fails and names `claude-haiku-4-5`, the input price, $1.1 and $1

#### Scenario: Price somewhere new
- **WHEN** a page prints a model's price in a table the check doesn't know
- **THEN** the check fails and names the table's heading and columns

### Requirement: A pricing page that can't be read fails the check
When a maker's pricing page can't be downloaded or read, the price check
SHALL fail, and SHALL still compare the other maker's page.

Covered by: `an_unreadable_page_never_passes`, `one_page_that_fails_does_not_hide_the_other` (src/pricing/published.rs).

#### Scenario: Page not readable
- **WHEN** OpenAI's page comes back as an error page, or without one of its price tables
- **THEN** the check fails, says none of OpenAI's prices were compared, and still compares Anthropic's
