# Mail

Status: the driver is written and tested against servers on the same computer. It has never talked to a real provider. The screens are tested with made-up mail, and the main things on the real program with a mail server beside it. The code is [`drivers/mail`](../drivers/mail/src/lib.rs), with the screens in [`web`](../drivers/mail/web/index.ts).

An inbox is a node. It gets its mail in one of two ways, or both:

- **An address of our own**, on a [domain that is kept here](DOMAINS.md). Mail comes straight to this server and goes out from it. Nobody else has it. See [below](#addresses-of-our-own).
- **An account somewhere else**, such as at Fastmail. Then the truth is on that server. We keep a copy of everything and send changes back. Deleting the node only lets go of the account.

Share an inbox with Write and it is a shared address. Nothing else has to be set up for that. A conversation can be given to one of the people who can open it. They are told, and the others see whose it is.

## Addresses of our own

Status: written, and tested between two servers on one Mac. It has never seen the internet. [What takes the owner](NEEDS-YOU.md#mail) has the steps.

The domain says which addresses there are and where each leads: `sam@example.org` to an inbox, `*@example.org` for everything that nobody else has. An inbox can have several, and several people can have one inbox, because that is ordinary access to the node. `sam+shop@example.org` is `sam@example.org`. `postmaster` and `abuse` always work, and go to the first address there is unless they have their own.

If two nodes say that they have the same domain, only the one that was made first counts. Otherwise anybody in the organization could make a second one, and read and write mail as somebody else.

### Mail that comes in

`nbk serve --mail 0.0.0.0:25 --mail-name mail.example.org` opens the door. Anybody can come to it and say anything, so:

- **It only takes what is for us.** Who has no address here hears that before the letter is sent. It never passes anything on, and there is no way to sign in, so there is nothing to guess.
- **It never answers with a letter.** What it does not want it refuses while the sender is still there. So somebody whose address was made up never gets our "could not be delivered".
- **One letter is one letter.** It ends with CR LF `.` CR LF and with nothing else. A line that ends any other way spoils all of it. Two servers that see different ends can be made to believe that a stranger wrote as your bank, which is called SMTP smuggling.
- **Nobody can fill it.** Everything has a limit: 50 MB for a letter, 512 MB for all that are arriving, 100 people in one, 200 connections, and for one network 10 connections, 300 letters and 1 GB an hour. A slow sender is cut off after a minute of nothing, or 15 minutes for one letter. A [quota](DESIGN.md) on the folder counts too.
- **It says yes when the letter is saved** in every inbox it is for. Before that, the other server keeps it and tries again. The same letter twice is one message.

**Who sent it.** SPF, DKIM and DMARC are checked. The result stands on top of the message, where the [warnings](#what-strangers-write) read it. If the domain in "From" says that forged mail should be refused, it is refused. If it cannot be proven, it goes to spam, and the message says why. The same if it could not be checked, because a forger can make the check take too long. Somebody new whose domain does not vouch for them is asked to come again in a minute. Real servers do, and most programs that send junk do not.

**Junk is learned by hand.** "This is spam" and "Move to inbox" are lessons. After five of each sort, an inbox compares new mail with what it was shown. It learns from its own people only, and nothing leaves it. An answer counts as a sign that a letter was good.

### Mail that goes out

It is signed with the key of the domain (DKIM) and goes straight to the server that the other domain names, encrypted if that one can. A domain that insists on encryption (MTA-STS) gets it, or no letter. The key was made here and [never leaves the core](DRIVERS.md#what-some-kinds-need).

Each server answers for itself, so a letter to five people can reach three. What is left is kept with it:

- **Not now.** Tried again after 1, 2, 4 and more minutes, up to every three hours, for four days. After four hours whoever wrote it hears that it takes long.
- **No, or four days are over.** Whoever wrote it gets an answer in the same conversation that says whom it did not reach, and why. That answer never leaves the inbox. If it reached nobody, it stays in the outbox to be changed.
- **Not known.** Only those who were being told at that moment are in doubt. Everything about [never sending twice](#sending) holds for each of them.

From one address of a domain to another one, nothing goes over the network.

**A server at home** can often receive and not send, because the provider closes port 25, or because large services take nothing from an address at home. So a domain can send through another server that takes a password. The mail is still signed here.

**One inbox may write to 500 people a day**, unless its domain says otherwise. So whoever gets into one cannot send junk to the world and ruin the name of the domain.

### Why not a mail server beside us

The plan was to run [Stalwart](https://github.com/stalwartlabs/stalwart). It is good, and free software. We built on libraries of the same people in place of it:

- **One program, one computer.** A second server has its own store, its own accounts, its own backup and its own updates. Everything that is easy here, such as sharing an inbox, undo or restoring yesterday, would have to be kept in line between the two.
- **The truth would be there and not here.** That is right for an account somebody has elsewhere, and a detour for one of our own.
- **What we need of it is small.** Reading mail, checking who sent it and signing are libraries. The door is about 2,000 lines, and a third of them are tests.

What it has and we do not: IMAP for other mail programs, calendars over CalDAV, clusters, and years of dealing with real junk. Somebody who needs those runs it and connects the inbox to it like to any other server.

## Connecting

Give an address and a password. The servers are found like this, in this order:

1. A short list of large providers, in the program itself.
2. What the domain says about itself, at `autoconfig.` or in `.well-known`. The address is not sent along.
3. The names nearly everybody uses, such as `imap.example.org`. No password is sent while trying.
4. You type them in.

**A mail server at home** has to be allowed by an Admin of the organization first, as [any server in a private network](DESIGN.md#other-servers). On the internet the connection is always encrypted.

We never ask a third party, because that would tell it who has an account where. Both servers are tried with the password before anything is saved. The driver never sees the password, only a [stand-in](DRIVERS.md#what-some-kinds-need).

## Keeping both sides in line

For each message we remember what the server last said about it: where it is, and how it is marked. From that follows everything else.

| Compared with what the server last said | Means | So |
| --- | --- | --- |
| The server says something else now | Another program changed it | We follow |
| We have something else | Somebody here changed it | We tell the server |
| Both | Both changed it | Each mark and each folder counts by itself, so nearly always both changes stay |

It makes no difference how something changed here. An action, an undo and an edit on a plane all go the same way.

**A message keeps its ID.** The ID is made from what never changes about a message. So it is the same after it was moved, after the server numbered everything again, and after the account was connected again. Links and comments stay where they are.

**A message is not gone until every folder was looked at.** If it left one folder, it may be on its way to another.

**A message that the server lists and does not hand over** is written down and asked for again, after seconds at first and later every hour. Until it is here, the inbox says that it is still fetching.

**A folder is only removed on the server when the server says it is empty.** Servers throw away what is in them.

Old mail comes in steps, newest first: the headers of everything, then the messages themselves. Each step is saved together with how far it got. Between two steps, new mail and whatever people did go first.

## Sending

Nothing is sent twice, whatever breaks when.

```mermaid
flowchart LR
  draft[Draft] --> waiting[Waiting] --> sending[Sending] --> sent[Sent]
  waiting --> stopped[Stopped]
  sending --> failed[Refused]
  sending --> unknown[Not known]
```

- **Waiting.** 10 seconds unless you choose otherwise, or until a time you picked. Mail from an AI waits at least 60 seconds, and everyone who can open the inbox is told.
- **Sending.** This is saved before we talk to the server. If the program finds a message in this state when it starts, it was interrupted, and it does not try again by itself.
- **Not known.** The server got all of it and hung up without a word. We look among the sent messages on the server. If it is not there either, we say that we do not know, and you decide.
- **Refused.** If one address is wrong, nobody gets the message. So you can put it right and send it once.

A rule that forwards mail uses the same way out. It does not pass on what another rule sent, so two of them cannot send mail in circles.

## Bringing mail in

An inbox does not need an account. `bring_in` takes a message or a whole mailbox (`.mbox`) from a file, and then the inbox keeps what was in it, can be sorted and searched, and cannot send. If an account is connected later, nothing of it goes to that server. A letter that is there as well is recognized and stays one letter.

The mail of a Takeout gets there [by itself](IMPORT.md#google). For any other mailbox, use the action.

A large mailbox comes in pieces, each with whole messages in it. The same piece again changes nothing, so an import that was cut off can send its last piece once more. The answer says how many messages were `added`, `known` already, and `left_out` because nobody can read them.

**From Google** (Takeout) the labels come along, and the conversations are the ones Gmail made. Google writes its own labels, such as Inbox, in the language of the account. We know those in 73 languages. "Unread" has only been seen in English, German and French, and "Opened" and "Archived" in those we found somebody writing about. A word we do not know stays as a label, so nothing is lost, but such a letter counts as read.

Labels only count if every letter in the file has them. Otherwise a stranger could write into a letter where it should go.

**It says that it was brought in**, by whom and from where, above every letter and in the settings of the inbox. A file can say anything, so that is all we know. Nobody is told about these letters, no rule applies to them, and nothing in them does anything by itself.

## What strangers write

Everything that arrives is read [in a process of its own](FORMATS.md#reading-a-file-from-somebody-else). What a server says has limits on size, depth and time. A message made to trick somebody gets a warning when:

- the name of the sender has somebody else's address in it
- it has the name of somebody you wrote to before, and another address
- it names more than one sender, since servers check only the first
- it does not say who sent it
- answers would go to another domain
- the server found that it does not come from where it says
- a link says one address and leads to another
- it holds more hidden text than the line a mailbox shows before a mail is opened

**A page in a mail is built anew** from [what is harmless](FORMATS.md#html-from-strangers), and shown in a frame that can do nothing. A page without colors or tables of its own looks like the rest of the app.

**Pictures from outside stay out** until you ask for them, for one message or always for one sender. Then our server fetches them, so the sender learns that the message was opened, and not where you are. The address is taken from the message, so nobody can use this to fetch something else. Only real pictures are passed on, judged by their first bytes. Pictures that only count readers are never fetched.

**An AI reads what a person sees.** A mail can hold one text for programs and another page for people. For such a mail the text comes from the page, without what is hidden in it.

Text aimed at an AI is only text. Nothing in a message is ever carried out.

**Notes between colleagues are comments on a message.** They stand below the conversation, in an inbox that more than one person can open. Comments belong to the core, and the driver cannot read them. So there is no way for one to end up in a mail.

## The screens

The Mail app shows every inbox you can open, together or one at a time. A click on an inbox in the tree opens the same app with only that one.

- **The list** says who, what and when, and is bold if something is new. Among several inboxes, a shared one is named. Behind the inbox are what waits for an answer, what you put off, and the rest.
- **A long list** is read in slices of time. New mail only changes the first slice, so nothing moves under somebody who has scrolled down.
- **Sorting shows at once**, for one or for many, and one Undo takes all of it back. It also works without a connection.
- **Writing** happens under the conversation, in a corner, or as the whole page. A new letter comes from your own address, and "From" offers every other one you may write from. Every pause in typing saves it. Without a connection you can still answer, and it goes out when there is one again.
- **A message is shown in a frame of its own.** Nothing in it can run, and it cannot ask any other server for anything.
- **Reading marks it as read for everyone** who shares the inbox, because the server only knows one state. Whoever may only read changes nothing.
- **A message becomes a task or an event** in any table or calendar you can write in. It asks for a day where a table keeps days. A comment leads back to the message.

To see it without a server: `pnpm --dir apps/web dev`, then `/apps/mail`. `?big=100000` adds an inbox with that many conversations.

## Below an inbox

| Path | What |
| --- | --- |
| `m4k…/2-report.pdf` | A file that came with a message |
| `m4k…/message.eml` | The whole message, as it arrived |
| `m4k…/page.json` | What a screen shows: text, page, invitation, warnings, how to unsubscribe. `page-400.json` is the same for a screen 400 pixels wide. |
| `m4k…/picture/2.png` | A picture that the page shows and that came with it |
| `m4k…/outside-400/3.png` | A picture from outside, fetched now |

On disk an inbox is a folder of `.eml` files.

## Gmail

Gmail has one folder with everything, and labels. We read that folder, the trash and spam, and take the labels from it. A label is a label here too, and "Inbox" is one of them. This was tested against our own server that behaves like that.

## The server for tests and the demo

[`drivers/mail/testserver`](../drivers/mail/testserver/src/lib.rs) is a small mail server with IMAP and SMTP. It listens on this computer only and refuses every address it does not have, so nothing can leave through it. With a folder to keep things in, it has the same mail and the same numbers after a restart, and it does not start if some of that is missing. It can also be slow, hang up at any byte, lack what others have, number everything again, and say things that are not true.

## How fast it is

200,000 messages in 100,000 conversations, in the real store. The computer was very busy at the time, with a load of about 180 on 16 cores, so processor time says more than the clock.

| | Took | Processor |
| --- | --- | --- |
| The newest 50 in the inbox, in everything, or in a large folder | under 1.1 ms | |
| One conversation | 0.05 ms | |
| A slice far down in the list, as the screen asks for it | 1.2 ms | 0.5 ms |
| A folder with three conversations | 1.2 to 5 s | 0.15 s |
| Saving all of it | about 10 minutes | 1 minute |

A small folder is slower because the store has no index for what is in a list of values, so it looks at every conversation. The data was in memory, because the disk was too busy to measure anything. `cargo run -p nbk-mail --example speed -- 200000` does it again.

The list was scrolled in a browser with 100,000 made-up conversations. 32 rows are drawn at a time, and a frame typically takes 17 ms.

## How it was tested

Addresses of our own:

- Two whole programs on this Mac with a made-up domain each, and a name server of the test's own as the only one they can ask. It fails if a question is about anything else. Writing, answering, somebody who does not exist, a server that is gone and comes back, an inbox in the trash.
- The door, from outside: 15 ways to ask it to pass something on, six ways to hide a second letter in the first, slow senders, crowds, guessing names, letters without an end, commands slipped in before the encryption, and a disk that is full.
- Who sent it: a bank and a forger on a name server of the test's own. Signatures that leave out the sender, that belong to somebody else, or that lead to a name server that never answers.
- Sending: refused, put off for days, no server there, the next one on the list, hung up without a word, stopped when some have it, a chosen server, the limit for a day, and an address that was taken away in between.
- Junk: twelve lessons, then one of each sort.
- A second domain of the same name, an inbox that asks for keys that are not lent to it, and a folder that is full.

An account somewhere else:

- The [test kit](DRIVERS.md#how-drivers-are-tested), on a live connection.
- Changes on both sides, against a modern server, an average one, one with nothing but the basics, and one like Gmail. After each, both sides are compared message by message.
- The connection cut at 20 different places, and after the server did something but before it said so.
- Six kinds of lies, such as a message of four billion gigabytes.
- Sending: stopped in time, stopped too late, refused, refused for now, cut off, taken without a word, and found interrupted after a crash.
- A server that lists a message a moment before it hands it over, and one that never does.
- A server that is gone for a while. The inbox says so at once, and gets the mail when it is back.
- From one end to the other with `nbk serve`: receiving, answering, taking a sent mail back, sending later, and the program killed in between, also in the middle of sending. Without encryption, because the server for tests has none.
- Four messages of one conversation, arriving in each of the 24 possible orders.
- A newsletter with scripts, a hidden picture, a lying link, hidden orders for an AI, and a file that claims to be a picture. Reading it loads nothing.
- The screens, in Chromium, used the way a person would: only with the keyboard, with a finger, without a connection, with Read only, and on a screen 320 pixels wide. `pnpm --dir apps/web check mail` does it.
- Two people in one inbox, in Chromium, on the real program with the mail server beside it: connecting, answering, a mail as a task and as an event, giving a mail to somebody, talking about it, a rule, and the mail server gone and back. `pnpm --dir apps/web check:server-mail` does it.
