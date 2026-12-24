# The driver contract

Status: version 0, written and tested. It grew on 2026-12-24 for repositories, mail, chat, tables and calendars, which are being built on it now. The code is [`crates/nbk-driver`](../crates/nbk-driver/src/lib.rs). Read [DESIGN.md](DESIGN.md) first for how drivers fit in.

A driver adds a kind of node: a calendar, an inbox, a repository. This is the agreement between a driver and the core. It exists so that many people and agents can write drivers at the same time without touching the core or each other.

## The one rule

**A driver never saves anything. It returns what should change, and the core saves all of it or none of it.**

Someone moves an event. The core checks their access, checks the input, and asks the calendar driver. The driver answers "change these two fields, and write this line in the activity list". The core checks that answer and saves it.

Everything the core promises on every kind of node follows from this:

- **Undo** works without help, because the core saw every change.
- **Logs** cannot be skipped, because every call passes through the core.
- **Sync** works the same for an edit made here and one made offline yesterday.
- **A crash** halfway through leaves nothing half saved.
- **A bad driver** can spoil its own node and nothing else.

## What a driver provides

First, a manifest. It is plain data, and the API, CLI, MCP tools, menus and logs are built from it.

| In the manifest | Example |
| --- | --- |
| Kinds of node, and where the truth is | `calendar`, ours |
| Way of syncing | One file, records, or its own |
| File endings | `.ics` |
| Records and their fields | An event has a title, a start and an end |
| Actions, the level each needs, and whether it can be undone | "Move" needs Write |
| Lines for the activity list | "moved {title} to {start}" |
| Runners | "remind", every minute |
| Shapes it fits | Its events are `events`, so the Calendar app finds them |
| Notices | "{title} starts soon" |
| Live messages | "typing", which nobody saves |

Then it answers questions. Only the manifest is required.

| The core asks | When |
| --- | --- |
| `create` | Someone makes a node of this kind |
| `act` | Someone uses an action |
| `check` | Any change is about to be saved, including one from a device that was offline |
| `run` | A runner's time has come |
| `export`, `import` | A record becomes a file on disk, or a file on disk was edited |
| `scrape` | The search index needs the text of one item |
| `stats` | Someone looks at the node's numbers |
| `health` | Monitoring asks whether it is working |
| `kind` | People define the fields themselves, as in a table |
| `list`, `read` | Someone looks below the node at things that are not stored, such as branches and files in a repository |
| `answers`, `answer` | A request arrives in a protocol of its own, such as Git |
| `settle` | A folder of its own may have changed, and the records have not heard |

To read a long list page by page, a driver passes the place of the last record it saw, which is that record's sort value and ID. The next page starts there, even if the record has been moved or removed since.

A small calendar takes under 400 lines, a third of them for reading and writing `.ics` files. [`drivers/example-calendar`](../drivers/example-calendar/src/lib.rs) is the one to copy, and [`drivers/example-note`](../drivers/example-note/src/lib.rs) shows the smallest useful driver, for a kind that is one file.

## What some kinds need

Most drivers use none of these.

**Records that belong to one person.** How far you have read, a draft, a star, your own view of a table. A type of record marked `personal` is only ever given to its owner. Changing one needs no more than Read, and never shows up in the activity list.

**Fields that people define.** A table's columns are records in the table itself. `kind` turns them into the kind of that one table, and everything else is checked by it. So adding a column has undo, history and sync like any other change.

**Telling people, and waking up later.** An outcome can carry notices for one person, for the Admins or for everyone who can open the node. It can also ask for a runner to run at a moment. That is how a message is sent tomorrow at nine, or a reminder arrives ten minutes before. Both are saved with the change or not at all.

**A folder of its own.** A repository is a real folder on the server that Git works on. That folder and the records cannot be saved in one step, so the driver has `settle`: look at the folder, and return what the records have not heard. It runs after a push, at every start and after a restore, and doing it twice changes nothing.

**Other servers.** The core opens every connection. When someone types a password, the core keeps it and gives the driver a stand-in, a text that means nothing. Sent through the connection, it turns into the real one on the way out, and only once the connection is protected. A driver can use a password and never see it.

## Asking for records

A query has tests that must all hold, fields to sort by, and a limit. A test on an indexed field is fast. `tally` counts instead, for each value of a field, and can add up others.

| Test | Holds when the field is |
| --- | --- |
| `Equal`, `Not`, `OneOf` | The same, anything else, one of several |
| `Below`, `AtLeast` | A lower or higher number, time or text |
| `Has` | A text with this in it, or a list with this in it |
| `Missing`, `There` | Empty, or not |

Text is sorted without looking at the letter case of A to Z, and a missing value counts as lowest. The store and the test kit are compared on hundreds of random queries, so a driver gets the same answer from both.

## Stats, logs and search

These were asked for on every kind of node. Two of the three do not need the driver, which means it cannot get them wrong.

| | The core does | The driver adds |
| --- | --- | --- |
| **Storage** | Measures every byte itself: records, saved blobs, old versions, trash | A label when it saves something, such as `attachments`, so the total can be broken down |
| **Access** | Records who opened or changed what, when, and through which app or AI | Nothing |
| **Activity** | Keeps the list, and shows times in the reader's own time zone | The sentence, once, in the manifest |
| **Numbers** | Shows and charts them | What only it knows, such as unread messages |
| **Search** | Decides when to index, splits long text, filters every result by access | `scrape`: the title, the plain text, a time, and facts such as the sender |

`scrape` answers for one item at a time and always gives the same answer for the same item. So the index can be rebuilt at any moment, and when we add embeddings they use the same text. No driver will need to change.

## How drivers are tested

[`nbk-driver-test`](../crates/nbk-driver-test/src/lib.rs) plays the part of the core, in memory. Every driver passes the same test, called `problems`. Give it a few sample actions and it checks that:

- the manifest makes sense and every action was tried
- the same question gets the same answer twice
- every change is announced in the activity list
- undo returns to exactly what was there
- every record survives becoming a file and coming back
- damaged and half-written files give an error and never a crash
- looking at something changes nothing
- search can find something in it
- what belongs to one person is not told to everyone, and Read changes nothing else
- everything it lists can be read, page by page too, and a path cannot climb out
- settling twice changes nothing the second time

The test is tested too. It is run against sixteen drivers that are each broken in one way, and it has to catch them all.

It is a stand-in. The same checks have to pass on the real core once that exists, which is [step 2 of the foundation](FOUNDATION.md#the-steps).

## What is not in version 0

Running outside the program, in a sandbox. That waits for the first driver we did not write.

The contract stays at version 0 until files, a records driver, repositories and tables all work on it. Then it becomes version 1, and changes after that must not break existing drivers.

## Working on drivers in parallel

- One driver is one folder in `drivers/`, screens included. Work on a driver stays in that folder.
- Drivers never use each other. If two need to meet, they do it through a shape such as `events`.
- If the contract is missing something, that is a separate change to `nbk-driver`, reviewed by itself, before the driver that needs it.
- A driver is ready when `problems` finds none and its own tests pass.
