# Later

Design work for things that wait, kept so it does not have to be worked out twice. [DESIGN.md](DESIGN.md) covers what comes first.

**Being built now**, since [round 5](DECISIONS.md#2026-12-24-round-5-answers): [objects people define](#objects-people-define) as tables, [calendar](#calendar), [mail](#mail), [chat](#chat), and one phone app per job. Their notes stay here until each has its own page.

Each entry is a [driver](DESIGN.md#drivers) unless it says otherwise, so adding one should not change the core.

## Objects people define

Tasks in the style of ClickUp, and any other kind of record. You name a class and list its fields, and every record is a real node with an ID, history, comments and sharing.

```yaml
class: Task
fields:
  title:    text
  due:      date
  assignee: person
  blocks:   node(class = Task), many
  code:     node(shape = pull_request)
provides:
  events: { title: title, start: due }
```

- A field can point at any node. A task can point at the pull request that finishes it.
- `provides` maps fields onto a [shape](DRIVERS.md#what-a-driver-provides). Map `due` to `events` and tasks appear in a calendar with no integration written.
- A record can live in any folder, next to files. A table, board or calendar is a view of every record of a class below some folder.
- Fields have permanent IDs, so renaming one breaks nothing. Removing one hides its values, and history keeps them.
- Two offline edits to one record merge field by field. If the same field changed twice, the later one wins and history shows both.

Built as tables, in [`drivers/table`](../drivers/table/README.md). A table has its own columns, so the class is the table itself. What still waits is one view over the rows of several tables.

## Databases

A database is a folder of tables, and a table is a folder of rows that draws as a grid. Rows are virtual nodes, so we never store a node per row. If someone comments on row 42, we store a small record keyed by its ref.

Our own are SQLite. Outside ones, such as Postgres, are references and look the same.

SQLite and not PGlite, because PGlite allows [one connection](https://electric.ax/blog/2026/06/25/pglite-reaches-10-million-weekly-downloads), is WebAssembly that a Rust server would have to host, and carries a full Postgres data directory per database.

## Calendar

The suggested first driver after the main four stages, because it is small and proves that [apps are views](DESIGN.md#two-ways-in).

- A calendar is a node, and each event in it is a record. On disk it is a folder of `.ics` files.
- `/calendar` shows every calendar you can see, merged. `/calendar/{ref}` shows one.
- Read lets someone see it, Write lets them add and change events, Admin lets them share it.
- CalDAV gives Apple Calendar and phones access.

## Mail

An inbox is a node. The Mail app lists every inbox you can see as an account. Sharing an inbox with Write gives a team a shared address, with no feature written for it.

Both kinds. An existing IMAP account is a reference: we keep a copy and send changes back. An address on our own domain is owned, with [Stalwart](https://github.com/stalwartlabs/stalwart), a Rust mail server, running beside us. Its license needs a check first. Receiving works anywhere. Sending goes through a relay until we have an address with a clean reputation, because [DigitalOcean](https://docs.digitalocean.com/support/why-is-smtp-blocked/) and [Google Cloud](https://docs.cloud.google.com/compute/docs/tutorials/sending-mail) block outgoing mail from their machines.

- By default a device holds recent mail. "Always sync" holds all of it, with attachments.
- Mail written offline waits in the outbox. Mail from an AI waits 60 seconds, so it can be stopped.
- Mail is text written by strangers. An AI that reads it should not also hold anything dangerous.

## Chat

In the style of Slack or Teams. A channel is a node and its messages are records. The Chat app lists every channel you can see. Who is in a channel is who has access to it. Files dropped into a channel are files in the tree.

## Drivers made by AIs

Much further out. Someone describes a kind of thing they want to keep, and an AI writes the driver for it.

Three rules in the first design keep this possible: a driver uses the same operations as everyone else, it can run in a sandbox outside the server, and its screens are made only of our components. A driver nobody has read should then be able to break its own nodes and nothing else.

## Cloud

Undecided. The research is in [CLOUD.md](CLOUD.md): rent plain machines anywhere, or own them, and build the rest.

Two rules matter as soon as any driver controls something real.

**Editing is not operating.** Giving someone Write on a project folder must not hand over the power button of a server inside it. The three access levels stay the only ones, and a driver says which level each action needs. For a server, restarting, deploying, opening a shell, creating and destroying all need Admin.

**Undo needs help from the driver.** A destroyed machine keeps its disk for 7 days. A folder has a budget, and going over it fails. What cannot be undone says so.

## The edge

A server elsewhere cannot reach a light on your home network, a NAS or a Docker socket. The edge is the same `nbk` program running at home and dialing out to your server, with no open ports. It offers drivers and volumes, and they appear in the tree like any others. When it is unreachable, its nodes show their last known state with an age, and their actions are disabled. Actions are never queued, because a restart that arrives six hours late is worse than an error.

## Secrets

A secret is a node with a "use" permission separate from "read". A driver can use a key that the person clicking the button can never see. Sharing a reference shares what we allow through it, never the credential behind it.

## Automations

A flow is a node with a trigger, steps and picked nodes. Triggers come from the event log or a clock. Steps are actions. Runs are virtual children with logs. CI is a flow triggered by a push that runs a container, so it needs the cloud.

Picking is granting: an automation given one calendar and one light can reach one calendar and one light. Nobody fills in a scopes screen. With objects, this grows into "when a Task moves to Done, do this". A visual editor comes after that.

## Our own document format

Settled as the direction, but not in the first pass. Blocks, edited live by several people, with any node embedded in the text, such as a real calendar or a real table.

A document would be one real file, `.nbdoc`, that holds the text and its editing history. Two people can then edit it on two planes, and the copies merge when they land. [Loro](https://docs.rs/loro/latest/loro/enum.ExportMode.html) is the first candidate because it can save a whole document with its history to one file and import another copy of it.

## Word files

A `.docx` should open in our own editor and save back to the same `.docx`. The danger is losing something, so:

- What we cannot edit is shown as a locked block and written back unchanged.
- A save changes the parts you touched and leaves the rest alone.
- Things only we have, such as a live embed, are saved into a Word file as a link.

We should not write this from nothing. Two libraries were checked, and the license decided it:

| Library | License | Verdict |
| --- | --- | --- |
| [EigenPal docx-editor](https://github.com/eigenpal/docx-editor) | Core and React parts are Apache-2.0. Some extras need a paid license. | First to try, using only the open parts |
| [SuperDoc](https://github.com/superdoc/docx-editor) | The editor is AGPL-3.0, but it needs an engine whose [license](https://docs.superdoc.dev/resources/docx-engine-license) says it is proprietary and cannot be redistributed | Ruled out |

[One comparison](https://benchmarks.law/editors-trial/round-trip) found EigenPal kept everything it checked, but that was a single document opened and saved without edits. Before choosing, take about twenty real Word files, change one sentence in each, save, and look at the result in Word.

## Spreadsheets and slides

Editing `.xlsx` and `.pptx` in the browser. [Euro-Office](https://github.com/Euro-Office/DocumentServer) can do it: AGPL-3.0, works in Microsoft's formats internally and speaks WOPI, the standard way to plug an editor into a file host. It is a whole server, and it looks like Office and not like us. It is also the fallback for Word files if our own editor cannot do them justice.

For Pages, Numbers and Keynote, Apple does not document the format. [iwork-rs](https://github.com/zebra-pig/iwork-rs) is a young Rust library that writes it and needs testing on real files.

## Sealed folders

Not a driver. In a sealed folder, only the computers of its members hold the key, and the server stores contents it cannot read. Connecting an AI to one hands the key to the server's memory for as long as that access lasts.

A sealed folder has no search, previews or browser editing on the server while it is locked.

## More than one server

Not a driver. The approach is worked out because it is the part most likely to lose data if improvised.

[Cloudflare Durable Objects](https://blog.cloudflare.com/sqlite-in-durable-objects/) run the same shape in production: many small SQLite databases, one owner each, changes shipped to object storage.

1. Opening a node file downloads it to local disk and claims ownership.
2. Reads and writes use the local file.
3. Changes ship to the volume as numbered segments, with regular snapshots.
4. Idle files close. The volume has everything.

Two servers must never both write the same node file. Ownership is recorded in the central database, never inferred from the bucket:

- The central database grants a file to one server for a limited time, with an epoch number that goes up on every change of owner.
- The owner stops accepting writes before its time runs out, unless it renewed.
- Nobody else gets the file until that time has passed. The new owner reads what was shipped, and the central database records where the old epoch ends. Anything uploaded late under the old epoch is ignored.

Draft 1 used "create this object only if it does not exist" in the bucket instead. That fails on storage we might run ourselves. Garage [does not support conditional writes and says it will not](https://garagehq.deuxfleurs.fr/documentation/reference-manual/known-issues/), and in [reported tests](https://github.com/lance-format/lance/issues/9762) it accepted the header and overwrote the data.

One server holds the central database at first, and a person promotes the standby if it dies. Automatic failover needs three control machines that vote.

We looked at [Litestream](https://litestream.io/reference/vfs/) for shipping. Its write mode detects conflicting writers but does not prevent them, and there is an [open race condition](https://github.com/benbjohnson/litestream/issues/1018) in its write buffer. It is also written in Go. Its file format is worth studying.

## More ways in

S3 for backup tools, WebDAV for Finder and phone file apps, IMAP and SMTP for mail apps. Each is a door over the same operations.

## Small apps made by AIs

A screen made only of our components is a tree with no styling and no code, so it can be written as data. An AI could make a small app by producing that tree. It would look right because our components draw it, and it could only do what the AI's own access allows.

## Other projects worth looking at

Ideas to read, not code to depend on. None has been checked for this use.

- [Sanctum](https://github.com/ArcaneArts/Sanctum): full-text and meaning-based search with indexes in SQLite, kept as independent collections.
- [Obelisk](https://github.com/ArcaneArts/Obelisk): its rule for retries. A request ID is tied to one exact operation and always returns the original receipt.
- [Cantrip](https://github.com/ArcaneArts/Cantrip): a coding workspace that could sit inside a project folder.
- [Arcane](https://github.com/ArcaneArts/arcane): React components. See [UI.md](UI.md#what-sits-underneath).

## Also parked

Renting capacity to others, a driver marketplace, linking separate servers together.
