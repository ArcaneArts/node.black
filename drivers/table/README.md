# Tables

The driver behind tables people define: tasks, bugs, contacts, anything. [docs/DRIVERS.md](../../docs/DRIVERS.md) says what a driver is.

A table is a node. What is in it are records, so undo, history and sync work on all of them.

| Record | Is |
| --- | --- |
| `row` | One row. What people typed, and nothing that can be worked out. |
| `field` | One column: its name, its type and its settings |
| `view` | A saved way to look at the rows, or a form |
| `my_view` | The same for one person. Takes no more than Read. |
| `rule` | "When this happens, do that" |
| `template` | A row to start from, with its subtasks |

## What is stored and what is not

Formulas, counts and sums are worked out when somebody looks. They are never out of date, a change to a formula changes one record, and "today" can be another day for somebody in Tokyo. The price is that sorting or filtering by a formula reads every row. Everything else is a question to the store, which reads only the rows on the page.

IDs are made from the first name something had, such as `due_date`, and never change. Formulas, views and rules store IDs, so renaming a column or a choice breaks nothing.

The order made by hand is a text in each row that sorts between its neighbors. Moving a row changes that row only, so two people who move different rows both get what they wanted.

## Formulas

`{Price} * {Count}`, `if({Due} < today(), "late", "fine")`, `join(", ", {Tags})`. Columns are named in braces, and names of one word also work without. `{Trip.end}` is the end of a range. Text can be put together with `&`. Adding a number to a date adds days.

An empty value counts as nothing: adding to it leaves the other number, and multiplying with it gives nothing. `functions()` in [src/lib.rs](src/lib.rs) lists every function with an example.

There are no loops, a column cannot depend on itself, and one cell can only cause so much work.

## Filters

```json
{ "all": [
  { "field": "done", "is": "is", "value": false },
  { "any": [
    { "field": "due", "is": "before", "value": "today" },
    { "field": "who", "is": "has", "value": "me" }
  ] }
] }
```

| For | `is` can be |
| --- | --- |
| Everything | `empty`, `filled` |
| Text | `is`, `is_not`, `has`, `has_not` |
| Numbers | `is`, `is_not`, `above`, `at_least`, `below`, `at_most` |
| Dates | `on`, `is_not`, `before`, `after`, `at_least`, `at_most`, and `in` with `week`, `month+1` or `year-1` |
| Choices, people, relations | `is`, `is_not`, `any_of`, `none_of`, `has`, `has_not` |

Dates can be typed the way people do: `tomorrow`, `friday`, `in 3 days`, `today-7`, `24 Dec`.

## Rules

A rule waits for a row that is added, a field that changes, a date that is reached or a row that enters a view. It can set a field, tell somebody or add a row. What it does is part of the same step, and undone with it.

A text can say what is in a field, `{Owner}`, and for a rule that waits for a date also its day, `{when}`: today, yesterday, 23 Dec. A rule makes up for the time the server was off, so "today" is only right if it is worked out when the text goes out.

A rule runs at most once for a row in one step, and a row that a rule added does not set off rules for new rows. So two rules that undo each other both run once, and it ends there.

## For other apps

A table with something that can be done is a list of `tasks`. One with a date that counts has `events`, and one with mail addresses or phone numbers has `people`. The first date and the first person that are added count, until somebody chooses others with `main`.

Every view is also a CSV file below the table, such as `Board.csv`.

## The grid

`web/` has the screens. The driver works out everything: which rows, in which order, in which groups, with which results. The browser only draws, so there is no second place that sorts or calculates.

1. `look` with `limit: 100` brings the first page, so something is there at once.
2. `look` with `order: true` brings the IDs of all rows in their order, and nothing else.
3. `look` with `rows: [...]` brings the ones that come into sight. They are kept by ID, so a new row at the top asks for nothing again.

What somebody types goes to the driver as it is, and `tomorrow` or `1.200,50` is read there. The screen shows a guess until the answer comes. A new row brings its own `id`, so it can be typed into before the server knows it.

With 100,000 rows on a real server, on the same Mac (M4 Max), the first ones are there after 0.25 s and all of them can be reached after 1.4 s. A change shows after 0.1 s, and scrolling stays at 60 frames a second.

One field has the keyboard for the whole grid. It types, copies, pastes and speaks to a screen reader, and what is selected is drawn over the cells.

## Speed

A table with 100,000 rows and 60 columns in the real store, measured on 24 December 2026 on an M4 Max. The numbers are processor time, because the computer was busy with other work. Waiting for the disk is not in them.

| | |
| --- | --- |
| Show the first 100 rows, or the next | 20 ms |
| Change a cell, add a row, move a row | Under 10 ms |
| A board with three groups and their counts | 1.2 s |
| Filter with "or", sorted by a date | 1.5 s |
| Groups with the sums of two columns | 1.6 s |
| Sort or filter by a formula | 1.7 s |
| Sort by a sum over subtasks | 2.8 s |
| Search in every text | 2.0 s |
| Change 33,333 rows in one step | 9.9 s |
| Give a column another type | 12 s |
| Add 100,000 rows | 14 s |

Whatever counts, or looks at a column without an index, reads all 100,000 rows. Most of that time goes into reading their JSON.
