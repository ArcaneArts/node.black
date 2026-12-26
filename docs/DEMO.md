# The demo

Status: `nbk demo` starts and is filled with people, access, files, chat, calendars, tables, forms, a repository with pull requests, comments, notices and mail. The code is [`crates/nbk-demo`](../crates/nbk-demo/src/lib.rs).

```sh
nbk demo            # starts it, and keeps what you do there
nbk demo --reset    # starts over
nbk demo --lan      # also for phones and computers in the same network, and says where
```

It prints a link for each person, such as `http://localhost:4748/in/dana-k7qf93`, and a key for an AI that works as Claude. Opening a link is all it takes to be that person, as often as you like and until you start over. On another device or in an app, type only the end of it as the code. With `--lan` the terminal also shows a picture that the camera of a phone reads.

Nobody here has an authenticator app, and nobody needs one. Where a real organization asks whether it is still you, the demo has a button for that. You can add a passkey or an app to one of these people, and it works like a real one. A demo from before 26 December 2026 has to be made again with `--reset` for that.

 Everything is in a folder of its own, beside the one of `nbk serve`, and it uses another port. So it never touches a real organization.

`--reset` only clears a folder that was empty when the demo took it and has the demo's mark in it. Anything else is left alone, and so is a demo that is running.

## Tidewater

Six people build small rowing boats. In three weeks they open orders for a new one, the Plover: 3.4 meters, 39 kilos, finished or as a kit. Before that, people can book a test row, and the booking service has to be ready for it.

| Who | What they can do | Good for trying |
| --- | --- | --- |
| Dana | Admin of everything | What even an Admin cannot open: other people's own folders |
| Sam | Admin of the booking folder, and looks after Claude | Code, and what an AI did |
| Lee | Admin of the workshop | "Only this folder": sees the files in `money`, and not the invoices |
| Mika | Admin of the launch folder | Sharing with somebody from outside |
| Ines | Admin of avatars and money | Letting people in without running everything |
| Jo | Reads most things, writes in some | Read next to Write |
| Noor | From outside, one folder, until a week after the launch | How little a guest sees |
| Claude | Write in `booking` and `launch`, Read in `workshop`, nothing else | No person signs in here, only an AI. Lee has one as well, beside them, which can do what Lee can |

**Mail** works between these people and whoever is in their inboxes. A small mail server of the demo's own holds the accounts and keeps the letters. It listens on this computer only and refuses every address it does not have, so nothing can leave. There is a shared inbox, `support`, and one each for Dana, Sam and Lee. A fifth one, `hello` in the launch folder, has no account there. Its address, `hello@plover.example`, is on the domain below, and only what it sends goes out through that server. Its ports are 4749 for IMAP and 4750 for SMTP, or two others if one of these is taken on the first start. `nbk demo` says which.

**The boathouse disk** is a [folder on another server](ELSEWHERE.md): a small WebDAV server that the demo starts itself, on port 4751 or another one. Its files are in a real folder beside the rest of the demo, and `nbk demo` says where. Whoever changes one there, in Finder for example, is somebody else who works on that disk.

**Three folders look different**: `workshop` is teal, `launch` is orange with a rocket on it, and `booking` has a small picture.

**A domain** of the new boat, `plover.example`, in the launch folder. The demo is its name server, at `127.0.0.1:4753` or at a free port if that is taken, and only this computer can ask: `dig @127.0.0.1 -p 4753 www.plover.example`.

**Two vaults.** `Team` in the launch folder has the sign-ins of the team, and asks who you are. `Booking service` in the booking folder has the variables of the service, and does not. Every password in them is made up.

Also in there: the code of the booking service with two pull requests that were merged and two that are open, a list of tasks where something is late, a list of bugs with a form to report one, a form for test rows that anybody can fill in with a link and one for taking a boat out, a table with a formula and a rule, two automations of which one goes by the clock, somebody who waits for access, two limited folders, a share that has ended, notes that lead to each other, Sam's journal and two templates, links from one place to another, things in the trash, a change that was taken back, a file that five people changed, and a picture folder with a quota.

**Every date counts from the day it is first started.** The launch is always three weeks away, and there is always something this week. What happened before today happened on working days.

## Much more than anybody has

```sh
nbk demo --large files,rows          # any of the parts below
nbk demo --large files=1000          # with a number
```

For [measuring](SPEED.md). It adds a folder called `large`, is kept apart from the usual demo, and says how long each part took.

| Part | What it makes, if no number is given |
| --- | --- |
| `nodes` | 2,000,000 files and folders, spread as people do it: half of the folders hold three files or fewer, and the largest thousands |
| `files` | 50,000 files in one folder |
| `rows` | A table with 100,000 rows and some 20 columns, with a relation, a formula and a count |
| `messages` | A channel with 100,000 messages |
| `events` | A calendar with 20,000 events, some repeating |
| `mail` | An inbox with 200,000 letters, three to a conversation |
| `commits` | A repository with 100,000 commits and 5,000 files |
| `people` | 50 colleagues who can open some of it, and Vera, who was given some 500 small things one by one |

All of it goes through the same operations as everything else, in steps as large as they allow. Files have no large step, so 64 callers make them side by side. Letters go in one after the other. The repository gets its history in one push. Many files share their contents, because two million blobs of their own would say nothing more about the tree.

It never waits for the disk until all of it is there, like the usual demo.

## How it is made

[`fill`](../crates/nbk-demo/src/lib.rs) plays three months into an empty tree through the operations every door uses, as the people who would have done it. A [clock](../crates/nbk-demo/src/clock.rs) stands at the time of each step and goes back to the real time at the end. Nothing is written into the store directly. So history, undo and access are what they would be, and a mistake in the script is refused like anybody else's. While it was written, the core refused Jo in a channel and Claude in the handbook, because nobody had given them access.

- Nothing waits for the disk while it is made. All of it is flushed once, at the end, and until then the folder [cannot be opened](DESIGN.md) by anybody. If the program ends before that, the next `nbk demo` starts over.
- The texts are in [`content`](../crates/nbk-demo/content), as the files they become. Conversations and letters are plain text with a line for each message.
- `{{date 3}}` in a text is the third working day after the start, and `{{ref /launch/launch brief.md}}` is a ref to what was made there.
- Pictures, PDFs, Office files, the archive, the foghorn, a film, a font and a letter with attachments are made by [our own code](../crates/nbk-demo/src/make), so nothing has to be shipped. Every picture is painted by a formula.
- There is at least one file of every kind that opens on its page, so each can be tried.

**To add a kind,** write one file in [`parts`](../crates/nbk-demo/src/parts) and name it in `mod.rs` with the kind of node it needs. It is left out while no driver brings that kind.

## A day of work

[A test](../crates/nbk-cli/tests/demo/day.rs) over the real server. Every step is checked from the outside, also as Noor, who must not see it: by opening it, in the activity, in the list of changes, in notices and by searching. It was tried with a leak put in on purpose, twice, and noticed both.

Not in it yet: that the message shows the task (step 2) and that things show the note (step 10), because the core cannot say yet what points at something. The live card of step 6 is for a test of the app. The task is marked as done by hand, not by a rule.

| # | Who | Does | Then |
| --- | --- | --- | --- |
| 1 | Jo | Writes in the booking chat that people ask which boat is theirs | Sam and Claude see it. Noor gets nothing, not even a count |
| 2 | Sam | Makes a task out of that message | The task links to the message, and the message shows the task |
| 3 | Sam | Gives the task to Claude | Claude has one notice. It cannot open what the task does not lead to |
| 4 | Claude | Pushes a branch and opens a pull request that names the task | History says Claude. The task shows the pull request |
| 5 | Claude | Tries to merge it | Refused, because the branch is protected and nobody approved |
| 6 | Sam | Sends the pull request to the chat | A live card for Sam and Jo. Whoever has no access sees a link and no title |
| 7 | Mika | Asks for a change on one line | Claude has a notice, answers and pushes again |
| 8 | Sam | Approves and merges | The task is done by its rule. A clone has the change |
| 9 | Sam | Puts the release in the launch calendar and invites Jo and Noor | Jo says yes. Noor sees the event, and nothing else of the calendar |
| 10 | Dana | Writes a note with the decision, with links to all of it | Each of them shows the note as something that points there |
| 11 | Mika | Shares the note with Noor | Noor can read it. The links in it lead to "no access" and tell no names |
| 12 | Everybody | Searches for a word that is in all of it | Everybody finds what they can open, and the counts fit that |
| 13 | Dana | Takes back everything Claude did since the morning | What Sam merged stays, and is listed as left alone |
