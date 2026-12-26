# Bringing things in

Status: Google, Notion, Slack and Trello work, on exports we wrote ourselves. The code is [`crates/nbk-import`](../crates/nbk-import/src/lib.rs), with the readers in [`nbk-formats`](FORMATS.md#exports-of-other-services) and the screens in [`packages/import`](../packages/import/index.ts).

Take your things out at the other service, and bring in the file you got. You see what is in it before anything is made.

```text
In the app       Add, From another service. Or open the file and press "Bring it in".
In a terminal    nbk import "Tidewater Slack export.zip" /projects, after nbk login
An AI, a script  read_export, then run_import, and imports to see how far it is
```

"From another service" asks where your things are now, and then says step by step how to get the file there, with a link to what the service says itself. Those menus change, so the steps have a date in [the code](../packages/import/src/steps.ts).

We never ask the other service anything. Whatever is not in the file does not come over.

## What comes over

| From | Becomes | Comes along | Does not |
| --- | --- | --- | --- |
| **Slack**, the `.zip` | A folder with a channel for each channel | Messages with their time and the name of who wrote them, threads, reactions, edits, topics, links from one channel to another, what apps wrote | Files, which are only links in there. Lines such as "Kim joined". What a message said before it was changed. The pictures of emoji a company made itself. Canvases, and what was flagged. |
| **Trello**, the `.json` | A table with a status for each list | Cards with their text, labels, names, dates, checklists, comments, own fields, archived ones, links from one card to another. A board and a calendar to look at them. | Files, which are only links in there. Comments older than the last 1,000 things that happened. Covers, stickers, votes and automation. |
| **Google**, every `.zip` from Takeout | A folder with a folder for each service | [See below](#google) | Who has access and older versions. Names of people in photos. What you threw away. A Takeout as `.tgz`. |
| **Notion**, the `.zip` as "Markdown & CSV" | Notes in folders, and a table for each database | Pages with their checklists, tables and pictures. Links from one page to another, also to a row. Databases with fitting columns, and the page of each row as its text. Relations lead to the same rows as before, also into another table, and files in a column lead to the file. | Comments, history and who wrote what. More than one view of a database, and what a formula was. An export as HTML. |

What is left out of your file is counted and listed, before and after.

**Columns of a Notion database** come from what is in the cells, as for any CSV file. If a guess is wrong, change the type of the column. People in it stay names. A relation that Notion wrote down on both sides is one relation here too: it is changed in one of the two tables, and the other one shows it. What a column led to and is not in the file is counted.

**Rows with the same name**, such as a meeting every week, get their own page back, because the values at the top of the page say which row it is. If two rows are the same in everything, their pages go in order.

**`Private & Shared`** and the name of a team space are folders that Notion puts around everything. If there is only one, it is left out.

## Google

| In a Takeout | Here |
| --- | --- |
| **Drive** | The files in their folders, with the day they were changed. Documents, sheets and slides come as Word, Excel and PowerPoint files, and those open here. |
| **Photos** | Each picture once, in the folder of its year, with the day it was taken. An album is a folder with links to them, under its whole name. What was written under them is in a note beside them. |
| **Calendar** | A calendar for each |
| **Keep** | A note for each, with labels, pictures and what was ticked. Archived ones are in a folder. |
| **Tasks** | A table for each list, with what is due and what is a part of what |
| **Chat** | A channel for each conversation, with threads, reactions and files. Only if you tick them, and then [only for you](#what-was-private-stays-private). |
| **Mail** | An inbox that only you can open, with your labels, what was unread and starred, and the conversations Gmail made. It has no address, so it cannot send. An address can be added to it later. |
| **Contacts** and all others | The files they are. `.vcf` files open here. |

**It comes in several files.** Bring in all of them at once, or put them in one folder and open any. They are read as one, so a photo in the first finds its date in the third. If a number in the middle is missing, it says which. It cannot know about one that is missing at the end.

**Nothing is copied first.** A Takeout can be several files of 50 GB. We read the list of each and then only the part that is needed, so the server needs room for the files and for what comes out of them, and no more.

**Mail is never unpacked.** All of it is one file in the archive, often the largest. It is read as a stream, cut into pieces of whole letters, and put into the inbox piece by piece. How far it is counts in megabytes, because nobody knows the number of letters before the end. Wherever the rest of the Takeout goes, the inbox goes into your own folder. If somebody else can open everything in there, leave the mail out, or it stops with that reason.

**Folders are known by what is in them.** Google names them in the language of the account: `Photos from 2019` is `Vuosi 2019` in Finnish.

**Dates.** Something that is older than today keeps its day, also in lists and when you sort. Its history still says who brought it here and when. Google writes the day of the export on some files. Those get the day of the import, because the other one would say nothing.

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

It is read [in a process of its own](FORMATS.md#reading-a-file-from-somebody-else) that can reach nothing, for at most two minutes and with 1 GB of memory for each piece. The path of a file in a zip leads nowhere, whatever it says. A zip whose files lie on top of each other is refused, because a small one could fill any disk that way. What a server gets from Slack, Trello and Notion is a copy without a name, which is gone when the import ends. A Takeout is read where it is.

## How it was tested

With exports we wrote ourselves, from what [Slack](https://slack.com/help/articles/220556107-How-to-read-Slack-data-exports) and [Trello](https://support.atlassian.com/trello/docs/exporting-data-from-trello/) say about theirs. **No real export was ever tried**, and that is the first thing worth doing.

- The program was killed in the middle of an import, twice in a row, and the result compared message by message.
- The same with 750 pages of Notion that lead to each other, and with 700 files of Google in two archives.
- 50,000 files of Google Photos in three archives: read in 4 seconds, and all there after 82, on the same Mac, with 110 MB of memory.
- 200,000 letters in one mailbox: all there after six and a half minutes, on the same Mac, with the files of the test in memory. On its real disk it takes [far longer](KNOWN.md#bringing-things-in). A mailbox of 3,000 was killed twice on the way, with a letter of 23 MB in it, and none was missing or there twice.
- What a Takeout looks like comes from [Google's help](https://support.google.com/accounts/answer/3024190) and from programs that others tried on theirs. Google does not describe the inside of Photos, Keep and Chat.
- 50,000 pages of Notion, half of them rows of one table that all have the same name. Each had its own text and led to the right next one. That took three and a half minutes in a slow build on a busy Mac, and 260 MB of memory.
- What Notion's files look like comes from [their help](https://www.notion.com/help/export-your-content) and from others who read them, because Notion does not describe the inside.
- Files that stop halfway, days that make no sense, 20,000 messages in one channel, names and texts made to look like something here.
- 20,000 messages took 4.5 seconds on GitHub's Linux machine, and 20 on a Mac that was busy with other work.
