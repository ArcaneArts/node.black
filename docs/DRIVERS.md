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
| File endings | `.ics`. The file stays a file, and apps offer to make a calendar from it |
| Records and their fields | An event has a title, a start and an end |
| Actions, the level each needs, and whether it can be undone | "Move" needs Write |
| Lines for the activity list | "moved {title} to {start}" |
| Runners | "remind", every minute |
| Shapes it fits | Its events are `events`, so the Calendar app finds them |
| Notices | "{title} starts soon" |
| Live messages | "typing", which nobody saves |
| Calls | Whether people can call each other there, and whether it rings |
| Dials | Whether a node is a program somewhere else that dials in |

Then it answers questions. Only the manifest is required.

A color, an emoji and a picture are not among them. [Every node can have those](DESIGN.md#how-a-node-looks), and the core keeps them. Do not add a setting for a color to a kind: there would be two. On a screen, use `leadOf(node)`, or `node.look.color` with `tintColor` for what else has that color, as the events of a calendar do.

| The core asks | When |
| --- | --- |
| `create` | Someone makes a node of this kind |
| `act` | Someone uses an action |
| `check` | Something is about to be saved, whoever did it. The driver sees the whole step, before and after |
| `follow` | A device changed records without an action, and something else has to happen with it |
| `show` | Records are on their way out, and some fields are worked out and not stored |
| `wants` | A notice is about to reach somebody |
| `run` | A runner's time has come |
| `export`, `import` | A record becomes a file on disk, or a file on disk was edited |
| `scrape` | The search index needs the text of one item |
| `names` | The search index wants to find files the driver lists, such as those of a repository |
| `stats` | Someone looks at the node's numbers |
| `health` | Monitoring asks whether it is working |
| `kind` | People define the fields themselves, as in a table |
| `list`, `read`, `read_from` | Someone looks below the node at things that are not stored, such as branches and files in a repository |
| `past` | Someone wants the history of one of those, such as the commits that changed a file. Whoever did it may have no avatar here. |
| `answers`, `answer` | A request arrives in a protocol of its own, such as Git |
| `settle` | A folder of its own may have changed, and the records have not heard |
| `undo` | Something that also happened in the folder is taken back |
| `elsewhere` | The kind is a folder on another server. This is the way to list, read and write there. |

To read a long list page by page, a driver passes the place of the last record it saw, which is that record's sort value and ID. The next page starts there, even if the record has been moved or removed since.

A small calendar takes under 400 lines, a third of them for reading and writing `.ics` files. [`drivers/example-calendar`](../drivers/example-calendar/src/lib.rs) is the one to copy, and [`drivers/example-note`](../drivers/example-note/src/lib.rs) shows the smallest useful driver, for a kind that is one file.

## What some kinds need

Most drivers use none of these.

**Records that belong to one person.** How far you have read, a draft, a star, your own view of a table. A type of record marked `personal` is only ever given to its owner. Changing one needs no more than Read, and never shows up in the activity list.

**Records about one person, for everyone to see.** Whether you come, a vote, a reaction, a review. A type of record can name the field with that person. They may add, change and remove it with no more than Read, as long as it stays theirs.

**People without access.** An action can be marked for anyone. Once an Admin of the node switches it on, people here who cannot open the node may use it. It may only reply, such as with when somebody is free, or add one type of record, such as an answer to a form.

**People without an avatar.** An action can be marked `by_link`. Then somebody who has a link that leads straight to the node can use it, such as to fill in a form. The caller has no user, `is_stranger()` says so, and personal records are empty. The action can reply, and it can add or change records of the type in `adds`. The core does not know which of those are theirs, so the driver has to, such as from a secret that it replied with and only keeps the hash of. Nobody is said to have done it, and everybody hears of it who would. The kit tries every such action as a stranger. [`drivers/form`](../drivers/form/README.md) is the example.

**What somebody chose.** `cx.peek` says what another node is and what it is called, if whoever is asking can open it. For a field in which people choose one of their calendars.

**Something to make one with.** A kind can say what making one takes, in `input`, the same way an action does. It is checked and drawn like that, and AIs and programs read it in the list of kinds. A field can hold an uploaded file, so a repository is made from a Git bundle, or a password. A kind that says nothing gets whatever somebody sent, as they sent it.

**Fields that people define.** A table's columns are records in the table itself. `kind` turns them into the kind of that one table, and everything else is checked by it. So adding a column has undo, history and sync like any other change.

**Fields that are worked out.** The result of a formula is not stored, so it is never out of date. `show` adds it when somebody looks.

**Fields that only keep count.** A driver may write something of its own with every change, such as when a record was last changed. `FieldDef::keeps_count` says so. Without it only the last change of a record can be undone, because each older one finds that this field was changed since. With it, undo looks past the field and leaves it as it is. It is never for something people set: undo would write over that without a word. The kit refuses it on a field that an action takes.

**Telling people.** An outcome can carry notices for one person, for the Admins, for everyone who can open the node, or for those of them who are here right now. Before a notice reaches somebody, the driver is asked whether they want it, and can look at what they chose. Whoever did the thing is not told, also if an AI did it as them. If one outcome has several notices about the same thing, each person gets the first that is for them. A notice can carry a file, and an invitation can reach somebody who cannot open the node.

**Waking up later.** An outcome can ask for a runner to run at a moment. That is how a reminder arrives ten minutes before. It can also run as the person who asked, with their personal records and the access they have by then. So a message for tomorrow waits where nobody else sees it. Both are saved with the change or not at all.

**A runner that takes a while.** It can save on the way. So it can say "sending" before it sends, and after a crash it knows that it was interrupted. `changed` tells it which records moved since it last looked, also through an undo or a device that was offline, which is how it finds out what it still has to pass on.

**A runner that depends on everything.** While a runner works, others go on changing the node. It is only refused if one of the records it changes was changed too, because fetching mail should not start over whenever somebody reads. A runner that works something out of the rest, such as the next free number, needs more: `RunnerDef::new("later", When::Asked).whole()` is worked out again at once if anything changed since it began, as an action is. It has to be quick, does nothing outside, and saves only at its end.

**A runner beside everything else.** In a node with a folder of its own, a runner that takes ten minutes would keep everybody from changing anything for ten minutes. `RunnerDef::new("copy", When::Changed).beside()` runs next to the turns. It may read the folder and must not change it, and the test checks that. Three things hold for it:

- It never runs twice at once on one node, whoever asked for it.
- What it returns or saves on the way is saved between two turns. If somebody changed one of those records since it began, it is refused and asked again, like every runner. It never undoes an action that finished in between.
- It is cut off when the node is settled or goes to the trash, and those wait until it is gone. After settling it is asked again within seconds, and in the trash it rests. So it has to be fine with ending anywhere, which every runner has to be anyway.

[`tests/beside.rs`](../crates/nbk-driver-test/tests/beside.rs) has an example.

**Only for somebody who is really there.** A vault must not open for whoever sits down at an unlocked computer. `cx.proved(Duration::from_secs(60))?` lets the call go on if the person showed who they are within the last minute, with a passkey or a code, through what they are using now. If not, it gives `Error::Prove`. The app asks them then, by itself, and does the same call again. In a terminal that is `nbk prove`.

- Ask in every call that gives something out: opening, copying and exporting. A screen that asked once protects nothing.
- The time is yours to choose, or whoever makes the node chooses it in the settings. The core remembers it for an hour, so that is the most.
- An AI, a script with a key and a runner never can, and neither can somebody who acts as someone else. Say so in the text of the action.
- In the kit, nobody has shown anything until `rig.proves("sam")`, and `rig.wait(…)` lets it get old. [`tests/more.rs`](../crates/nbk-driver-test/tests/more.rs) has an example.

**Something that must not lie around.** Proof only guards your actions. A record is also there for every query, for the search, in history, in an export and on every device that syncs. Three things together keep something in:

- `RecordDef::closed()` gives a type of record to your driver and to nobody else. No operation of the core reaches one, and asking for one that is there and for one that is not has the same answer. Undo still works. It cannot be personal, a file on disk, or part of a shape, and every action of the kind has to be `now()`: one that waits for a connection does so on the disk of a device, with what somebody typed.
- `cx.seal("entry/e1", bytes)` encrypts with the key of the server, for a field of a record, and `cx.unseal` opens it. It only opens with the same words in the same node. The key is not in a backup.
- `Outcome::opened("copied", Some(&record))` says what somebody got to see, with a line from your activity list that has no place for a value. It is in the log of who opened what, on disk before the answer leaves. The answer is kept nowhere, not even for the same request again, so such an action changes nothing and is sent by itself.

An action that adds something closed answers with its ID, or nobody could name it: `id`, or `ids` for several. The kit uses that too. [`drivers/vault`](../drivers/vault/src/lib.rs) is made this way, and [`closed.rs`](../crates/nbk-tree/tests/tree/closed.rs) tries every door of the core.

**Something that goes on later for whoever asked.** `wake_me` runs a runner as them, and only as long as they still come in the way they did: a person who signs in, one AI, or one key. Somebody else can sign in to the same avatar later. So a record that says for whom something goes on, such as a message for later or a run of workflows, has the avatar and next to it `cx.caller.mark` in a field called `mark`. Before a runner goes on with one, it asks `cx.caller.asked_for(&record, "who")`. The avatar alone would do it for whoever is there by now. `cx.still_in(user, mark)` says whether anybody will ever go on with it.

**A request that takes long.** In a protocol of the driver's own, whoever asks decides how long the request takes. Somebody can start a push, lose their access, and send the rest hours later. So before something that cannot be taken back, ask `cx.still(Level::Write)`. It answers with what is true now: the account and the connection still work, the level is high enough, and the node is not in the trash. The latest moment is the best one. For a push that is right before the first branch moves. [`tests/still.rs`](../crates/nbk-driver-test/tests/still.rs) has an example, and in the kit `rig.give("sam", None)` takes access away in the middle. Actions need none of this, because the core looks again by itself before it saves an outcome.

**Calls.** A kind with `calls` lets people talk to each other at its nodes, with sound and pictures. The core does all of it, and the driver only hears that a call is over, in a runner of its own, with who was there and how long. A client cannot run that one, so nobody can make up a call. The rules are the same on every kind:

- Whoever can open the node sees who is in a call and can join. Starting one needs the level in `needs`. At most six people, each with one screen, always as themselves.
- The core looks at everybody in a call once a second. Whoever lost access, was signed out or has said nothing for 20 seconds is out, and everybody else's browser hears that and cuts them off.
- What one browser tells another to be found has addresses in it. It goes to that one screen, and not to everybody who has the node open.
- Nothing is recorded, and who is in a call is only in memory. After a restart of the server, the browsers say it again.

**Running something on a computer.** An outcome can carry jobs, such as the tests of what somebody just pushed. A job names an image or a command, tags, how much it needs and how often it is tried. It is saved with the change or not at all, runs for the caller, or for whoever stands behind the node, on whichever computer fits and lets them, and belongs to the node, so whoever can open that reads along. `JobAsk::then` names a runner that hears how it went, as whoever the job ran for, so it can start the next one. A job can also be a list of steps (`steps`), have a way back to the node while it runs (`door`), or be the end of one that is out there (`stop`). The repository uses all three for [workflows](COMPUTERS.md#workflows). [COMPUTERS.md](COMPUTERS.md#starting-one-from-a-driver) has an example.

**A program somewhere else.** With `dials`, a node of the kind is a program on another computer that dials in and stays connected. The core lets it in with a code, knows it by its key from then on, and passes streams between it and whoever has Write. The driver only hears what the program says about itself, in a runner of its own, and must not believe any of it. [COMPUTERS.md](COMPUTERS.md) is about the one there is.

**Reading another node.** A driver can read another node of its own kind, such as the table a column leads to, if the caller can open it. Never for a runner, and never to change it.

**Looking around.** An action that says `looks_around` may do anything that only looks, on any node, with `cx.look("query", …)`. It is done as whoever uses the action, with what they can open. Such an action may only reply: it saves nothing, tells nobody, and reaches no folder and no other server. Otherwise what one person can open would end up where others can read it. What it saw is not kept as the answer to the request either, so it cannot be one of several actions in one step. Trying a small app is one: it shows what the app would show to whoever asks.

**Doing something in another node.** An automation does. A kind that does says with `acts_by` which of its records say what it does, and then three things are possible:

- An action can return `stand`. Then whoever used it **stands behind** the node, for the places it names. Such an action says so in the manifest, so that people are told first. It also writes something down, such as since when, so that history has a change to take back. Taking that change back ends it.
- A runner with `When::Elsewhere` runs soon after something happened at one of those places. `happened` says what, in order and with a number to go on from. Keep that number in the memo, saved with what comes of it. Then nothing is missed and nothing is taken twice.
- `ask` does one operation from the list everybody uses. Each has an ID, and with the same ID it is done once, also after a crash. In an action that says `looks_around` it can only look, as the caller, the same as `look`. In any other it is refused.

Whoever turns it on sends the revision of what they have seen, as `base`, and nothing else in the same step. The core checks that they can open every place, and that they have Write where it `changes` something. `named` turns a path that somebody typed somewhere in the input into a ref.

The core keeps who stands behind a node, and [decides everything about access](DESIGN.md#nodes-that-act-for-somebody). A driver can write none of it.

What a node was refused can have something in its words that not everybody here may know. So it is for whoever stands behind the node, and not for a record that everybody can read. The same goes for how many things there were.

A runner belongs to the time in which somebody turned the node on. If they turn it off, or on again, while it works, `behind` says that it stopped and `ask` refuses. Look at `behind` before anything that goes out without asking, such as a notice.

On the other side, `Caller::by_itself` says that such a node is calling. Nobody has seen what it does. So a driver that writes to people outside keeps it until somebody sends it, as the mail does.

**A folder of its own.** A repository is a real folder on the server that Git works on. That folder and the records cannot be saved in one step, so the driver has `settle`: look at the folder, and return what the records have not heard. It runs after a push, after an action that went wrong, at every start and after a restore, and doing it twice changes nothing. Whoever pushed gets the end of the answer when the records are in line, or after ten seconds. Actions, runners and `settle` take turns on such a node. Two things never wait for a turn: requests in its own protocol, because one can take as long as a slow connection, and actions that need only Read and change nothing. Actions and pushes that changed the folder are taken back by the driver, in `undo`.

**A folder on another server.** A kind that says `elsewhere` holds ordinary files and folders, and the core does nearly everything: it looks what is there, makes nodes, carries over what people changed, keeps copies for undo and tells people what went wrong. The driver speaks the protocol. It has nine small questions to answer, such as `list`, `read` and `write`, in [`Elsewhere`](../crates/nbk-driver/src/elsewhere.rs). Three things matter most in there. `write`, `rename` and `remove` take what somebody has seen, and refuse if it is something else by now. And every one of them can come twice, because the last answer may have been lost. And `list` never leaves out what it is not sure about: that goes in `unsure`, since whatever is in neither list counts as gone. Making such a node takes its settings, and they are tried in `meet` before anything is saved. How the core does its part is in [ELSEWHERE.md](ELSEWHERE.md). [`tests/tree/shed.rs`](../crates/nbk-tree/tests/tree/shed.rs) is the smallest example, a server in memory.

**Other servers.** The core opens every connection. When someone types a password, the core keeps it and gives the driver a stand-in, a text that means nothing. Sent through the connection, it turns into the real one on the way out, also inside Base64, and only once the connection is protected. A driver can use a password and never see it. For SSH, `connect_ssh` signs in and gives a channel. An address that a stranger wrote, such as a picture in a mail, is fetched in another way that never reaches this network. How this is kept is in [DESIGN.md](DESIGN.md#other-servers).

**As many secrets as people want.** What somebody types in a field that holds a secret is kept under the ID of that field. `cx.name_secret("value", "secret/NPM_TOKEN")` gives it a name of its own, and `cx.forget_secret` removes one. A repository keeps those of its workflows that way.

**A part of something large.** `cx.contents_from(at)` reads a node's contents from a byte on, and says which contents these are, so a driver can notice that they changed in between. What a driver lists can be read from the middle as well: `read_from` is for that, and without it the core reads up to there. The test compares both. [`drivers/files/src/spots.rs`](../drivers/files/src/spots.rs) reads the end of a packed log that way.
**Names on the internet.** `cx.lookup("example.org", "MX")` asks the name servers of the world, through the same way out as everything else. Whoever runs those servers sees the question, so ask only when somebody wanted that. A protocol that everybody may read along, such as asking a name server, takes a connection with `Tls::Open`. No secret ever goes out on one.

**Proving that one knows a key.** Some protocols never send a key, and sign with it. `cx.mac("key", bytes)` does that with a secret somebody typed. The driver gets the signature and never the key. `mac_for` is the same for a password that belongs to one server, such as the secret key of a bucket.

**Signing with a key of its own.** `cx.key("dkim")` gives the public half of a pair of keys that belongs to the node, and makes the pair the first time. `cx.sign("dkim", bytes)` signs. The other half stays with the core. It is not even given to a server that a driver writes its stand-in to.

**Something that arrives.** A runner with `When::Arrives` gets what somebody left at a door of the server where nobody signs in, such as a mail. It gets an `Arrival` with the bytes as a blob. Whoever brought it hears that it is here once the outcome is saved, and brings it again after an error, so the same thing may come twice. Which node it is for is in the shapes `domains` and `addresses`.

**Working with what another node lends.** A domain names an inbox in an address. That lets the inbox use the keys of the domain, and nothing else in it: `cx.lent(id)` gives a context in which `connect`, `secret`, `sign` and `leave` work, and in which there seems to be nothing. It is refused unless a record of a shape in that node names this one.

**Finding a shape in other nodes.** `cx.known("domains", "name", "example.org")` finds every record of a shape with that value, wherever it is. That is how kinds of different drivers meet, and how a driver finds out that there is one of something already. It does not ask who may open those nodes, so an answer to a person says no more than "there is one already", and never where.

**Other forms of a file.** A driver can list them below the node, with `list` and `read`: `text.md` is the same as Markdown, for AIs and for search. Whoever reads the node and asks for `md` gets that one, through every door. For something it lists itself, the form is below its path, as `main/report.docx/text.md`. For a record it is `event/ev1/text.md`. A record without one is given as its file on disk, inside a block of code.

## What is below an app in the sidebar

This is in `web/index.ts` and not in the manifest, because only the screen has a sidebar. An app that says nothing does not open up.

```ts
apps: [{
  id: 'computers', name: 'Computers', icon: Cpu, finds: { shape: 'machines' },
  screen: () => import('./src/app.tsx'),
  beside: { which: 'all' },
}]
```

| | |
| --- | --- |
| `which` | `all` for everything the app finds, `lately` for those this person was at lately |
| `useThese` | A hook with their names, colors and order, if those are not the usual ones. Leave out what should not be there. Take what your app has already and ask for nothing: it runs while the app is closed as well. |
| `stays` | What of the address stays from one to the next, such as the week |
| `at` | Which one somebody is at, if that is not the one in `open` |

Your app has to show one alone at `?open=` with its ref. In the app, `useAddress` leads there as well, so whatever is in it keeps somebody in the app. The number at each one is what `count` says of it alone. The sidebar asks what your app `finds` with the same words as `finds`, so ask with those too, and it is one question. Names of what is in a node do not belong here, only the names of nodes.

## Asking for records

A query has tests that must all hold, fields to sort by, and a limit. Tests can be put together with all, any and none. A test on an indexed field is fast. `tally` counts instead, for each value of a field, and can add up others.

| Test | Holds when the field is |
| --- | --- |
| `Equal`, `Not`, `OneOf` | The same, anything else, one of several |
| `Below`, `AtLeast` | A lower or higher number, time or text |
| `Has` | A text with this in it, or a list with this in it |
| `Missing`, `There` | Empty, or not |

Text is sorted without looking at the letter case of A to Z. A missing value comes first when sorting upward, unless the query wants it last. The store and the test kit are compared on hundreds of random queries, so a driver gets the same answer from both.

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

While it is asked for text, a driver can read this node: its records, its contents, blobs, its folder. It cannot see everybody's personal records, another node or a secret, and cannot reach another server, because whatever it returns is found by everybody who can open the node. If the text has words of other records in it, it is read again when a record of that type changes. So do not look at records of the item's own type: in a busy node, everything would be read again all the time.

A form feed in the text starts a new page, slide or sheet, and the line after it is what that is called. Then a result can say "Page 4", and lead there.

Facts are what people narrow a search with. Any name works, as in `status:done`. These mean the same everywhere, so use them where they fit:

| Fact | Holds |
| --- | --- |
| `from`, `to`, `cc` | The ID of an avatar, or a name and an address |
| `who` | Users it is about |
| `has` | What comes with it: `file`, `link`, `picture`. For `has:file`. |
| Yes or no, such as `done` | For `is:done` and `-is:done` |

## How drivers are tested

[`nbk-driver-test`](../crates/nbk-driver-test/src/lib.rs) plays the part of the core, in memory. Every driver passes the same test, called `problems`. Give it a few sample actions and it checks that:

- the manifest makes sense and every action was tried
- the same question gets the same answer twice
- every change is announced in the activity list
- undo returns to exactly what was there
- every record survives becoming a file and coming back
- damaged and half-written files give an error and never a crash
- a kind that is one file copes with whatever people write into it: nothing, words, bytes that are no text, a letter cut in half, and two megabytes
- looking at something changes nothing
- search can find something in it
- what belongs to one person is not told to everyone, and Read changes nothing else
- everything it lists can be read, page by page and from the middle too, and a path cannot climb out
- the history of what it lists comes to an end, and is the same page by page
- settling twice changes nothing the second time
- a runner beside everything else changes nothing in the folder

The test is tested too. It is run against twenty-six drivers that are each broken in one way, and it has to catch them all.

That one is a stand-in. [`nbk-tree-test`](../crates/nbk-tree-test/src/lib.rs) is the second half, on the real core with a real store on a disk. It takes the same sample actions, and four people: one with each level, and one with none. It checks that:

- nobody without the level can do anything or learn anything
- everybody reads who changed what, unless it was only theirs
- a change can be taken back, and that as well, and both times everything is what it was
- a device can send back every record it got, and nothing changes
- runners run without an error, and nothing is stuck
- it is all the same after a restart, and after a stay in the trash
- after it was removed for good, it is gone
- whoever runs the server hears of no trouble

It lives that life twice: once with the least that each action needs, and once with one person who does everything. This test is tested too, with ten broken drivers.

## What is not in version 0

Running outside the program, in a sandbox. That waits for the first driver we did not write.

The contract stays at version 0 until files, a records driver, repositories and tables all work on it. Then it becomes version 1, and changes after that must not break existing drivers.

## Working on drivers in parallel

- One driver is one folder in `drivers/`, screens included. Work on a driver stays in that folder.
- What Space shows of a node of yours in a list is `quick` in `web/index.ts`. It begins with the small view that a note shows (`embed`), and a driver can say more. [How](../packages/app/README.md#looking-without-going-there).
- It is in the program, `nbk`, once it has a line in [`crates/nbk-cli/src/drivers.rs`](../crates/nbk-cli/src/drivers.rs), and its screens once they have one in `apps/web/src/drivers.ts`.
- Drivers never use each other. If two need to meet, they do it through a shape such as `events`.
- If the contract is missing something, that is a separate change to `nbk-driver`, reviewed by itself, before the driver that needs it.
- A driver is ready when `problems` finds none and its own tests pass.
