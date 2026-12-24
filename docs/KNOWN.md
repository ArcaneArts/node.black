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

## Search

- Of one text, 16 MB are indexed. What comes after that is not found.
- Two words that are more than 32 KB apart in a long text do not find it together, unless one of them is in its name.
- Words that nothing has anymore stay in the list for typing mistakes until the index is made again. They lead nowhere and cost a little time.
- A typing mistake in the first two letters of a word is only found if those two were swapped or the first is missing.
- `before:` and `after:` read years, months and days. `last week` is looked for as text.
