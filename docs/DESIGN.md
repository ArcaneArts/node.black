# node.black design

Status: draft 1, nothing built yet. Every decision here can still change. The [open questions](#open-questions) at the end are the ones most likely to change it.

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
| Edge | node.black running near your devices and dialing out to your server. |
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
| `grant` | Change access |

Rules that hold for all of them:

- Writes carry the revision they were based on. A stale write is rejected with the current revision, never silently merged.
- Writes accept an idempotency key, so a retry cannot create two droplets.
- Slow actions return a task node you can watch, cancel and link to.
- There is one error list across all doors.

### Formats

The same node can be read in several formats, requested the way HTTP already does it, with `Accept`. A calendar gives `text/calendar`, a table gives CSV or JSON, a doc gives Markdown or HTML. The CLI uses `--as csv`. Export, email attachments and the desktop mount all use this one mechanism.

### MCP

MCP gets about eight general tools (`node_get`, `node_list`, `node_read`, `node_query`, `node_call` and so on), not one tool per type. An agent calls `describe` to learn a new type. The tool list stays the same size when we add providers.

We target the [2026-07-28 revision](https://modelcontextprotocol.io/specification/2026-07-28/changelog). It removed protocol sessions, so any server in a cluster can answer any request. It also added a standard way for a tool to reply "I need input first", which is how approvals will work.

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
4. Idle cells close. The bucket has everything.

Two servers must never both write the same cell. Each owner gets an epoch number. Segments are created with "only if this does not exist". A new owner writes a seal into the next free segment slot of the old epoch, so the old owner's next upload fails and it knows it lost ownership. This needs only create-if-absent. That matters because Google Cloud Storage documents conditional PUTs through [its own generation header](https://docs.cloud.google.com/storage/docs/request-preconditions), not `If-Match`. This protocol is a design on paper. It needs a fault-injection test before anyone trusts data to it.

A write can be acknowledged after the local disk has it, or after the bucket has it. The first is faster and can lose the last moments of work if the machine disappears. The default is local on a server with a real disk, and bucket on throwaway cloud machines.

We looked at using [Litestream](https://litestream.io/reference/vfs/) for this. Its write mode detects conflicting writers but does not prevent them, and there is an [open race condition](https://github.com/benbjohnson/litestream/issues/1018) in its write buffer. It is also written in Go. Its file format is worth studying.

With thousands of cells, we cannot migrate them all during an upgrade. Each cell records its schema version and upgrades when it is next opened.

### Volumes

A volume is a bucket or a directory. A drive has a default volume, and any folder can override it for everything below. "Work goes to the bucket, `/work/legal` stays on the NAS" is one setting on one folder.

| Layout | On disk | Good for |
| --- | --- | --- |
| Packed | Content-addressed chunks, deduplicated, encrypted | Buckets, large history |
| Plain | Real folders, real filenames, real `.sqlite` files, bare Git repositories | Local use, and leaving |

In plain layout, someone will edit a file without telling us. The server watches the folder, takes the disk as correct, records the change as made by "filesystem" and keeps the previous version in history.

`nbk export` turns any drive into the plain layout at any time. It is how we prove nobody is locked in, so it runs in CI.

## Providers and the edge

A cloud server cannot reach a light on your home network, a NAS or a Docker socket. The edge fixes that. It is the same `nbk` program, running at home, dialing out to your server. No open ports. It offers providers and volumes, and they appear in the tree like any others.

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

### AI agents

An agent is its own principal with a folder, a maximum effect and an expiry. Its history entries say who it acted for.

One tree makes one attack worse. An email is text written by a stranger, and here it sits near things that can delete servers. So agents always need a person to approve destroy, spend and send, and content from outside is labeled as such when an agent reads it.

### Limits we should state plainly

- Anyone who can clone a repo has all of it. We cannot hide one folder inside a repo.
- Moving a node changes who inherits access. The move dialog shows who gains and who loses.
- Search results are filtered by access before they are counted. A count is a leak.

## Does building it ourselves make it safer?

Partly. Self-hosting on a private network removes a lot of exposure, and we stop depending on other companies' incident response.

It does not remove zero-days. We will write our own, and we will have fewer people looking for them than Google does. One break-in would also reach mail, code, cloud accounts and the front door together. The design has to assume that:

- The core is small safe Rust, and everything that parses untrusted input runs in a separate sandboxed process.
- Credentials live in a separate vault process. The web server asks it to act and never holds the keys.
- Each drive has its own encryption key.
- Destroy, spend and send ask for a fresh passkey check.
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

**Projects.** A project is a folder with a repo, services, databases and docs inside as separate nodes. Its page shows the repo's files first with the live services beside them. A repo may also contain a small `.node` pointer file, which displays as the live resource. The file holds a ref and no credentials, so the viewer's own access applies.

**Databases.** A database is a folder of tables, and a table is a folder of rows that draws as a grid. Native ones are SQLite cells. External ones are references with the same traits.

**Compute.** We control resources that run elsewhere, plus containers on machines with an edge. We do not run a cloud. Monitoring history is stored in a cell and thinned out as it ages.

**Docs.** Blocks, edited live by several people. [Loro](https://github.com/loro-dev/loro) is the first candidate for merging edits because it handles moving blocks between parents. Any node can be embedded in a doc, so a runbook can contain the real restart button and the real CPU graph. That button still checks the reader's access.

**Mail.** Mounting an existing IMAP inbox comes first. Receiving on your own domain is reasonable later. Sending reliably from a home IP address is not, so outgoing mail uses a relay. [Stalwart](https://github.com/stalwartlabs/stalwart) is a Rust mail server we could run beside us. Its license needs a check first.

**Automations.** A flow is a node with a trigger, steps and picked nodes. Triggers come from the event log or a clock. Steps are actions. Runs are virtual children with logs. CI is a flow triggered by a push that runs a container.

## The event log does six jobs

Every change records who, what, which node and the revisions before and after. Live updates in the browser, desktop sync, the search index, automations, the audit trail and webhooks all read that log. The search index can be deleted and rebuilt from the cells at any time.

## Ways to run it

| | Solo | Hybrid | Cluster |
| --- | --- | --- | --- |
| Runs as | One program, one folder | One server, plus edges | Several servers |
| Cells | Local disk | Local disk, shipped to a bucket | Bucket, any server can own any cell |
| Internet | Never needed | To reach the edges | Yes |
| Extra services | None | None | None, Postgres optional |

The program includes the web UI. It loads nothing from a CDN and sends no telemetry, and updates install from a file. Otherwise the offline promise is false.

## Code layout

```text
crates/
  nbk-core        Nodes, refs, traits, operations, grants. No I/O.
  nbk-cell        SQLite files: ownership, shipping, snapshots, upgrades
  nbk-volume      Buckets and disks, packed and plain
  nbk-tree        Drives, access checks, event log
  nbk-providers   Built-in providers, one module each
  nbk-server      Doors
  nbk-cli         The nbk program, including server and edge modes
packages/
  client          Generated TypeScript client
  ui              Components and faces
apps/
  web             React and Vite
  workbench       Where the UI gets designed
```

`nbk-core` and `nbk-tree` must never mention a specific type. A test searches them for provider names.

## Build order

Each phase ends with a test we can fail.

**Phase 0: prove the model.** CLI, HTTP and MCP only, no web UI. Three providers chosen because they are nothing alike: files, a SQLite database, and Docker containers. Then a fourth, a light, written outside the core over the provider protocol.
*Done when* all four work through the same operations, and adding the light changed no core code. If it did, we fix the model before building on it.

**Phase 1: a drive worth using.** Web shell, workbench, upload, preview, sharing, trash, history, search, node picker, both volume layouts, export.
*Done when* it has replaced a real person's cloud drive for a month, and a restore from a bucket onto an empty machine works.

**Phase 2: code.** Git over HTTPS and SSH, browsing, pull requests, issues.
*Done when* node.black is developed on node.black, with a GitHub mirror for safety and visibility.

**Phase 3: edge and cloud.** Edge mode, secrets vault, SSH hosts, DigitalOcean, Cloud Run, metrics, logs, shell.
*Done when* one real project's code, database and running service live in one folder, and an Editor cannot restart it.

**Phase 4: calendar, docs, tables.** CalDAV, live editing, embeds.
*Done when* a phone's built-in calendar app syncs with it, and a doc holds a working control.

**Phase 5: mail and automations.** Mounted inboxes, flows, CI.

**Phase 6: cluster and hosting.** Cells moving between servers, organizations, billing.

### Not planned yet

Editing `.docx` and `.xlsx` in place, a spreadsheet formula engine ([IronCalc](https://github.com/ironcalc/IronCalc) is worth watching), running our own virtual machines, linking separate servers together, a provider marketplace, native phone apps.

## Biggest risks

1. **Scope.** Each app here competes with a company. Shared traits and generated UI make the tenth type cheap, but only if phase 0 is right. Until phase 2 ships, new ideas go on a list.
2. **Average at everything.** A calendar drawn as a table of rows is worse than Google Calendar. Generated UI is the starting point, and daily apps need their own design.
3. **Cell ownership.** A bug there loses data. It gets the most testing of anything in the project.
4. **One break-in reaches everything.** See the section on safety above.

## Open questions

Each has a default. If a question goes unanswered, the default stands.

1. **What do you use first?** Drive, code or cloud. *Default: Drive, then code.*
2. **Who uses it in the first year?** Just you, a team, or the public. *Default: you and a small team, no public signup.*
3. **How should a project that is also a repo look?** The repo as one item inside the project folder, or its files and the live services merged in one listing. *Default: separate nodes, merged on the project page.*
4. **How far does "layer two cloud" go?** Controlling resources you rent elsewhere, also running containers on your own machines, or renting capacity to others. *Default: the first two.*
5. **How strict is "make everything ourselves"?** Standard `git` in a sandbox and an existing mail server, or no outside programs at all. *Default: reuse protocol software, own the model, storage, access and UI.*
6. **May the server read your data?** If it must not, search, previews, databases, Git browsing and AI stop working on that data. *Default: encrypted at rest with your keys, readable by your server. A locked folder type later.*
7. **In plain layout, do edits made straight on disk count?** *Default: yes, both directions.*
8. **How soon do you need offline and desktop?** A mounted drive, offline edits, a phone app. *Default: web first, desktop sync after phase 2, phone through the browser.*
9. **Office files?** Edit `.docx` and `.xlsx` directly, or use our own docs with import and export. *Default: our own.*
10. **Mail?** Bring in existing inboxes, or host addresses on your domain. *Default: existing inboxes first.*
11. **How far does visual programming go?** A list of steps ("when this, do that"), or a canvas of connected boxes. *Default: steps first, the same data drawn as a canvas later.*
12. **Who is the design tooling for?** Us, designing node.black, or users, building dashboards and interfaces from their nodes. *Default: us first. Dashboards reuse the same parts.*
13. **Which products feel right to you, and what should change in the base style?** *Default: the direction in [UI.md](UI.md).*
14. **License?** GPL-3.0 lets a company host a modified version without publishing its changes. AGPL-3.0 does not. *Default: AGPL-3.0 for the server and a permissive license for the client and provider kits, decided before outside contributions arrive.*
