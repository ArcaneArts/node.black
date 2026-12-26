# The QA guide

Status: written, each part from steps that whoever wrote them did. The phone apps only have their start.

Everything there is to try, by app. Each step has an ID, so a list of problems can say `CAL-12` and nothing more. A step says what to do, and then what should happen.

## Start

From a fresh copy, with Rust, Node 24 and pnpm there:

```sh
rustup target add wasm32-unknown-unknown
pnpm install && pnpm --filter @node-black/web build
cargo run --release -p nbk-cli -- demo --reset
```

Add `--lan` to try it on a phone as well. It says at which addresses the phone finds it. Building takes a few minutes the first time. After that the program is `target/release/nbk`, and the steps in here call it `nbk`.

It prints the address, and a link for everybody in it. Open one to be that person. [The demo](DEMO.md) says who the people are. Nothing in it reaches a real account.

## The parts

They are in the order a new person would meet things. Each stands alone.

| Part | IDs | What is in it |
| --- | --- | --- |
| [The tree and the first day](qa/tree.md) | `TREE-` | Signing in, moving around, adding, naming, moving, the trash, undo, history |
| [People, sharing and AIs](qa/people.md) | `WHO-` | Access, limited folders, invitations, avatars and their ways in, notices |
| [Files](qa/files.md) | `FILE-` | Opening every format, thumbnails, archives, editing text and tables |
| [A folder on another server](qa/elsewhere.md) | `AWAY-` | Connecting S3, SFTP, WebDAV or FTP, both sides changing things, a server that is gone |
| [Word files](qa/word.md) | `WORD-` | Changing a Word file on its pages, versions, two people, what is kept |
| [Notes](qa/notes.md) | `NOTE-` | Writing, links, pictures, comments, two people in one note |
| [Calendar](qa/calendar.md) | `CAL-` | Views, repeating events, invitations, free and busy, other calendar apps |
| [Mail](qa/mail.md) | `MAIL-` | Reading, writing, rules, a shared inbox, all on a mail server of the demo's own |
| [Domains](qa/domains.md) | `DNS-` | Records, zone files, name servers, when it runs out, two servers |
| [Vaults](qa/vaults.md) | `VAULT-` | Passwords, codes, variables, encrypted vaults, other password managers |
| [Code](qa/code.md) | `CODE-` | Browsing, pull requests, review, `git clone` and `git push` |
| [Tables](qa/tables.md) | `TAB-` | Columns, views, a row as a page, forms, rules, pasting from Excel |
| [Forms](qa/forms.md) | `FORM-` | Questions with conditions, answers, a link that anybody can fill in |
| [Chat](qa/chat.md) | `CHAT-` | Channels, threads, direct messages, mentions, cards, files |
| [Calls](qa/calls.md) | `CALL-` | Talking in a channel or a direct message, cameras, a shared screen |
| [Automations](qa/automations.md) | `AUTO-` | One that works already, who gets nothing through it, by the clock, one of your own |
| [Search](qa/search.md) | `FIND-` | Words, filters, what other people must not find |
| [The desktop app and synced folders](qa/desktop.md) | `DESK-` | The tray, a real folder on disk, no connection, Finder |
| [From computer to computer](qa/direct.md) | `NEAR-` | Large files between computers in one network, and turning that off |
| [The phone apps](qa/phones.md) | `PHONE-` | Six apps on the iPhone simulator and the Android emulator |
| [Computers](qa/computers.md) | `COMP-`, `RUN-` | Joining, what a computer allows, who uses it, running jobs, terminals, files, screens, workflows of repositories |
| [Bringing things in](qa/import.md) | `IMP-` | What Slack, Trello, Notion and Google give people who leave |
| [An app for one job](qa/one-job.md) | `ONE-` | Its list, its bell, its search, and the way to the other apps |
| [The command line, scripts and AIs](qa/ai.md) | `AI-` | `nbk`, HTTP and MCP |
| [Small apps](qa/small-apps.md) | `APP-` | Opening one, what it asks for, having an AI make one, and what it must not do |
| [Backup and restore](qa/safe.md) | `SAFE-` | Copies, restoring, taking everything out, encryption |
| [One day of work](qa/day.md) | `DAY-` | One story through all of it |

What does not work yet is at the end of each part and in [KNOWN.md](KNOWN.md).

## Decisions you may see differently

These were made without you. Each can still be changed, and the third column says to what. The numbers are the ones in [DECISIONS.md](DECISIONS.md), where the reasons are.

| | How it is now | The other way |
| --- | --- | --- |
| A5 | Commenting needs Write | A fourth level between Read and Write |
| A40 | Whoever can open a channel is in it. Nobody is invited, and nobody leaves | Members, as in Slack |
| A316 | Anybody makes an avatar, and looks after it until a person signs in to it | Only whoever manages avatars |
| A319 | Whoever looked after an avatar loses its folder when a person comes | They keep it, and the person has to throw them out |
| A320 | An AI needs a person with a passkey for four things: connecting something, inviting, moving a way in, and opening the own network | Nothing is asked for, and a stolen key can make more keys |
| A311 | An AI can make a link for anybody where its avatar can. The link ends with the AI | Only a person makes one |
| A312 | A computer trusts the person behind a name, and not whoever signs in to that avatar later | The avatar, whoever that is |
| A65 | A browser stays signed in for 90 days, and an app until it is cut off | Shorter, or until it was not used for a while |
| A158 | After ten wrong codes from strangers, a new computer needs two codes in a row | A wait, which lets a stranger lock you out |
| A159 | Whoever starts the server can let anybody in, with `nbk serve --let-in` | Nobody can, and an Admin without a way in has lost the organization |
| A70 | Text has no "Edit" button. Who may change it types where they read, and it saves by itself | A mode for reading and one for writing |
| A72 | Pictures from other servers wait until you ask for them, in mail and in documents | Load them from people you know |
| A73 | A direct message lives in the folder of whoever started it | A place that belongs to nobody |
| A74 | A channel only tells you something when you are called | Every message, or a choice when you first open one |
| A83 | Two people without any server cannot work on one text together | A format of our own beside the file, which other programs then break |
| A94 | On the first start of the desktop app, your own folder is already chosen for syncing | Nothing is chosen |
| A101 | Sorting or hiding a column changes the view for everybody, unless it is "only for me" | Only for you, until you save it |
| A106 | Every new Markdown file is a note. Older ones stay plain files | All of them are notes, or none is until you say so |
| A108 | The Calendar, Chat and other single apps have no tray and do not sync folders on a computer. The main app does | Each app does it alone |
| A112 | An automation acts for whoever turned it on, and stops when somebody changes it | It has an avatar of its own from the start |
| A343 | Going to another week in the calendar jumps there, and its events come in one after the other | It glides there, as it did until 26 December |
| A354 | A quick look at a file or a note counts as opening it after two seconds. Looking at mail or a chat that way marks nothing as read | It never counts, or at once |
| A364 | A color, an emoji or a picture belongs to the thing, and everybody sees the same. Changing it takes Write | Everybody has their own |
| A370 | A calendar has one color, for everybody | A color of your own for a calendar of somebody else, as before |
| A305 | The key that files on disk are encrypted with lies next to them, until somebody moves it with `nbk key` | Ask for a place at the first start, and do not start without it |
| A307 | Names, messages, calendars and the search index are not encrypted on disk | Encrypt the databases as well, which costs speed |
| A195 | If both sides changed a file on another server, theirs keeps the name and ours stands beside it | Ours keeps the name, and theirs stands beside it |
| A197 | Words inside files on another server are only found if an Admin of the folder says so | Always, and some providers charge for that |

## Never tested

Nobody has tried any of this on:

- a real iPhone, iPad or Android phone. Simulators and emulators only
- a real mail account, or a mail server that is not ours
- a real S3 bucket, or an SFTP, WebDAV or FTP server that is not ours
- Apple Calendar, Thunderbird or DAVx5. The calendar door was tried with requests in the shape they send
- a real passkey or security key. The browser played one
- a real authenticator app, and a real camera on one of our pictures
- a real microphone or camera
- Windows and Linux on a desk. GitHub built them once and took pictures, and nothing builds them any more since our checks run on one machine of our own
- Firefox, a screen reader, and text that runs from right to left
- a computer that loses power. Killing the program at every step stood in for that
- a team. The most at once were scripts that acted as people
