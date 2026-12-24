# Known problems

What does not work yet, or not well. One line each, under its area, with what happens and when. Anything that loses data or lets someone see what they should not does not belong here: it gets fixed.

## Storage

- Notices that were seen are never removed. One row each, so it takes years to matter.
- Changing contents and records of one node takes two saves.
- What programs such as Git write in a node's folder is not flushed by the store.

## Chat

- A status for each person, and quiet hours for everything at once, wait for the core. A single channel can be quiet until a moment.
- Every message gives search its sender and whether it has a file. Asking search for those waits for the core.
- What a message said before it was edited or deleted stays in the history of the channel, for everyone who can open it.
- A direct message belongs to whoever started it. If that person is removed, it goes to whoever gets their things, like the rest of their folder.
- Two people who start a direct message with each other at the same moment get two.
- For somebody who never opened a channel of 100,000 messages, the first count of what is unread takes about a second.
- Emoji of your own are not there yet.

## Drafts

- Zooming a picture with a trackpad in Safari was written and never tried there.

## Components

- Only tried in Chromium. Safari and Firefox have not been looked at.
- `Thread` keeps every message it was given in the page. It skips drawing the ones out of sight, and was only tried with a handful.
- `Board` draws all its cards, and was never measured with many.
- A finger that holds a card on a `Board` lifts it, so on a phone its menu is only on the page of the card.

## File formats

- On Windows, the process that reads files has no limit on memory yet and can still open files. Nothing was tried there.
- Mail that wraps its lines for old programs (`format=flowed`) keeps those line breaks in its text.
- An attachment that Outlook packed into `winmail.dat` is shown as that one file.

## Client

- Answers that are kept on a device stay there until the browser clears them. Nothing removes old ones yet.
- Without a connection, search and the lists that were never opened are empty.
- `browserKeep`, which keeps things in the browser, was written and not tried yet. The tests use one in memory.
