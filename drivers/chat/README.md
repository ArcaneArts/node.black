# Chat

Channels and direct messages. Two kinds of node, `channel` and `direct`, which hold the same records.

## Where things are

```text
/projects/launch/          a folder with channels works like a server
  general                  a channel
  design                   another
  chat                     marked as `main`: the channel of the folder itself
  plan.md
/avatars/sam/
  Messages/                Sam's direct messages
    Dana                   shared with Dana
```

- **Who is in a channel** is who has access to it. Read follows, reacts and votes. Write speaks. Admin runs it. To make a private channel, limit it to its own list.
- **Order and sections** are kept in each channel, in `about`: a `section` and a `position`. Only an Admin changes them, with `arrange`. Sections come in the order of their first channel. Nothing is kept in the folder, so a list of channels never tells anybody about one they cannot open.
- **A direct message** is a node in the folder of whoever started it, shared with the others with Write. A personal folder is the only place that Admins from above cannot open. A limited folder still lets them in. The kind is `tucked`, so it stays out of "Shared with me". Before starting one, look for one with the same `people` first. Its name is what whoever started it calls it. The core shows everybody else the names of the others, and does not tell them that something was shared: what is said there is the notice.
- **What happens in the folder**, such as "Lee pushed 2 commits", is not copied into the channel. If an Admin turned on `lines`, a client shows the core's activity of that folder between the messages. So everybody sees only lines about things they can open.
- **Slash commands** are the actions of the nodes next to the channel. A client reads them from the core and uses them there. This driver never hears of it.

## Messages

| Field | Is |
| --- | --- |
| `n` | Counts up with every message. This is the order for everyone. |
| `line` | The same number, if the message is shown in the channel. A reply has none, unless it was sent there `also`. |
| `spot` | For a reply, its thread and number as one text: `m1/000000000042` |
| `filed` | The same number, if it has files |
| `text` | Markdown. `[@Dana](node:dana)` or `@node:dana` mentions somebody. A plain `@dana` is turned into the first when exactly one person fits, so a script or an AI needs no ID. `@everyone` and `@here` are plain words. |
| `calls` | Whom it calls: users, `here`, or only `everyone` |
| `options` | Makes it a poll. The text is the question. |
| `brought` | Somebody else wrote it in another service, and `from` only brought it here: `name`, `service`, and `reactions` as `{ emoji, count, names }` |
| `gone` | It was deleted. The text and files are gone, and the place in the order stays. |

| To show | Ask for `message` with |
| --- | --- |
| The end of the channel | `line` there, down |
| Up from where somebody stopped | `line` below that number, down |
| A thread | `spot` at least `m1/` and below `m10`, which is the thread's ID with `0` in place of the `/` |
| All files | `filed` there, down |
| What is pinned | `pinned` there, down |
| From a day on | `at` at least that moment, up |

A store uses one index for each question. These are the fast ones. A thread asked for by `thread` and sorted by `n` reads the whole channel.

Reactions and votes are records of their own, and each belongs to whoever made it. They have the `n` of their message, so a client asks for the messages from one number to another, and for the reactions to them, at the same time. So two people who react at once never overwrite each other.

**Sending** takes an `id` that the client makes: 8 to 40 lowercase letters and digits. The message can be shown right away under that ID, and sending it again after a lost answer changes nothing.

**From another service**, such as Slack, messages come with `bring_in`: up to 500 at once, with the time they were written and a name. That name is only a name. Nobody is told, nothing counts as new, `@everyone` calls nobody, and no text may mention anybody here. A device cannot bring in anything by itself, and nobody can change the words, not even whoever brought them. They can be deleted.

## What is new to somebody

Everybody has a personal record that says how far they have read the channel, and one for each thread they opened. A mark only moves forward, so a phone that was offline cannot undo what was read on a laptop. "Mark as unread" is the one thing that moves it back.

`stats` gives three numbers for whoever asks: unread messages in the channel, mentions anywhere in it, and threads with something new. A fourth, `quiet`, is there only for somebody who wants to hear nothing of it. They are counted from the messages each time, and nothing has to be kept in step.

## Who hears of a message

Each person hears once, of the first that fits: they were mentioned, they were answered, everyone or everyone here was called, somebody replied in a thread they are in, or somebody wrote.

With no choice made, a channel only tells people when they are called, and a conversation tells them everything. `hear` changes that to `all`, `mentions` or `nothing`, or makes it quiet until a moment.

## Rules that hold for every change

They are in `check`, so they also hold for a change a device made by itself. What follows from such a change, such as the count of a thread and who hears of it, comes from `follow`.

- Nobody writes in somebody else's name, and only the author changes a message. An Admin can delete one.
- A changed text always says that it was edited. The core's history has what it was before.
- An AI's message says that it is one, also where a person signs in as well. The same holds for a message it puts aside for later, a reaction and a vote. If it changes what the person wrote, that message says so from then on, whoever changes it next.
- After 6 messages in a row from AIs, at least two of them, the next one has to wait 10 minutes, then 20, and so on. A person who says something ends that. One AI by itself never waits.

## Calls

Both kinds have [calls](../../docs/CALLS.md). The core does everything about them, and this driver only says who may start one, that a conversation rings and a channel does not, and what stays.

What stays is a message with `call` and no text, from whoever started it: when it started and ended, and who was in it for how long. Only the runner `called` writes one, and nobody can start that but the core. It does not count as unread. In a conversation between a few people, everybody who was not in it gets the notice `missed`.

## The screens

They are in `web/`, and [`index.ts`](web/index.ts) says what they bring to the app.

| File | What |
| --- | --- |
| `src/model.ts` | What the records mean, and which stretch of a long channel is loaded. Draws nothing, asks nothing. |
| `src/talk.ts` | The messages around wherever somebody reads, a thread, and where to begin |
| `src/outbox.ts` | Messages on their way out, and their files before them |
| `src/carried.tsx` | What hangs on a message: pictures, files, and a live card for each thing it leads to |
| `src/doing.ts` | Everything somebody does, and what it looks like before the server has answered |
| `src/commands.ts`, `src/folder.tsx` | What a line after a slash means, and what happens in the folder. The first draws nothing. |
| `src/polls.tsx` | Asking everybody something, and what they said |
| `src/list.ts` | The list of the Chat app: what stands where, and which one is next. Draws nothing, asks nothing. |
| `src/app.tsx`, `src/begin.tsx` | The Chat app, and how a talk or a channel begins |
| `src/channel.tsx`, `src/thread.tsx` | The page, and a thread beside it. On a phone a thread is a page of its own. |
| `stand-in/` | A small version of the driver and made-up channels, to try the screens on. `manifest.json` is written by the real driver, and a test says when it is out of date. |

- **A channel is cut into blocks of 50 numbers.** At most six are on the page. A block is always the same question, so what was seen once comes from this device.
- **A message is on screen from the moment it is sent**, and stays there until the channel itself has it. If it was refused it stays, also after closing the app.
- **It opens at the first message that is new**, or at the end for somebody who was never there. The line above what is new does not move while they read.

- **The app is a list and the same page of a channel.** New things come first: what was said to somebody alone, then mentions, then the rest. After that people, then each folder with its channels. The one that is open keeps its place while somebody reads.
- **A file that somebody brings to a channel becomes a file in its folder**, and the message has its ref. Without Write in that folder, and between a few people, it stays with the message. Either way the message is on screen at once, and goes when its files have arrived.
- **A link to something here gets a card** that says what is going on with it right now. Whoever cannot open it sees only the words.
- **A line after a slash** uses an action of something beside the channel: `/season quick_add Lift the boats friday 9:00`. Words in quotes and `name: value` fill the fields, and what is left goes to the next one that is needed. If something is missing, its form opens with what was written. The chat driver never hears of it.
- **What happens in the folder** stands between the messages as quiet lines, if an Admin turned that on in About. It comes from the log of the core, so everybody sees only what they can open.
- **What goes out later** stands at the end of the talk, under its day, and only its writer sees it. It can go now, at another time, or not at all.
- **The app begins with the conversation that was open last**, or the most urgent one. It counts as read only once somebody does something in it.
- **`Messages` in somebody's own folder** has the conversations they started. It is limited to its own list, so sharing the own folder does not share them.
- **Alt with the arrows** goes to the next conversation, also while writing. With Shift it goes to the next one with something new.

`pnpm --dir apps/web dev`, then `/apps/chat` or `/at/projects/crew/harbor`. With `?large` there is a channel `log` with 100,000 messages.
