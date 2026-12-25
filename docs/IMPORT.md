# Bringing things in

Status: Slack, Trello, Notion and Google work, on exports we wrote ourselves. The code is [`crates/nbk-import`](../crates/nbk-import/src/lib.rs), with the readers in [`nbk-formats`](FORMATS.md#exports-of-other-services) and the screens in [`packages/import`](../packages/import/index.ts).

Take your things out at the other service, and bring in the file you got. You see what is in it before anything is made.

```text
In the app       Add, From another service. Or open the file and press "Bring it in".
In a terminal    nbk import "Tidewater Slack export.zip" /projects, after nbk login
An AI, a script  read_export, then run_import, and imports to see how far it is
```

We never ask the other service anything. Whatever is not in the file does not come over.

## What comes over

| From | Becomes | Comes along | Does not |
| --- | --- | --- | --- |
| **Slack**, the `.zip` | A folder with a channel for each channel | Messages with their time and the name of who wrote them, threads, reactions, edits, topics, links from one channel to another, what apps wrote | Files, which are only links in there. Lines such as "Kim joined". What a message said before it was changed. The pictures of emoji a company made itself. Canvases, and what was flagged. |
| **Trello**, the `.json` | A table with a status for each list | Cards with their text, labels, names, dates, checklists, comments, own fields, archived ones, links from one card to another. A board and a calendar to look at them. | Files, which are only links in there. Comments older than the last 1,000 things that happened. Covers, stickers, votes and automation. |
| **Notion**, the `.zip` as "Markdown & CSV" | Notes in folders, and a table for each database | Pages with their checklists, tables and pictures. Links from one page to another, also to a row. Databases with fitting columns, and the page of each row as its text. | Comments, history and who wrote what. More than one view of a database. An export as HTML. |
| **Google**, the `.zip` from Takeout | A folder with a folder for each service | Documents in their folders. Calendars as calendars. The notes of Keep as notes, with labels, pictures and what was ticked. Contacts and mail as the files they are, which open here. | Who has access, comments, older versions. Notes in the trash. Mail as an inbox, because an inbox belongs to an account at a mail server. A Takeout as `.tgz`. |

What is left out of your file is counted and listed, before and after.

**A large Takeout comes in several files.** Bring in one after the other. Each makes a folder of its own.

**Columns of a Notion database** come from what is in the cells, as for any CSV file. If a guess is wrong, change the type of the column. People in it stay names.

## People

Whoever is in the file has no account here, and we do not guess. So people stay names: on a message with an empty ring in place of a face, and in Trello as a column of names. Somebody here with the same name is somebody else.

**Nobody can put words in somebody's mouth with this.** A file can say anything. So a message says that it was brought in, by whom and from where, on screen and in the activity list, and nobody can change it afterwards. Everything else, such as a page or a card, is made by whoever brings it in, and its history says so. A text from outside cannot mention anybody here or lead to anything here.

## What was private stays private

Some exports of Slack have private channels and direct messages in them. They are left out unless you tick them. Then they go into a folder of their own, in your own folder, that only you can open. If somebody else could open it, for example because you shared your folder, nothing of it is brought in.

The file has them as well. Its page says so if others can open it, and a file you send with "From another service" goes into your own folder.

## Stopping, going on, taking back

- **It runs at the server.** You can leave the page, close the app or end the command.
- **Going on makes nothing twice.** That holds after a stop, a full disk, or a server that lost power. Every step has an ID that is the same each time, and the core gives the first answer again.
- **All of it is one step to take back.** An import makes one new folder, or one table, and "Take it back" puts that in the trash. Private conversations are a second one.
- **You can only bring in what you could write by hand.** The import does everything as you, so access, quota and history are as always. If somebody takes your access away meanwhile, it stops.

## A file from outside

It is read [in a process of its own](FORMATS.md#reading-a-file-from-somebody-else) that can reach nothing, for at most two minutes and with 1 GB of memory for each piece. The path of a file in a zip leads nowhere, whatever it says. What a server gets is a copy without a name, which is gone when the import ends.

## How it was tested

With exports we wrote ourselves, from what [Slack](https://slack.com/help/articles/220556107-How-to-read-Slack-data-exports) and [Trello](https://support.atlassian.com/trello/docs/exporting-data-from-trello/) say about theirs. **No real export was ever tried**, and that is the first thing worth doing.

- The program was killed in the middle of an import, twice in a row, and the result compared message by message.
- The same with 750 pages of Notion that lead to each other, and with 700 files of Google.
- Files that stop halfway, days that make no sense, 20,000 messages in one channel, names and texts made to look like something here.
- 20,000 messages took 4.5 seconds on GitHub's Linux machine, and 20 on a Mac that was busy with other work.
