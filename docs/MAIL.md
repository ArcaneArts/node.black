# Mail

Status: the driver is written and tested against servers on the same computer. It has never talked to a real provider. The screens come next. The code is [`drivers/mail`](../drivers/mail/src/lib.rs).

An inbox is a node. It belongs to an account somewhere else, so the truth is on that server. We keep a copy of everything and send changes back. Deleting the node only lets go of the account.

Share an inbox with Write and it is a shared address. Nothing else has to be set up for that.

## Connecting

Give an address and a password. The servers are found like this, in this order:

1. A short list of large providers, in the program itself.
2. What the domain says about itself, at `autoconfig.` or in `.well-known`. The address is not sent along.
3. The names nearly everybody uses, such as `imap.example.org`. No password is sent while trying.
4. You type them in.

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

## What strangers write

Everything that arrives is read [in a process of its own](FORMATS.md#reading-a-file-from-somebody-else). What a server says has limits on size, depth and time. A message made to trick somebody gets a warning when:

- the name of the sender has somebody else's address in it
- answers would go to another domain
- the server found that it does not come from where it says

Text aimed at an AI is only text. Nothing in a message is ever carried out.

**Notes between colleagues are comments on a message.** Comments belong to the core, and the driver cannot read them. So there is no way for one to end up in a mail.

## Below an inbox

| Path | What |
| --- | --- |
| `m4k…/2-report.pdf` | A file that came with a message |
| `m4k…/message.eml` | The whole message, as it arrived |
| `m4k…/page.json` | What a screen shows: text, invitation, warnings, how to unsubscribe |

On disk an inbox is a folder of `.eml` files.

## Gmail

Gmail has one folder with everything, and labels. We read that folder, the trash and spam, and take the labels from it. A label is a label here too, and "Inbox" is one of them. This was tested against our own server that behaves like that.

## The server for tests and the demo

[`drivers/mail/testserver`](../drivers/mail/testserver/src/lib.rs) is a small mail server with IMAP and SMTP. It listens on this computer only and refuses every address it does not have, so nothing can leave through it. With a folder to keep things in, it has the same mail and the same numbers after a restart, and it does not start if some of that is missing. It can also be slow, hang up at any byte, lack what others have, number everything again, and say things that are not true.

## How it was tested

- The [test kit](DRIVERS.md#how-drivers-are-tested), on a live connection.
- Changes on both sides, against a modern server, an average one, one with nothing but the basics, and one like Gmail. After each, both sides are compared message by message.
- The connection cut at 20 different places, and after the server did something but before it said so.
- Six kinds of lies, such as a message of four billion gigabytes.
- Sending: stopped in time, stopped too late, refused, refused for now, cut off, taken without a word, and found interrupted after a crash.
- Four messages of one conversation, arriving in each of the 24 possible orders.
