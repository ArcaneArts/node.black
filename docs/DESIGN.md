# node.black design

Status: draft 5. The [driver contract](DRIVERS.md) is written and tested, and so is [storage](#storage). [DECISIONS.md](DECISIONS.md) records what has been settled, why, and what is still open. Read it before changing anything here.

This file covers what we build first. Related: [DRIVERS.md](DRIVERS.md) for the contract, [MAIL.md](MAIL.md) for mail, [DOMAINS.md](DOMAINS.md) for domains, [VAULT.md](VAULT.md) for vaults and what is encrypted end to end, [ELSEWHERE.md](ELSEWHERE.md) for folders on another server, [FOUNDATION.md](FOUNDATION.md) for the next steps, [UI.md](UI.md) for how screens get made, [LATER.md](LATER.md) for everything that waits, [CLOUD.md](CLOUD.md) for running our own machines, which is parked.

## The idea

An organization is one tree. People, folders, files, repositories, calendars and inboxes are all nodes in it.

Underneath it is a virtual file system. Sharing, syncing, history, logs and storage use work the same way on every node, because they belong to the file system and not to the kind of thing. A **driver** adds a kind of thing: how it is stored, how it syncs, what it can do and what it looks like. Giving someone read access to an inbox is the same act as giving them read access to a folder.

There are two ways in. The tree shows everything where it lives. An app, such as Calendar, finds every node of one kind and shows them side by side.

It is open source, and the same program runs on a laptop with no internet or on a server for a group.

| Order | What | In one line |
| --- | --- | --- |
| 1 | People and files | The organization tree, sharing, and AIs that connect to it |
| 2 | Repositories | We are the Git host |
| 3 | Sync on your computer | The tree in Finder, "Always sync" on anything, offline |
| 4 | Documents | An editor for Markdown, RTF and other basic formats |
| Later | More drivers | Calendar, mail, chat, tasks, databases, cloud, home |

### Where "everything is a file" broke before

Linux puts devices in the file tree, but `read` and `write` only fit things that behave like bytes. Everything else went into `ioctl`, a side channel of numbered commands with no way to ask a device what it supports.

Merging a pull request is our version of that problem. It is not a write to a file. So a node has contents and also typed actions, and you can ask any node which actions it has.

## Words we use

| Word | Meaning |
| --- | --- |
| Organization | The whole tree. One server holds one, at first. |
| Node | One thing in the tree. Has an ID, a name, a parent, a kind and a revision. |
| Ref | A stable pointer to a node. Survives renames and moves. |
| Driver | The code that adds a kind of node, such as repositories or calendars. |
| Shape | A set of fields that several kinds share, such as `events`. Apps look for shapes, not for drivers. |
| App | A view of every node of one kind, wherever it lives. Owns no data. |
| Avatar | Somebody in the organization. A person signs in to it, an AI connects to it, or both. |
| Always sync | Keep this node and everything in it on this device. |
| Volume | Where bytes physically go: a disk or a bucket. |
| Node file | A small SQLite file holding what is inside one node, such as a calendar's events. |

## How it fits together

```mermaid
flowchart TB
  subgraph Clients
    apps[Apps and the tree] ~~~ desk[Finder] ~~~ cli[CLI] ~~~ ai[AIs] ~~~ git[Git]
  end
  Clients --> doors[Doors: HTTP, WebSocket, MCP, Git, sync]
  doors --> core[Core: tree, access, sync, history, logs, storage use]
  core --> drivers[Drivers]
  drivers --> users[Users]
  drivers --> files[Files]
  drivers --> repos[Repositories]
  drivers --> docs[Documents]
  drivers -.-> later[Later: calendar, mail, chat, cloud]
  core --> vol[(Volumes: disk or bucket)]
  drivers --> vol
```

A door translates a protocol. It never holds logic of its own. If `git push` and the web editor could disagree about who may write to a repository, the check is in the wrong place.

## The organization

```text
/                          the organization
  avatars/                 everybody in it
    sam/                   an avatar that a person signs in to, with a folder of its own
    claude/                the same thing. Here an AI connects, and no person signs in
  projects/
    api/
      code                 a repository
      launch               a calendar
      README.md
  support                  an inbox
```

**There is one kind of account, and it is called an avatar.** A person signs in to one, an AI connects to one over MCP, or both to the same. That makes no difference to anything else: each avatar has a folder of its own, is given access like any other, and history shows its name. [Ways in](#ways-in) says how somebody gets into one.

**An avatar is a node.** `/avatars` is a folder run by the users driver, and each avatar in it opens as its own folder. Its picture, its ways in, its devices and its keys are on that node, and turning it off is an action on it.

There is no separate admin panel. Someone with Admin on `/avatars` manages all of them. Someone with Admin on `/` runs the organization. Managing avatars alone does not allow impersonating, or it would mean owning everything.

The core keeps the list of avatars, because access checks need it. The users driver is how they appear in the tree.

**Personal folders are the one exception to inheriting.** Someone who runs the organization cannot see into other people's folders or inboxes. They have two tools instead:

- **Impersonate.** Act as that person, for example to add yourself to something or to sort out what they left. History says "Dana, as Sam", and Sam can see it. An AI can never do this, because somebody has to be named for it.
- **Transfer.** When you remove someone, choose who gets their things. They arrive in the new person's folder as "From Sam", and wherever Sam was Admin the new person becomes Admin. Links keep working. You can also turn the avatar off and decide later.

**Removing somebody** happens in one step, and the preview says what will:

- "From Sam" is limited, so it does not open to those with whom the new person shares their own folder. Whoever could open all of Sam's folder still can.
- Everything that was shared with Sam ends. Every way in and every key is cut off at once, also what Sam connected to an avatar they looked after, because Sam still has those keys. A laptop of Sam's is told so the next time it asks, and removes what it has. What Sam asked to run later does not run.
- The new person does not become Admin at the top or of `/avatars`. Who runs the organization is decided by sharing it. In the folder of another person nothing is passed on either, since that person is its Admin.
- The avatar stays in the trash of `/avatars`, where nobody can open it. That is where history gets the name from. `avatars` lists it if asked for those that are gone.
- **Undo** brings all of it back that nobody has changed since. It lets nothing in by itself: Sam signs in again, and an AI and keys are switched on again one by one.

**What time it is for somebody.** Each call says the time zone of the device it comes from, so "tomorrow" is the day after the one that device shows. An avatar keeps one as well, for what happens while nobody is there: a reminder, a rule at nine. It follows the device on which a person last did something, until they choose one. Looking at something, a screen that was left open, an AI, a script and somebody who acts as them do not move it. A zone that nobody knows is refused when it is set, and does not count in a call.

**What everybody sees of everybody:** the name, a picture, a status and whether they want quiet right now. A status is a few words and an emoji, and can end by itself. Earlier ones are not kept. Of an avatar that no person signs in to, everybody sees who looks after it, because they can see what is shared with it.

**Quiet hours** are days and times by the clock where somebody lives, or simply "until eight". A notice still arrives and is listed, and says that it should make no sound. Others see that you are quiet now, and never the hours.

**What somebody chose for themselves**, such as their colors or how they like to open a format, is a set of small values by name. It goes with the avatar, so every device has it, and nobody else sees it: it is in no history, no list of changes and no log. An AI or a script with everything the account has can read and change it, like the person. One that was given some folders cannot, because a choice can name things outside of them. Each name is a choice of its own. A device that had no connection says how long ago each was made, so for the same name the later one stays, whoever arrives first. `get_choices` and `set_choices` are the operations, and `useChoice` is the hook for a screen. Quiet hours, the time zone and the name are not among them: the server itself goes by those, or others see them.

An Admin of everything can choose what holds for whoever chose nothing, with `set_defaults`. So far that is the hue of the accent and of the surfaces, and never light, dark or contrast. A person's own choice wins. Taking it back leaves the default, so later changes of that reach them again. The default is a setting of the top: it is in the history there, and undo takes it back.

**What is pinned and where somebody was lately** goes with the avatar as well. A pin is a choice called `pins/` and the ID of the node, with a number for its place. So two devices without a connection can each pin something, and moving one changes only that one. The sidebar asks for the nodes themselves, as that person. So a new name is there at once, and what was closed to them is gone, with its name.

`suggest` with nothing typed is where somebody was, the latest first. A screen says so with `visit`, once somebody has stayed for a moment. Reading alone does not say it: a chat reads the pictures in it, "Always synced" reads whole folders, and the calendar looks at every calendar there is. What was only read comes after all of the places. A visit is in no log, and nobody else can see it. What an AI opens on somebody's account does not count.

**You see what you can reach.** If someone shares one deep folder with you, it appears under "Shared with me", and the names of the folders above it stay hidden.

## Nodes

### Paths and refs

```text
/projects/api/README.md      path: for people, breaks on rename
node:k29x                    ref: for machines, survives rename and move
node:k29x/src/main.rs        ref into something a driver produces
```

Anything saved, such as a share link or an embed, stores a ref.

A ref can also point at a record, as `node:k29x#event/ev1`. Spaces and other characters that could end a word are written as in a web address, so a ref can be found in the middle of a text.

**Names.** Two names in one folder cannot differ only by letter case, by how an accent is written, or like `straße` and `STRASSE`, because a Mac would take them for one file and lose one. A name has at most 255 bytes, which is what every computer can keep, and no invisible characters, except where they are part of how a word or an emoji is written. There can be 250 folders in each other.

Every node has exactly one parent. To show it in a second place, create a link node. The target decides who has access.

Because saved pointers are refs, the server knows what points at what. Before you delete a file, it can list the documents that embed it.

### How a node looks

Any node can have a color, and an emoji or a small picture in front of its name. It belongs to the node, so everybody who sees the node sees it that way. `customize` changes it and needs Write. It is in the history like a new name, can be undone, and goes along with a copy, with a synced device and with a backup. An export of files has no place for it.

- **A color is a hue and a saturation.** How light it is, is never kept. Whoever shows it works that out from what is behind it, see [UI.md](UI.md#colors-and-signs-of-things).
- **A picture is a blob** of at most 256 KB and 1024 pixels: PNG, JPEG, WebP or GIF, by how it starts and not by its name. It counts in the storage like other contents, under `picture`. Whoever sees the node can read it, also with a link for anybody. Its hash gives it to nobody else. Every picture a node ever had stays as long as the node does, because undo needs it.
- **It is in the row of the node** in the central database (`look`), so a list costs nothing more. No driver has anything to do with it.
- **Not on an avatar**, which has a picture of its own (`set_avatar`), and not on what a driver lists, such as a file in a repository or an archive. What is inside a folder on another server is a node of ours, so it can have one. The other server does not hear of it.
- A calendar has one color, and this is it, also for Apple's Calendar.

**Whether a folder is empty** is in the answer too, as `filled`, because full folders are drawn full. It is about whoever asks: it is true exactly if a list of the folder would have anything for them. So it says nothing that the list does not. Somebody with a link does not hear of what is closed, and a folder with nothing else in it is empty for them. When something goes to another folder, whoever watches also hears which one it left. It costs one look into an index for each folder: a list of 10,000 took as long with it as without (290 and 299 ms at best, on a busy Mac and without optimization).

### Three kinds of backing

This decides what move, copy and delete mean, so every driver must declare it.

- **Owned.** Our copy is the truth. Files, documents, repositories.
- **Reference.** Something else is the truth and we hold a pointer. A linked Google Doc today, a server or a light later. Deleting one detaches it and never destroys the real thing.
- **Virtual.** Nothing is stored. The driver produces it when you look. Branches, commits and files inside a repository.

## Drivers

The core knows nodes, access, sync and history, and never mentions a specific kind. A driver brings the rest. The last two columns are not being built yet. They are here because the design has to fit them.

| A driver brings | Users | Files | Repositories | Calendar | Mail |
| --- | --- | --- | --- | --- | --- |
| Storage | The list of avatars | Blobs | Packfiles and records | Records | Records and blobs |
| [Way of syncing](#three-ways-to-sync) | Records | Files | Its own: Git | Records | Records |
| Form on disk | None | The file | A checkout | A folder of `.ics` | A folder of `.eml` |
| Screens | People | Preview | Code browser | Calendar app | Mail app |
| Actions | Invite, disable | | Merge | Accept, decline | Reply, archive |
| Runners | | Make previews | Mirror to GitHub | Reminders | Fetch and send |

A **runner** is work that happens with nobody looking, such as checking an inbox. It runs on the server, within the access its node was given.

A driver never saves anything itself. It returns what should change, and the core saves all of it or none of it. That is why undo, logs, sync and storage totals work on kinds of node the core knows nothing about. [DRIVERS.md](DRIVERS.md) has the contract, which exists as code with a test kit and two example drivers.

The first drivers are Rust modules inside the program. Later ones can run outside it, in a sandbox, over the same operations. That also leaves room for [drivers an AI writes for you](LATER.md#drivers-made-by-ais).

### What every node gets without asking

| The core does this once | The driver only adds |
| --- | --- |
| **Access.** Read, Write and Admin, inherited down the tree | Which level each of its actions needs |
| **Access log.** Who opened what, when, from which app or AI | Nothing |
| **Activity.** What changed, by whom | A sentence for each event, such as "moved Standup to 3pm" |
| **Storage use.** Measured by the core and added up for any folder | A label, such as `attachments` |
| **Limits.** A quota on any folder. A person's quota is the one on their folder. | Nothing |
| **Monitoring.** What is healthy, what is stuck | Whether it is working, and numbers such as unread messages |
| **Sync, trash, history and undo** | Which way it syncs |
| **Search and comments** | The text worth finding, used for embeddings later |

So "what did Claude open today", "what is using the space" and "is anything broken" are each one screen, and they already cover kinds of node that do not exist yet.

- Repeated opens of the same thing by the same avatar within a few minutes are one line in the access log.
- Whoever reads many things in a node at once, such as a week of a calendar or a whole conversation, opened that node. So an AI or a key that copies all of it leaves a line as well. What is only your own is in no log.
- A folder's Admins can read its logs. Everyone can read their own.
- Storage use counts a file's full size, even when the disk keeps identical files only once. Old versions and trash count too, and are shown as their own line.

### One definition, every client

A driver's manifest lists its actions and what they ask for. Every client is built from that list:

| Client | Moving an event |
| --- | --- |
| CLI | `nbk do /projects/launch move --on standup --start 2026-12-25T10:00` |
| HTTP | `POST /v1/call` with the same input as below |
| WebSocket | `{"id":1,"op":"call","ref":"…","action":"move","on":"…","input":{"start":…}}` |
| MCP | tool `node_call` with `ref`, `action`, `on` and `input` |
| Web | A menu entry and a form, with no code written for them |

CI fails if a generated client is out of date.

## Operations

Every door maps to one list, and adding a driver never adds to it. The list is code, in [`crates/nbk-core/src/op.rs`](../crates/nbk-core/src/op.rs), with the input, the answer and the level each one needs. HTTP, MCP, the command line and the TypeScript client get made from it, so nothing can be missing from one of them.

| Operations | Do |
| --- | --- |
| `get`, `describe`, `list`, `find`, `search`, `suggest`, `backlinks`, `kinds` | Look around. `describe` says which actions there are and what you may do. `find` gives every node of one kind, for apps. `suggest` gives names while somebody types. |
| `create`, `link`, `move`, `trash`, `restore`, `delete` | Change the tree. `delete` is for good, and only works on what is in the trash. |
| `read`, `write`, `upload`, `upload_part`, `query`, `tally`, `get_record`, `record_changes`, `merge`, `call`, `call_all`, `set_secret` | Use what is in a node. `merge` takes changes that were made offline, `record_changes` is how a device catches up, `call` uses an action, and `call_all` several in one step: all or none. |
| `read_export`, `imports`, `run_import`, `stop_import` | Bring in what another service gave somebody. [IMPORT.md](IMPORT.md) says what comes over. |
| `get_access`, `share`, `unshare`, `limit`, `ask_access`, `refuse_access`, `shared`, `given` | Decide who can open what |
| `me`, `avatars`, `add_avatar`, `invite`, `turn_avatar`, `remove_avatar`, `set_status`, `connections`, `connect`, `take_way_in` and a few more | Look after avatars and who gets into them |
| `allow_servers` | Say which servers in your own network may be reached |
| `get_backups`, `add_backup`, `remove_backup`, `backup_now` | See how the backups are doing, and say where they go |
| `history`, `undo`, `undo_since`, `activity`, `opened`, `opened_by`, `opened_in`, `get_usage`, `changes` | See what happened, and take it back |
| `comments`, `comment`, `set_comment`, `react`, `resolve`, `notices`, `see_notices`, `set_quiet`, `silence` | Talk about it, and choose what you are told. `kinds` asks for the notices about some kinds of node, and marks only those as seen |
| `get_choices`, `set_choices`, `set_defaults` | What somebody chose for themselves, on all of their devices, and what holds for whoever chose nothing |
| `here`, `arrive`, `leave`, `signal`, `watch` | Follow what happens right now |
| `visit` | Remember where somebody was, for what is recent |
| `calls`, `join_call`, `leave_call`, `signal_call` | Call each other. Sound and pictures go from browser to browser, and these are how they find each other. |

- An operation is about a ref or a path. Both work everywhere.
- A request in a protocol of a node's own, such as cloning a repository, is not an operation. Doors pass it on through `Core::answer`, behind the same access check.
- Input that does not fit is refused with the name of the field, so that an AI can correct itself.
- Writes carry the revision they were based on. A stale write is rejected with the current revision, and [the way that node syncs](#three-ways-to-sync) decides what happens next.
- Writes accept a request ID, so a retry cannot create two of something.
- Slow actions return a task you can watch and cancel. *Not built yet.*
- There is one error list across all doors.
- The same node can be read in several forms, with `as` in `read`. `md` gives Markdown, if [its driver has that](DRIVERS.md#what-some-kinds-need). `Accept` over HTTP and `--as` in the CLI are the same thing. *Those two are not built yet.*

MCP gets ten general tools, not one tool per kind of node. An AI calls `node_describe` to learn a new kind. The tool list stays the same size as drivers are added.

### Over HTTP

[`crates/nbk-server`](../crates/nbk-server/src/lib.rs) makes this from the list of operations. There is no code for a single one of them, apart from how contents travel.

```text
POST /v1/list                              {"ref": "/projects", "limit": 50}
GET  /v1/list?ref=/projects&limit=50       the same, for what only looks
POST /v1/write?ref=/notes.md&base=4        the body is the contents
GET  /v1/read?ref=/film.mp4                the contents, or a part of them
POST /v1/read                              {"ref": "/notes.md"}, answers with name, revision and short text
```

- Anything that changes something is a `POST`. Its input is in the body, because addresses end up in logs. Only where contents take the body does the input go in the address. A short text can also go in the input, and then nothing is in the address.
- The header `nbk-zone` says the time zone of the device, such as `Europe/Berlin`. The connection that stays open takes it once, as in `/v1/live?zone=Europe/Berlin`.
- `request` is the request ID, and `act_as` is somebody to act as. Both go beside the input, everywhere.
- An error has the fields from the one list and a `message` in words. The HTTP status follows from the error.
- Contents come with their hash as `ETag`, their revision as `nbk-rev`, and in parts if asked. They are asked for again every time, which is cheap with the hash, because access can end.
- A large upload can go on after a break. It follows the IETF's [Resumable Uploads for HTTP](https://datatracker.ietf.org/doc/draft-ietf-httpbis-resumable-upload/), draft 16. What the server says it has is flushed to disk.
- An upload reaches the core only once all of it is here. So a slow sender holds up nobody, and one that breaks off leaves nothing behind. The price is that a large file is written twice.

**A connection that stays open**, `GET /v1/live`, is for hearing what changes. Any operation works over it too. Everything has an `id` that the caller chooses.

```text
{"id": 1, "op": "list", "ref": "/"}          {"id": 1, "ok": {…}}
{"id": 2, "op": "watch"}                     {"id": 2, "ok": {}}, and then {"id": 2, "event": {…}}
{"id": 2, "stop": true}
```

- Whoever was away for a while says so with the number of the last change they know, and gets what is missing. If that is too much, they get one `behind` and ask again for what they show.
- Somebody who reads too slowly gets `behind` as well. Nothing piles up for them.
- A connection that was cut off closes at once.
- A browser sends our cookie along when another site opens one. So with a cookie it has to come from a page of ours.

**One text for several people** is a connection of its own, `GET /v1/text?ref=…`. What is said on it belongs to the editor and is described under [Documents](#documents). The server only finds out who is there and what they may do, and keeps finding out while the connection is open. Whoever reads, changes or comments on the file in another way gets everything that was typed up to then, because it is saved first.

**Files from strangers** come from the same address as the app, so a page among them could act as whoever opens it. Three things prevent that:

1. What a file is depends on its ending and a fixed list. Anything unknown is a download, and no file is ever sent as a script or a style sheet.
2. HTML and SVG are opened in the browser's sandbox, without scripts, without our address and without loading anything from outside.
3. The app's own pages only run scripts from the server, and no file counts as one.

### Git and calendar apps

They speak protocols of their own, so they come in through [`protocols`](../crates/nbk-server/src/protocols.rs). It finds out who it is and which node they mean, and carries the bytes both ways as they come. The driver does the talking, behind the core's access check.

```text
git clone https://files.example.org/git/booking/boathouse.git    by its path
git clone https://files.example.org/git/node:k29x.git            by its ID, which survives renaming and moving
https://files.example.org/dav/                                   all calendars, for a calendar app
```

A calendar app usually needs only the name of the server. It finds the rest through `/.well-known/caldav`.

- **They sign in with a name and a key.** The name is the one of somebody's folder. The key is made for that one app on the page of their avatar, and can be limited to reading or to a few folders. Cutting it off ends it with the next request. Nothing a person signs in with works here.
- **Without a key there is one answer,** 401, whether something is there or not. With one, what is closed and what is not there get the same answer too.
- **Guessing gets slow,** and is counted apart from signing in. Only a name and a key that were not heard before count as a guess. So an app that was cut off and keeps asking slows down nobody else in the building.
- **Browsers are sent away,** and cookies do not count. A browser that was given a key here would send it along for any other site.
- **What a driver answers is never a page of ours.** It comes from the same address as the app. So it cannot be HTML, a script or a style sheet, set a cookie, or lead to another host.
- **Nothing is held in memory.** Pushing and cloning a repository with a 200 MB file in it adds less than 80 MB to the server, which a test checks. A push that breaks off leaves the branches as they were.

The CLI is `nbk`. `node` belongs to Node.js, `black` is a Python formatter and `nb` is a note-taking tool.

### Where nobody signs in

A name server answers the whole world, so there is no avatar whose access could count. Such a door is made with [`strangers.rs`](../crates/nbk-tree/src/strangers.rs). It gets every node with a record of one shape, and from those only the types of record it asks for by name, never a personal one and never a secret. It can have a runner look for news, and changes nothing itself. The first is [the name server](DOMAINS.md#the-name-server), which `nbk serve --dns` opens.

### On the command line

`nbk` is the server and also everything a person can do from a terminal.

```sh
nbk login files.example.org            # opens the browser
nbk ls /projects
nbk put plan.md /projects              # a new file, or a new version of it
nbk cat /projects/plan.md
nbk share /projects dana --as write --until friday
nbk link /press --until friday         # a link for anybody
nbk look /projects --color teal --emoji ⛵   # how it looks, for everybody
nbk import "Slack export.zip" /projects  # what another service gave you
nbk do /team/calendar                  # what this node can do
nbk do /team/calendar add --title Launch --start "2027-01-08 09:00"
nbk op                                 # every operation there is
nbk op history ref=/projects/plan.md
```

- **There is no code for any driver.** `nbk do` asks the server what a node can do and what each action takes. `nbk op` is made from the one list, so `nbk` can do whatever a person can.
- **A program can use it.** `--json` prints the answer as it came. `NBK_SERVER` and `NBK_KEY` take the place of signing in.
- **The key** is in a file that only its owner can read. It is never an option, because everybody on a computer can read the options of a running program.
- What comes from the server can hold signs that move the cursor or change what stands above. They are taken out of everything that is printed, apart from the contents of a file.

### Over MCP

[`crates/nbk-server/src/mcp`](../crates/nbk-server/src/mcp/mod.rs) follows the [2026-07-28 version](https://modelcontextprotocol.io/specification/2026-07-28), where every message stands alone. Programs that begin with `initialize`, as before, are answered too.

An AI gets ten tools, whatever drivers there are:

| Tool | Does |
| --- | --- |
| `node_list`, `node_search`, `node_read` | Looks around. Long text comes in pieces, and small pictures as pictures |
| `node_write`, `node_edit`, `node_create` | Changes files. `node_edit` replaces a part of a text and leaves the rest alone |
| `node_describe`, `node_query`, `node_call` | Finds out what a kind of node holds and can do, and does it |
| `node_do` | Every other operation there is, by name. Without input it says what one takes |

- **An answer is made to be read.** It leaves out what is empty and what only a program can use, and says who did something as "Sam", or "Dana, as Sam". Times are written as `2026-12-24T08:00:00Z`, and an AI can send them like that.
- **An error says what to do next.** A name that is taken comes with the way to get a free one, and a folder that is closed with "go on without it". Whoever can open that folder for it hears about it once.
- **There is one address, `/mcp`,** and the key says which avatar it is. Only what was connected over MCP is let in there. A key for a script, an app of ours and a browser's cookie are not.

## Access

Three levels, the same on every node.

| Level | Can |
| --- | --- |
| Read | Open, download, and receive changes |
| Write | Also change, add, comment, move, and delete to the trash. Push to a repository. |
| Admin | Also decide who has access, change the folder's settings, and delete for good |

```text
nbk share /projects/api    sam     --as write
nbk share /projects/launch claude  --as read                      # a calendar
nbk share /support         lee     --as write --until friday      # an inbox
nbk share /legal           claude  --as read  --only-this-folder
```

- Sharing a folder shares everything inside it.
- Only an Admin can add people. With Read or Write you cannot invite anyone, including an avatar.
- Sharing something deeper can give a person more access there, never less.
- To hide a folder from people who can see its parent, an Admin limits it to its own list. They see it greyed out, which is [how Google does it](https://support.google.com/drive/answer/14254362?hl=en&co=GENIE.Platform%3DDesktop). Admins from above keep access, so a folder cannot be lost.
- Two extra choices on any share: **only this folder**, which leaves subfolders closed, and **until**, which ends it by itself.
- There are no "deny" rules, because working out why someone cannot see a file should take one look.

The fine print, which is code in [`access.rs`](../crates/nbk-core/src/access.rs). Its test compares it with a second, plainer version of the same rules, on every mix of three nodes above each other:

- "Only this folder" opens the folder and the files straight in it. It passes nothing on to the folders in it.
- A limited folder lets in Admins from above and nobody else from above. Someone's personal folder lets in nobody from above at all.
- An avatar is always Admin of its own folder, whoever is behind it.
- A share that ends is simply over at that moment. Nothing has to run for it.
- What a folder gives is worked out once and kept, for each avatar. It says how long each level lasts and not what applies now, so time passing never makes it wrong.

Two more rules belong to the tree:

- Asking for a path that leads through a folder you cannot see says "no access", whether or not there is something. Otherwise the answer would tell.
- Only someone with Admin on the folder above can set a quota, so nobody lifts their own.

Search results are filtered by access before they are counted. A count is a leak, and so is the order they come in. [Search](#search) says how.

### One gate for everything

[`nbk-tree`](../crates/nbk-tree/src/tree.rs) does the operations. Every one passes the same gate first, which goes by the list of operations and the level each one needs. So an operation that is added to the list is checked from the start. A test tries all of them as people with every level, and fails if one has no row in its table.

- **Moving gives nobody more.** What you have comes from the folders above, and in your own folder that is Admin. So with Write you can move something to where you have as much or less, and not carry it home. An Admin of it can. The same goes for putting something back somewhere else, and for undo. Taking back your own move always works, as long as nothing in it was closed to you since, and nothing was taken from you on the way up.
- **Moving something limited**, or a folder with something limited in it, needs Admin of that. Admins from above can open what is limited, so it would open to other people.
- **Deleting for good** needs Admin of everything inside, not only of the folder.
- **What is closed says one thing:** no access, this needs Read. Not what else it would have taken, and not that it is in the trash.
- **Taking access away** waits for whatever is being saved, and nothing is saved after it. An upload or an action that was on its way is looked at again right before it is saved, and refused. So is a runner that works for somebody.
- **A blob** in the input of an action has to be one you uploaded, or a file you can open. Knowing the hash of a file is not having it. A driver gets only the blobs of its own node.
- **Nobody can be locked out.** The last person who is Admin of everything cannot step down, and neither can the last one of an avatar that nobody signs in to. Only avatars that a person signs in to count, because no other could let anybody in again.
- **Acting as somebody** gives what they have, and not both. It is checked again at every call, so it ends when your own rights do. Meanwhile you cannot connect anything to their avatar, and what you look at does not count as seen by them.
- **Being Admin of somebody's folder is not being them.** Where a person signs in, only they connect something. Where nobody does, the Admins of the folder look after the avatar, and what one of them connected stops when they are not its Admin any more.
- **No connection makes another one.** Connecting something, letting it back in, giving a key more, inviting a person and moving a way in all need somebody who [showed a moment ago](#signing-in) that it is them. An AI and a key never can. So whoever stole a key is out once it is cut off.
- **A key can have less than its avatar:** some folders, or only Read. It hears of what is in those folders and of nothing else. With only Read it changes nothing at all, also not what is its avatar's own: it does not vote, draft, or mark anything as read. MCP has no limits. For an AI that should have less, there is another avatar.
- **Making an avatar** is for anybody. It has nothing but its own folder, and whoever made it looks after it. What is in it counts for the room of whoever made it, until a person signs in to it.
- **Inviting** a person to an avatar takes managing avatars, and Admin of whatever that was given already, and of its folder if there is anything in it. Whoever has the link can come in as it. Turning it off ends the invitation.
- **Watching** is checked for each thing that happens, at that moment. If something moves where you cannot follow, you hear that it is gone, and not its new name. If you were away, you hear it without a name, because it may have gone before your time.
- **Moving does not bring the past along.** The history, the activity list and older versions start for you where it came from a folder you can open.
- **What was taken out of a record stays out.** A message, an event or a row as it was is only for whoever wrote it that way and for whoever changed it from that. Nobody else gets it, also no Admin. An Admin can take the change back, and then everybody sees that. The versions of a file are for everybody who can open it.
- **A size** that counts something closed to you is left out. What a folder takes up counts only what you can open all of.
- **What was remembered** about a folder is forgotten before whoever changed access hears that it is done.

### Trash and undo

- **The trash.** Something in it stays a node in its place, and gives up its name. People who may change it can look at it and put it back. For everybody else it is gone. Deleting for good needs Admin, and only works on what is in the trash.
- **Taking something back** looks at each part by itself: every field of a record, the contents, the place, what each person was given. If somebody changed that part afterwards, it stays the way they left it and is listed. Half an undo is never saved, because it would leave something nobody ever wrote.
- **What counts is the change, not the name on it.** An AI that works as you has your name on what it does. You can still take back only what the AI did. If you went on with something it made, that stays.
- **What reached outside** stays. A mail that was sent cannot be unsent, so its record is not put back either.
- **Undoing an undo** puts everything back. It is a change like any other. If it touched many things, it was saved in many parts, and all of them belong to the one request that was sent. So if the program ends in between and the request is sent again, the rest is done and nothing is done twice.
- Undo needs what the change itself needed. That is kept with the change, so a driver cannot forget it. Taking back a share takes Admin, and so does what a driver lets only an Admin do, such as protecting a branch. A quota takes Admin of the folder above, and your own vote only Read.
- Undo lists what it left alone. About places you cannot open, it only lists what you did yourself.
- In a node with a folder of its own, the driver takes a change back in the folder too. If somebody pushes at the same moment, undo looks again, so that the push stays.

### Telling people, and asking for access

- **Who is told** is decided when the change is saved, and saved with it. The driver says "everyone", "whoever is here", "the Admins" or one person. The core leaves out the avatar that did it, also if an AI worked as it, those who cannot open the node, those who silenced it, and anybody the driver says does not want it.
- **Silencing** works on any node and everything in it: everything, only what is for me in person, or nothing. Quiet hours go by the clock of the device that would make the noise.
- **An invitation** can reach somebody who cannot open the node. They get the sentence and the file in it, and not even the name of the node.
- **Asking for access** answers the same whether or not there is something. The Admins get one notice for each person who asks, however often. An AI that runs into something closed asks by itself, if it has the avatar for itself. Where a person signs in as well, it does not ask in their name. It is told that it could, and to ask them first.

### What points at something

- `backlinks` gives every link, every field that holds a node, every text that mentions it, and every comment. Only from places you can open, and what is personal only to whoever it belongs to.
- Asked about a node, it leaves out what points there from inside that node. Asked about one record in it, only refs to exactly that record count.
- Links and fields are known the moment they are saved. Refs in a text are found when the search index reads it.

### Runners

- A runner runs by the clock, soon after its node changed, all the time, or at a moment somebody asked for. One runner of a node never runs twice at once, and what is asked for during a run leads to another.
- A run is nobody, or the person who asked for it, with what they can open by then. If they cannot open the node any more, nothing runs. If they asked through an AI, it runs through that, with what the AI may do, and not after it was cut off.
- If the program dies during a run, it is done again, and saving the same thing twice changes nothing.
- A runner that fails is tried again after 2, 4, 8 seconds and so on, up to an hour. After three times in a row the node says that it is stuck, and why.
- What a runner changed is no reason for itself to run again.
- A runner never saves over what somebody changed while it ran. It is asked again.
- In a node with a folder of its own, runners take turns with everybody else, unless they only read the folder and say so.
- In the trash, runners rest.

### Nodes that act for somebody

An automation adds a row in one place because a mail arrived in another. It has no access of its own. Somebody turns it on, and from then on it acts for them. The code is [`errands.rs`](../crates/nbk-tree/src/errands.rs), and it knows nothing about steps or conditions.

- **It never has more than they have.** It has Write at most, and only in the places it names. Everything else is closed to it, also if they can open it. They are looked up at every step, so it ends when their access does, when their avatar is turned off, and [with the way in](#ways-in) they turned it on through: when the AI is cut off, or the person signs in to another avatar. Nothing it does decides who has access, is about an avatar, or deletes for good.
- **They turn on what they have seen.** Whoever does says which revision that was. If anybody changed what it goes by since, they are told and look again. What it writes down about its own work does not count.
- **It does exactly what they turned on.** What it goes by is compared at every step, and once more right before anything is saved. If anybody changed a word of it, with an action, on a device or with undo, it does nothing until somebody turns it on again. That goes by the revision, so changing it back does not help. And a run that began before it was turned on again does nothing more, because it may have read what was there in between. Then it has what that person has. So changing an automation gives nobody what its owner has.
- **Set off by hand,** it also does no more than each of those who had a hand in that, also with what it leaves for later. Whoever acted as one of them counts too. Nobody gets an answer that was for somebody else who pressed.
- **It follows only links that it was given.** Whoever may only read something can still put a link to it where an automation works.
- **The trash ends it.** Whoever takes it out again does not turn it on.
- **Undo never turns one on.** Who stands behind it is not in the history. It is kept beside the tree, and goes with the node. Taking back that somebody turned it on turns it off, for good: whoever wants it on says so again. If one person turns it on and another turns it off or takes that back in the same moment, the later of the two counts.
- **Another avatar** can be chosen in place of oneself, by whoever looks after it and for as long as they do. That is for an automation that should outlive its owner.
- Nobody can turn one on while they act as somebody else, and one cannot turn on another.
- History says "Dana, through Mail to bugs". Whoever sees that it did something sees its name, like that of a script with a key. What it does was not Dana, so Dana is told.
- **Circles.** Every change says how many of these are behind it, also one that waited, and nothing starts from its own changes. The core stops after 16. A driver should stop much sooner and say so.
- What happened before somebody turned it on is none of its business, and neither is what is personal, or what was in a folder they could not open back then.

### Comments

People can write about any node, a record in it, words in a text, or something a driver lists, such as a line of a file in a repository. Whoever can open a node can read what is said about it. Writing needs Write.

- They are records in the node they are about, of types that belong to the core. So undo, history, totals and moving work without anything extra. Drivers cannot see them.
- **A comment stays with its words.** Nothing is written when a text changes. The version it was written about is kept anyway, so the two are compared when somebody looks: first by lines, then by words. What was corrected or added inside the words does not matter, and a paragraph that was moved is found again. If less than a third of the words is left, the answer says that they are gone. If somebody puts them back, the comment is back too.
- Of something a driver lists there is no older version here. So about 1,000 letters around the words are kept with the comment, and compared in the same way.
- **Mentioning somebody** tells them, if they can open the node. If they cannot, they hear nothing, and whoever wrote it sees their names. What was said is not kept in the notice. It is looked up when somebody looks, so it is gone from there once it was removed, or once they cannot open the node any more.
- Everybody who said something in a conversation hears of more, and whoever made the file or the record hears of a new one. Many answers are one notice.
- Only the writer changes what they said. An Admin can remove it. Undo follows the same rule, and does not remove a conversation in which others have answered.

### A link for anybody

An Admin can make a link to one file or folder. Whoever has it looks and downloads in a browser, without an avatar. It can have an end. There is no password on it: the key in the address is long and random, and node.black has no passwords anywhere.

- **A link shows what is there now.** Earlier versions stay closed, because what somebody took out may be the reason why.
- **It shows no more than somebody would see who was given Read there.** A folder in it with a list of its own stays closed, also if whoever made the link can open it, and is not even listed. Its name gets the same answer as one that never was, a list is filled up so that a gap says nothing, and there is no number that counts changes. Neither are names of people told: a stranger learns nobody's name, not what is above, and not whose server this is.
- **What it leads to is the top** for whoever has it: `/` is the folder, and `/plan.md` a file in it. So the web app opens it like any other tree, and no real path is ever told. Its page is `/open/link_…`, and something in it is `/open/link_…/at/plan.md`. A driver says with `opened` in its `web/index.ts` how a kind looks there.
- **It does not follow into a limited folder.** If what it shows is moved into one, or the folder it is in is limited later, the link stops. Nobody decided that strangers are on that list. Whoever makes one for something inside a limited folder means it.
- **It lives on the avatar of whoever made it**, as a connection like a key or a phone. So it is on their list, and ends when the avatar is turned off or is not an Admin there any more.
- **Every Admin of the place sees it** where access is shown, with who made it and when it was last used, and can end it. Somebody who is Admin of one thing in a folder also sees a link to the whole folder, and not what that folder is called. So a link without a name of its own is only "A link".
- With the key of a link the core only does `get`, `list` and `read`, and only for files and folders. No driver is asked about anything in there, because it would take the stranger for whoever made the link. So a calendar or a channel shows nothing, and neither does a record in one. Whatever is added to the list of operations later refuses such a key by itself.
- **A driver can open single actions to strangers,** as a form does for filling it in. That counts only if the link leads to that very node. The driver is asked by nobody, and such an action can reply, and add one type of record. It takes no user, no node and no file from here. In the history it is "Somebody with a link". How much one address can send in an hour is limited.
- **An AI can make one where its avatar can,** because it can do what the avatar can. The link ends with the AI or the script that made it: when that is cut off, replaced, or moved to another avatar. Otherwise whoever had taken it over could go on looking.
- Such a key opens nothing but `/open/link_…`. The core refuses it everywhere else, so no door has to think of it. One that ended, was taken back or never was one all look the same.

### When a driver does something wrong

It is asked on the thread of the one call it is for. If it panics, that call fails. If it takes too long, the call fails and whatever it returns later is not saved. Everything it returns is checked before anything is saved: the types of all fields, blobs that nobody stored, refs that are none, sentences without their values, and changes to what others see by somebody who only has Read.

If two people change the same node at once, the second one is worked out again from what the first one left. After the first try they take turns, so nobody waits forever.

### Signing in

There are no passwords. Somebody comes in with a passkey, with the code of an authenticator app, with one of the codes they kept, or because they say yes on a phone they are signed in on. Whoever is in becomes a **connection**: a browser, a device, a key for a script or an AI. They are all on the page of the avatar, and each can be cut off, which counts from the next request on.

- **The first start.** The terminal prints a link and a code. Whoever has it names the organization and themselves, and right after that adds a passkey or an authenticator app. Until then every start prints a new code, and nobody gets further than the first page without it.
- **Passkeys** are enough by themselves, and nobody types a name. There can be as many as somebody has browsers and devices, and each opens one avatar only. A passkey remembers the ID of a way in and not of an avatar, so it still works after that way in was moved to another one. It belongs to the name of the server and needs `https`, so there are none at an address made of numbers. On `localhost` they work.
- **An authenticator app** shows six digits that are new every half a minute. An avatar has one. It works everywhere, also where passkeys do. The clock of the phone may be half a minute off. A code works once, also after a restart.
- **Codes to keep.** Ten, shown once, right after somebody came for the first time. Each lets them in once. They are kept as hashes.
- **An invitation** is a link that works once. For somebody who was here before, only an Admin of the whole organization can make one, and that person hears of it. It ends when whoever made it is removed, turned off, leaves their avatar or does not manage avatars any more, because they still have the link.
- **Whoever runs the server** can let anybody back in with `nbk serve --let-in dana`. They can read everything on it anyway. If nobody who is Admin of everything can sign in, `nbk serve` prints such a link by itself.
- A browser gets its key in a cookie that no page can read. A request with a cookie has to come from a page of ours, or it is refused. Apps and scripts send a key instead.
- Before anybody signs in, `GET /auth/about` says that this is node.black, which versions of our own language it understands, and how to sign in: `{ "node_black": { "speaks": 2, "since": 2 }, "ways": ["passkey", "authenticator", "code", "phone"] }`. It has `"new": true` as long as nobody has come. An app sees from that whether it or the server is too old. The numbers go up only when something breaks for the other side. It never says whose server it is.

**An SSH key is a connection too.** You add the public half to your avatar with `add_ssh_key`. It gets a name, a level and folders like a key for a script, and can be cut off the same way. So a build server can have a key that only reads one repository. A key is on one account, because it says who somebody is. The name before the `@` does not matter.

- The public half is no secret. It never lets anybody in by itself, only the proof that somebody has the other half.
- There is no shell, no files and no forwarding. A command is the name of a protocol and the path of a node: `git clone ssh://git@example.org:4722/team/code`.
- Something you cannot open and something that is not there give the same answer.
- The server makes its own key the first time. It shows the fingerprint at every start, and to everybody who is signed in, where they copy the address: `me` has it as well. So whoever connects for the first time can compare.
- It is one more door to the same rooms. A push over SSH and one over HTTPS go through the same checks, and what somebody may do is asked again right before a branch moves. Whoever is cut off in the middle of a push changes nothing.
- Such a key is never a way in for an AI. That is MCP.
- **Strangers get little.** Somebody who has not signed in gets 30 seconds and may send 64 KB. They count in the same crowd as everybody on the web, with 10 from one network. SSH has two threads of its own, so whatever happens there does not slow down anything else. Whoever is signed in and runs nothing for ten minutes is let go.
- Only current algorithms: ML-KEM or X25519 to agree on a key, Ed25519 for the server, AES or ChaCha20, and no SHA-1.

**The device beside you.** A browser that is not signed in shows a picture. Somebody scans it with a phone they are signed in on, or types the short code under it, and sees there what is asking and from where. If they say yes, the browser is in.

- The picture only has the code in it, and whoever sees it can do no more than say yes or no for their own avatar. The browser that asked has a secret that nobody else has, and only with that does a yes become a sign-in. So a stolen picture opens nothing.
- It lasts five minutes, the first answer counts, and it works once.
- Yes needs somebody who showed who they are in the last ten minutes. If that phone is cut off before the browser hears the answer, nobody is let in.
- An app uses the same way to get to a passkey. It opens the browser of the device with that code, and goes on when somebody has said yes there.
- `nbk login` opens the browser at `/auth/app` instead, somebody says yes there, and `nbk` gets a code that works once and for a minute. It trades the code for its key at `/auth/app_key` and has to know a secret for that which it never sent through the browser. `nbk login --phone` shows the picture in the terminal, for a computer without a browser.

**Showing that it is still you.** Changing how you sign in, letting anything or anybody in to an avatar, moving a way in, and opening the network around the server need a passkey or a code from the last ten minutes. A script or an AI can never do it. So a stolen key does not become a stolen avatar. A driver can ask for the same with a time of its own, up to an hour: [`cx.proved`](DRIVERS.md#what-some-kinds-need).

**The last way in stays.** Nobody can remove the last passkey or app one by one, because codes run out. Taking the whole way in off an avatar is something else, and says so. And the last Admin of the organization who can sign in can neither be removed nor lose that.

**Guessing leads nowhere, and nobody can be locked out by it.** Three of a million codes count at any moment. After ten wrong ones, one code is not enough any more: it takes two in a row, this one and the next, which nobody guesses. The count is on the avatar and on disk, so many computers together get those ten tries, and a restart does not give them new ones. The owner types a second code, or uses a browser they signed in with before, which has a count of its own. A right code starts the count again. Beside that, tries get slow for each network, half a minute at most.

A wrong name, a wrong code and an avatar that is turned off all get the same answer after the same time.

### Ways in

An avatar has at most two, and at most one of each kind.

| | A person | MCP |
| --- | --- | --- |
| Who comes in | Somebody who signs in | An AI app |
| It is | Any number of passkeys, one authenticator app, and the codes they kept | One key |
| It can do | What the avatar can | The same, and also what only an Admin can |
| History says | "Dana" | "Dana" |
| To get one | An invitation | [The page that lets a program in](#how-an-ai-program-gets-its-key), or a key made on the page of the avatar |

**Access belongs to the avatar and not to the way in.** So an AI beside a person can do everything they can. For an AI that should have less, make another avatar, which starts with nothing except its own folder, and share folders with it.

Two things are left that an AI cannot do: what takes a passkey or a code, and acting as somebody else, because a person has to be named for that. Everything else it can, also make a [link for anybody](#a-link-for-anybody) or join a call. What an AI looks at beside a person does not count as seen by them, so a notice is still new.

**Somebody looks after an avatar that no person signs in to.** Those are the Admins of its folder, beginning with whoever made it. They connect an AI to it, and so can see what it sees. The sharing dialog names them.

**When a person comes, it is theirs alone.** Nobody else can open its folder or anything in it any more, and everything that was connected to it is cut off, links for anybody as well. Otherwise whoever made the avatar, or was there before, could have left a way in for themselves. The person can let back in what they want, and then answers for it.

It is the same for avatars that this one looks after. What the last person connected to those ends when another one comes, because they still have the keys. If the same person comes back, it goes on.

**Taking a way in off** ends it for good, or moves it to another avatar that you look after and that has none of that kind.

- What it opened before is closed at once: every browser, app, open line and half-sent request.
- An AI keeps its key and is the other avatar from the next request on. It can reach nothing of the one before.
- A person keeps their passkeys, their app and their codes. They sign in again, and are the other avatar. They look after the one they left, and what is connected there goes on for as long as they do. Others who were Admin of its folder keep what is in there and do not look after it, because it was never theirs. If they go to one that they looked after already, what they shared and connected there stays, and only others who looked after it are out.
- A second AI does not come in beside the first. Whoever connects one is told that the one before stops.
- Whoever is the last Admin of everything who can sign in cannot take themselves off.

**What goes on without somebody ends with their way in.** A job on a computer, a terminal, an automation, a message for later: each remembers the way in that it was asked for through, and looks every time whether that is still there. "Sam" alone would not do, because somebody else can be Sam by now.

- For an AI or a script that is its connection. For a person it is what they sign in with, so another browser of theirs changes nothing.
- When Dana does something as Sam, both count: Sam's way in, and that Dana still runs the organization and comes in the same way.
- An automation that stopped like that goes on if the same person comes back to the same avatar. A job does not, because it was ended.
- For changes in the history only the time is known. So whatever a person did before somebody else came to that avatar was not that one. The code is [`later.rs`](../crates/nbk-tree/src/later.rs).
- What somebody chose for themselves, such as colors, pins and the keys for [encrypted vaults](VAULT.md), is gone when another person signs in to the avatar.

**Keys** are for scripts, Git and calendar apps. There can be many, and each can have only some folders or only Read. They are no way in for an AI, and do not open `/mcp`. History says "Sam, through backup script".

### How an AI program gets its key

It is told the address, `https://your-server/mcp`, and nothing else. The server answers that it needs a key and where to get one, and the program opens your browser. This is OAuth 2.1, as the MCP standard asks for it.

- The page says what wants in and where the answer goes. Anybody can call their program "Claude". Nobody can make up `claude.ai`, so that is what the page shows, or that it is a program on your own computer.
- You pick the avatar that it becomes, from those that are you or that you look after, or make a new one right there. The program has no say in that.
- Yes needs a passkey or a code from the last ten minutes. The program then has a minute to fetch its key. A key that nobody fetched, or that the wrong program asked for, is cut off again.
- A program says who it is with a page of its own on the web. The server fetches that page only once you are signed in, only over HTTPS, and never from an address inside your network. Older programs register here first. The server keeps nothing for that: what they said is their ID.
- A program that cannot open a browser uses a key made on the page of the avatar.

### No "are you sure"

Sharing is the decision. After that, anything the level allows runs without asking.

When an AI reaches something it cannot open, the call returns "no access" and it carries on with other work. The folder's Admins get one "Claude wants access to Legal" notice with the usual sharing choices, the same as when a person asks. Ten blocked calls to the same folder are one notice.

Mistakes are cheap to reverse instead. Every version of a file is kept, deleted things go to the trash, and "undo everything Claude did since 2pm" is one button. If someone else has changed a file since, undo leaves that file alone and lists it.

One attack remains. A file from someone else can contain text aimed at your AI, telling it to copy things around. Narrow access is the main defense: an avatar of its own that has only the folders it needs.

## Storage

### One central database, and small ones for what is inside

| Where | Holds | If it is lost |
| --- | --- | --- |
| **Central**, `org.db` | Users, every node in the tree, access, the list of changes that sync reads, storage totals | Restore from backup. This is the important one. |
| **Node files**, `nodes/….db` | What is inside one node: a calendar's events, an inbox's messages, a repository's pull requests | Restore from backup |
| **Blobs** | File contents and attachments | Restore from backup |
| **Logs**, `logs/2026-12.db` | Activity and access, one file per month | Restore from backup |
| **Search**, `search.db` | Scraped text, and embeddings later | Rebuild it from the others |

All of these are SQLite except the blobs.

**What goes where.** If a person put it somewhere in the tree, it is in the central database: a folder, a file, a calendar. If it lives inside one of those, it is in that node's file: an event, an email. So the central database stays small, and an inbox with 200,000 messages is one row in it.

**Why one central file.** Opening the tree, checking access, moving a folder and finding every calendar you can see are each one question to one file, and a move is saved in one step. Draft 4 split the tree into many files. Measured side by side, reading was about as fast either way, and the split only made moves and searches across folders harder.

**Why not only one.** SQLite allows [one writer at a time](https://www.sqlite.org/whentouse.html). A large import into the central file would hold everybody up.

| Measured with the real store, 2 million nodes | Typical | Slowest 1% |
| --- | --- | --- |
| One flush of a file, without the store | 5 to 38 ms | 27 to 95 ms |
| List a folder of 100 files | 0.7 to 1.0 ms | 78 to 214 ms |
| Find a file by its path, three names deep | 0.02 ms | 0.1 to 2 ms |
| The total of everything, for a quota | under 0.01 ms | 0.01 ms |
| Open a calendar and read a week | 1.2 to 1.9 ms | 93 to 145 ms |
| The same when it is open already | 0.03 ms | 7 to 9 ms |
| Rename a folder | 5 to 12 ms | 41 to 107 ms |
| The same while 200,000 messages are imported | 7 to 13 ms | 58 to 65 ms |
| Move an event | 11 to 26 ms | 61 to 161 ms |
| The same during that import | 16 to 30 ms | 95 to 123 ms |

| How much gets done | |
| --- | --- |
| Import 200,000 messages, 500 in a save | 54 to 77 seconds |
| Save events in one calendar, one person | 44 to 59 a second |
| The same, 64 people at once | 1,400 to 1,580 a second |
| Change the settings of 64 folders, 64 people at once | 1,870 to 2,520 a second |
| Make files with IDs that sort by time, many at once | 3,990 to 4,730 a second |
| The same with random IDs | 950 to 1,530 a second |

These are three rounds on an M4 Max on 24 December 2026, with a load between 160 and 270 from other work. The laptop never got quiet, so read them as what a very busy computer does, and compare them only with each other. At a quieter moment one flush took about 4 ms. To measure again: `cargo run --release -p nbk-store --example measure -- <folder>`.

- **An import holds nobody up.** That was the reason for node files, and it holds: a small change takes little longer than without one. In an earlier throwaway test it went from 0.02 ms to between 1.4 and 3.7 ms when the messages were in the central file.
- **Nearly all of a save is waiting for the disk.** That test did not wait, so its numbers were far lower. A change in the tree waits for one flush, and one inside a node for two.
- **The central file is bigger than that test said:** 956 MB and not 161 MB, about 480 bytes for each node. A quarter of that is the nodes themselves. The rest is the list of changes, the versions of contents, what each node uses, and the indexes to find things by.

**Keeping them in step.** SQLite [cannot save to two files in one step](https://www.sqlite.org/lang_attach.html) and survive a crash in the mode we use. So a change inside a node is saved to its file together with a note saying "tell the central database". The note is delivered straight after, and again at the next start if the program died in between. Notes are numbered, so delivering one twice does nothing. The central database has its own notes, for lines on their way to the logs.

| Step of a save inside a node | If the program dies right after it |
| --- | --- |
| 1. The central database marks the node's file, before its first change since the store opened | Nothing happened. The mark is cleared at the next start. |
| 2. The change, its history, the totals and the note go into the node's file, in one write | The change is safe. At the next start every marked file is asked for its notes. |
| 3. The central database takes in the note: new revision, list of changes, totals, line for the logs | The note is delivered again and skipped |
| 4. Whoever made the change is told | |

Making a node with its own file goes mark, file, node. Removing one goes node and mark together, then the file. The mark says which of the two it was. If the node was removed, its file has to go. If it was only being made, the file goes as long as nothing was saved in it since. Nothing else ever removes a file.

**What you see after saving.** A save returns after step 3, so whoever saves and then lists the folder sees the change. If step 3 fails, for example because the disk is full, the change is still safe in its file. The save counts and says so, and the folder catches up with the next change that works.

**Two revisions.** One number cannot be kept in two files. So a node with its own file has one revision for its place in the tree and one for what is inside.

**Stale and repeated saves.** A save says which revision it was based on, and is refused with the current one if that is not it. A long import may ask for less: refuse only if a record it touches has changed. Otherwise everybody else in that inbox would be refused until it is done. A repeated request ID gives the first answer again, also if what it did is in its own way by now, such as a name that is taken by what it made. Both are checked inside the write that saves.

**Records in any node.** A node gets its own file with the first record in it. So a picture can have comments, and a file nobody commented on costs nothing extra. Contents and records are kept in different files, so one save changes one or the other.

**Telling people, and running later.** A change can carry notices for people and times at which a runner should run again. They are saved with it and travel in the same note, so neither can get lost. The core says who gets a notice, because that depends on access. A notice that happens again before it was seen counts up and stays one. A runner stays due until its work is saved. What it is asked for once it was told that it is due is kept as well, because it may have looked already.

**Names and the trash.** Two names in one place cannot differ only by letter case or by how an accent is written, because some computers take those for the same file. The check happens in the write that gives the name. Something in the trash keeps its place and frees its name, so taking it out again can fail if the name is in use.

**Several changes in one step.** Edits of several nodes can be made together, all or none. A new avatar is its node, what the core knows about it, and its first share in one step.

**What came before.** Each change keeps the values it replaced and nothing more. Following those back from a record gives every earlier state and the revision that set each field, which is what undo, history and merging need. The list of changes says which request made each one, so whoever made it can take it back. A change that is only about one person's own records, such as how far they have read, says so and does not count as a change for others. It also says how it can be taken back: automatically, by the driver, or not at all, like a mail that was sent. Every version of a file's contents is kept.

**Totals.** Every record counts the full size of its own blobs, even if another record has the same one. What only older versions still have is counted once, on its own line. It is what clearing the history would free.

Each node also has the total of everything below it. A change adds its difference to every node above, in the same write. So checking a quota is reading one number, and moving a folder takes its whole total along.

**What points at what.** Fields that hold a node, and links, are followed by the store. The core adds refs it finds in text. So a node can always say what points at it, before somebody deletes it.

**Logs.** A line for the activity list is written with the change it describes, into the central database, and moves on to the file of its month in groups. It is removed here only once it is safe there. Reading the list takes the last lines along first, so nothing is ever missing from it. Each line remembers every folder it was in at the time. So a folder can be asked what happened in it, and moving something later does not show its past to the Admins of its new folder. The month is that of the line's own time, in UTC. If the file of one month is damaged, its new lines wait in the central database, and other months are written and shown as usual.

The access log is not that safe. Who opened what is kept in memory and written down every minute or so, and what was not written yet is lost if the program dies. Opening something is not a change, and waiting for the disk each time would make reading slow.

**Caching.** Access answers are kept in memory per folder and dropped when access changes above it. That matters: finding every calendar one person can see among 2,000 took 120 ms with no cache. Node files stay open while they are in use and close when idle. Every device has its own small database of what it holds.

**Saving safely.** Forcing each change to disk by itself would allow about 230 changes a second at best on that laptop. So changes that arrive together share one trip to the disk, and none is confirmed before that trip is done.

Whoever wants to save joins a queue for that file. If nobody is saving, they take the whole queue, save it as one group and tell the others. While they wait for the disk, the next group forms. The busier it gets, the more changes share a flush. Each change in a group can still be refused by itself. What SQLite needs for that is kept in memory and not in a file, which made creating many nodes at once 5 to 7 times faster.

**Filling a new store.** An import into an empty organization has thousands of changes that nobody relies on before the last one. If it is interrupted, it is thrown away and done again. So a store that never existed before can be filled without a single flush in between, and flushed as a whole at the end. Until then there is a mark in its folder, and no store with that mark can be opened. The mark is on disk before anything else is, and goes after everything else is. A store that is in use, or was, cannot be filled this way, and one that a program left half filled cannot be finished by another.

**What an error means.** If a disk error comes back, the change was not confirmed. It is almost certainly not saved, but it can still turn up if the very last flush failed and the program then died, because the change was already in SQLite's log. This is why a save has a request ID. Sending it again is safe either way.

**When the disk goes away.** A cable is pulled, or somebody ejects the wrong disk. The files that were open are then of no use any more, also once the disk is back. SQLite says that a database is damaged, or gives other errors that would send somebody looking in the wrong place. So after an error from the disk, the store really writes something to the one file it has open from start to end. If that fails, or that file is not at its place any more, the disk is gone. Everybody who asks hears "the disk of this server is not answering", which devices take as a reason to try again later and not to remove anything. The log says it once. Nothing that runs by itself tries anything until the disk is back. Then `nbk serve` starts itself again, because only that opens the files anew.

SQLite usually keeps the index of its log in a file that is mapped into memory. Touching that after the disk is gone makes the system end the program, with no word to anybody. So the store, the search index and the log of who used which program are opened [for one program alone](https://www.sqlite.org/vfs.html#standard_unix_vfses), which keeps that index in ordinary memory. Only one program may have them open anyway. This also means that nobody can look into them with `sqlite3` while the server runs.

SQLite knows a file by the number of its disk and its own number on it. Everything in one program that has the same numbers shares one index of the log. On macOS a disk that comes back can have the same number, and so can the next disk that is put in. So as long as anything from before is open, SQLite reads the file with an index that may be wrong by now, because another computer can have used the disk in the meantime. We tried it: the old server said that a page did not exist, and it did. That is why [a store that lost its disk](../crates/nbk-store/src/db/ours.rs) opens no database any more, and the search reads none. It asks the file with the lock, which has been open from the start and never answers again once its disk was gone. A server that starts after a power cut remembers nothing, so none of this concerns it.

**What about PGlite and Postgres?** PGlite allows one connection and would mean running WebAssembly inside a Rust server, so it is out. Postgres could replace the central file if we ever run [several servers](LATER.md#more-than-one-server). The core talks to storage through one Rust interface, which leaves that open.

Each file records its version and upgrades when it is next opened. Everything is copied to a backup volume as it changes, node files before the central file, so a restored central database never mentions something that was not saved.

### Blobs

A blob is a file's contents or an attachment, stored once under the SHA-256 of its bytes. It is streamed in and out in small parts.

Storing one takes four steps, in this order: write it to a file with a temporary name, flush that file, give it its real name, flush the folder. Only then may a database mention it. So a file with a blob's name always has the right bytes, and a half-written one is thrown away when the store next opens.

**Sealed on disk.** Every new organization has a key from its first start, and no file is on disk without it. A blob is encrypted in pieces of 64 KB, so a video can be read from the middle: at most two pieces too many are opened. Each piece knows its number and whether it is the last, and at the end is the hash of the whole. So a piece that was changed, moved, left out or taken from another file gives an error, wherever somebody starts to read. The name of the file is the hash, encrypted, because the hash alone says whether somebody has a file that is known elsewhere. Whoever finds the disk sees how many files there are and how long each is.

What it costs is under [Speed](SPEED.md#files-on-disk). This is XChaCha20-Poly1305 the way [STREAM](https://eprint.iacr.org/2015/189) does it, and AES-KW ([RFC 3394](https://www.rfc-editor.org/rfc/rfc3394)) for the names, both from the RustCrypto project and with keys made from the one of the organization.

A damaged blob gives an error, and storing the same bytes again repairs it.

**Cleaning up.** Blobs that no version of any node mentions are removed, at most once a day. A blob that was just stored is held until the change that mentions it is saved and the central database knows, so cleaning up can run while everybody works. It removes nothing if it cannot be certain: if a node file is damaged or is not in the tree, or if [an older central database was put back](#putting-back-an-older-copy).

**Contents that are somewhere else.** A file in a [folder on another server](ELSEWHERE.md) has contents, and they are not here. Its version says so. It counts for nothing in the totals, cleaning up does not keep anything for it, and a backup does not miss it. If nobody has read those bytes, nobody knows their hash, and the version has a mark in its place, which no real blob can have. Where the bytes of a version are can change without the node getting a new revision, because for whoever looks at it nothing did.

### Putting back an older copy

A backup of everything at once needs nothing special. These are for when one file was damaged and only that one is put back. Everything around it is newer then, and the store must neither lose what is there nor get stuck.

| Put back | What the store does |
| --- | --- |
| An older node file | It counts on from the revision the central database knows. What was saved in it since the backup is gone. |
| An older central database, next to newer node files | It takes over from each file how things are now: the revision, what it uses and every blob. That happens when the file is opened, and for all files before anything is cleaned up. |
| A node file from another day, while everything else goes on | Nothing has to look wrong: both can be at the same revision. So before cleaning up, the store looks up every blob that any node file mentions, and does not trust the numbers. |
| An older central database, next to blobs and nodes it never heard of | They stay, and nothing is cleaned up until somebody says that they may go |
| Nothing, and the central database is missing or empty | It does not open. Starting over would take everything there is for unused. |

To notice an older central database, the store keeps the number of its last change in a small file called `reached`, written every minute or so. If the database is ever behind that, it is an older copy. New changes, notices and wakes then get numbers well past the old ones, so whoever syncs does not take them for changes they have seen.

What the central database alone had is lost with it: the tree as it was, access, contents saved since, notices, and when runners wanted to run again. So this is no replacement for good backups of `org.db`.

### Backup and restore

`nbk backup add <place>` makes a copy of everything every hour from then on, while the server runs and people work. The place is a folder, such as one on another disk or a mounted share, or a [bucket or another server](#a-backup-in-another-house). Settings can do the same. `nbk restore <place>` makes the organization again on an empty machine, to any state the backup keeps.

**One moment, without stopping anybody.** Several files cannot be read at the same moment. So `org.db` is read first, in one read transaction, and the node files after it. A node file may then be newer. That is fine as long as it has every note since, and [notes](#one-central-database-and-small-ones-for-what-is-inside) are how the store catches up anyway. So while a backup is made, node files keep the notes that were heard, files of deleted nodes stay until later, and no blobs are cleaned up. The folder of a repository is kept still while it is read, one at a time.

Still does not mean that nobody pushes, because Git does not wait for us. A push adds its commits first and moves the branch last. So whoever reads the branches first and the commits last finds every commit a branch leads to. The driver says [which names come last](../crates/nbk-driver/src/manifest.rs), and that counts in every folder below as well: everybody's unfinished work is a repository of its own inside the shared one.

Databases are read page by page through SQLite and never as files. Some pages are only in the log, and [closing a file drops the locks](https://www.sqlite.org/howtocorrupt.html#_posix_advisory_locks_canceled_by_a_separate_thread_doing_close_) this program has on it.

**Only what is new.** Everything is cut into pieces: 16 KB of a database, a whole blob, or 1 MB of a longer one. A piece is named by what is in it, so it is there once however many states have it. Many pieces go into one file of about 8 MB. A state lists its pieces and is written last. If the program dies before that, there are pieces nobody needs, and the next backup uses them.

**Which states stay.** The last one of each of the last 24 hours, 31 days and 13 months that have one. It counts hours that have a state and not how long ago they were, so a clock that was wrong once removes nothing.

**The key.** Everything in a backup is encrypted, also the names of the pieces. Whoever finds it sees how much there is and when it was made. The key is the one of the [organization](#encryption). It is never in the backup. `nbk key` shows it as 14 groups of four letters and digits to write down, and the last four tell whether it was typed right. Until somebody says `nbk key --saved`, every command about backups says that the key is only on this computer.

| If this happens | Then |
| --- | --- |
| The program dies or the disk is pulled out while a backup is made | Every state from before is as good as it was |
| The disk with the backup is away for a moment, and back before the backup ends | That backup fails and is made again five minutes later. What could not be written there is never taken for something that is gone here. |
| The disk with the organization goes away while a backup is made | There is no new state. Otherwise it would say that everything is damaged. |
| It dies while restoring | What is there cannot be opened, and has to be removed before the next try |
| A part of the backup is damaged | What was in it is copied again with the next backup, as far as the organization still has it. `nbk backup check --all` reads every byte to find that. |
| It is damaged, and the organization is gone | Everything else is restored. A damaged database comes from the nearest state that has it whole. It says what is lost, by name. |
| Something was lost before the backup was made | The state remembers that, and both `nbk backup check` and `nbk restore` say it. After restoring, everything that the organization mentions is looked for once more, and what is not there is listed by name, whatever the reason. |
| A calendar is damaged in the organization | The backup keeps the good one from before, and everybody who runs the organization gets a notice |
| The backup does not work for an hour | They get one notice, and no other until it has worked again |

**After restoring.** What happened since that state is gone. Somebody whose access was taken away since has it again, an automation that was turned off since is on again, and a mail that was sent since may be sent once more. New changes get numbers that no device has seen, so devices notice and start over.

### A backup in another house

A backup in the same house does not survive a fire. So a place can also be a bucket on anything that speaks S3, or a folder on another server over SFTP. Everything above holds there too. [`nbk-offsite`](../crates/nbk-offsite/src/lib.rs) signs in with the clients that [connected folders](ELSEWHERE.md) use.

A place has an address in one line, which can be written down beside the key:

| Address | Is |
| --- | --- |
| `s3://s3.eu-central-1.amazonaws.com/harbor/backup` | A bucket, and a folder in it |
| `s3+http://192.168.1.10:9000/harbor` | The same without TLS. Only in a private network |
| `sftp://sam@nas.home:2222/srv/backup` | A folder on another server, from its top |
| `sftp://sam@nas.home/~/backup` | The same in the folder of `sam` |

**What a folder relies on, and what stands for it there.**

| In a folder | In a bucket | Over SFTP |
| --- | --- | --- |
| A file is written beside its place, flushed, and gets its name in one step | There is no rename. A `PUT` is all of the file or nothing, and its hash is signed, so the server refuses what changed on the way | The same as in a folder: written in `new/`, flushed with `fsync@openssh.com` if the server knows it, compared by length, renamed |
| When writing returns, it is on the disk | When the server says 200, it is kept | When the rename is answered. A server without that flush can lose the last seconds if its power fails. The next backup sees by the length that a pack is cut off, and copies it again |
| A list shows what is there | A list may be an old one | A list shows what is there |
| Nobody else writes `backup.json` | It is written only if there is none (`If-None-Match`), and then read again. Where the server knows no conditions, we look first | A rename never replaces a file |
| A read ends where the file ends | A line that breaks looks the same, so the length is compared with what the server said | The same |

Every file has a name that nothing else ever gets, and none is ever changed. So whatever got no answer is simply asked again, up to five times over half a minute, and nobody has to know whether the first time had worked. If the server has not answered at all, the whole backup is tried again five minutes later.

**An old list** can leave out a file that was just written, or show one that was just removed. Three rules make that harmless:

- Nothing counts as gone because a list leaves it out. What we wrote is asked for by its name, and only a clear no counts.
- A file on the list that is not there was removed. It is not damaged, and nobody is told.
- What nothing needs any more is only noted at first, on our side. From then on no new state relies on it. A day later, if still no state needs it, it is removed. So a state that a list left out never loses anything.

**What a provider has to promise:**

1. A `PUT` that was answered with 200 is kept, all of it. One that was not may be there as a whole, and never in part.
2. Asking for a file by its name right after that finds it.
3. A list is never older than a day.
4. Nothing is removed or changed by itself. **No rule that deletes old files**, or moves them to an archive that takes hours to read from. A state from today needs packs from the first day.

[Amazon promises more than this](https://docs.aws.amazon.com/AmazonS3/latest/userguide/Welcome.html#ConsistencyModel), also for lists. Everybody else has to be asked. `If-None-Match` is not needed, and [Garage does not have it](https://garagehq.deuxfleurs.fr/documentation/reference-manual/known-issues/).

**A slow line keeps nobody from working,** and no other backup from being made: folders and other servers have a thread each. Four packs are sent at the same time, while the next ones are filled. The folder of a repository is kept still while it is read, and nobody can push then, so what does not fit in memory waits on the disk of the server, up to 1 GB and encrypted. Reading back asks for whole packs and not for each piece.

**The password for the place** is sealed with [the key](#encryption) in `backup/places.json` and is in no backup. It is typed where nobody sees it, or read from a file, and is refused in an address. It only goes to the server it was given for, never in the open, and over SFTP only if the server shows the same key as the first time. No answer, error or log has it.

A server that somebody chose for the backups may be in a private network without being on the list of [other servers](#other-servers). Choosing it asks for the same proof as that list. Drivers cannot use it.

**Restoring comes before there is any server,** so nothing on the old one can help. Three things are needed, and they belong together on paper or in a password manager, somewhere else than the server:

1. The key of the organization, from `nbk key`.
2. The address of the backup, with the access key. `nbk key` and `nbk backup list` show the whole command.
3. The password or secret key. If it is lost, whoever has the account at the provider can make a new one. Nothing in the backup depends on it.

Then `nbk restore <address>` asks for the key and the password. `nbk backup check <address>` also works on a computer without the organization.

**If somebody steals the key of the bucket,** they see how many files there are, how large they are and when each was made. Names, contents and which files belong together are encrypted, and the key for that is not in the bucket. They could still delete everything. Against that, use a key that can write and not delete:

| Where | How |
| --- | --- |
| Amazon | Turn on versioning for the bucket. Give the key only `s3:ListBucket` on the bucket, and `s3:GetObject` and `s3:PutObject` on what is in it |
| Backblaze B2 | An application key for this one bucket with `listFiles`, `readFiles` and `writeFiles`, and without `deleteFiles`. [It can hide files, and not erase them](https://www.backblaze.com/docs/cloud-storage-s3-compatible-app-keys), so do not let a lifecycle rule remove hidden ones soon |
| Garage | Not possible. It has no versions, and no right to write without deleting. Use a second place |
| SFTP | Snapshots on that server, made by somebody else than the user who signs in |

Versioning is not optional at Amazon. Whoever may write can also write over a file, and only the older version brings it back. With such a key, removing old states does not work, and that is no error: they stay, the bucket only grows, and Settings says so. To make room, remove old states now and then with another key: `nbk backup add` with that one, `nbk backup now`, and the first one again.

```json
{ "Version": "2012-10-17", "Statement": [
  { "Effect": "Allow", "Action": "s3:ListBucket", "Resource": "arn:aws:s3:::harbor" },
  { "Effect": "Allow", "Action": ["s3:GetObject", "s3:PutObject"], "Resource": "arn:aws:s3:::harbor/*" }
] }
```

**How long it takes.** 2.07 GB of films, photos, notes and code that do not get smaller, on a busy Mac with sixteen cores, with a server for S3 on the same computer. So this is what the program itself takes, and over the internet the line decides.

| What | Took | Questions to the bucket |
| --- | --- | --- |
| The first backup | 16 s, 126 MB a second. To a folder it is 19 s | 259 |
| The one after it, when nothing had changed | 0.06 s | 4 |
| One after an hour of work, 4.4 MB | 0.13 s | 6 |
| Opened on another computer, with 50 ms for each answer | 3.8 s | 249 |
| All of it restored from there | 46 s, 45 MB a second | 575 |

`cargo test -p nbk-offsite --release --test offsite -- --ignored --nocapture large` measures it again.

WebDAV and FTP are not offered. Neither can say that a file is safely kept, and FTP cannot say how much of one arrived.

### Folders and secrets

A node that syncs in its own way, such as a repository, gets a real folder. The store makes it, measures it and removes it with the node. It does not promise that what other programs write there survives losing power. That is up to them.

Passwords and keys for other services are encrypted one by one before they reach the database, with XChaCha20-Poly1305 and [the key](#encryption). A sealed secret only opens in the node it belongs to. History says that one changed and never what it was. **A backup must leave the key file out,** and somebody has to keep a copy of it elsewhere. Without it the secrets are gone, and the store says so and does not make a new key quietly.

### Other servers

A mail server, a calendar somebody follows, a picture in a mail: every connection to somewhere else goes through [`nbk-reach`](../crates/nbk-reach/src/lib.rs).

**Where it may go.** A name is looked up once, each address is checked, and the connection goes to one that was checked. So a name cannot lead somewhere else a moment later.

| Who chose the address | Public internet | Private network, or this computer |
| --- | --- | --- |
| A stranger, such as in a mail | Yes, with a limit of bytes and time | Never |
| Somebody with Admin on the node | Yes, encrypted | Only a server that is on the list |
| Another server that sends us on | Checked again each time | Never from the internet into a private network |

The list belongs to the organization. Only an Admin of all of it can change it, and adding a server needs somebody who showed a moment ago that it is them, because it decides what everybody's drivers can reach around the server. An entry is a name or an address, with a port if only one service is meant.

Private means everything that is not certainly public: this computer, also under its public address, networks at home, what a cloud tells its own machines, and every range that is kept for something else.

**Where a secret may go.** A password belongs to the servers it was tried with while somebody typed it. After that it goes nowhere else. Somebody with Write can use the inbox, and cannot point it at a server of theirs to get the password. If it was not tried right away, it belongs to the first server it goes to. An address that is secret itself, such as a private calendar's, says by itself where it belongs.

It goes out only once the connection is encrypted, or if it stays in a private network that was allowed. If a server repeats a password in its answer, the driver reads `(hidden)`. It must not be the stand-in: people may read that text, and whoever knows a stand-in could write it in a mail and have it filled in.

**Proof instead of a secret.** Some protocols never send the secret and want something signed with it. The core signs, with the same rule: only for a server that the secret belongs to, because whoever has the signature can use it there. The driver gets the signature and not the secret.

**Over SSH.** The core signs in, with a password or a private key, and the driver gets one channel, such as the one for SFTP. The server shows its key first. It is kept from the first time on, and with another one nothing secret is sent. That first time, nobody checks it, as with every program that uses SSH, unless somebody typed the key they expect.

**Who is there.** Certificates are checked against the authorities the computer trusts. For a mail server at home with a certificate of its own, add its authority to the computer. There is no switch to look away.

One kind of connection believes everybody: `Tls::Open`, for mail to the server of a stranger. Few of those can prove who they are, and it would go out in the open otherwise. No secret goes out on it, encrypted or not.

### Doors without an avatar

A name server and a mail server answer people who have no avatar. They get into the tree through [`strangers.rs`](../crates/nbk-tree/src/strangers.rs) and [`post.rs`](../crates/nbk-tree/src/post.rs) and nowhere else. There they can read the types of record they ask for by name, ask whose an address is, and leave something for a node whose kind takes that. The driver of that node decides what becomes of it, as nobody. Nothing else can be read or changed from there, and a quota counts for them too.

### What is proven and what is trusted

Killing a program does not imitate losing power, because the operating system still finishes its writes. So these are separate claims.

| Claim | How we know |
| --- | --- |
| Killing the program loses no confirmed change and leaves no half of one | Proven. A test starts a real process and kills it at every step, and at random moments with several writers. |
| Dying again while picking up the pieces is safe too | Proven, for each different way that can go |
| After a crash, sending the last request again ends in the same files as if nothing had happened, byte for byte | Proven at every step |
| That test would notice a loss | Proven. It is run on eight stores with a flaw, such as counting a repeated note twice or cleaning up a blob that is held, and catches each one. |
| Everything storage can do gives what a model of it in memory gives, however often the program dies | Proven with random stories, each of which can be told again by its number. A few run with every check. Thousands were told on Linux before this was merged. |
| The tests would notice other flaws too | Somebody who did not write the store put in 18 new ones. The tests from before missed 12. Eleven of those are caught now. The last one, a key for secrets that is not flushed, is still noticed by none. |
| A thousand saves at once, with no file left to open, lose nothing that was confirmed | Proven with a limit of 256 |
| What comes back from a backup is what was there | Proven by reading everything on both sides: every node, record, version, history, secret, notice and file, compared by hash. Also for a backup made while four writers were at work and nodes came and went, and with the real program killed in the middle of either. |
| Every backup of a busy organization is whole | Proven with all of the demo while people write, upload, push, throw away, delete for good and take back. Each state is restored onto an empty place. Every database is checked, all contents are read, Git checks every repository, and everything that was confirmed before the backup is there. With real Git also while three people push to the shared repository and to their own unfinished work. |
| A backup that is cut off costs nothing | Proven at every single step it asks of the disk, with the step done and not done |
| A damaged backup gives back the rest and says what is lost | Proven with every file of it missing, cut short, changed and empty |
| An older store is brought up to date, also if it dies halfway. A newer one is refused and not changed. | Proven for the central database, node files and logs |
| An organization from before is encrypted without losing a file, also if it dies on the way | Proven at every step of the store, for losing power on a stand-in disk, and with a real server that was killed up to 40 times in the middle while somebody wrote and read |
| A changed, cut, moved or exchanged piece of an encrypted file is noticed, wherever reading starts | Proven with damage in each part of the file |
| Secrets are in no file in the open | Proven by searching every file, with the store open and closed |
| Every line reaches the logs once, in the right month | Proven at every step, across the end of a year |
| Cleaning up never takes a blob that is needed | Proven while several writers store, mention and let go of the same few blobs |
| Putting back an older copy of one file loses nothing that is still there | Proven for each row of [that table](#putting-back-an-older-copy), and at random with copies from several days in any mix. Somebody who did not write the store found where it was not so. |
| A disk that is taken away confirms nothing, and nothing looks deleted | Proven on macOS with a small disk that is detached by force under an open store, and under a server. Every read gives what it gave before or an error about the disk. Once the disk is back and the store is opened again, all of it is there. |
| A full disk confirms nothing and breaks nothing. Once there is room, the same request works. | Proven twice. Every step that can fail is made to fail, and everything after it, until somebody makes room. And the same story is told on small disks that really are full, with 0 to 720 KB to spare. The second part ran on macOS only. |
| Thousands of node files work in a program that may have 256 files open | Proven with 2,000 |
| A store that is being filled is refused or whole, wherever the program is killed | Proven, at every step of finishing it and at some before. That it is flushed before its mark goes is proven for the order of our own steps. |
| Every connection to a store that is in use asks SQLite for a full flush | Proven. The settings are read back from each connection the store opens. |
| A blob that was confirmed survives losing power, and none ever has the wrong bytes | Proven for the order of our own steps, on a stand-in disk that keeps or loses each unflushed name in every mix, and cuts short or blanks unflushed bytes. Leaving out any one of the flushes is caught. |
| The folder is flushed before the first change to a new file | Proven for the order of our own steps |
| The whole store survives losing power | Proven as far as a program can. It runs on a small disk that is really one file, and copies of that file are taken while several writers are at work. What the system had not handed to the disk is not in them. A store that never flushes comes back damaged. Only on macOS. |
| SQLite flushes when it is told to, and its log survives losing power | Trusted. [Write-ahead log](https://www.sqlite.org/wal.html), [settings](https://www.sqlite.org/pragma.html#pragma_fullfsync), [how SQLite tests this](https://www.sqlite.org/testing.html) |
| The disk really saves what it is asked to flush | Trusted. No program can check this. |

On macOS an ordinary flush stops at the disk's own cache. SQLite has two settings for a full one, and we use both. Reading its source showed a gap: it flushes the folder of a new log only the ordinary way. Without the folder the file's name could be lost, so we flush the folder ourselves before the first change.

### Volumes

A volume is where bytes live: a disk, or a bucket on any S3-compatible service or Google Cloud Storage. The organization has a default volume, and any folder can override it for everything below. "Everything goes to the bucket, `/legal` stays on the NAS" is one setting on one folder.

| Layout | On disk | Good for |
| --- | --- | --- |
| Packed | Chunks named by SHA-256, deduplicated, encrypted | Buckets, large history |
| Plain | Real folders, real filenames, `.ics` and `.eml` files, bare Git repositories | A NAS, a home server, leaving |

In plain layout, an edit made directly on the disk is a real edit. The server takes the disk as correct, records the change as made by "filesystem", keeps the previous version and syncs the new one everywhere else.

`nbk export <path> <folder>` turns any folder, or everything somebody can open, into the plain layout at any time. An event becomes an `.ics`, a mail an `.eml`, a repository a bare one, and whatever has no format of its own is in a JSON file with every field. It asks the server as the person who runs it, so nobody gets out what they cannot open. `export.json` says what each file was, and its real name if a disk could not hold that. It is how we prove nobody is locked in, so it runs in CI.

### Encryption

**In short.** The contents of every file are encrypted on the disk of the server, with a key that each organization has. Names, messages, calendars, tables, repositories and the text that search keeps are not. For those, encrypt the whole disk with the operating system: FileVault, BitLocker or LUKS. An Admin reads the same under Settings, Backups.

**One key.** Every organization has one, 32 random bytes in a file that only its owner can read. It is made when the organization is, or when one from before is first opened, and never again. If it is missing or another one is there, the organization does not open and says so. Files, secrets, uploads and backups are encrypted with keys made from it.

**If the key is lost,** nobody can read the files or a backup again. We cannot help, because we never had it. So whoever runs the server should do this once, on the first day:

1. `nbk key` shows it as 14 groups of four letters and digits. Write it down, or put it in a password manager. Not beside a backup, because whoever has both can read everything.
2. `nbk key --saved` says that it is done. Until then every start of the server, every command about backups and the Settings of the organization say that the key is only on this computer.

No backup has the key in it. `nbk restore` asks for it. If only the file with the key is gone, `nbk key --put-back` takes it from paper.

**Where the key is, and what that is worth.** It is in the folder of the organization, as `key`, next to what it opens.

| Somebody has | The key is next to the data | The key is on another disk |
| --- | --- | --- |
| A backup, or a copy of `blobs` that went to a cloud | Cannot read the files | Cannot read the files |
| The disk with the organization, stolen or thrown away | Has the key as well, and can read everything | Cannot read the files. Can read what the table below says is open |
| The whole computer, with every disk | Can read everything | Can read everything |
| The running server | Can read everything | Can read everything |

`nbk key --move-to <file>` moves it to another disk, such as a USB stick that is pulled out once the server runs. The server then only starts while that disk is there. The old file is removed last, so stopping halfway leaves one copy too many and never one too few. What was removed from an SSD can leave a trace that no program can wipe for certain.

**What is encrypted on disk, and what is not:**

| Place | Encrypted | What it is, and why |
| --- | --- | --- |
| `blobs` | Yes | The contents of every file and all its versions, photos, films, attachments, and mail as it arrived. How is under [Blobs](#blobs). Whoever has the disk sees how many there are and how long each is. |
| `uploads` | Yes | Large files on their way in. A note beside each says who sends it and what it will be called, and that is open. It goes when the upload is done, or after a week. |
| Passwords for other services, everything in a [vault](VAULT.md) | Yes | One by one, inside the databases |
| Backups | Yes | Everything in them, names too |
| `org.db` | **No** | The name of every folder and file, people, who can open what, notices, history. Also the secret of each authenticator app that somebody signs in with. |
| `nodes/*.db` | **No** | What is inside things: messages, events, the sender and subject of mail, rows of tables, answers to forms |
| `logs/*.db` | **No** | Who did and opened what, and when |
| `search.db` | **No** | The text of everything that has any: documents, notes, PDFs, mail, messages. Files are encrypted in `blobs`, and their words can be read here. It can be removed at any time and is made again. |
| `folders` | **No** | Git repositories, as Git keeps them, because Git reads them itself |
| `texts` | **No** | What people are typing in a shared text, for the seconds until it is saved |
| `jobs`, `programs.db` | **No** | What jobs were given, what they printed and what they left, and which program was used when |
| `imports`, and copies for `ffmpeg` and Git in the system's folder for temporary files | **No** | Other programs read these as files. Only the account that the server runs as can open them. The copy of an import has no name and is gone when it ends. The films go when the server ends. If it was killed, they stay until the system tidies up. |
| Small pictures and previews | | Never on the disk of the server. It makes them in memory each time. |
| Devices that sync | **No** | Real files, for the programs on that computer |

So somebody with the disk and without the key can read what everything is called, who wrote what to whom, the calendars and tables, the code, and the words of documents. They cannot open a photo, a film, a recording, or any file as it was.

The databases stay open because SQLite does not encrypt. [SQLCipher](https://www.zetetic.net/sqlcipher/) does, as a changed SQLite with OpenSSL. That is a change to every database, to how a backup reads them, and to how fast they are, and it was not done here. It is the next step if the disk of the server cannot be encrypted as a whole.

**An organization from before.** The server encrypts its files by itself at the first start, one after the other, while people work. New ones are encrypted from that moment on. Each is there twice for a moment. The open one goes when the encrypted one is safely on disk and was read once more and compared. So the server can be killed anywhere and goes on at the next start. A file that is damaged stays as it is. Everybody who runs the organization gets a notice when it is done. Without a server, `nbk seal` does the same. What was open before leaves traces in the free space of the disk.

Everything in packed layout is encrypted before it reaches a volume, with keys stored apart from the data. A leaked bucket or a stolen backup is unreadable. Plain layout has real files, so its disk should be encrypted by the operating system.

The running server can read what it stores, because search, previews and Git browsing need it to. Whoever runs the server could read it as well, and we say that to every person who gets an invite. Nobody else with an account on that computer can: the program makes its folder for its owner only, and says so at the start if an older folder is open to others. [Sealed folders](LATER.md#sealed-folders) remove that for the folders that need it.

## Everything syncs

There is no special kind of synced folder. Every node works this way:

- **Open it** and it comes down to your device and stays there.
- **Change it** and the change goes back. If you are offline, it goes when you return.
- **Someone else changes it** and your copy updates.
- **Right-click it, or touch and hold,** and choose "Always sync". Everything in it comes down, including things added later, and it all works offline. This can be a folder, a calendar, an inbox or a repository.

| State | Means |
| --- | --- |
| Online | You can see it. Opening it needs a connection. |
| On this device | You used it, so there is a copy. It may be cleared to make room, longest unused first. |
| Always synced | Kept until you say otherwise |

A copy with changes the server has not confirmed is never cleared.

With Read, changes only flow to you. If you edit your copy anyway, yours is kept beside it and the original comes back.

### Three ways to sync

| Way | For | If two people change it while apart |
| --- | --- | --- |
| Files | Files, documents | Both versions are kept, side by side |
| Records | Calendars, mail, people, later tasks | Merged field by field. If both changed the same field, the later one wins and history shows both. If one removed what the other edited, the edit wins, whichever arrives first, and the device is told. |
| Its own | Repositories | The driver decides. Git has its own answer. |

A driver picks one. The core does the queueing, retrying, progress and "Always sync" for all three, so those behave the same everywhere.

Changes made offline wait. Actions do not, unless the driver says it is safe. An email can wait in the outbox. A server restart that arrives six hours late is worse than an error.

What somebody wrote offline must not end with a no. Hours later the folder may be in the trash, the name taken, or somebody else may have saved the same file. The app in a browser then puts it beside the other version, as `plan (from sam).md`, or into that person's own folder, and says where. If the server is full or broken, it stays on the device and is sent again with the next connection.

### What a device holds

A device has a small database of its own and a folder with contents, in [`crates/nbk-sync`](../crates/nbk-sync/src/lib.rs). An app talks to it in the same language as to the server, so it does not have to know which of the two answers. What is here is answered at once. What can be changed here is changed at once, and waits in a queue on disk until the server has confirmed it.

| Rule | Why |
| --- | --- |
| The list of changes says what to look at, and every answer says what a node is now | Hearing something twice, late or in another order changes nothing |
| If access may be different, everything is looked at again | Nobody tells you what you lost |
| Each change goes out with the same ID until it is confirmed | It is done once, whatever happens to the answer |
| A version says what it was made from | Nobody writes over what they have not seen |
| News comes first, then what waits here | So little as possible is sent on top of something old |
| Order is kept for one node, for one name in a folder, and around everything that moves or removes more than itself | Everything else goes side by side |
| A change the server refuses holds up what depends on it and nothing else | One stuck file does not stop the others |
| No decision depends on the time of day | People set clocks |

A device reaches its server through [`crates/nbk-remote`](../crates/nbk-remote/src/lib.rs): ordinary HTTPS, with the operations from the one list. Whatever is larger than 4 MB goes up in parts, and goes on after a cut or a restart with the part that was missing. Downloads do too. It also keeps [a connection open](../crates/nbk-remote/src/live.rs) on which the server says what changes, so a change elsewhere arrives in a moment. Where something in between does not let that through, it asks every five seconds. Only an answer in the server's own words counts as a no. A login page of a hotel, a proxy or a server that is starting means the same as no connection.

**When two sides did something different:**

| Here | Elsewhere | Then |
| --- | --- | --- |
| Changed a file | Changed it too | Both stay. Ours is called `plan (from Sam's MacBook).md`. |
| Made `plan.md` | Made `plan.md` | One file if they are the same, otherwise as above. Two folders become one. |
| Changed a file | Threw it away, or a folder around it | It comes back in a folder with the old name, as one file with everything that was written to it |
| Threw away a folder | Changed something in it, or put something in | That stays, with the folders on the way to it. The rest goes. |
| Moved something | Moved it too | The later one stays |
| Moved A into B | Moved B into A | The first one stays, and the other goes back |
| Moved something out of a folder, and threw the folder away | Closed the place it went to | It is back where it was, and that folder stays with it. The rest goes. |
| Made something in a folder | Lets us only read that folder | It stays on this device until we may write there. If something else gets its name, ours gets another one. Thrown away, it is in the list of notes, because there is no trash it could be in. |
| Changed a file with Read | | Ours goes beside it and stays on this device until we may write there |
| Changed something that is closed to others | Changed it too, threw it away, or lets us only read it | Theirs stays. Ours stays on this device, in the list of notes. A copy next to it would be open to everybody who can open the folder. |
| Changed something | Took our access away | The device lets go of everything, also of the contents on its disk, and keeps what we had not sent in the list of notes |

Throwing away a folder nobody opened on that device means everything in it, seen or not. It is in the trash either way.

**When nobody is signed in,** because the key does not work any more, nothing is shown, asked or sent. Everything stays on the disk, also what was not sent, and is back once the same person signs in. If it is somebody else, the folder stays closed to them, so every person needs one of their own on a device.

**When somebody cut the device off,** or turned the avatar off, it also removes every copy of what the server has: contents, records and names, also from the inside of its files. What was never sent stays, with the names of the folders it is in, and is not shown. If the same person is let in again, it goes out, and everything else is looked at from the start. If the device was not running at that moment, all this happens the next time it asks.

**When the server was put back from a backup,** it has forgotten what happened since, and devices may be the only ones who know. With every answer about changes the server sends a mark for the last one, made with a key of its own, and a name for its latest start. A device sends the mark back with the next question. If the server has another change under that number, or none, all of what the device was told is in doubt. If only the start is a new one, that goes for what came in after the last question. Nothing about a node is sent until the device has asked for it again.

| The device has | The server has now | Then |
| --- | --- | --- |
| A folder, a file or a calendar | Nothing | The device makes it again, with the same ID, so links to it work. If another device was faster, it goes on with that one. |
| Other contents | Its own | Both stay. Ours is called `plan (before the restore).md`, and there is one, however many devices have it. |
| A record | Nothing | It goes back in, unless somebody touched it since |
| A record | A different one, or somebody removed it | The server's stays. Ours is in the list of notes. |
| Something that waits to go out | Any of these | It goes out after that, on top of what is there. It changes only what somebody here changed. |
| A folder that was thrown away, with something in it that cannot go out yet | It is still there | The folder waits as well, so that nothing goes along that was moved out of it first, or that somebody else wrote |
| Something only we have, in a folder | Somebody threw the folder away | Files come back in a folder with the old name. Records are in the list of notes. |
| Something that was closed to others, or that we could only read | Nothing | It stays on the device, in the list of notes. Nobody gets to see something because of a backup. |

A folder that is made again becomes one with a folder of the same name that is there, as always. Then it is open to whoever can open that one. Names, places and who may open what are as the backup has them. What no device kept is gone, and so are older versions that were only in the history.

**Who lost access since the backup.** The server has forgotten that as well, so they are in again. That is for whoever restores it to look at, and `nbk restore` says so. What the devices bring back must not make it worse: Lee was taken out of a folder, Sam wrote something in it, and Lee must not find that there now. So with each answer about changes the server says whether somebody else may have lost access to something this person can open: a share that was taken back, a folder that was limited, something that was moved where fewer people get in, an account that was turned off, a link that was ended. It tells them nothing that they could not see under Sharing. A device remembers the last such change. After the server was put back it asks whether the server still knows that one.

| The server | Then |
| --- | --- |
| Still knows it | Nobody lost access since the backup, as far as this device was told. Everything goes back by itself. |
| Does not know it | All that is from before stays on the device, in its place and as it was, with the reason. It goes when somebody says so: "Put it back" in the tray, or `nbk sync --give-back`. |

What somebody writes after that goes out as always, unless it is on top of something that waits. A device that never heard that somebody lost access, because it was offline until after the server was put back, cannot know it.

What a device holds is in a folder that only its owner can open.

Contents that only this device has are never cleared to make room: what waits to go out, with the files that a record or an action in it mentions, what an app handed over a moment ago, and what a note keeps. Everything else goes when nothing mentions it any more.

People see what happened in a list of notes: both versions were kept, something was not thrown away, a change was refused and why, work that has no place any more.

**What is proven.** A test plays two people with three devices and a server: edits on every side, moves, removing, lost connections before and after the server did something, half a download, devices killed at any step, clocks that jump, access that changes. At the end everything has to be the same everywhere, and every version anybody saved has to be somewhere a person would find it. The same test is run on copies of the engine with one flaw each, such as sending without saying what a version was made from, and has to notice every one.

The same test puts the server back from a backup, again and again, also from the same one twice, with one that goes on counting and one that gives out the same numbers again. Then nothing that any device or the backup has may be lost, nothing may be there twice, and everything has to end up the same everywhere. While access changes as well, a referee in the made-up server notes who could read each text before, and nobody else may ever be able to read it after. With the real server and `nbk sync`, a test does what somebody would do: two computers, a backup, more work on both, a restore onto an empty disk at the same address, and one of the computers killed on the way.

A program that is killed is not a computer that loses power. What somebody wrote here is flushed before the app hears that it was saved. That SQLite and the disk keep what they are told to flush is trusted, as [on the server](#what-is-proven-and-what-is-trusted).

### On your computer

The desktop app lives in the menu bar or system tray, because syncing has to continue with every window closed. The tray shows what is moving, what is stuck and what needs a decision, and can pause everything. Its window is the same web app. It is built with Tauri, which is Rust and has a tray. [APPS.md](APPS.md#on-the-desktop) has what works.

It puts the whole tree in Finder, with contents arriving as you open things. Each kind has its form on disk, so an inbox is a folder of `.eml` files and a calendar is a folder of `.ics` files, and other programs can open them.

It also works from the other end. Right-click any folder you already have and choose "Sync with node.black". It stays exactly where it is as ordinary files, always synced, and appears in the tree where you put it. Share it, and it does what Resilio Sync does.

Computers holding the same data pass files [directly to each other](#straight-from-the-next-desk) when they can, and use the server when they cannot. The server always gets a complete copy.

### Straight from the next desk

Somebody puts a film of 20 GB in a synced folder. It goes up to the server once. Everybody else in the room gets it from the computers next to them, at the speed of the room. If nobody in the room has it yet, one of them gets it from the server, and the others follow that one while it arrives.

This is [`nbk-near`](../crates/nbk-near/src/lib.rs) on the server and [`nbk-direct`](../crates/nbk-direct/src/lib.rs) on a computer. What is taken in is checked in [`near`](../crates/nbk-sync/src/near.rs) of `nbk-sync`.

| Rule | Why |
| --- | --- |
| The server says what is in a file, who may have it, and the hash of every piece of 4 MB. Computers only pass bytes. | Another computer is not to be trusted. One that lies costs a piece, and is left alone for half an hour. |
| Each computer tells the server twice a minute which private networks it is in, and with which key | They find each other without calling out into the network. In a café, strangers would hear that. |
| Somebody only hears of computers that may read the very same file | Being asked for a file says that it is there |
| For each file and each pair of computers there is a permit. The one that gives asks the server five times a second whether it still counts. A yes is good for 0.9 seconds, from when the server looked. | Whoever loses access gets nothing more a moment later, also in the middle of a film. It is the same if the connection to the server breaks, or a computer slept in between. |
| The two speak [Noise](https://noiseprotocol.org/noise.html), as a computer does with its server. The keys are made anew at every start, and only the server hands them around. | Others in the Wi-Fi see that something goes from here to there, and how much |
| A wrong permit, no access and "I do not have it" sound the same, and the server is asked before the disk is looked at | A hash, or a permit that somebody found, opens nothing and tells nothing |
| Everybody only waits for those who began before them. From anybody else, only a complete file counts. | Otherwise two could wait for each other for ever |
| Whoever gives nothing right now is asked first | With ten computers, each gets it from the one before, and nobody has to send it ten times |
| It listens in private networks alone, not in a VPN and not between containers, and only while the server says that another computer is there | By yourself, nothing is open |
| Who does not answer within a second or so, or is slower than half of what the server does, is left alone for five minutes. So is one that waits for the rest itself and gives next to nothing for half a minute. | It is never slower than without this for long |
| Files below 256 KB come from the server | [Asking around takes as long](SPEED.md#straight-from-computer-to-computer) as to send them |

What was on its way at the moment when access ended still arrives, 1 MB at most. The access log has everybody who got a file, whichever way it came.

It is on by itself. The window of the tray says what it does and where it listens, and has a switch. For `nbk sync` there is `--no-direct`, and an Admin can turn it off for everybody, under Settings of the organization or with `set_defaults` and `files/direct`. It listens on port 4746, or on any other if that is taken. Whoever has a firewall opens that one. Phones and browsers have no part in this.

**What is proven.** The plays of the engine are played in one room as well, where devices pass files to each other, some lie, some leave, and access goes in the middle. Tests with real connections try somebody with a program of their own who goes on taking after they lost access, a stranger with and without a permit that was not theirs, and computers that say nothing, lie, stall, hang up, wait for ever or crawl.

### A real folder, kept in step

This is [`folder`](../crates/nbk-sync/src/folder/mod.rs) in `nbk-sync`. What was on the disk when we last looked is written down. Whatever is different there now was done by somebody at this computer, and goes out like any other change. Whatever is different in the node was done elsewhere, and is done on the disk. So a crash at any moment is found out by looking again, and never looks like somebody deleted something.

| Rule | Why |
| --- | --- |
| What still has its name is the same thing, whatever is in it now | Most programs save by writing a new file and giving it the old name |
| What lost its place is looked for by the number of the file, and then by its contents | A move is a move, and the history stays |
| A file goes out once it was quiet for a moment, and only if it was the same before and after reading it | Nobody gets half of a save |
| Something that is missing has to stay away for a moment before it counts as removed | Some programs move the old file away before they write the new one |
| A new version is written next to its place, checked, and changes places with the old one in one step | A file in the folder is always whole, also when the disk is full |
| What is replaced or removed is looked at once more when it is out of the way. If somebody changed it, it goes back. | People save at every moment there is |
| If ten or more files and half of the folder are gone at once, it stops and asks | It can be a mistake, a virus or a broken disk |
| If the folder is not there, or another one is in its place, nothing is done on either side | A disk that was taken out leaves an empty folder on some systems |
| Links are not followed, Git repositories are left to Git, and a name that would not work elsewhere stays here and says why | Each would break something |

A name that this system does not allow, such as `aux.txt` on Windows, gets one that looks alike and keeps its own everywhere else. If something that is not kept in step has the place a file should have, the file goes beside it.

**One folder in another.** Your own folder can be always synced and stand in `~/node.black`, and `Documents/Photos` can be synced as well and be in your own folder in the tree. Then it stays in Documents, and is left out of the other one, so nothing is on this computer twice. Once it is not synced by itself any more, it is in the other one like everything else.

**A folder can go again.** Putting it away sends what was changed first, and then takes every file from the disk that the server has just as it is there. The rest stays, and people hear how many. The same happens to a folder that the app made when access is taken away or the device is cut off. A folder that somebody had before is made of their own files, and stays as it is.

**What is proven.** Two people work in two real folders and in the apps at the same time, with connections that break, devices that are killed, clocks that jump and access that changes. They save the way real programs do, also in the middle of what the device is doing. At the end every byte on both disks has to be what the server has, and every version anybody saved has to be somewhere. Each rule above also has a test of its own, and most of them a flaw that the test has to notice.

**Without an app,** `nbk` does it from a terminal, on a server at home or a computer without a screen:

```text
nbk sync ~/Work /work          both ways, until Ctrl-C
nbk sync ~/Work /work --once   until both sides are the same
nbk sync ~/Work /work --forget not any more, and both sides stay as they are
```

If there is no such folder on the server, it is made. Several computers that do this at the same moment share one. It uses the key that `nbk login` got, like every other command. For each folder there is one of these, and each keeps what it knows for itself, so several can run at once. If the server is not there, it goes on with what it knows, and sends the rest later. If the key is cut off, it stops, and the folder stays as it is.

### In a browser and on a phone

The screens are React and Vite everywhere. In a browser that is the web app. On phones and the desktop, the same screens run inside small apps built with Tauri, one for everything and one per job, with our Rust and SQLite in each. [APPS.md](APPS.md) says how, and what was tried.

The web app keeps what you use in the browser's own storage, and that storage is not ours to promise. Safari [deletes it after 7 days](https://webkit.org/tracking-prevention/) without a visit, unless the site was added to the home screen. So "Always sync" appears in the desktop app and in the installed web app, and an ordinary browser tab does not offer it.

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

Our own tests: kill the program at every step of a transfer, cut the network, fill the disk, delete everything on one computer, rename files that differ only by letter case, change a file while it is being read, and compare every byte at the end.

### Repositories sync as checkouts

Copying a `.git` folder between computers can corrupt it, and Git's own documentation [warns against it](https://git-scm.com/docs/gitfaq). File sync sees thousands of separate files, while Git needs them to change together. So the repository driver uses its own way, which is Git:

- **Browsing** a repository in the tree works like any folder.
- **"Always sync"** makes a normal checkout in an ordinary folder. Every Git tool and editor works.
- **History** arrives by itself. New branches and commits are fetched in the background with Git's own transfer.
- **Shared branches** change only when you push. Nothing half finished reaches other people.
- **Unfinished work** follows you. Edits you have not committed, and commits you have not pushed, are saved privately to the server as you go. Your other computer shows "3 changed files on the laptop, 10 minutes ago" with a button to continue there. *The saving is there. The button is not.*
- **Ignored files stay put.** Build output and files such as `.env` never leave the computer.

**Where a checkout is.** In a folder that is kept in step, a repository is a checkout in its place and under its name. If either changes, on the server or by hand on the disk, the other side follows. The device decides that, and when there is something to do: when the repository is different, when the connection is back, and about once a minute. It never looks into a checkout and removes nothing in it. That is Git's part, in [`nbk-checkout`](../crates/nbk-checkout/src/lib.rs), which runs the Git that is on the computer.

**What happens in one by itself:**

| | When | And never |
| --- | --- | --- |
| The branch you are on moves to where the server has it | It is behind, has no commit of its own, no file is changed, and nothing is going on, such as a merge | When any of that is not so. Then you bring the two together, as always. |
| What you did not push goes to the server, for you alone | There is a commit or a file that the server does not have | Your index, your branches and your files stay as they are. Of more than 200 MB, nothing is sent. |
| Your own `git push` finds the key | You are in a checkout that this app made | The key is in no file. Git asks the app for it, and the app takes it from the keychain. |

Deleting a checkout is only about this computer. The repository stays for everybody, and the checkout stays away until somebody wants it here again. When a checkout has to go, because its folder is put away, access is taken or the device is cut off, it only goes if the server has everything in it. One file that Git ignores, something that was put aside, or a commit that somebody threw away and may want back is enough to keep all of it.

Unfinished work goes only between your own computers. That follows Git's rule that a working copy is not safe to share between people who do not fully trust each other.

If a folder you right-click is a repository, or has one inside it, each is recognized and synced as a repository. An existing GitHub remote is left alone.

## Two ways in

**The tree** shows everything where it lives. **An app** shows one kind of node, flat, wherever it lives.

| App | Finds | Shows |
| --- | --- | --- |
| Files | Everything | The tree |
| Code | Every repository you can see | A list of repositories |
| Calendar, later | Every calendar | One calendar with a list you can tick |
| Mail, later | Every inbox | A list of accounts |
| Chat, later | Every channel | A list of channels |

An app is a saved question plus a good way to draw the answer. It owns no data, so share a calendar in the tree and it appears in the other person's Calendar. Remove the app and nothing is lost.

- Opening a calendar from the tree opens the Calendar app. Every item in an app has "Show in tree".
- Something made inside an app goes in your own folder unless you choose another place. Move it anywhere and the app still finds it.
- An app that needs its own database table is a sign the model is missing something.

## Repositories

Packfiles never change once written, so they go on the volume. Pull requests and reviews live in the repository's node file. Branches, commits and files are virtual nodes. Editing a file in the browser makes a commit.

Everything we do with Git is one Rust module, [`drivers/repository/src/git`](../drivers/repository/src/git/mod.rs), over a bare repository in a folder. It knows nothing about nodes or access.

| Job | Done by | Why |
| --- | --- | --- |
| Names, commits, folders, file contents | [Gitoxide](https://github.com/GitoxideLabs/gitoxide/blob/main/crate-status.md), in our process | A screen reads many small things, and starting a program for each takes milliseconds |
| Clone, fetch and push | Git's own server commands | Gitoxide lists server support as not done |
| Merge, rebase, history, renames, blame, search, archives, import | `git` | People should get the answers their own Git gives |
| Changing branches and tags | `git update-ref` | It takes the same locks as a push that arrives at that moment |

`git` has to be installed, 2.41 or newer. It runs with an empty environment, none of the computer's Git settings, no network and a time limit. Nothing checks for it up front. If a call fails because Git is missing or too old, the error says which version is there and which is needed.

- **Merging needs no working folder.** Git makes the result in a folder of its own. Then it is flushed and moved in, or thrown away if it was only a try. A conflict comes back as a list of files, cut into what is settled and what someone has to choose.
- **Whether a push may change a branch** is asked once per branch, after everything has arrived, so the answer can look at the commits. If the question cannot be asked for any reason, Git refuses the push.
- **`MAIN` is not a way around `main`.** On most Macs the two are one file, so a push to one would move the other. A new branch whose name differs from an existing one only in capital letters or in how an accent is written is refused, on every system.
- **A push is confirmed when it is on disk.** The end of the answer is held back until the files and the names of the files are flushed.
- **Who may push is asked three times:** when a push begins, once everything has arrived, and right before the first branch moves. Whoever pushes decides how long it takes to arrive, and by then they may have lost access, or an Admin may have protected something.
- **A protected branch cannot be replaced.** If it only changes through a pull request, or if no commits may be taken out, it cannot be removed or renamed either. A new branch with a protected name has to start from a commit on the main branch or another protected one. So anybody can cut a release from `main`, and nobody can make one out of something that nobody has seen.
- **An approval is for what was approved.** Where new commits need a new approval, or checks have to pass, a conflict is not solved while merging. It is solved on the branch of the pull request, and looked at again.
- **A push has a limit on work.** A few hundred kilobytes can be made to keep Git busy for hours. Git gets ten minutes for what is in a push, on top of the time it takes to arrive, and half of the processor cores. Then it is stopped, with everything it started, and nothing has changed. Once it asks about the branches it is never stopped.
- **An edit from the browser** goes on top of whatever the branch has by then, unless someone changed the same file since it was opened.
- **Old commits are kept,** also when no branch leads to them. That is what makes it possible to undo a force push or a removed branch.

| 100,000 commits, 5,000 files | Typical |
| --- | --- |
| Find a branch, list a folder or open a file | 0.1 ms |
| A page of 50 commits, at the top or far down | 0.11 to 0.14 s |
| The last change of everything in a folder | 0.09 to 0.13 s |
| History of one file | 1.3 s |
| Who wrote each line of a file | 1.6 s |
| Compare with 50,000 commits ago, first 50 files | 0.4 s |
| Search the text of all files | 0.13 s |

Measured without optimizing our own code, on a Mac so busy that around 500 programs were waiting for its 16 cores. So these are close to the worst case. `tests/git/measuring.rs` measures again.

The **driver** puts such a folder in the tree. Branches and commits stay in the folder, and the records say where each branch and tag was last seen. After a push, an edit or a crash the two are compared, and what the records had not heard becomes a line in the activity list. So live updates, history and undo work for branches too. Undoing an edit moves the branch back, unless somebody has added to it since.

Below the node, `main/src/lib.rs` is a file on a branch, and a commit's ID in place of `main` is the same file as it was then. Everything a screen shows is an action that needs Read, such as `commits`, `diff`, `blame` and `search`. So the command line and an AI can ask the same questions.

An Admin can protect branches by a pattern such as `release/*`: commits cannot be taken out, the branch cannot be removed, or it changes only through a pull request. The rules hold for pushes and for every action, and can leave out certain people.

**Pull requests** are records in the node.

- They follow their branch. When somebody merges by hand and pushes the result, or a crash comes between moving the branch and writing it down, the pull request still ends up as merged.
- A protected branch can ask for a number of approvals, for certain checks and for one way of merging. An approval by someone who may only read is shown and does not count. An approval is for one target branch, and a rule can make it end with the next commit.
- Checks come from outside. A program reports `passed` or `failed` for a commit with the action `report_check`.
- Comments on lines are ordinary comments on the pull request that name a commit, a file and a line. `follow_lines` says where those lines are now, also in a file that was renamed. A suggestion is applied with one press, or several as one commit.
- Conflicts are solved in the browser, on the branch of the pull request. `conflicts` cuts each text into what is settled and what is not, a page of files at a time, and names the two commits it looked at. An answer sends them back as `seen` and `seen_into`, and is refused if either branch has moved, because it may hold whole files. For each path it says what the file becomes, or `take` with `into`, `from` or `both`. `rest` is the same for every file it does not name, so thousands of conflicts are one short answer.

**Releases** are a tag with a page and files to download. The tag of a release stays where it is. The text can start from the titles of what was merged since the last one.

**A copy at another host.** An Admin gives an address, a name and a password, and every change to branches and tags is sent there. What somebody else did over there is never overwritten. The Admins are told once, and the rest still goes. The copy is only for branches and tags, not for pull requests.

**Unfinished work** lives in a small repository of its own for each person, beside the shared one, where their devices put it. It can use the shared commits, so only what is new takes up room. It is apart because Git gives any commit to whoever knows its ID. Nobody else gets it, whatever their level.

A project is an ordinary folder that holds a repository next to its documents and files. Cloning gets the repository and nothing else.

Running CI needs somewhere to run code, and that is every [computer](COMPUTERS.md#workflows) that joined. A repository reads the workflows that were written for GitHub Actions. It can also mirror to GitHub and use the CI there.

Anyone who can clone a repository has all of it. We cannot hide one folder inside it.

## Documents

The first editor shows the finished result as you type, with no Markdown symbols in the way. It handles Markdown, RTF, plain text and code. "New document" makes a Markdown file. It edits the real file, so there is nothing to import or export.

- **The toolbar follows the file.** RTF can hold a font color and Markdown cannot, so a Markdown file does not offer one.
- **Nothing is lost quietly.** If a file contains something the editor cannot keep, it says so at the top of the page before you type. The version from before your edit is always in history.
- **Only what you touched changes.** Saving a Markdown file must not reformat the rest of it, or every edit to a README would show up as a rewrite. So the editor works on the file's own text and only draws it as a page. [Its README](../packages/editor/README.md) says how.
- **Several people in one text** see each other's cursors and words as they type. That goes for Markdown, code and plain text.

The server holds a text while somebody has it open, in [`nbk-live`](../crates/nbk-live/src/lib.rs). It puts all changes in one order, and every editor moves its own over those that came first. Nothing is kept beside the file, so an AI or a script can write it at any time, and people who have it open see the difference arrive.

- **A change is confirmed once it is on the server's disk**, in a journal. The file is saved as a whole two seconds after the last letter, and every ten while somebody goes on typing. So its history has versions that make sense, not one for each letter.
- **The history says who typed.** People who type at the same time share a version, in the name of the last one. An AI never shares one: when an AI and a person take turns, the text is saved each time it changes hands. So what an AI wrote as Sam can be taken back by itself, also if it was cut off before that was saved.
- **Without a connection** typing goes on. What was typed waits on the device and is moved over everything that happened meanwhile, however long it takes. It goes out when the app is back, also if nobody opens that page again. If the page is gone by then, the words go into that person's own folder.
- **Files that are not text**, and texts above 8 MB, follow the rule for files. When two people changed them apart, both versions are kept.

- **One message cannot be hours of work.** An editor waits for the answer to what it sent, and at most a thousand of its messages wait. If moving a change over what others did would take too long, the editor starts again from the text and sends all it has as one change.

The tests kill the server before and after every step it takes on its disk, and at random moments under four people who type. Every word is in the file once.

**Notes** are Markdown files, and [`drivers/notes`](../drivers/notes/src/lib.rs) makes every new one a note. The Notes app shows all that somebody can open, wherever they are in the tree, with the latest first.

- **The title is the name.** A new note is saved as `Winter storage.md` once somebody has written that at the top. It follows the title until a person gives the file another name.
- **Links** are made by typing `[[` and a name. If nothing is called that, a note can be made on the spot. Each note lists what links to it.
- **The journal** has one page for each day, such as `journal/2026-12-24.md`. "Write something down" adds a line to it without opening it.
- **Templates** are the notes in a folder called `templates`. `{{day}}`, `{{date}}`, `{{time}}` and `{{title}}` are filled in.
- **An AI or a script** can add a line, under a heading if it wants, tick a box, or replace some words. The rest of the file stays as it is.

**Rich text** keeps the file of the program that made it. The editor knows for each letter on the page where it is in the file, and changes only that place. What it does not know, such as the styles of Word, stays in the file.

[Word files](LATER.md#word-files) and [our own document format](LATER.md#our-own-document-format), with live embeds, come after this. What was learned about both is written down.

| Format | For now |
| --- | --- |
| Word, Excel, PowerPoint, Pages, Numbers, Keynote | Preview here, edit in their own app from the synced copy |
| Google Docs | Link it and keep editing at Google, or convert it, which we suggest. Google [exports Markdown and RTF](https://developers.google.com/workspace/drive/api/guides/ref-export-formats), up to [10 MB](https://developers.google.com/workspace/drive/api/guides/manage-downloads). |
| PDF, images, video, audio | Preview |

## Safety

Running this on a private network removes a lot of exposure, and we stop depending on other companies' incident response. It does not remove zero-days. We will write our own, and fewer people will be looking for them. One break-in would reach everything at once, so:

- The core is safe Rust, and everything that parses untrusted files runs in a separate process with limits. [FORMATS.md](FORMATS.md) says which ones, and what is still missing for a full sandbox.
- Keys live in a separate process. The web server asks it to act and never holds them.
- We do not write our own cryptography, TLS or image decoders.

## The event log

Every change records who, through what, which node and the revisions before and after. Live updates, sync, the search index, undo and the activity screen all read that log. The search index can be deleted and rebuilt at any time.

## Search

One index for everything: nodes, the records in them, and what drivers list below them. It is [`crates/nbk-search`](../crates/nbk-search/src/lib.rs), on SQLite's own text index, with no other server and no other library. It holds nothing that is not somewhere else, so it can be deleted at any time and makes itself again while people work.

### Finding things

```text
harbor plan            both words, in any order, the start of a word is enough
"harbor master"        these words after one another
-draft                 not this word
from:dana has:file     any fact a driver gave when it was scraped
kind:calendar in:projects before:2026-12-01 after:2026-11 on:yesterday
```

- **Words** are found with and without accents, `Müller` also as `mueller`. `HarborMaster_v2.md` is found by `harbor`, `master`, `harbormaster` and `md`. Japanese, Chinese and Thai have no spaces, so they are kept as pairs of characters.
- **Names while typing**, for links, the path bar and pickers, come from the same index: nodes and people, with what you used lately first. `projects/ap` is what starts with `ap` in a folder called `projects`.
- **Who** wrote something counts as a word. `sam invoice` finds an invoice that Sam sent.
- **A time or a folder alone**, such as `on:today` or `in:legal`, is everything in it. Without a word, what is closest to now comes first.
- **Mistakes** are forgiven when there are fewer than five results: a wrong, missing or swapped letter, the second half of a compound such as `plan` in `Hafenplan`, two words written as one. If there is nothing at all, one word may be missing.
- **The order** comes from where the words are, how close together, how new it is, and how often you opened it. Names count about three times as much as text. What you open is only ever used for you.
- **Long texts** are kept in sections of 32 KB. A result says how many characters into the text it is, and on which page, slide or sheet.
- **Comments** are found like everything else, by whoever can open what they are about. `is:comment` finds only those, and `kind:` leaves them out.
- **Files that are not stored one by one**, such as those of a repository, are found by their names. Their driver names them all when something moved, and only what is new or gone is written.
- **Not read yet** is said and not hidden. While something you can open still waits to be read, the answer says so, because then "nothing found" may be wrong. What you cannot open does not count, or this would tell you that something is going on there.

Nothing typed is an error. What makes no sense is looked for as text.

### Nobody learns what they cannot open

The rule is stronger than leaving out results: **an answer is the same, down to the order, as if everything you cannot open was not there.** Three things follow from it.

- Every limit is applied after access. "The newest 300" are the newest 300 that you can open. So a page is never short, and never empty with a next one behind it.
- The order never depends on how common a word is. That is how most search engines do it, and by watching the order somebody could measure what is in texts they cannot open.
- A guess for a mistyped word only counts if it leads to something you can open. Otherwise hidden words could push out the one you meant.

**And nobody finds what something used to say.** People clean up before they share: they rename a file, change a note, delete a record. Texts are read a moment after they change, or minutes after it during a large import. So everything in the index has a stamp of what it was made from. If a node has changes that were not read yet, each thing in it is compared with what is there now, and left out if it is not the same. What did not change is found as always. What did change is found again once it was read. If a driver cannot read the new text, the old one is removed all the same.

A text can have words of another record in it. In a table, the name of a status is in the text of every row that has it. So it is noted which types of record a driver looks at while it is asked for a text. When one of those changes, everything that was made with it is read again, and is not found until then.

A page says where it ended with a time and a count, and with nothing about the index.

| Claim | How we know |
| --- | --- |
| It finds exactly what a slow search without an index finds | Random trees, shares, limits, moves, trash and questions, for five avatars, every page of every answer. The slow one has access rules of its own, written down from this document. |
| Hidden things change nothing | Two organizations that differ only in what one person cannot open. Their answers and suggestions are equal letter for letter, also where limits are reached and words are guessed. |
| A change of access counts at once | The same comparison after sharing, limiting, moving and trashing, before the index did any work |
| While the index is behind, nothing hidden is shown | Random changes with the index always late, and the tree's own check switched off |
| Whatever is shown is what is there now | Random changes to names, texts and access with the index always late. Every title and piece of text in an answer is compared with the tree at that moment. An agent that attacked the first version found the gap this closes. |
| Killed at any moment, it is right afterwards | A real process killed at random moments, over and over, and every answer compared with those of a fresh index |
| What you look for comes first | A made-up company with 3,000 things and 111 searches that were written before anybody saw a result. At least 95 in 100 are first. |

Time is not hidden. A word that is in thousands of closed texts takes about a millisecond longer than one that is nowhere, and one that is in a few does not. [KNOWN.md](KNOWN.md#search) has the numbers.

### How it knows quickly

Every row in the index has a number, and the number says when, where and which: the minute, the node, and a counter. SQLite goes through what it finds by that number. So the newest come first without sorting, a time is a range, and the node is known without reading the row.

Who can open that node is worked out from a small copy of the tree in memory, eight bytes a node, with the same rules as everywhere else ([`access.rs`](../crates/nbk-core/src/access.rs)). Nothing of it is kept from one search to the next, so nothing can be out of date.

Somebody who can open very little would still wait while a common word is gone through. If there are at most 64 folders in which they can find anything, or if they look inside one folder, those folders become part of the question, and SQLite skips the rest. With more of them it was measured to be slower than going through everything with the word.

**While somebody types**, a word is only half there. The first two, three and four letters of every word are in the index as words of their own. From five letters on, a list of all words says which ones start that way, and SQLite goes through those, newest first, and stops when there is enough. SQLite can keep the starts of words by itself, and that was tried first. It keeps them for everything, also for facts and names in one piece, where nobody types half of one. And beyond four letters it put together a list of every match before it gave the first.

### Keeping up

1. **Following.** Every search first reads the list of changes to its end. That tells it where nodes are and who can open them, and writes nothing. So access is never late.
2. **Reading.** Texts come after that, in bites of a fifth of a second. How far it got is saved in the same step as what it read. New changes go before old texts, so what you just wrote is found while the index is still being made.

The tree owns the index and keeps it up to date in the background, from [one file](../crates/nbk-tree/src/search.rs). A server turns that on with one line, and without it everything else works. The tree also has the last word: each result that is about to be shown is checked once more, by the same code that every other operation uses.

A driver is asked for the text of a record as nobody, or for a personal one as its owner.

Moving or sharing a folder touches nothing that is in it. A changed record is read alone. If a driver cannot read something, its name is still found, and it is asked again after the next start.

The file is thrown away and made again if it is damaged, if it is from another version, or if the list of changes is not the one it knows, as after a backup was put back.

### What it costs

Measured with a made-up organization of 2 million nodes and 200,000 messages, of which 20,000 files and all messages have text. On an M4 Max with a load between 350 and 840 on its 16 cores. So this is the time the processor worked, which on a quiet computer is about what somebody waits. Run it with [`measure`](../crates/nbk-search/examples/measure.rs).

| | |
| --- | --- |
| The file | 1.6 GB. Names take 570 MB of it, texts and their words 700 MB. |
| Making it from nothing | 208 seconds of work. Every name can be found after 147. |
| Memory for who can open what | About 70 MB for the program with all of it open |
| Opening it at a start | 0.3 to 0.4 seconds |
| One message is different | 0.3 ms |

| Milliseconds of work, the middle of seven | Everything | 100 folders | 100 with 50 in each | One file |
| --- | --- | --- | --- | --- |
| A word that is in 500,000 names | 11 | 22 | 11 | 2 |
| A word that is in every message | 5 | 35 | 10 | 0.2 |
| Two common words | 24 | 36 | 32 | 11 |
| A rare word | 4 | 6 | 1 | 4 |
| The first three letters of a common word | 12 | 43 | 20 | 3 |
| A phrase | 20 | 44 | 29 | 1 |
| A sender and a word | 17 | 66 | 63 | 11 |
| A mistyped word | 3 | 24 | 4 | 0.2 |
| Names while typing, one to six letters | 1 to 5 | 1 to 16 | 1 to 5 | 0.3 to 9 |

Sharing 10,000 files with somebody and searching right after takes 27 ms, or 59 if they find nothing in there.

### By meaning, later

*Not built. Off by default when it is.*

The text of everything is kept in the index, cut the same way every time. So embeddings can be made from it without asking a driver again. They would sit in the same file under the same numbers, which means that access works for them as it does for words: checked before anything is counted.

What could run on the same machine, with no internet and an open license, looked up in December 2026:

| Model | License | Size | What it takes to run |
| --- | --- | --- | --- |
| [bekko-static-embedding-v1](https://huggingface.co/hotchpotch/bekko-static-embedding-v1), 40 languages | MIT | 52 MB with 256 numbers for each piece, and 5 MB for its words | A table. Look up each word, take the average. No library. |
| [potion-multilingual-128M](https://huggingface.co/minishlab/potion-multilingual-128M), 101 languages | MIT | About 128 million numbers | The same |
| [multilingual-e5-small](https://huggingface.co/intfloat/multilingual-e5-small) | MIT | A real language model | A library to run it, and much more time for each text |

By their authors' own tests, the first one is not far behind the third at finding texts (43.8 against 51.2 on one test, 50.0 against 50.9 on another), and well ahead of the second (32.2 and 37.9). Nobody else has confirmed that. In the same tests, plain word search was better in 21 of 37 comparisons. So it would add results to those from words, and never replace them.

**What it would cost.** 256 bytes for each piece of text. The 200,000 messages and 20,000 files that the measurements below use come to about 300,000 pieces, so 77 MB. Comparing a question with all of them is one pass over that memory. That size needs no special index, and [sqlite-vec](https://github.com/asg017/sqlite-vec), which has one, still calls itself unfinished.

The model would not come with the program. Whoever wants it puts the file in a folder.

## Ways to run it

| | Solo | Hosted for a group |
| --- | --- | --- |
| Runs as | One program, one folder | One server, plus everyone's devices |
| Internet | Never needed | To reach the server from outside |
| Users | One | By invite, with a quota each |

The right column is the first real target: one operator hosting for people they know.

```text
nbk serve                                              only for this computer
nbk serve --listen 0.0.0.0:4747                        for everybody on the network
nbk serve --address https://files.example.org          behind a proxy that does the encryption
nbk serve --listen-ssh 0.0.0.0:22                      SSH somewhere else than on port 4722, or --no-ssh
nbk serve --dns 0.0.0.0:53                             also as the name server of the domains in it
```

- Everything is in one folder: `~/Library/Application Support/node.black` on a Mac, `~/.local/share/node.black` on Linux, or wherever `--folder` says. One program at a time can have it.
- The first start makes the organization with one person in it, and prints a link that lets them in. Until somebody has used one, every start prints a new link, and the one before stops working.
- Without `--listen` nobody else on the network can reach it. The server does no encryption itself, so anything outside your own network needs a proxy that does.
- `--resolver` asks one name server in place of the one the computer uses, such as one at home.
- Every setting can come from the environment as well: `NBK_FOLDER`, `NBK_LISTEN`, `NBK_LISTEN_SSH`, `NBK_ADDRESS`, `NBK_DNS`, `NBK_RESOLVER`.

The program includes the web UI. It loads nothing from a CDN and sends no telemetry, and updates install from a file. Otherwise the offline promise is false.

## Code layout

```text
crates/
  nbk-driver      The driver contract. Exists.
  nbk-driver-test Plays the core, to test a driver. Exists.
  nbk-core        Refs, operations, access rules, errors. No I/O. Exists.
  nbk-search      The index over everything. Exists.
  nbk-store       The central database, node files, blobs, logs. Exists.
  nbk-reach       Connections to other servers. Exists.
  nbk-safe        Backups, and restoring from one. Exists.
  nbk-offsite     Puts a backup in a bucket or on another server. Exists.
  nbk-tree        Does the operations: the tree, avatars, access, drivers. Exists.
  nbk-tree-test   A life on the real core, to test a driver. Exists.
  nbk-live        Several people in one text at the same time. Exists.
  nbk-sync        What a device holds, and the three ways to sync. Files, records and real folders exist.
  nbk-remote      How a device reaches its server over HTTP. Exists.
  nbk-import      Brings in exports of other services, with the operations above. Exists.
  nbk-server      Doors. HTTP and signing in exist.
  nbk-near        What the server does so that computers in one network pass files to each other
  nbk-direct      The way between two of them
  nbk-cli         The nbk program. `nbk serve` and `nbk sync` exist.
drivers/          One folder per driver, screens included. Two examples exist.
  nbk-formats     Reads and writes file formats, in a process of its own
  nbk-settings    Changes one value in a file with settings, here and in the browser
packages/
  client          Generated TypeScript client
  ui              Components. See UI.md.
  app             The window, addresses, the tree and sharing, for every app
  users           The screens for avatars, which are part of the core
  editor          Edits Markdown, code and plain text
  settings        nbk-settings as WebAssembly
  speed           Measures a running server from the outside. See SPEED.md.
apps/
  web             The main app, in React and Vite
  shell           What the desktop and phone apps share
  main            The app with everything, for desktop and phones
  ...             One folder per separate app
```

`nbk-core` and `nbk-tree` must never mention a specific kind of node. A test searches them for driver names.

## Build order

Each stage ends with a test we can fail.

**Stage 0: the core and the first screens, side by side.** The central database, the tree, avatars, access, logs and storage use, running drivers through [the contract](DRIVERS.md), over CLI, HTTP and MCP. Sync is in from the start. [FOUNDATION.md](FOUNDATION.md) has the steps. The screens are [drafted with made-up data first](UI.md#how-screens-get-made).
*Done when* an avatar can edit a file in a shared folder and gets "no access" next door, both example drivers pass every check on the real core, and the first screens are approved.

**Stage 1: people and files.** Invites, upload, preview, sharing, trash, history, search, quotas, logs, volumes, backup and export.
*Done when* it has replaced a real person's cloud drive for a month, two invited people use it, an AI is used every week, and a restore onto an empty machine works.

**Stage 2: repositories.** Git over HTTPS and SSH, browsing, pull requests, GitHub mirror, and the Code app.
*Done when* node.black is developed on node.black.

**Stage 3: sync on your computer.** The desktop app. First a right-clicked folder through the server, then directly between computers, then repositories, then the whole tree in Finder.
*Done when* two people on two networks edit a shared folder for two weeks, offline part of the time, and a comparison of every file finds nothing lost. And unfinished code started on one computer is finished on another.

**Stage 4: documents.** The editor for Markdown, RTF and plain text, live editing, and Google import.
*Done when* twenty real RTF files from different programs survive an edit, checked in the program that made them.

**Side by side with these, since [round 5](DECISIONS.md#2026-12-24-round-5-answers):** calendar, mail, chat, tables, and one app per job on phones, desktop and web. The stages above still say when each part can be trusted with real work.

## Biggest risks

1. **Scope.** Until stage 2 ships, new ideas go in LATER.md.
2. **Sync loses a file.** It is the one bug people do not forgive. It gets the most testing of anything here.
3. **One system that fits nothing well.** An inbox with 200,000 messages is not a folder with 200,000 files, even if it can be shown as one. The example calendar tests the idea early, and a driver may always bring its own way.
4. **Other people's data.** Hosting for friends means their only copy may be ours. Tested restores come before the first invite.
5. **An AI with too much access.** One that is connected to your own avatar can do everything you can. The page that lets it in picks nothing by itself and offers a new avatar beside yours, and the page of each avatar shows what it can reach and what an AI has opened.
