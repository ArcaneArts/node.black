# Known problems

What does not work yet, or not well. One line each, under its area, with what happens and when. Anything that loses data or lets someone see what they should not does not belong here: it gets fixed.

## Storage

- Notices that were seen are never removed. One row each, so it takes years to matter.
- A file that only a notice still needs is in nobody's storage total.
- Changing contents and records of one node takes two saves.
- What programs such as Git write in a node's folder is not flushed by the store.

## Drafts

- Zooming a picture with a trackpad in Safari was written and never tried there.

## Components

- Only tried in Chromium. Safari and Firefox have not been looked at.
- `Thread` draws every message it is given. It was tried with 200 at a time out of 100,000.
- On an iPhone, adding older messages while the page still glides may stop the glide. That was not tried on a real one.
- `Board` draws all its cards, and was never measured with many.
- A finger that holds a card on a `Board` lifts it, so on a phone its menu is only on the page of the card.

## File formats

- On Windows, the process that reads files has no limit on memory yet and can still open files. Nothing was tried there.
- Mail that wraps its lines for old programs (`format=flowed`) keeps those line breaks in its text.
- An attachment that Outlook packed into `winmail.dat` is shown as that one file.

## Calendar

- An invitation to one time of a series, without the series, is an event by itself. If the rest arrives later, that is a second event.
- Tasks in a calendar file (`VTODO`) are left out, and the import says so.
- A file that repeats in two ways at once, with two rules or with `EXRULE`, is refused. Programs stopped writing those long ago.
- Reminders by mail, or counted from the end of an event, are kept in the file and do nothing here.
- One event with a reminder of its own has it for all its times.
- Everything a program writes about one of our series after "this and later" goes to that part of it, which is an event of its own to every other program.
- `understand` and `quick_add` know English only.

## Client

- Answers that are kept on a device stay there until the browser clears them. Nothing removes old ones yet.
- Without a connection, search and the lists that were never opened are empty.
- `browserKeep`, which keeps things in the browser, was written and not tried yet. The tests use one in memory.

## Editor

- Never tried on a real phone, in Firefox, with a screen reader, or with text that runs from right to left.
- Find in a page misses a word with a mark in the middle of it, and finds words in the hidden address of a link.
- With several cursors in a page, Enter works only at the main one. In code it works at all of them.
- One table cell is edited at a time. Several cells cannot be selected, and rows and columns move through a menu, not by dragging.
- A table that is the first thing in a list item hides that item's bullet.
- Formulas, `==marked==` words, `:emoji:` names and drawn diagrams are shown as they are written.
- A look that Markdown cannot write is dropped. Bold that ends in a quotation mark right before a letter loses the bold on the mark.
- Comments beside lines of code cannot be reached by a screen reader, because CodeMirror hides that column from it. The list of comments has to offer them too.
- The time a letter takes grows with the size of a page, to about 11 ms at the end of 1 MB. A phone will be slower.
