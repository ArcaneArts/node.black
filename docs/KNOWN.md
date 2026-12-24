# Known problems

What does not work yet, or not well. One line each, under its area, with what happens and when. Anything that loses data or lets someone see what they should not does not belong here: it gets fixed.

## Storage

- Notices that were seen are never removed. One row each, so it takes years to matter.
- Changing contents and records of one node takes two saves.
- What programs such as Git write in a node's folder is not flushed by the store.

## Drafts

- Zooming a picture with a trackpad in Safari was written and never tried there.

## Components

- Only tried in Chromium. Safari and Firefox have not been looked at.
- `Thread` keeps every message it was given in the page. It skips drawing the ones out of sight, and was only tried with a handful.
- `Board` draws all its cards, and was never measured with many.
- A finger that holds a card on a `Board` lifts it, so on a phone its menu is only on the page of the card.

## Client

- Answers that are kept on a device stay there until the browser clears them. Nothing removes old ones yet.
- Without a connection, search and the lists that were never opened are empty.
- `browserKeep`, which keeps things in the browser, was written and not tried yet. The tests use one in memory.

## The tree

- Not built yet, and says so: trash, undo, history, activity and the access log, comments, notices, runners, quotas and totals, secrets, asking for access, finding nodes by kind, "Shared with me", removing a user, protocols of a node's own, and connecting to other servers.
- Two names in one folder can still differ only by letter case. Only exactly the same name is refused.
- Moving a folder looks at everything in it for something limited, which is slow for a very large one.
- Changing something that is yours alone, such as how far you have read, still shows others that the node changed, and when.
