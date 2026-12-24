# Known problems

What does not work yet, or not well. One line each, under its area, with what happens and when. Anything that loses data or lets someone see what they should not does not belong here: it gets fixed.

## Drafts

- Zooming a picture with a trackpad in Safari was written and never tried there.

## Components

- Only tried in Chromium. Safari and Firefox have not been looked at.
- `Thread` keeps every message it was given in the page. It skips drawing the ones out of sight, and was not tried with more than a few hundred.
- `Board` draws all its cards, so a lane with a thousand is slow.
- A finger that holds a card on a `Board` lifts it, so on a phone its menu is only on the page of the card.
