# The QA guide

Status: being put together. Each part is written by whoever built it, from steps they did themselves. It is finished when somebody has gone through all of it on a fresh copy.

Everything there is to try, by app. Each step has an ID, so a list of problems can say `CAL-12` and nothing more. A step says what to do, and then what should happen.

## Start

```sh
nbk demo --reset
```

It prints the address, who can sign in, and the password they all share. [The demo](DEMO.md) says who the people are. Nothing in it reaches a real account.

## The parts

They are in the order a new person would meet things. Each stands alone.

| Part | IDs | What is in it |
| --- | --- | --- |
| [The tree and the first day](qa/tree.md) | `TREE-` | Signing in, moving around, adding, naming, moving, the trash, undo, history |
| [People, sharing and AIs](qa/people.md) | `WHO-` | Access, limited folders, invitations, avatars, notices, your account |
| [Files](qa/files.md) | `FILE-` | Opening every format, thumbnails, archives, editing text and tables |
| [Notes](qa/notes.md) | `NOTE-` | Writing, links, pictures, comments, two people in one note |
| [Calendar](qa/calendar.md) | `CAL-` | Views, repeating events, invitations, free and busy, other calendar apps |
| [Mail](qa/mail.md) | `MAIL-` | Reading, writing, rules, a shared inbox, all on a mail server of the demo's own |
| [Code](qa/code.md) | `CODE-` | Browsing, pull requests, review, `git clone` and `git push` |
| [Tables](qa/tables.md) | `TAB-` | Columns, views, a row as a page, forms, rules, pasting from Excel |
| [Chat](qa/chat.md) | `CHAT-` | Channels, threads, direct messages, mentions, cards, files |
| [Search](qa/search.md) | `FIND-` | Words, filters, what other people must not find |
| [The desktop app and synced folders](qa/desktop.md) | `DESK-` | The tray, a real folder on disk, no connection, Finder |
| [The phone apps](qa/phones.md) | `PHONE-` | Seven apps on the iPhone simulator and the Android emulator |
| [The command line, scripts and AIs](qa/ai.md) | `AI-` | `nbk`, HTTP and MCP |
| [Small apps](qa/small-apps.md) | `APP-` | Opening one, what it asks for, having an AI make one, and what it must not do |
| [Backup and restore](qa/safe.md) | `SAFE-` | Copies, restoring, taking everything out, encryption |
| [One day of work](qa/day.md) | `DAY-` | One story through all of it |

What does not work yet is at the end of each part and in [KNOWN.md](KNOWN.md).
