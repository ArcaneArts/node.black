# Later

Design work for things we are not building yet, kept so it does not have to be worked out twice. Nothing here is scheduled. [DESIGN.md](DESIGN.md) covers what comes first.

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
  code:     node(trait = pull_request)
acts_as:
  events: { title: title, start: due }
```

- A field can point at any node. A task can point at the pull request that finishes it.
- `acts_as` maps fields onto a trait. Map `due` to `events` and tasks appear in a calendar with no integration written.
- A record can live in any folder, next to files. A table, board or calendar is a view of every record of a class below some folder.
- Fields have permanent IDs, so renaming one breaks nothing. Removing one hides its values, and history keeps them.
- Two offline edits to one record merge field by field. If the same field changed twice, the later one wins and history shows both.

What this needs from the core is already there: a driver can add types while the server runs.

## Databases

A database is a folder of tables, and a table is a folder of rows that draws as a grid. Rows are virtual nodes, so we never store a node per row. If someone comments on row 42, we store a small record keyed by its ref.

Our own are SQLite cells. Outside ones, such as Postgres, are references with the same traits.

SQLite and not PGlite, because PGlite allows [one connection](https://electric.ax/blog/2026/06/25/pglite-reaches-10-million-weekly-downloads), is WebAssembly that a Rust server would have to host, and carries a full Postgres data directory per database.

## Calendar

A calendar is a node that holds events. The Calendar app is a saved question, "every node with the `events` trait that I can see", plus a good way to draw the answer. It owns no data.

- Opening a calendar from Drive opens the Calendar app in a new tab. `/calendar` shows all of them merged, `/calendar/{ref}` shows one.
- New calendars land in a default folder, such as `/me/Calendars`. Move them anywhere and the app still finds them.
- CalDAV gives Apple Calendar and phones access.

Mail, Home and Cloud would follow the same pattern.

## Cloud

Undecided. The research is in [CLOUD.md](CLOUD.md): rent plain machines anywhere, or own them, and build the rest.

Two rules matter as soon as any driver controls something real.

**Editing is not operating.** Sharing a folder as Editor must not hand over the power button of a server inside it. Actions that touch the world declare an effect, and roles alone do not include them:

| Effect | Example | Who |
| --- | --- | --- |
| Operate | Restart, deploy, open a shell, turn off a light | Added to a share by name |
| Destroy, spend, send | Delete a server, create one, email an outsider | Owner, or added to a share by name |

**Undo needs help from the driver.** A destroyed machine keeps its disk for 7 days. A folder has a budget, and going over it fails. Mail from an avatar waits 60 seconds in the outbox. What cannot be undone says so.

## The edge

A server elsewhere cannot reach a light on your home network, a NAS or a Docker socket. The edge is the same `nbk` program running at home and dialing out to your server, with no open ports. It offers drivers and volumes, and they appear in the tree like any others. When it is unreachable, its nodes show their last known state with an age, and their actions are disabled. Actions are never queued, because a restart that arrives six hours late is worse than an error.

## Secrets

A secret is a node with a "use" permission separate from "read". A driver can use a key that the person clicking the button can never see. Sharing a reference shares what we allow through it, never the credential behind it.

## Mail

Both kinds. An existing IMAP inbox is a reference. An address on our own domain is owned, with [Stalwart](https://github.com/stalwartlabs/stalwart), a Rust mail server, running beside us. Its license needs a check first. Receiving works anywhere. Sending goes through a relay until we have an address with a clean reputation, because [DigitalOcean](https://docs.digitalocean.com/support/why-is-smtp-blocked/) and [Google Cloud](https://docs.cloud.google.com/compute/docs/tutorials/sending-mail) block outgoing mail from their machines.

Mail is text written by strangers. An avatar that reads it should not also hold anything dangerous.

## Automations

A flow is a node with a trigger, steps and picked nodes. Triggers come from the event log or a clock. Steps are actions. Runs are virtual children with logs. CI is a flow triggered by a push that runs a container, so it needs the cloud.

Picking is granting: an automation given one calendar and one light can reach one calendar and one light. Nobody fills in a scopes screen. With objects, this grows into "when a Task moves to Done, do this". A visual editor comes after that.

## Spreadsheets and slides

Editing `.xlsx` and `.pptx` in the browser. [Euro-Office](https://github.com/Euro-Office/DocumentServer) can do it: AGPL-3.0, works in Microsoft's formats internally and speaks WOPI, the standard way to plug an editor into a file host. It is a whole server, and it looks like Office and not like us. It is also the fallback for Word files if our own editor cannot do them justice.

For Pages, Numbers and Keynote, Apple does not document the format. [iwork-rs](https://github.com/zebra-pig/iwork-rs) is a young Rust library that writes it and needs testing on real files.

## Sealed folders

Not a driver. In a sealed folder, only the computers of its members hold the key, and the server stores contents it cannot read. Sharing one with an avatar hands the key to the server's memory for as long as that share lasts.

A sealed folder has no search, previews or browser editing on the server while it is locked.

## More than one server

Not a driver. The approach is worked out because it is the part most likely to lose data if improvised.

[Cloudflare Durable Objects](https://blog.cloudflare.com/sqlite-in-durable-objects/) run the same shape in production: many small SQLite databases, one owner each, changes shipped to object storage.

1. Opening a cell downloads it to local disk and claims ownership.
2. Reads and writes use the local file.
3. Changes ship to the volume as numbered segments, with regular snapshots.
4. Idle cells close. The volume has everything.

Two servers must never both write the same cell. Ownership is recorded in the directory, never inferred from the bucket:

- The directory grants a cell to one server for a limited time, with an epoch number that goes up on every change of owner.
- The owner stops accepting writes before its time runs out, unless it renewed.
- Nobody else gets the cell until that time has passed. The new owner reads what was shipped, and the directory records where the old epoch ends. Anything uploaded late under the old epoch is ignored.

Draft 1 used "create this object only if it does not exist" in the bucket instead. That fails on storage we might run ourselves. Garage [does not support conditional writes and says it will not](https://garagehq.deuxfleurs.fr/documentation/reference-manual/known-issues/), and in [reported tests](https://github.com/lance-format/lance/issues/9762) it accepted the header and overwrote the data.

One server holds the directory at first, and a person promotes the standby if it dies. Automatic failover needs three control machines that vote.

We looked at [Litestream](https://litestream.io/reference/vfs/) for shipping. Its write mode detects conflicting writers but does not prevent them, and there is an [open race condition](https://github.com/benbjohnson/litestream/issues/1018) in its write buffer. It is also written in Go. Its file format is worth studying.

## More ways in

S3 for backup tools, WebDAV for Finder and phone file apps, IMAP and SMTP for mail apps. Each is a door over the same operations.

## Small apps made by AIs

A screen made only of our components is a tree with no styling and no code, so it can be written as data. An avatar could make a small app by producing that tree. It would look right because our components draw it, and it could only do what the avatar's shares allow.

## Other projects worth looking at

Ideas to read, not code to depend on. None has been checked for this use.

- [Sanctum](https://github.com/ArcaneArts/Sanctum): full-text and meaning-based search with indexes in SQLite, kept as independent collections.
- [Obelisk](https://github.com/ArcaneArts/Obelisk): its rule for retries. A request ID is tied to one exact operation and always returns the original receipt.
- [Cantrip](https://github.com/ArcaneArts/Cantrip): a coding workspace that could sit inside a project folder.
- [Arcane](https://github.com/ArcaneArts/arcane): React components. See [UI.md](UI.md#what-sits-underneath).

## Also parked

Renting capacity to others, a driver marketplace, linking separate servers together, native phone apps.
