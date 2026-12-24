// Made-up files to try the editor on.

export const BRIEF = `# Launch brief

We open the boathouse booking service on **14 January**. This page says what has to be true by then and who is looking after it.

## Who it is for

People who already rent a boat from us, *about 140 of them*. They book by phone today, and most of them would rather not. See [the handbook](node:h4ndb) for how it works now.

## What has to work

- Book, move and cancel a slot from a phone
- See who has the boat right now
  - The small one
  - The big one
- Get a message when the weather closes the harbor

1. Dana writes the texts
2. Sam tries it on the water
3. Everybody else tries to break it

- [x] Pick a date
- [ ] Ask the harbor office
- [ ] Print the sign for the door

> We used to write bookings on the wall. It worked until somebody painted the wall.

## Prices

| Boat  | People | Half a day |
| :---- | -----: | ---------: |
| Small |      4 |        120 |
| Big   |      9 |        210 |

\`\`\`js
export function price(boat, hours) {
  // Half a day is the shortest we do.
  const days = Math.max(0.5, hours / 24);
  return boat.price * days;
}
\`\`\`

Run \`nbk demo\` to try it. The key hangs on hook 7.[^1]

---

Payments can wait.

[^1]: Not on hook 11, whatever the old sign says.
`;

export const WRAPPED = `---
title: Old readme
tags: [boats, water]
---

Boathouse
=========

This file was written in a program that starts a new line after about
seventy letters. Nobody who reads it should notice, so these lines are
*one paragraph* here.

Two spaces at the end  
or a backslash\\
make a real new line.

* stars instead of dashes
* and a second line in the
  same item

> a quote
> on two lines
>
> > and one inside it

    code by indentation

Text with \\*stars\\*, an &amp; and a <kbd>Ctrl</kbd> key. ~~Gone.~~ <!-- a note to self -->
`;

export const THINGS = `# Things in a page

A picture on its own:

![The small boat on the water](pictures/boat.jpg)

A node as a card, and one that is a picture:

![Harbor calendar](node:c4l)

![The small boat](node:ph0to)

One that is gone: ![Old map](maps/old.png) and a link by name, [[Handbook]].

Ask [@Dana](node:dana) or look at https://example.org/tides before you go.
`;
