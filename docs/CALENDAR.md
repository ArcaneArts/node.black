# Calendar

Status: the driver is written and tested on the stand-in core. CalDAV and the screens come next. The code is [`drivers/calendar`](../drivers/calendar/src/lib.rs).

A calendar is a node, and each event in it is a record. Read lets someone see it, answer invitations and set their own reminders. Write lets them add and change events. Admin lets them share it.

## When something is

An event keeps **what the clock says and the name of the place**, such as nine o'clock in `Europe/Amsterdam`. The exact moment is worked out from that. So a meeting at nine stays at nine when clocks change, and also when a government changes the rules. The rules come with the program and not from the computer, so everyone gets the same answer without internet. After an update, a runner goes over all events once.

| Kind | Kept as |
| --- | --- |
| A time | What the clock says, and the place. A flight has a second place for its end. |
| Whole days | The first and the last day, the same everywhere |
| Seven in the morning, wherever I am | What the clock says, and no place |

If clocks skip the hour something falls in, it comes an hour later that day. The standard says to leave it out, but then a pill at half past two would be missing one night a year.

## Repeating

The full RRULE of [RFC 5545](https://www.rfc-editor.org/rfc/rfc5545#section-3.3.10), written by us. It is compared with python-dateutil on 737 rules, including every example of the RFC. [`tools/known-rules.py`](../drivers/calendar/tools/known-rules.py) makes that list, and says where the two differ on purpose.

**This one, this and later, all.** Three things keep an occurrence from getting lost or doubled, also when two people change a series at once or one of them was offline:

- Every changed occurrence is a record of its own. Its ID comes from the day it first fell on. Two people who change different ones never touch the same record.
- When a whole series moves by a day, it remembers how far. So a change made before the move still finds its occurrence.
- "This and later" adds a part that says from which day it counts. The part before it ends where the next one starts, so two parts never both have the same occurrence.

A test does thousands of random edits and compares the result with a calendar that simply keeps a list. Another lets two people edit apart and puts the results together.

What happens in cases that could go either way:

| Someone | Then |
| --- | --- |
| Changes the title of all, and one had its own | That one keeps its own |
| Moves all, and one had been moved by hand | That one stays where it was put |
| Changes how all of them repeat | Changed ones that no longer fall on a day of the series go. Undo brings them back. |
| Changes one that somebody else took out | It is an error, and nothing comes back by itself |

## Private events

Others see "Busy" and when. The title, place, notes, links and tags are in a record only whoever made the event can read, so they are not in search, activity, files or invitations. Someone with Write can still move or remove the event. A private event has no guests, because everybody could see who comes.

## People

Somebody here gets a notice with the invitation as a file, also without access to the calendar, and can add it to one of their own. A mail address gets a letter: a record with the `.ics` that waits in the calendar until the mail account of whoever invites takes it along. `receive` takes in what comes back.

- An answer counts only if it comes from the address that was invited, and only if that address is on the list.
- Only whoever invited can call something off. It then stays in the calendar, crossed out.
- When all of it moves, everybody is asked again. When one time moves, the answers stay and everybody hears about it.
- Quick add invites full addresses and never first names. It says which names it found, so a screen can offer them.

**When is Dana free.** `busy` gives times and nothing else. An Admin of a calendar can open that one action to people without access. `find_time` takes the busy times of others and gives the best times for everybody, and says who would miss it if there is none.

## Reminders

Everybody has their own, for everything in a calendar and for single events. A new calendar reminds whoever made it ten minutes before, and at nine in the evening before a whole day. Each comes once. After the program was off, those for things that are not over yet still come.

## Files and feeds

Each event is an `.ics` file on disk, with all of its changed times in it. The whole calendar is `calendar.ics` below the node. What a file says that we have no field for is kept and written back.

When a file is edited, only what is different in it changes here. Dropping the same file in twice adds nothing. An import says what it left out.

A calendar can follow another one at an address. The address is kept as a secret, since Google and others put a password in it. Nobody can change such a calendar, but everyone can set reminders in it. If the address stops working, what was there stays.

## What to call

Every action works in the app, the command line, HTTP and MCP. The ones a program needs most:

| Action | Does |
| --- | --- |
| `look` | Events between two days, each time of a repeating one by itself, with its `id` and `key` |
| `open` | One event with notes, guests and reminders |
| `add`, `quick_add` | From fields, or from "lunch with Dana friday 12:30 at the harbor" |
| `change`, `move`, `remove` | With `key` and `which`: `one`, `later` or `all` |
| `understand` | What a sentence would become, and what each word was taken for |
