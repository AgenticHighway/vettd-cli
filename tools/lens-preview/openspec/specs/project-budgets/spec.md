# project-budgets Specification

## Purpose
The Budgets page of `--live`: what each project spends in a month against a
budget, with warnings at percentages the person sets, and the daily totals that
Lens keeps for it.

## Requirements

### Requirement: Projects are found in the logs
Lens SHALL sort each Claude Code and Codex request into a project by the folder
it was made in. Copies and worktrees of one repo SHALL be one project, also once a
worktree is deleted. So SHALL the parts of one product be, such as repos of one
owner whose names start with the same telling word.

Covered by: `copies_worktrees_and_parts_are_one_project`,
`a_deleted_worktree_still_belongs_to_its_repo` (src/projects/tests.rs).

#### Scenario: A worktree
- **WHEN** a session runs in a worktree of a repo
- **THEN** its spend is in the same project as the repo's

### Requirement: A project outlives its folder
What the person set for a project SHALL stay with it once its folder is deleted.

Covered by: `a_deleted_project_folder_keeps_its_name_and_budget`
(src/projects/tests.rs).

#### Scenario: A folder that isn't in git
- **WHEN** a project folder with a budget is deleted while its logs are still there
- **THEN** its spend is still in a project of that name, with that budget

### Requirement: Spend in no project is shown
Spend made in a folder that belongs to no project, such as a temporary one, SHALL
be shown with its folder and why it is in none.

Covered by: `spend_outside_any_project_is_named_and_not_lost`
(src/projects/tests.rs).

#### Scenario: The home folder
- **WHEN** a session runs in the home folder and changes no project's files
- **THEN** its spend is listed as in no project, with that folder

### Requirement: A match by name alone is asked about
When only a name says that a folder belongs to a project, Lens SHALL ask, and
SHALL leave its spend out of every project until it is answered. An answer SHALL hold
from then on, and the person SHALL be able to take it back.

Covered by: `a_match_by_name_alone_waits_for_an_answer`,
`a_part_can_be_split_off_and_a_project_put_into_another` (src/projects/tests.rs), `a
match by name is asked about once, and can be taken back`
(tui-tests/tests/live.test.mjs).

#### Scenario: A folder that is gone
- **WHEN** a deleted folder that named no repo has the name of a repo elsewhere
- **THEN** the page asks whether they are one project, with the folder's dates and dollars

### Requirement: One-off folders are one project
Folders whose name was made for one chat or one try, and repos in a temporary
folder, SHALL together be one project, unless they name a repo or something ties
them to a project.

Covered by: `folders_made_for_one_chat_are_one_project` (src/projects/tests.rs),
`names_that_an_agent_made_for_one_chat`, `names_that_a_person_gives_a_project`
(src/projects/oneoff.rs).

#### Scenario: A folder for each chat
- **WHEN** three sessions each ran in a folder named by a date and a random number
- **THEN** the page shows one project with the spend of all three

#### Scenario: A name with a word of its own
- **WHEN** a session runs in `chat-app-2026-01-05` or `demo-gpt4o`
- **THEN** that folder is a project and no one-off folder

### Requirement: The person sorts one-off folders
The person SHALL be able to take a one-off folder out or put another in, and what is
set for them all SHALL hold for those that come later, and for no other project.

Covered by: `what_is_said_of_one_one_off_folder_is_not_said_of_all`
(src/projects/tests.rs).

#### Scenario: One in a project, and a budget for the rest
- **WHEN** one of them was put into a project, and the person then types a budget for them all
- **THEN** the budget holds for the others, and that project's stays as it was

### Requirement: Projects are joined and grouped on the page
The person SHALL be able to pick several projects and join them into one or move them
to a group, and to take either back. The one that others are put into SHALL keep its
name and what was set for it.

Covered by: `projects are joined with two ticks and a press, moved to a group, and it
can be undone` (tui-tests/tests/live.test.mjs),
`a_project_put_into_another_goes_by_what_was_set_there` (src/projects/tests.rs).

#### Scenario: A small project with a budget of its own
- **WHEN** it is joined into a bigger one that has another budget
- **THEN** the bigger one's budget holds for both

### Requirement: Nothing set is lost by a join
What was set for a project that is put into another SHALL be put aside, and the page
SHALL say so. It SHALL hold again once the project is split off. Of all that was said
of where a folder belongs, the last SHALL hold.

Covered by: `one_joined_before_can_be_split_off_with_its_own_budget`
(src/projects/tests.rs), `projects are joined with two ticks and a press, moved to a
group, and it can be undone` (tui-tests/tests/live.test.mjs).

#### Scenario: Joined and split off
- **WHEN** a project with a budget of $50 is joined into another and later split off
- **THEN** its budget is $50 again

### Requirement: The page answers first and adds up
`--live` SHALL open on Budgets, which SHALL begin with whether any project needs a look, what was spent and where the
month is heading. It SHALL show the biggest projects and those that need a look, and
fold the others with their dollars in sight. What it shows SHALL add up to the month's total.

Covered by: `many projects: a few in sight, the rest one step away, and all of it adds
up` (tui-tests/tests/live.test.mjs).

#### Scenario: Two dozen projects
- **WHEN** 24 projects have spend this month
- **THEN** eight are listed, and one line holds the other 16 and their total

### Requirement: Only what matters asks for a look
A project SHALL need a look when it has passed a warning that isn't dismissed or, from
the eighth day, is heading for a quarter more than its budget.

Covered by: `only a project far off its budget needs a look, and the page says which`
(tui-tests/tests/live.test.mjs).

#### Scenario: A little over
- **WHEN** a project has spent $40 of $100 by the 16th and is heading for $120
- **THEN** its row says that it is close to its budget, and it needs no look

### Requirement: Repos without spend are named once
The page SHALL name the repos beside the person's projects that have no spend. It SHALL
leave out one whose name it shows already, one-off folders, and what is in a temporary
or tool folder, which it SHALL NOT look into for this.

Covered by: `repos_without_spend_are_named_once_and_not_the_passing_ones`
(src/projects/tests.rs).

#### Scenario: A test's repos
- **WHEN** a session ran in a repo that a test made in the temporary folder
- **THEN** the other repos in that folder aren't listed

### Requirement: The first count shows spend so far
Until every log has been read once, the page SHALL show each project's spend so far and
say that Lens is still counting. It SHALL warn only if Lens kept totals from an
earlier run, and SHALL save nothing until all logs are read.

Covered by: `a_first_count_shows_spend_so_far_and_no_budget`,
`part_of_the_spend_sets_off_no_warning` (src/projects/tests.rs),
`the first count shows spend by project before every log is read`
(tui-tests/tests/live.test.mjs).

#### Scenario: The first start
- **WHEN** Lens has read some of the logs and kept no totals before
- **THEN** the page shows dollars by project and no budget

### Requirement: Names and groups are the person's
Groups SHALL start as the owners of the repos. The person SHALL be able to
rename a project or group and to move a project to another group. No name of a person's
project or group SHALL be fixed in Lens.

Covered by: `groups_come_from_repo_owners_and_take_any_name` (src/projects/tests.rs).

#### Scenario: A group renamed
- **WHEN** the person renames the group of a repo owner
- **THEN** every project of that owner is in the group of the new name

### Requirement: Every project has a budget
On the 1st, a project's budget SHALL be the spend of the 28 days before, scaled to the
month's days, plus a quarter, rounded up, and SHALL stay so until the month ends. A project that is new, or starts again after 28 days without spend, SHALL get one
on its eighth day.

Covered by: `a_steady_project_gets_four_weeks_and_a_quarter`,
`a_new_project_gets_its_budget_on_day_eight`,
`four_quiet_weeks_make_it_quiet_and_then_new` (src/projects/budget.rs).

#### Scenario: A steady project
- **WHEN** a project spent $2 on each of the 28 days before a month of 30
- **THEN** its budget is $75 all that month

### Requirement: The person's own budget wins
A budget the person types SHALL win until they ask for Lens's again. The page
SHALL show spent, budget, percentage and where the month is heading at the pace
of the last 14 days.

Covered by: `a_typed_budget_wins_until_it_is_taken_back` (src/projects/tests.rs),
`heading_goes_on_at_the_pace_of_two_weeks` (src/projects/budget.rs).

#### Scenario: A budget of one's own
- **WHEN** the person types a budget
- **THEN** it replaces Lens's number, also after Lens is started again

### Requirement: Warnings at percentages the person sets
A project SHALL warn when its spend reaches a percentage of its budget: 80 and
100 until the person sets others, for all projects or for one. Each SHALL show on
the page until dismissed, and once dismissed not again that month unless
the budget changes.

Covered by: `each_warning_shows_once_a_month_until_dismissed`,
`percentages_are_for_all_projects_or_for_one` (src/projects/tests.rs), `a budget and
its warnings are set on the page, and outlive Lens` (tui-tests/tests/live.test.mjs).

#### Scenario: Dismissed, then the next one
- **WHEN** the warning at 80% was dismissed and the project reaches 100%
- **THEN** the warning at 100% shows

### Requirement: Warnings don't fill the other pages
Budgets SHALL show at most three warnings in full, those furthest over first, and mark
the others in its list. Another page SHALL show one alone in full, and several as one
line that links to Budgets.

Covered by: `many warnings don't fill the other pages, and use with no price isn't
called quiet` (tui-tests/tests/live.test.mjs).

#### Scenario: Five warnings
- **WHEN** five projects have passed a warning
- **THEN** Overview says so in one line that leads to Budgets

### Requirement: A warning says what it means
A project that has used its whole budget SHALL be called over budget, whatever
percentages it warns at. A warning before that SHALL say, from the eighth day, whether
the month ends inside the budget at the pace of the last 14 days.

Covered by: `a warning says what is over, and where the month ends`
(tui-tests/tests/live.test.mjs).

#### Scenario: Past 80% on the 30th
- **WHEN** a project has used 85% of its budget and is heading for 95%
- **THEN** its warning says that the month ends inside the budget

### Requirement: A project says where its money went
A project's panel SHALL show this month's dollars by day and by model, last month's
total, and the costliest sessions whose logs are still here. Each session SHALL open
from there and lead back. No name that a log gives a session SHALL reach the page.

Covered by: `a_project_says_where_its_money_went` (src/projects/tests.rs), `a project's
panel says where the money went, down to the session` (tui-tests/tests/live.test.mjs).

#### Scenario: Over budget
- **WHEN** the person opens a project that is over its budget
- **THEN** they see the day it spent the most and can open the session that cost the most

### Requirement: Totals outlive the logs
`--live` SHALL keep daily totals in `~/.vettd/lens/days.json`, so that spend counts
after the agent deletes its log. A request in both SHALL count once. The file SHALL
hold no title, prompt, answer or session id.

Covered by: `a_deleted_log_keeps_its_totals_and_nothing_counts_twice`,
`what_isnt_saved_yet_counts_after_its_log_is_deleted`,
`the_kept_files_say_nothing_of_a_session` (src/projects/tests.rs),
`what_is_saved_outlives_lens_and_warns_in_the_status_line` (tests/live.rs).

#### Scenario: Claude Code deletes a chat
- **WHEN** a log that Lens has seen is deleted, also before Lens has saved its totals
- **THEN** its project's spend stays the same

#### Scenario: An answer still being written
- **WHEN** a request is first seen partway, on a day that has lost a log
- **THEN** it counts for all it cost by its end

### Requirement: A file Lens can't read is left alone
When `days.json` or `answers.json` is damaged or was written by a newer Lens, Lens
SHALL not write to it, and the page SHALL say so.

Covered by: `a_file_lens_cant_read_is_never_written_over` (src/projects/tests.rs).

#### Scenario: Damaged totals
- **WHEN** `days.json` is cut off in the middle
- **THEN** the page shows what the logs hold and says that the totals can't be read

### Requirement: Only the page can save
Lens SHALL save only for a request with this run's key, this page's own `Origin`
and the type `application/json`, and only what the page can say. An answer that isn't
saved SHALL be said on the page.

Covered by: `only_the_page_can_save` (tests/live.rs),
`what_nobody_could_say_on_the_page_is_refused` (src/projects/tests.rs), `it says so
when an answer isn't saved` (tui-tests/tests/live.test.mjs).

#### Scenario: Another web site
- **WHEN** a page from another site sends a budget to 127.0.0.1
- **THEN** Lens refuses it and no file changes

### Requirement: The limits are on the page
The Budgets page SHALL say that work done in the cloud isn't counted and that
dollars are published API prices, not a bill. When the budgets rest on less than 28
days of logs, it SHALL say since when there are any.

Covered by: `a budget and its warnings are set on the page, and outlive Lens`
(tui-tests/tests/live.test.mjs).

#### Scenario: First month
- **WHEN** Claude Code's oldest log is from the 20 days before the 1st
- **THEN** the page calls this month's budgets rough and names that day
