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

## Tables

- Sorting or filtering by a formula, a count or people reads every row. See the README of the driver for how long that takes.
- A count over another table cannot look at something that is a count itself there. The cell says so.
- A running number is given out again if the last row was removed before the next was added.
- A form cannot ask for a relation, and rules that change other rows do not run for an answer.
- Undoing something does not run rules, and neither does taking it back again.
- A status stays a status. Turning another column into one means adding a status and moving the values.
- Commas in the name of somebody break the name in two when it is pasted.
