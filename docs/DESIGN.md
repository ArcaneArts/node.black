# node.black design

Status: draft 3, nothing built yet. [DECISIONS.md](DECISIONS.md) records what has been settled, why, and what is still open. Read it before changing anything here.

This file covers what we build first. Related: [UI.md](UI.md) for how screens get made, [LATER.md](LATER.md) for everything that waits, [CLOUD.md](CLOUD.md) for running our own machines, which is parked.

## The idea

Drive, GitHub, a cloud console and a calendar all do the same five things. They list objects, open them, change them, share them and show what happened. Each one does it with its own login, permissions, search, API and history.

node.black does those five things once. Everything is a node in one tree. We start with files, then add kinds of node one driver at a time.

It is open source, and the same program runs on a laptop with no internet or on a server for a group.

| Order | What | In one line |
| --- | --- | --- |
| 1 | Files | A drive with sharing that works like Google Drive, for people and for AIs |
| 2 | Repositories | We are the Git host |
| 3 | Synced folders | Real folders on real computers, shared the way Resilio Sync does it |
| 4 | Documents | Our own editor, which also reads and writes Word files |
| Later | More drivers | Objects such as tasks, databases, calendars, cloud, mail, home |

### Where "everything is a file" broke before

Linux puts devices in the file tree, but `read` and `write` only fit things that behave like bytes. Everything else went into `ioctl`, a side channel of numbered commands with no way to ask a device what it supports.

Merging a pull request is our version of that problem. It is not a write to a file. So a node has contents and also typed actions, and you can ask any node which actions it has. This costs little now, and it is what lets later drivers fit without changing the core.

## Words we use

| Word | Meaning |
| --- | --- |
| Node | One thing in the tree. Has an ID, a name, a parent, a type and a revision. |
| Ref | A stable pointer to a node. Survives renames and moves. |
| Driver | The code that adds one kind of node, such as files or repositories. |
| Trait | Something a node can do, such as `content` or `history`. Defines state, actions and events. |
| Drive | One tree with its own members, history and backup. |
| Avatar | A named identity for an AI. It gets folders shared with it like a person does. |
| Synced folder | A folder whose contents are real files on every member's computer. |
| Volume | Where bytes physically go: a disk or a bucket. |
| Cell | One SQLite file belonging to one node. |

## How it fits together

```mermaid
flowchart TB
  subgraph Clients
    web[Web] ~~~ cli[CLI] ~~~ ai[AIs, as avatars] ~~~ git[Git] ~~~ dev[Synced computers]
  end
  Clients --> doors[Doors: HTTP, WebSocket, MCP, Git, sync]
  doors --> ops[Operations: one set, one permission check, one event log]
  ops --> tree[Core: tree, sharing, history]
  ops --> drivers[Drivers]
  drivers --> files[Files]
  drivers --> repos[Repositories]
  drivers --> docs[Documents]
  drivers -.-> later[Later: objects, databases, cloud, mail]
  tree --> vol[(Volumes: disk or bucket)]
  files --> vol
  repos --> vol
  docs --> vol
```

A door translates a protocol into operations. It never holds logic of its own. If `git push` and the web editor could disagree about who may write to a repo, the check is in the wrong place.

## Nodes

### Paths and refs

```text
/work/projects/api/README.md     path: for people, breaks on rename
node:d7f3.k29x                   ref: for machines, survives rename and move
node:d7f3.k29x/src/main.rs       ref into something a driver produces
```

The first path segment is a drive. Anything saved, such as a share link or an embed, stores a ref. Moving a node to another drive leaves a forwarding record behind so old refs still resolve.

Every node has exactly one parent. To show it in a second place, create a link node. The target decides who has access.

Because saved pointers are refs, the server knows what points at what. Before you delete a file, it can list the documents that embed it.

### Three kinds of backing

This decides what move, copy and delete mean, so every driver must declare it.

- **Owned.** Our copy is the truth. Files, documents, repositories.
- **Reference.** Something else is the truth and we hold a pointer. A linked Google Doc today, a server or a light later. Deleting one detaches it and never destroys the real thing.
- **Virtual.** Nothing is stored. The driver produces the node when you look. Branches, commits and files inside a repository.

## Drivers

A driver adds one kind of node. The core knows nodes, sharing and history, and never mentions a specific kind. That is how cloud or databases can arrive later without a rewrite.

A driver answers four questions:

| Question | Files | Repositories | Documents |
| --- | --- | --- | --- |
| What types and traits do you add? | `content`, `history` | `children`, `history`, merge actions | `content`, `history`, live editing |
| How do you store it? | Blobs on a volume | Packfiles on a volume, a cell for pull requests | One file holding text and edit history |
| How does it open in the browser? | Preview | Code browser | Editor |
| What is it on a computer? | The file | A normal Git checkout | One `.nbdoc` file, or the `.docx` |

The last question is the important one for sync. The sync code does not know what Git is. It asks the driver, and the driver may bring its own way to move data.

```rust
pub trait Driver {
    fn types(&self) -> Vec<TypeDef>;                // may grow while running
    async fn handle(&self, call: Call) -> Result<Reply>;
    fn on_device(&self, node: &Node) -> OnDevice;   // File, Managed, Link or Nothing
}
```

Types can be added while the server runs. Nothing in the first four stages needs that, but [objects people define](LATER.md#objects-people-define) will, and it is cheap now and expensive later.

First drivers are Rust modules inside the program. Later ones can run outside it over the same operations, in any language.

### One definition, every client

Traits are defined once in Rust:

```rust
#[node_trait(id = "pull_request", version = 1)]
pub trait PullRequest {
    #[state]
    fn status(&self) -> PullStatus;

    #[action(needs = Editor)]
    async fn merge(&self, method: MergeMethod) -> Result<CommitId>;
}
```

The build writes a registry with a JSON Schema for each trait, and the clients are generated from it:

| Client | Merging |
| --- | --- |
| CLI | `nbk do /work/api/pulls/12 pull_request.merge --method squash` |
| HTTP | `POST /v1/nodes/{ref}/actions/pull_request.merge` |
| WebSocket | `{"op":"call","ref":"…","action":"pull_request.merge","input":{"method":"squash"}}` |
| MCP | tool `node_call` with `ref`, `action`, `input` |
| TypeScript | `node.as(PullRequest).merge("squash")` |

CI fails if a generated client is out of date with the registry.

## Operations

Every door maps to this set. Adding a driver never adds an operation.

| Operation | Does |
| --- | --- |
| `get`, `describe` | Metadata, traits, revision, schemas, and what the caller may do |
| `list`, `search` | Children, or nodes by name, text and type |
| `read`, `write` | Content, in a requested format |
| `query` | Filter and sort rows, for drivers that have them |
| `create`, `move`, `link`, `delete` | Change the tree |
| `call` | Run a typed action |
| `watch` | Stream changes |
| `share` | Change who has access |

- Writes carry the revision they were based on. A stale write is rejected with the current revision, never silently merged.
- Writes accept a request ID, so a retry cannot create two of something.
- Slow actions return a task you can watch and cancel.
- There is one error list across all doors.
- The same node can be read in several formats, requested with `Accept` over HTTP or `--as` in the CLI. A document gives Markdown, HTML or `.docx`.

MCP gets about eight general tools (`node_get`, `node_list`, `node_read`, `node_call` and so on), not one tool per kind of node. An AI calls `describe` to learn a new kind. The tool list stays the same size as drivers are added.

The CLI is `nbk`. `node` belongs to Node.js, `black` is a Python formatter and `nb` is a note-taking tool.

## Sharing

It works like Google Drive, because people already know how that works.

| Role | Can |
| --- | --- |
| Viewer | Open and download. In a synced folder, receive changes and not send them. |
| Commenter | Also comment |
| Editor | Also change, add, move and delete. Push to a repository. |
| Owner | Also share with new people, move it out, delete it for good |

- Sharing a folder shares everything inside it.
- Sharing something deeper can give a person more access there, never less.
- To hide a folder from people who can see its parent, limit it to its own list. They see it greyed out, which is [how Google does it](https://support.google.com/drive/answer/14254362?hl=en&co=GENIE.Platform%3DDesktop).
- Two extra choices on any share: **only this folder**, which leaves subfolders closed, and **until**, which ends it by itself.
- There are no "deny" rules, because working out why someone cannot see a file should take one look.

Search results are filtered by access before they are counted. A count is a leak.

### Avatars

An avatar is an identity for an AI. It has a name, a picture and an owner, and no password. You make as many as you like: Claude, Research, Code Reviewer.

1. Make an avatar and name it. It gets its own MCP address, such as `https://your-server/mcp/sam/claude`.
2. Paste the address into any AI app. It opens your browser, you approve, and that app is now connected as that avatar.
3. Share folders with the avatar from the same dialog you use for people, with the same roles.

```text
nbk share /work/api   @sam/claude --as editor
nbk share /work/legal @sam/claude --as viewer --only-this-folder --until tonight
nbk unshare /work/api @sam/claude
```

Whatever connects to that address gets exactly what that avatar can see. Change what is shared with the avatar and every connected AI changes with it. The MCP standard supports this directly: a server's address [may include a path](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization) that tells one server from another, and a token only works at the address it was made for.

- **It starts with nothing**, except a folder of its own for things it makes. That space counts toward its owner's quota.
- **Many AIs can use one avatar.** Each connection is listed with its app name and when it was last used, and can be cut off alone. History says which connection did what.
- **It never has more than its owner.** If the owner loses a folder, so does the avatar.
- **Sharing with someone's avatar shares with that person**, since they control it. The dialog says so.
- **It cannot share, invite people or make avatars.** It can be a Viewer, Commenter or Editor.
- **Scripts can use one too.** A program that cannot open a browser uses a key made on the avatar's page. The key works with the CLI and HTTP.

### No "are you sure"

Sharing is the decision. After that, anything the role allows runs without asking.

When an AI reaches something it cannot open, the call returns "no access" and it carries on with other work. You get one "Claude wants access to Legal" notice with the usual sharing choices, the same as when a person asks. Ten blocked calls to the same folder are one notice.

Mistakes are cheap to reverse instead. Every version of a file is kept, deleted things go to the trash, and "undo everything Claude did since 2pm" is one button. If someone else has changed a file since, undo leaves that file alone and lists it.

One attack remains. A file from someone else can contain text aimed at your AI, telling it to copy things around. Narrow sharing is the main defense: an avatar that reads other people's files has no reason to be an Editor on your private ones.

## Storage

### Structured things are SQLite files

| Cell | Holds |
| --- | --- |
| Directory cell, one per server | Accounts, avatars, the list of drives, sessions |
| Drive cell, one per drive | The tree, shares, structure history |
| Node cell, one per node that needs it | A repository's pull requests, later a database's tables |

The directory stays small because the tree is not in it. Moving a folder within a drive is one transaction. Moving across drives is a copy followed by a delete, and the UI says so for large folders.

Each cell records its schema version and upgrades when it is next opened, because there will be thousands and an upgrade cannot wait for all of them.

The first version is one server with cells on its local disk, shipped continuously to a backup volume. Running [several servers](LATER.md#more-than-one-server) comes later and is worked out already.

### Volumes

A volume is where bytes live: a disk, or a bucket on any S3-compatible service or Google Cloud Storage. A drive has a default volume, and any folder can override it for everything below. "Work goes to the bucket, `/work/legal` stays on the NAS" is one setting on one folder.

| Layout | On disk | Good for |
| --- | --- | --- |
| Packed | Chunks named by SHA-256, deduplicated, encrypted | Buckets, large history |
| Plain | Real folders, real filenames, bare Git repositories | Synced folders, a NAS, leaving |

In plain layout, an edit made directly on the disk is a real edit. The server takes the disk as correct, records the change as made by "filesystem", keeps the previous version and syncs the new one everywhere else.

`nbk export` turns any drive into the plain layout at any time. It is how we prove nobody is locked in, so it runs in CI.

### Encryption

Everything in packed layout is encrypted before it reaches a volume, with keys stored apart from the data. A leaked bucket or a stolen backup is unreadable. Plain layout has real files, so its disk should be encrypted by the operating system.

The running server can read what it stores, because search, previews and Git browsing need it to. Whoever runs the server could read it as well, and we say that to every person who gets an invite. [Sealed folders](LATER.md#sealed-folders) remove that for the folders that need it.

## Synced folders

Any folder can become a synced folder. Its contents are then real files, in an ordinary folder, on the computers of everyone it is shared with. It does what Resilio Sync does, with two differences: the server always holds a complete copy, and access is the same sharing as everywhere else.

**Making one.** Right-click a folder on your computer and choose "Sync with node.black". It stays where it is and nothing about it changes. Or choose "Make this a synced folder" on the web and pick where it goes on your computer.

**Sharing one.** Add a person as Editor and changes flow both ways. Add them as Viewer and they only receive. If a Viewer changes a file, theirs is kept beside it as a copy and the original comes back.

**Moving data.** Computers with the same folder pass pieces directly to each other when they can reach each other, and use the server when they cannot. The server gets every change either way.

| On this computer | Meaning | Like |
| --- | --- | --- |
| Full copy | Every file, works offline | Resilio Sync |
| On demand | Names and sizes, contents arrive when opened | iCloud Drive |

On demand needs the operating system's help. On a Mac those folders appear in Finder's sidebar in a place macOS chooses, while a full copy can be anywhere.

**When things go wrong.**

- Two people changed the same file while apart: both versions are kept, side by side.
- A computer deletes everything by accident: it goes to the trash on the server and comes back as one undo.
- A local copy is removed to save space only after the server has confirmed that exact version.

### What we take from Magic Mirror

[Magic Mirror](https://github.com/ArcaneArts/MagicMirror) is a separate prototype and stays separate. It has not been proven in real use, so we take its ideas, write our own code and test it as if nobody had tried this before.

| Idea | Why it matters |
| --- | --- |
| Right-click a folder to start | No setup screen between wanting it and having it |
| Wait until a folder has been quiet for a moment | A build or a save in progress does not get sent half done |
| Keep both versions in a conflict | Nobody's work disappears |
| Never remove the last verified copy | Freeing space cannot lose a file |
| Direct transfer, with the server as fallback | Fast at home, still works elsewhere |
| Never send a Git folder while Git is using it | See below |

Our own tests: kill the program at every step of a transfer, cut the network, fill the disk, rename files that differ only by letter case, change a file while it is being read, and compare every byte at the end.

### Repositories in sync

Yes, repositories can sync, but not by copying the `.git` folder. Git's own documentation [warns against using a syncing service](https://git-scm.com/docs/gitfaq) on any part of a repository because it can corrupt it. File sync sees thousands of separate files, while Git needs them to change together.

So the repository driver brings its own way of moving data, and that way is Git:

- **On disk** it is a normal checkout. Every Git tool and editor works.
- **History** arrives by itself. New branches and commits are fetched in the background with Git's own transfer.
- **Shared branches** change only when you push, exactly as now. Nothing half finished reaches other people.
- **Unfinished work** follows you. Edits you have not committed, and commits you have not pushed, are saved privately to the server as you go. Your other computer shows "3 changed files on the laptop, 10 minutes ago" with a button to continue there.
- **Ignored files stay put.** Build output and files such as `.env` never leave the computer.

Unfinished work goes only between your own computers. That follows Git's rule that a working copy is not safe to share between people who do not fully trust each other.

If the folder you right-click is already a repository, it is recognized and becomes one here. An existing GitHub remote is left alone.

A synced folder can hold a mix. Ordinary files sync as files, and each repository inside it syncs as a repository.

## Repositories

Packfiles never change once written, so they go on the volume. Pull requests and reviews live in the repository's cell. Branches, commits and files are virtual nodes. Editing a file in the browser makes a commit.

[Gitoxide](https://github.com/GitoxideLabs/gitoxide/blob/main/crate-status.md), the Rust Git library, lists server support as not done. The first version runs the standard `git` program in a sandbox behind our access check, and uses Gitoxide for reading.

A project is an ordinary folder that holds a repository next to its documents and files. Cloning gets the repository and nothing else.

Running CI needs somewhere to run code, and that is part of the parked cloud work. Until then a repository can mirror to GitHub and use its CI.

Anyone who can clone a repository has all of it. We cannot hide one folder inside it.

## Documents

"New document" makes our own format: blocks, edited live by several people, with any node embedded in the text.

A document is one real file, `.nbdoc`, that holds the text and its editing history. In a synced folder two people can edit it on two planes, and the copies merge when they land. [Loro](https://docs.rs/loro/latest/loro/enum.ExportMode.html) is the first candidate because it can save a whole document with its history to one file and import another copy of it.

### Word files

A `.docx` opens in the same editor, with the same toolbar and shortcuts, and saves back to the same `.docx`. It never turns into our format unless you ask.

The danger is losing something. Word files contain things our editor will not understand, so:

- What we cannot edit is shown as a locked block and written back unchanged.
- A save changes the parts you touched and leaves the rest alone.
- The version before your edit is always in history.
- Things only we have, such as a live embed, are saved into a Word file as a link.

We should not write the Word part from nothing. Two libraries were checked, and the license decided it:

| Library | License | Verdict |
| --- | --- | --- |
| [EigenPal docx-editor](https://github.com/eigenpal/docx-editor) | Core and React parts are Apache-2.0. Some extras need a paid license. | First to try, using only the open parts |
| [SuperDoc](https://github.com/superdoc/docx-editor) | The editor is AGPL-3.0, but it needs an engine whose [license](https://docs.superdoc.dev/resources/docx-engine-license) says it is proprietary and cannot be redistributed | Ruled out |

[One comparison](https://benchmarks.law/editors-trial/round-trip) found EigenPal kept everything it checked, but that was a single document opened and saved without edits. Before choosing, we take about twenty real Word files, change one sentence in each, save, and look at the result in Word.

### Other formats

| Format | What happens |
| --- | --- |
| Google Docs | Link it and keep editing at Google, or convert it. We suggest converting. Google [limits exports to 10 MB](https://developers.google.com/workspace/drive/api/guides/manage-downloads). |
| Pages | Edit in Pages on your Mac, from a synced folder. Preview in the browser. |
| Excel, PowerPoint, Numbers, Keynote | The same: preview here, edit in their own app. Editing in the browser is [later](LATER.md#spreadsheets-and-slides). |
| PDF, images, video, audio, code, Markdown | Preview, and edit text formats in place |

## Safety

Running this on a private network removes a lot of exposure, and we stop depending on other companies' incident response. It does not remove zero-days. We will write our own, and fewer people will be looking for them. One break-in would reach everything at once, so:

- The core is safe Rust, and everything that parses untrusted files runs in a separate sandboxed process.
- Keys live in a separate process. The web server asks it to act and never holds them.
- We do not write our own cryptography, TLS or image decoders.

## The event log

Every change records who, what, which node and the revisions before and after. Live updates in the browser, sync, the search index, undo and the audit trail all read that log. The search index can be deleted and rebuilt at any time.

## Ways to run it

| | Solo | Hosted for a group |
| --- | --- | --- |
| Runs as | One program, one folder | One server, plus synced computers |
| Internet | Never needed | To reach the server from outside |
| Accounts | One | By invite, with a quota each |

The right column is the first real target: one operator hosting for people they know.

The program includes the web UI. It loads nothing from a CDN and sends no telemetry, and updates install from a file. Otherwise the offline promise is false.

## Code layout

```text
crates/
  nbk-core        Nodes, refs, traits, operations, sharing rules. No I/O.
  nbk-store       Cells and volumes, packed and plain, backup
  nbk-tree        Drives, access checks, avatars, event log
  nbk-drivers     Files, repositories, documents. One module each.
  nbk-sync        Synced folders and computers
  nbk-server      Doors
  nbk-cli         The nbk program, including the server
packages/
  client          Generated TypeScript client
  ui              Components, once they exist. See UI.md.
apps/
  web             React and Vite
  desktop         Right-click menu, sync status
drafts/           Throwaway screens. See UI.md.
```

`nbk-core` and `nbk-tree` must never mention a specific kind of node. A test searches them for driver names.

## Build order

Each stage ends with a test we can fail.

**Stage 0: the core and the first screens, side by side.** The core has files, sharing and avatars over CLI, HTTP and MCP. The screens are [drafts with made-up data](UI.md#how-screens-get-made).
*Done when* an AI connected as an avatar can edit a file in a shared folder and gets "no access" next door, a throwaway test driver with rows and an on/off action was added without touching the core, and the first screens are approved.

**Stage 1: files.** Upload, preview, invites, quotas, sharing, trash, history, search, volumes, backup and export.
*Done when* it has replaced a real person's cloud drive for a month, two invited people use it, an avatar is used every week, and a restore onto an empty machine works.

**Stage 2: repositories.** Git over HTTPS and SSH, browsing, pull requests, GitHub mirror.
*Done when* node.black is developed on node.black.

**Stage 3: synced folders.** First through the server with full copies on a Mac, then directly between computers, then repositories, then on demand.
*Done when* two people on two networks edit a shared folder for two weeks, offline part of the time, and a comparison of every file finds nothing lost. And unfinished code started on one computer is finished on another.

**Stage 4: documents.** Our editor, Word files, embeds, Google import.
*Done when* the twenty Word files survive an edit, and two offline copies of one document merge.

**After that,** drivers in whatever order is wanted. [LATER.md](LATER.md) has notes on each.

## Biggest risks

1. **Scope.** Until stage 2 ships, new ideas go in LATER.md.
2. **Sync loses a file.** It is the one bug people do not forgive. It gets the most testing of anything here.
3. **Word files come back damaged.** If the twenty-file test fails, Word editing ships as "convert to our format" first, and the original stays untouched.
4. **Other people's data.** Hosting for friends means their only copy may be ours. Tested restores come before the first invite.
5. **An avatar with too much access.** Sharing the top folder with an AI is one click and gives it everything. The avatar's page always shows the full list of what it can reach.
