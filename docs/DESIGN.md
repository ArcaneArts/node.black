# node.black design

Status: draft 2, nothing built yet. [DECISIONS.md](DECISIONS.md) records what has been settled, why, and what is still open. Read it before changing anything here.

Related: [CLOUD.md](CLOUD.md) for machines and workloads, [UI.md](UI.md) for the interface.

## The idea

Drive, GitHub, a cloud console, a calendar and a smart home app all do the same five things. They list objects, open them, change them, share them and show what happened. Each one does it with its own login, permissions, search, API and history.

node.black does those five things once. Everything is a node in one tree: a file, a folder, a Git repository, a database, a table row, a droplet, an inbox, a light. Drive, Calendar and Code are views over that tree. They own no data.

It is open source, and the same program runs on a laptop with no internet or across a cluster.

### Where "everything is a file" broke before

Linux puts devices in the file tree, but `read` and `write` only fit things that behave like bytes. Everything else went into `ioctl`, a side channel of numbered commands with no way to ask a device what it supports.

Our version of that problem is restarting a server, accepting a meeting or merging a pull request. None of those is a write to a file. So a node has contents and also typed actions, and you can ask any node which actions it has. That one difference is what makes the picker, the API, the CLI and the AI tools possible from a single definition.

## Words we use

| Word | Meaning |
| --- | --- |
| Node | One thing in the tree. Has an ID, a name, a parent, a type and a revision. |
| Ref | A stable pointer to a node. Survives renames and moves. |
| Trait | Something a node can do, such as `rows`, `switch` or `logs`. Defines state, actions and events. |
| Type | A named set of traits plus a look, such as `calendar` or `cloud.droplet`. |
| Provider | The code that answers for a type. |
| Drive | One tree with its own access list, history and backup. The unit we shard by. |
| Volume | Where bytes physically go: a bucket, a disk, a NAS. |
| Cell | One SQLite file belonging to one node. |
| Class | A type a user defines by listing its fields. Its nodes are called records. |
| Edge | node.black running on another machine and dialing out to your server. |
| Unlock | Temporary access to a folder for a tool or an agent. |
| Face | How a type draws itself at a given size. See [UI.md](UI.md). |

## How it fits together

```mermaid
flowchart TB
  subgraph Clients
    web[Web apps] ~~~ cli[CLI] ~~~ ai[AI agents] ~~~ std[git, Apple Calendar, S3 tools]
  end
  Clients --> doors[Doors: HTTP, WebSocket, MCP, Git, CalDAV, S3]
  doors --> ops[Operations: one set, one permission check, one event log]
  ops --> tree[Drives: tree, grants, history]
  ops --> prov[Providers]
  prov --> owned[Owned: files, docs, repos, databases, calendars]
  prov --> ext[References: cloud accounts, external databases]
  prov --> edge[Edge: Docker hosts, NAS, lights]
  tree --> vol[(Volumes: bucket or disk)]
  owned --> vol
  sync[Synced devices] <--> vol
```

A door translates a protocol into operations. It never holds logic of its own. If `git push` and the web editor could disagree about who may write to a repo, the check is in the wrong place.

## Nodes

### Three kinds of backing

This distinction decides what move, copy and delete mean, so every type must declare it.

- **Owned.** Our copy is the truth. Files, docs, repos, calendars, native databases.
- **Reference.** Something else is the truth and we hold a pointer plus settings. A Cloud Run service, an external Postgres, a light.
- **Virtual.** Nothing is stored. The provider produces the node when you look. Table rows, commits, CPU readings, messages in a mounted inbox.

| | Owned | Reference | Virtual |
| --- | --- | --- | --- |
| Move | Moves it | Moves the pointer. The droplet does not notice. | The provider decides. Dragging mail between folders is real. Dragging a commit is refused. |
| Copy | Copies the content | A second pointer to the same thing. Cloning the droplet is a separate action. | Saves an owned snapshot |
| Delete | Goes to trash | **Detach.** The droplet keeps running. **Destroy** is a different action with its own permission. | The provider decides |
| Unreachable | Does not apply | Last known state with its age. Actions are disabled. | Same as its parent |

Deleting a folder must never destroy a server. It detaches everything inside and says so.

### Paths and refs

```text
/work/projects/api/db/users/42     path: for people, breaks on rename
node:d7f3.k29x                     ref: for machines, survives rename and move
node:d7f3.k29x/users/42            ref into virtual children of a node
```

The first path segment is a drive. Anything saved, such as an embed, a share link or an automation, stores a ref. Moving a node to another drive leaves a forwarding record behind so old refs still resolve.

We do not create a stored node for each table row or email. If someone comments on row 42, we store a small record keyed by the ref at that moment.

Every node has exactly one parent. To show it in a second place, create a link node. The target decides who has access.

### Used by

Because saved pointers are refs, the server knows what points at what. Before you delete a database, it can list the service, the doc and the automation that use it.

## Traits

Traits are small and shared across types. A picker asks for traits, never for a list of types.

| Trait | Gives you | Examples |
| --- | --- | --- |
| `children` | List what is inside | Folder, repo, database, mailbox |
| `content` | Read and write bytes, in more than one format | File, doc |
| `rows` | Schema, filter, sort, page | Table, mailbox, issue list, calendar |
| `sql` | Raw SQL | SQLite cell, Postgres |
| `history` | Past versions, view as of a time | File, doc, repo |
| `events` | Items with a start and an end | Calendar, on-call rota, deploy windows |
| `switch` | On and off | Light, container, droplet |
| `metrics` | Named series over time | Droplet, database, thermostat |
| `logs` | A stream of lines | Container, automation run |
| `shell` | An interactive terminal | Droplet, container |
| `deploy` | Release a version, roll back | Cloud Run service, static site |
| `messages` | Threads, send, reply | Mailbox |
| `cost` | Current spend and rate | Anything billed |

`switch` belongs to both the light and the container on purpose. One automation step can turn off either.

Comments, labels, stars, watching and access are not traits. Every node has them, because they need only a ref.

### One definition, every client

The definition lives in Rust:

```rust
#[node_trait(id = "switch", version = 1)]
pub trait Switch {
    #[state]
    fn is_on(&self) -> bool;

    #[action(effect = Operate)]
    async fn set(&self, on: bool) -> Result<()>;
}
```

The build writes a registry file with JSON Schema for each trait. Everything else is generated from it:

| Client | Turning something off |
| --- | --- |
| CLI | `nbk do /home/desk-lamp switch.set --on=false` |
| HTTP | `POST /v1/nodes/{ref}/actions/switch.set` |
| WebSocket | `{"op":"call","ref":"…","action":"switch.set","input":{"on":false}}` |
| MCP | tool `node_call` with `ref`, `action`, `input` |
| TypeScript | `node.as(Switch).set(false)` |
| Web UI | A toggle, with no frontend code written for that type |

CI fails if a generated client is out of date with the registry.

## Classes: types people define

A user can make their own type without writing code. Name it, list its fields, and every record made from it is a real node with an ID, history, comments, access and a place in the tree.

```yaml
class: Task
fields:
  title:    text
  due:      date
  assignee: person
  blocks:   node(class = Task), many
  service:  node(trait = switch)
acts_as:
  events: { title: title, start: due }
```

- A field can point at another node, and it uses the same picker and the same trait rules as everything else. A task can point at the server it is about.
- `acts_as` maps fields onto a trait. Map `due` to `events` and tasks appear in Calendar. Nobody writes an integration between the two.
- A record can live in any folder, next to files. A table, board or calendar is a view of every record of a class below some folder.
- Fields have permanent IDs, so renaming one breaks nothing. Removing one hides its values, and history keeps them.

The editor for this comes much later. The model has to allow it from the first commit: types are data loaded at runtime, and compiled-in types use the same registry. Phase 0 tests exactly that. If types were fixed at compile time, adding this later would mean rewriting the core.

## Operations

Every door maps to this set. Adding a type never adds an operation.

| Operation | Does |
| --- | --- |
| `get` | Metadata, traits, revision, and what the caller may do |
| `describe` | Schemas for a type or trait |
| `list` | Children, paged |
| `read`, `write` | Content, in a requested format |
| `query` | Filter and sort rows |
| `create`, `move`, `link`, `delete` | Change the tree |
| `call` | Run a typed action |
| `watch` | Stream changes, logs or metrics |
| `search` | Find nodes by name, text, type or trait |
| `grant` | Change access, open or close an unlock |

Rules that hold for all of them:

- Writes carry the revision they were based on. A stale write is rejected with the current revision, never silently merged.
- Writes accept an idempotency key, so a retry cannot create two droplets.
- Slow actions return a task node you can watch, cancel and link to.
- There is one error list across all doors.

### Formats

The same node can be read in several formats, requested the way HTTP already does it, with `Accept`. A calendar gives `text/calendar`, a table gives CSV or JSON, a doc gives Markdown or HTML. The CLI uses `--as csv`. Export, email attachments and the desktop mount all use this one mechanism.

### MCP

MCP gets about eight general tools (`node_get`, `node_list`, `node_read`, `node_query`, `node_call` and so on), not one tool per type. An agent calls `describe` to learn a new type. The tool list stays the same size when we add providers.

We target the [2026-07-28 revision](https://modelcontextprotocol.io/specification/2026-07-28/changelog). It removed protocol sessions, so any server in a cluster can answer any request. It also added a standard way for a tool to reply "I need input first". An agent that reaches a locked folder uses that to ask for a wider [unlock](#unlocks).

### Doors for software that already exists

| Door | What works with it |
| --- | --- |
| Git over HTTPS and SSH | Any Git client |
| CalDAV and iCalendar | Apple Calendar, Thunderbird |
| S3 | Backup tools, build caches |
| WebDAV | Finder, Explorer, most mobile file apps |
| IMAP, SMTP | Mail apps, later |

### The CLI is called `nbk`

`node` belongs to Node.js, `black` is a Python formatter and `nb` is a note-taking tool. `nbk` was unclaimed on crates.io and Homebrew when checked in December 2026.

## Storage

### Every structured node is a SQLite file

The starting idea was SQLite or PGlite files in object storage for complicated folders. This design uses SQLite files for everything structured, including our own data. There is one storage engine to build, test, back up and migrate.

| Cell | Holds |
| --- | --- |
| Directory cell, one per server or cluster | Accounts, organizations, the list of drives, sessions |
| Drive cell, one per drive | The tree, grants, structure history |
| Node cell, one per structured node | A calendar's events, a database's tables, a repo's pull requests |

The directory stays small because the tree is not in it. Moving a folder within a drive is one transaction. Moving across drives is a copy followed by a delete, and the UI should say so for large folders.

Content changes are logged in the node's own cell. The drive cell gets only a batched "this changed" note, so a busy database cannot slow down the rest of the drive.

### Why SQLite and not PGlite

- PGlite still allows [one connection](https://electric.ax/blog/2026/06/25/pglite-reaches-10-million-weekly-downloads), so it offers no concurrency advantage per cell.
- It is Postgres compiled to WebAssembly. A Rust server would have to run a WASM runtime for its main database.
- Each database carries a full Postgres data directory. A new SQLite file is a few kilobytes, and we expect thousands.

Postgres still matters in two places. People will want real Postgres databases as nodes, by connection string or as a container we run. A large hosted cluster may also want the directory in Postgres. The directory sits behind a Rust interface so that can be added without touching the rest.

### Cells in object storage

[Cloudflare Durable Objects](https://blog.cloudflare.com/sqlite-in-durable-objects/) run the same shape in production: many small SQLite databases, one owner each, changes shipped to object storage.

1. Opening a cell downloads it to local disk and claims ownership.
2. Reads and writes use the local file.
3. Changes ship to the volume as numbered segments, with regular snapshots.
4. Idle cells close. The volume has everything.

Two servers must never both write the same cell. Ownership is recorded in the directory, never inferred from the bucket:

- The directory grants a cell to one server for a limited time, with an epoch number that goes up on every change of owner.
- The owner stops accepting writes before its time runs out, unless it renewed.
- Nobody else gets the cell until that time has passed. The new owner reads what was shipped, and the directory records where the old epoch ends. Anything uploaded late under the old epoch is ignored.

Draft 1 used "create this object only if it does not exist" in the bucket instead. That fails on the storage we are most likely to run ourselves. Garage [does not support conditional writes and says it will not](https://garagehq.deuxfleurs.fr/documentation/reference-manual/known-issues/), and in [reported tests](https://github.com/lance-format/lance/issues/9762) it accepted the header and overwrote the data. The new version needs only that a finished upload can be read back.

One server holds the directory at first, and a person promotes the standby if it dies. Automatic failover needs three control machines that vote, and it comes last. On a single server none of this runs.

A write can be acknowledged after the local disk has it, or after the volume has it. The first is faster and can lose the last moments of work if the machine disappears. The default is local on a server with a real disk, and volume on throwaway cloud machines.

We looked at using [Litestream](https://litestream.io/reference/vfs/) for this. Its write mode detects conflicting writers but does not prevent them, and there is an [open race condition](https://github.com/benbjohnson/litestream/issues/1018) in its write buffer. It is also written in Go. Its file format is worth studying.

With thousands of cells, we cannot migrate them all during an upgrade. Each cell records its schema version and upgrades when it is next opened.

### Volumes

A volume is where bytes live. A drive has a default volume, and any folder can override it for everything below. "Work goes to the bucket, `/work/legal` stays on the NAS" is one setting on one folder.

| Volume | What it is |
| --- | --- |
| Disk | A directory on one machine |
| Bucket | Any S3-compatible service, or Google Cloud Storage |
| Pool | Several of our own machines, each block kept on more than one. See [CLOUD.md](CLOUD.md#storage-from-rented-disks). |

| Layout | On disk | Good for |
| --- | --- | --- |
| Packed | Content-addressed chunks, deduplicated, encrypted | Buckets, pools, large history |
| Plain | Real folders, real filenames, real `.sqlite` files, bare Git repositories | Local use, and leaving |

In plain layout, an edit made in Finder or vim is a real edit. The server watches the folder, takes the disk as correct, records the change as made by "filesystem", keeps the previous version in history and syncs the new one everywhere else.

`nbk export` turns any drive into the plain layout at any time. It is how we prove nobody is locked in, so it runs in CI.

### Encryption

Everything in packed layout is encrypted before it reaches a volume. Each drive has a key and each folder can have its own. The keys are stored apart from the data, so a leaked bucket or a stolen disk is unreadable. The running server can read normal folders, because search, previews, Git browsing and databases need it to. [Sealed folders](#sealed-folders) are the exception.

Chunks are named by SHA-256, computed with the drive's key so that names reveal nothing. Magic Mirror already uses SHA-256, and chunks are small enough that checking a whole one is cheap.

## Devices and sync

A device is a node. Each device chooses, per folder, how much to keep:

| Mode | On the device | Like |
| --- | --- | --- |
| Online | Nothing | A website |
| On demand | Names and sizes. Contents arrive on open. | iCloud Drive |
| Keep | A full copy, works offline | Dropbox |
| Seed | A full copy, and it serves other devices | Resilio Sync |

Where a folder is hosted is a separate choice, made once on the folder: which volumes, and how many copies must exist. A device may drop its local copy only when that many verified copies exist elsewhere.

[Magic Mirror](https://github.com/ArcaneArts/MagicMirror) already does most of this in Rust: seeds, Finder placeholders through File Provider, direct transfers between devices, conflict copies and the minimum-copies rule. The plan is to use its engine, not write a second one. [iroh](https://github.com/n0-computer/iroh) is the candidate for connecting devices that are not on the same network. Its core is past 1.0. Its file transfer crate [says it is not production quality yet](https://docs.rs/iroh-blobs/latest/iroh_blobs/), so we keep Magic Mirror's transfer code.

Offline edits depend on what was edited:

| Edited offline | When it reconnects |
| --- | --- |
| A file | Uploads. If someone else changed it too, both versions are kept. |
| A doc | Edits merge |
| A record or calendar event | Merges field by field. If the same field changed twice, the later one wins and history shows both. |
| An action, such as a restart | Not queued. A restart that arrives six hours late is worse than an error. |

## Providers and the edge

A cloud server cannot reach a light on your home network, a NAS or a Docker socket. The edge fixes that. It is the same `nbk` program, running on another machine and dialing out to your server. No open ports. It offers providers and volumes, and they appear in the tree like any others.

A rented machine in the [cloud](CLOUD.md) runs the same edge. The box at home and the box in a data center join the same way and differ only in what they offer.

The provider protocol is the operations above with the direction reversed: the server asks, the provider answers. Edge providers and third-party providers use the same protocol, so someone can write one in Python without learning Rust. Built-in providers skip the network and implement the Rust interface directly.

A provider supplies types, answers operations and gets a usable UI for free. It never sees another provider's credentials, and it cannot grant access.

## Access

Grants attach to a node and apply to everything below. A folder can stop inheriting, which makes it private to its own list. There are no "deny" rules, because working out why someone cannot see a file should take one look.

### Editing is not operating

If a project folder holds both docs and a production server, sharing it as Editor must not hand over the power button. Every action declares an effect:

| Effect | Example | Viewer | Editor | Operator | Owner |
| --- | --- | --- | --- | --- | --- |
| Read | Open, view metrics | Yes | Yes | Yes | Yes |
| Write | Edit a doc, push code | | Yes | Yes | Yes |
| Operate | Restart, deploy, open a shell, turn off a light | | | Yes | Yes |
| Destroy, spend, send | Delete a droplet, create one, email an outsider | | | If granted | Yes |

### Picking is granting

When you pick a node for an automation, a doc or an app, that pick is the permission. An automation given one calendar and one light can reach one calendar and one light. Nobody fills in a scopes screen.

### Secrets

A secret is a node with a "use" permission separate from "read". A Cloud Run provider can use a key that the person clicking Deploy can never see. Sharing a reference shares what we allow through it, never the credential behind it.

### Unlocks

An AI agent, a script or an app is its own principal and starts with access to nothing. You unlock a folder for it:

```text
nbk unlock /work/api   --for claude --deep    --can operate --until 6h
nbk unlock /work/legal --for claude --shallow --can read    --until tonight
nbk lock   /work/api
```

An unlock answers five things: who, which folder, how deep, what effects, until when.

- **Shallow** covers the folder and what sits directly in it. Subfolders show their names and nothing else.
- **Deep** covers everything below, except folders marked "never by deep unlock". The unlock names what it skipped.
- An unlock can have no end, for a tool you trust with a folder permanently.
- An agent never gets more than the person who unlocked it has.

**No repeated questions.** Whatever the unlock covers runs without asking, including destroy, spend and send if you ticked them. If the agent reaches something outside it, that call returns "locked", the agent carries on with other work, and you get one notice with a button that widens the unlock. Ten blocked calls to the same folder are one notice.

One tree makes one attack worse. An email is text written by a stranger, and here it sits near things that can delete servers. A narrow unlock is the main defense: an agent reading mail has no reason to hold an unlock on production. Content from outside is also labeled as such when an agent reads it.

### Undo instead of asking

Prompts get clicked through. We make mistakes cheap to reverse.

| Effect | What makes it safe |
| --- | --- |
| Write | History and trash |
| Destroy | The machine stops now, and its disk is kept for 7 days |
| Spend | A budget on the folder. Under it, go ahead. Over it, the action fails. |
| Send | Mail from agents waits 60 seconds in the outbox |

Everything an agent does under one unlock is one group in history, so "undo what it did since 2pm" is one button. A sent message or a light that blinked cannot be undone, and the history says so. People get the same treatment: a confirmation dialog appears only for things with no undo.

### Sealed folders

In a sealed folder, only the devices of its members hold the key. The server stores contents it cannot read. Unlocking one hands the key to the server's memory for that unlock and no longer.

This matters because one person will host this for others. Someone who runs the server can read normal folders, and we should say that to every person who gets an invite. A sealed folder has no content search, previews, automations or background work while it is locked. It comes after the basics.

### Limits we should state plainly

- Anyone who can clone a repo has all of it. We cannot hide one folder inside a repo.
- Moving a node changes who inherits access. The move dialog shows who gains and who loses.
- Search results are filtered by access before they are counted. A count is a leak.

## Does building it ourselves make it safer?

Partly. Self-hosting on a private network removes a lot of exposure, and we stop depending on other companies' incident response.

It does not remove zero-days. We will write our own, and we will have fewer people looking for them than Google does. One break-in would also reach mail, code, cloud accounts and the front door together. The design has to assume that:

- The core is small safe Rust, and everything that parses untrusted input runs in a separate sandboxed process.
- Credentials and drive keys live in a separate vault process. The web server asks it to act and never holds the keys.
- Opening an unlock that includes destroy, spend or send needs a passkey. Using it does not.
- We write the tree, storage, permissions and UI. We do not write our own cryptography, TLS or image decoders.

## Apps are saved questions

Calendar is a query, "every node with the `events` trait that I can see", plus a good way to draw the answer. Mail is the same for `messages`, Code for repos, Cloud for `metrics` and `switch`, Home for nodes under a home edge.

| URL | Shows |
| --- | --- |
| `/drive/work/projects` | The tree |
| `/calendar` | Every calendar you can see, merged |
| `/calendar/{ref}` | One calendar |
| `/n/{ref}` | Redirects to wherever that type opens |

- Each type says how it opens from Drive. Folders, repos and databases open in place. Calendars, docs and mailboxes open their app in a new tab.
- Things created inside an app need somewhere to live, so each app has a default folder, such as `/me/Calendars`. You can move them anywhere and the app still finds them.
- App settings, such as which calendars are ticked, are nodes under `/me/.apps`. An app that needs its own database table is a sign the model is missing something.

## How the big types map

**Repositories.** Packfiles never change once written, so they go on the volume. Branches, pull requests, reviews and issues live in the repo's cell. Files at the default branch, other branches and commits are virtual children. Editing a file in the browser makes a commit. The sync client clones a repo and never copies `.git` file by file, because syncing a live `.git` folder that way can corrupt it.

[Gitoxide](https://github.com/GitoxideLabs/gitoxide/blob/main/crate-status.md), the Rust Git library, lists server support as not done. Phase 2 runs the standard `git` program in a sandbox behind our access check, and uses Gitoxide for reading.

**Projects.** A project is an ordinary folder that holds a repo, services, databases and docs as separate nodes. Its page shows the repo's files first with the live services beside them. Cloning gets the repo and nothing else. A repo may also contain a small `.node` pointer file, which displays as the live resource. The file holds a ref and no credentials, so the viewer's own access applies.

**Databases.** A database is a folder of tables, and a table is a folder of rows that draws as a grid. Native ones are SQLite cells. External ones are references with the same traits.

**Compute.** We rent machines and build the rest ourselves: placement, isolation, networking, storage, databases, domains, logs. [CLOUD.md](CLOUD.md) covers it. Existing services such as a Cloud Run app can still be added as references.

**Docs.** Our own format, made of blocks and edited live by several people. [Loro](https://github.com/loro-dev/loro) is the first candidate for merging edits because it handles moving blocks between parents. Any node can be embedded, so a runbook can contain the real restart button and the real CPU graph. That button still checks the reader's access.

**Office files.** These open and save in their own format. We never replace a file with a version that lost something, and the original always stays in history.

| Format | Edit in the browser | How |
| --- | --- | --- |
| Word, Excel, PowerPoint, OpenDocument | Yes, saved in place | [Euro-Office](https://github.com/Euro-Office/DocumentServer) in a sandbox. AGPL-3.0, works in Microsoft's formats internally and speaks WOPI, the standard way to plug an editor into a file host. Any other WOPI editor can replace it. |
| Google Docs, Sheets | Yes, and the document stays at Google | There is no file to host. The node is a reference that opens Google's editor. Importing converts it to a file we own. Google limits [exports to 10 MB](https://developers.google.com/workspace/drive/api/guides/manage-downloads). |
| Pages, Numbers, Keynote | Preview first, small edits later | Apple does not document the format. [iwork-rs](https://github.com/zebra-pig/iwork-rs) is a young Rust library that writes it, and needs testing on real files. |
| Any of the above, on your computer | Yes | The file is a real file in the synced folder. Open it in Pages, Word or Photoshop and save. |

The last row matters most for Pages. Sync gives full editing in Apple's own app, with nothing for us to reverse-engineer.

**Mail.** Both kinds. An existing IMAP inbox is a reference. An address on your own domain is owned, with [Stalwart](https://github.com/stalwartlabs/stalwart), a Rust mail server, running beside us. Its license needs a check first. Receiving works anywhere. Sending goes through a relay until we have an address with a clean reputation, because [DigitalOcean](https://docs.digitalocean.com/support/why-is-smtp-blocked/) and [Google Cloud](https://docs.cloud.google.com/compute/docs/tutorials/sending-mail) block outgoing mail from their machines.

**Automations.** A flow is a node with a trigger, steps and picked nodes. Triggers come from the event log or a clock. Steps are actions. Runs are virtual children with logs. CI is a flow triggered by a push that runs a container. With classes, this grows into "when a Task moves to Done, do this".

## The event log does six jobs

Every change records who, what, which node and the revisions before and after. Live updates in the browser, desktop sync, the search index, automations, the audit trail and webhooks all read that log. The search index can be deleted and rebuilt from the cells at any time.

## Ways to run it

| | Solo | Hosted for a group | Cluster |
| --- | --- | --- | --- |
| Runs as | One program, one folder | One server, plus edges and synced devices | Several servers and a pool of machines |
| Cells | Local disk | Local disk, shipped to a volume | Any server can own any cell |
| Internet | Never needed | To reach the edges | Yes |
| Accounts | One | By invite, with a quota each | By invite or open |
| Extra services | None | Office editor and mail server, if wanted | The same |

The middle column is the first real target: one operator hosting for people they know.

The program includes the web UI. It loads nothing from a CDN and sends no telemetry, and updates install from a file. Otherwise the offline promise is false.

## What already exists

| Project | Use here |
| --- | --- |
| [Magic Mirror](https://github.com/ArcaneArts/MagicMirror) | The sync engine, Finder extension and placeholders |
| [Arcane](https://github.com/ArcaneArts/arcane) | `@arcanearts/react`, about 55 React components built to the same style rules, and Tome, their catalog. See [UI.md](UI.md). |
| [Sanctum](https://github.com/ArcaneArts/Sanctum) | Full-text and meaning-based search with indexes in SQLite. It already keeps independent collections, which map onto drives. |
| [Obelisk](https://github.com/ArcaneArts/Obelisk) | Its rule for retries: a request ID is tied to one exact operation and always returns the original receipt. We copy the rule. Cells replace the storage engine, because interactive edits should not wait on a bucket. |

Each needs a license file that allows this use before code moves.

## Code layout

```text
crates/
  nbk-core        Nodes, refs, traits, classes, operations, grants. No I/O.
  nbk-cell        SQLite files: ownership, shipping, snapshots, upgrades
  nbk-volume      Disks, buckets and pools, packed and plain
  nbk-tree        Drives, access checks, unlocks, event log
  nbk-sync        Devices, seeds and placeholders, from Magic Mirror
  nbk-cloud       Machines, placement, workloads, networking
  nbk-providers   Built-in providers, one module each
  nbk-server      Doors
  nbk-cli         The nbk program, including server and edge modes
packages/
  client          Generated TypeScript client
  kit             Intents and screens. The only UI package apps may import.
  faces           One folder per type
apps/
  web             React and Vite
```

`nbk-core` and `nbk-tree` must never mention a specific type. A test searches them for provider names.

## Build order

Each phase ends with a test we can fail. Drive then code is settled. The order after that is [question 15](DECISIONS.md#open-questions-round-2).

**Phase 0: prove the model.** CLI, HTTP and MCP only, no web UI. Four providers chosen because they are nothing alike: files, a SQLite database, Docker containers, and a light written outside the core over the provider protocol. Plus one class defined only as data, and unlocks.
*Done when* everything works through the same operations, and adding the light and the class changed no core code. If it did, we fix the model before building on it.

**Phase 1: a drive worth using.** The kit and its first screens, then upload, preview, invites, quotas, sharing, trash, history, search, the node picker, volumes, plain layout and export.
*Done when* it has replaced a real person's cloud drive for a month, two invited people use it, and a restore from a bucket onto an empty machine works.

**Phase 2: code.** Git over HTTPS and SSH, browsing, pull requests, issues, project folders.
*Done when* node.black is developed on node.black, with a GitHub mirror for safety and visibility.

**Phase 3: sync.** Magic Mirror's engine under the new tree. Seeds, placeholders, offline.
*Done when* a Mac edits a Pages file offline, reconnects, and another device pulls it from the Mac and not the server.

**Phase 4: our cloud.** Steps 1 and 2 of [CLOUD.md](CLOUD.md#build-in-steps).
*Done when* one real project's code, database and running service live in one folder on machines from two different providers, and an Editor cannot restart it.

**Phase 5: office, docs, calendar.** Office editor, our own docs, embeds, CalDAV.
*Done when* a phone's built-in calendar app syncs with it, and a doc holds a working control.

**Phase 6: classes, automations, mail.**

**Phase 7: failover and sealed folders.** Automatic directory failover, cells moving between servers, folders the server cannot read.

### Later

Applets made by agents (the [kit](UI.md#applets-later) is shaped to allow them), a canvas editor for automations, renting capacity to others, a provider marketplace, linking separate servers together, native phone apps.

## Biggest risks

1. **Scope.** This is an office suite, a Git host and a cloud. Shared traits and generated UI make the tenth type cheap, but only if phase 0 is right. Until phase 2 ships, new ideas go on a list.
2. **The cloud is a second product.** It has its own failures: dead machines, noisy neighbors, surprise bills. Everything before phase 4 must be useful without it.
3. **Average at everything.** A calendar drawn as a table of rows is worse than Google Calendar. Generated UI is the starting point, and daily apps need their own design.
4. **Cell ownership.** A bug there loses data. It gets the most testing of anything in the project, including killed processes, cut networks and clocks that disagree.
5. **Other people's data.** Hosting for friends means their only copy may be ours. Tested restores come before the first invite.
6. **One break-in reaches everything.** See the section on safety above.
