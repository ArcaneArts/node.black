# Calendar

Status: the driver, its app and the way of an invitation work on a real server. Calendar apps can use it over CalDAV. The code is [`drivers/calendar`](../drivers/calendar/src/lib.rs).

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

Others see "Busy" and when. The title, place, notes, links and tags are in a record only whoever made the event can read, so they are not in search, activity, files or invitations. Someone with Write can still move or remove the event.

In the app a private event has no guests, because everybody could see who comes. One from a phone or a file can have them:

- Who invited and who comes are kept in that same record. Only whoever made the event sees them, in the app and in their calendar apps.
- Nobody on that list hears about it from us. The program that made the event writes to them.
- What people here had answered goes when an event becomes private, and does not come back if it becomes public again.
- Letters about it that still wait in the calendar go when an event becomes private, because they say the title and who was asked.
- Lines of a file that we do not understand are kept in that record too.
- Only whoever made it opens it again. Nobody with Write can do that by undoing something, also not by undoing what happened before it became private. An Admin of the calendar can take back anything, and so can take back that it became private.
- An answer to somebody outside is refused, because the letter would lie in the calendar for others to read.

## People

Somebody here gets a notice with the invitation as a file, also without access to the calendar, and can add it to one of their own. A mail address gets a letter: a record with the `.ics` that waits in the calendar until the mail account of whoever invites takes it along. `receive` takes in what comes back.

- An answer counts only if it comes from the address that was invited, and only if that address is on the list.
- A file, or an event saved by a phone, answers only for whoever saves it. What other people here said stays as it is. For a guest with only an address the file is all there is, so that counts.
- Only whoever invited can call something off. It then stays in the calendar, crossed out.
- When all of it moves, everybody is asked again. When one time moves, the answers stay and everybody hears about it.
- Quick add invites full addresses and never first names. It says which names it found, so a screen can offer them.

**When is Dana free.** `busy` gives times and nothing else. An Admin of a calendar can open that one action to people without access. `find_time` takes the busy times of others and gives the best times for everybody, and says who would miss it if there is none.

## Reminders

Everybody has their own, for everything in a calendar and for single events. A new calendar reminds whoever made it ten minutes before, and at nine in the evening before a whole day. Each comes once. After the program was off, those for things that are not over yet still come.

A phone without a connection has to remind by itself. `reminders` says what will come between two moments, for whoever asks: `id`, `at`, `title`, `body`, `about` and `start`. The `id` stays when the event moves. The notice from the server is `about` the same and comes within a minute or two after `at`, so the phone knows that it has said it already. The runner and this action share their code.

## Files and feeds

Each event is an `.ics` file on disk, with all of its changed times in it. The whole calendar is `calendar.ics` below the node. What a file says that we have no field for is kept and written back.

When a file is edited, only what is different in it changes here. Dropping the same file in twice adds nothing. An import says what it left out.

A calendar can follow another one at an address. The address is kept as a secret, since Google and others put a password in it. Nobody can change such a calendar, but everyone can set reminders in it. If the address stops working, what was there stays.

## CalDAV

Calendar apps can use the calendars here. Which ones were tried is in [KNOWN.md](KNOWN.md#calendar). [`dav`](../drivers/calendar/src/dav/mod.rs) knows the protocol, and nothing about sign-in or storage. It has two halves:

- **The driver** answers whatever reads one calendar, through `Core::answer`. The core checks access first.
- **The door** is for what spans calendars: who somebody is, and the list of their calendars. The server lends it a `Shelf` with a handful of operations, all done as the person who signed in. Saving and removing are actions, with the same checks, history and invitations as in the app.

The server's shelf is [`shelf.rs`](../crates/nbk-server/src/protocols/shelf.rs).

**To connect an app,** make a key for it on the page of your account. Then add a CalDAV account in the app, with:

- the address of the server,
- the name of your folder as the user name,
- the key as the password.

"Use in another app" in the Calendar app makes such a key and shows all three. Apple's Calendar needs an address that begins with `https`.

How the server lets apps in is in [the design](DESIGN.md#git-and-calendar-apps).

| A client | Gets |
| --- | --- |
| Changes an event that somebody else changed since | An error, and the newest version. Nothing is overwritten. |
| Asks what is new | Only that, also when a guest answered or one time of a series was changed |
| Splits a series, as Apple does for "this and later" | Two events, with nothing lost in between |
| Is for somebody who can only read | "Busy" for private events, and no way to write |

Every event has a version of its own for each person, since reminders and private events differ. A program that sends invitations by mail itself keeps doing so. People here are told by us.

## The screens

**Comments** on an event stand at the end of its panel, for the whole series. A notice about one is told by Calendar, and opens the event with it.

In [`web`](../drivers/calendar/web/index.ts), as an app of its own and inside the main one. It shows every calendar somebody can open over each other, wherever it lives in the tree.

| View | |
| --- | --- |
| Day, three days, week | Hours down the side. Days and weeks scroll on without an end. |
| Month | Weeks under each other, also without an end |
| Agenda | A list of the next three months |
| Year | How full each day is |
| Day, on a phone | A list, with a week above it that folds out into its month |

**Events are changed where they stand.** Drag over nothing to make one, drag one to move it, and drag an edge to make it longer. With a finger, hold first. On a keyboard, Alt and the arrows move it, and Shift as well makes it longer. Escape while dragging puts it back. A series asks right there whether you mean this one, this and later, or all. What is known about an event stands beside the grid, and so does its form.

- **Things with a date from other drivers** are drawn lightly, such as rows of a table or tasks. They open where they live.
- **A second time zone** can stand beside the hours. This device remembers it.
- **Find a time** puts the day of each calendar side by side, with the best times under it.
- **Add from a sentence** marks what each word was taken for while you type.
- **Invitations for people elsewhere** wait until you send them. You choose the inbox, and answers come back to its address. `envelope` writes that address into the letter, and leaves out the people here who have no mail address.
- **A calendar file** in the tree stays a file. [`file.tsx`](../drivers/calendar/web/src/file.tsx) draws the events in it for the page of that file, and offers to add them to a calendar or to make one from them.
- **A link to an event**, and a notice about one, opens it on its day. A series opens at its next time.

Only what is in sight is drawn. With 20,000 events in a year that is about 500 of them. Scrolling took 16.7 ms a frame, and 17 to 33 ms for the slowest 1%, on a Mac that was busy with other work.

## What to call

Every action works in the app, the command line, HTTP and MCP. The ones a program needs most:

| Action | Does |
| --- | --- |
| `look` | Events between two days, each time of a repeating one by itself, with its `id` and `key` |
| `open` | One event with notes, guests and reminders |
| `add`, `quick_add` | From fields, or from "lunch with Dana friday 12:30 at the harbor" |
| `change`, `move`, `remove` | With `key` and `which`: `one`, `later` or `all` |
| `understand` | What a sentence would become, and what each word was taken for |
